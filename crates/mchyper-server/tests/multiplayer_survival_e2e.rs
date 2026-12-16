//! Phase 19 Wave 19A E2E proofs:
//! - Live 2-player visibility (`PlayerInfoUpdateS2C`, `SpawnEntityS2C`,
//!   `TeleportEntityS2C`, `RemoveEntitiesS2C`, `PlayerInfoRemoveS2C`)
//! - Survival status (`SetHealthS2C`, `SetExperienceS2C`, `UpdateTimeS2C`)
//! - Broadcast chat (`ChatMessageC2S` -> `SystemChatMessageS2C` to all peers)
//! - `playerdata/<uuid>.dat` load on join and atomic CoW flush on disconnect
//!   and `/save-all`, preserving `neoforge:attachments`, `ForgeData`, and
//!   inventory tags bit-identically (and never writing when `save_world=false`).

use std::io::Write as _;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mchyper_proto::codec::{
    DEFAULT_MAX_PACKET_BYTES, encode_compressed_frame, encode_frame, read_compressed_frame_from,
    read_frame_from,
};
use mchyper_proto::gameplay_1_21_1::{
    ChatMessageC2S, ENTITY_TYPE_PLAYER, PlayerInfoRemoveS2C, PlayerInfoUpdateS2C,
    RemoveEntitiesS2C, SetExperienceS2C, SetHealthS2C, SetHeldItemC2S,
    SetPlayerPositionAndRotationC2S, SpawnEntityS2C, TeleportEntityS2C, UpdateTimeS2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S, ChunkBatchStartS2C,
    ConfirmTeleportationC2S, GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C, RegistryDataS2C,
    SelectKnownPacksC2S, SelectKnownPacksS2C, SetDefaultSpawnPositionS2C, SetHeldItemS2C,
    SystemChatMessageS2C, UpdateTagsS2C, VanillaPlayLoginS2C,
};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag};
use mchyper_world::playerdata::PlayerSave;

static UNIQUE: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        if self.0.exists() && std::fs::remove_dir_all(&self.0).is_err() {
            eprintln!("temp dir cleanup failed: {}", self.0.display());
        }
    }
}

fn temp_world_dir(tag: &str) -> TempDir {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let id = UNIQUE.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mchyper-mp-survival-{tag}-{}-{nanos}-{id}",
        std::process::id()
    ));
    std::fs::create_dir_all(dir.join("playerdata")).expect("create temp playerdata dir");
    TempDir(dir)
}

fn format_uuid_dashed(uuid: &[u8; 16]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        uuid[0],
        uuid[1],
        uuid[2],
        uuid[3],
        uuid[4],
        uuid[5],
        uuid[6],
        uuid[7],
        uuid[8],
        uuid[9],
        uuid[10],
        uuid[11],
        uuid[12],
        uuid[13],
        uuid[14],
        uuid[15],
    )
}

fn compound(entries: Vec<(&str, NbtTag)>) -> NbtTag {
    let mut c = NbtCompound::new();
    for (k, v) in entries {
        c.insert(k, v);
    }
    NbtTag::Compound(c)
}

fn write_playerdata(world_dir: &Path, uuid: &[u8; 16], root: &NbtRoot) -> PathBuf {
    let path = world_dir
        .join("playerdata")
        .join(format!("{}.dat", format_uuid_dashed(uuid)));
    let save = PlayerSave::from_root(root.clone()).expect("build PlayerSave from root");
    save.save_atomic(&path).expect("write playerdata");
    path
}

fn diff_nbt(expected: &NbtTag, actual: &NbtTag, path: &str) -> Option<String> {
    if expected == actual {
        return None;
    }
    match (expected, actual) {
        (NbtTag::Compound(ec), NbtTag::Compound(ac)) => {
            for (k, ev) in ec.entries() {
                match ac.get(k) {
                    None => return Some(format!("missing key {path}.{k}")),
                    Some(av) => {
                        if let Some(d) = diff_nbt(ev, av, &format!("{path}.{k}")) {
                            return Some(d);
                        }
                    }
                }
            }
            for (k, _) in ac.entries() {
                if ec.get(k).is_none() {
                    return Some(format!("unexpected key {path}.{k}"));
                }
            }
            Some(format!("compound mismatch at {path}"))
        }
        _ => Some(format!("mismatch at {path}: expected {expected:?}, got {actual:?}")),
    }
}

fn build_modded_player_root(uuid: &[u8; 16]) -> NbtRoot {
    let mut root = NbtCompound::new();
    root.insert("DataVersion", NbtTag::Int(3955));
    root.insert(
        "UUID",
        NbtTag::IntArray(vec![
            i32::from_be_bytes([uuid[0], uuid[1], uuid[2], uuid[3]]),
            i32::from_be_bytes([uuid[4], uuid[5], uuid[6], uuid[7]]),
            i32::from_be_bytes([uuid[8], uuid[9], uuid[10], uuid[11]]),
            i32::from_be_bytes([uuid[12], uuid[13], uuid[14], uuid[15]]),
        ]),
    );
    root.insert(
        "Pos",
        NbtTag::List(NbtList::new(
            6,
            vec![
                NbtTag::Double(12.5),
                NbtTag::Double(70.0),
                NbtTag::Double(-8.5),
            ],
        )),
    );
    root.insert(
        "Rotation",
        NbtTag::List(NbtList::new(
            5,
            vec![NbtTag::Float(45.0), NbtTag::Float(-10.0)],
        )),
    );
    root.insert("Dimension", NbtTag::String("minecraft:overworld".to_owned()));
    root.insert("playerGameType", NbtTag::Int(0));
    root.insert("Health", NbtTag::Float(18.0));
    root.insert("foodLevel", NbtTag::Int(16));
    root.insert("XpLevel", NbtTag::Int(7));
    root.insert("XpP", NbtTag::Float(0.5));
    root.insert("SelectedItemSlot", NbtTag::Int(3));
    root.insert(
        "ForgeData",
        compound(vec![
            ("PlayerPersisted", compound(vec![("quest_stage", NbtTag::Int(4))])),
            ("mana_pool", NbtTag::Double(1250.5)),
        ]),
    );
    root.insert(
        "neoforge:attachments",
        compound(vec![
            (
                "ars_nouveau:mana",
                compound(vec![("current", NbtTag::Int(500)), ("max", NbtTag::Int(800))]),
            ),
            (
                "curios:inventory",
                compound(vec![("slots", NbtTag::ByteArray(vec![1, 2, 3, 4]))]),
            ),
        ]),
    );
    root.insert(
        "abilities",
        compound(vec![
            ("flying", NbtTag::Byte(0)),
            ("walkSpeed", NbtTag::Float(0.1)),
        ]),
    );
    root.insert(
        "Inventory",
        NbtTag::List(NbtList::new(
            10,
            vec![compound(vec![
                ("Slot", NbtTag::Byte(3)),
                ("id", NbtTag::String("mekanism:atomic_disassembler".to_owned())),
                ("count", NbtTag::Int(1)),
                (
                    "components",
                    compound(vec![(
                        "mekanism:energy",
                        compound(vec![("energy", NbtTag::Long(1_000_000))]),
                    )]),
                ),
            ])],
        )),
    );
    root.insert("EnderItems", NbtTag::List(NbtList::new(0, Vec::new())));
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

struct LiveClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

struct JoinSnapshot {
    entity_id: i32,
    held_slot: u8,
    sync_pos: SynchronizePlayerPosition,
    health: SetHealthS2C,
    xp: SetExperienceS2C,
    time: UpdateTimeS2C,
    player_info: PlayerInfoUpdateS2C,
    spawned_peers: Vec<SpawnEntityS2C>,
}

impl LiveClient {
    fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).expect("connect to VanillaSessionServer");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("set read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .expect("set write timeout");
        stream.set_nodelay(true).expect("set nodelay");
        Self {
            stream,
            threshold: None,
        }
    }

    fn send<P: Packet>(&mut self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => encode_compressed_frame(P::ID, &packet.encode(), thr).expect("encode"),
            None => encode_frame(P::ID, &packet.encode()),
        };
        self.stream.write_all(&frame).expect("write frame");
        self.stream.flush().expect("flush");
    }

    fn read_raw(&mut self) -> (i32, Vec<u8>) {
        let frame = match self.threshold {
            Some(thr) => read_compressed_frame_from(&mut self.stream, thr, DEFAULT_MAX_PACKET_BYTES)
                .expect("read compressed frame"),
            None => read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES)
                .expect("read raw frame"),
        };
        (frame.packet_id, frame.payload)
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        let (id, payload) = self.read_raw();
        assert_eq!(id, P::ID, "expected packet id {:#x}, got {id:#x}", P::ID);
        P::decode(&payload).expect("decode packet")
    }

    fn join_play(&mut self, addr: SocketAddr, username: &str, uuid: [u8; 16], expected_peers: usize) -> JoinSnapshot {
        self.send(&Handshake {
            protocol_version: ProtocolVersion::V1_21_1.get(),
            server_addr: "127.0.0.1".to_owned(),
            server_port: addr.port(),
            next_state: 2,
        });
        self.send(&LoginStart {
            name: username.to_owned(),
            uuid,
        });
        let comp: SetCompression = self.read_typed();
        self.threshold = Some(comp.threshold);
        let login_ok: LoginSuccess = self.read_typed();
        assert_eq!((login_ok.uuid, login_ok.username.as_str()), (uuid, username));
        self.send(&LoginAcknowledged);

        let packs: SelectKnownPacksS2C = self.read_typed();
        self.send(&SelectKnownPacksC2S { packs: packs.packs });
        for _ in 0..11 {
            let _reg: RegistryDataS2C = self.read_typed();
        }
        let _tags: UpdateTagsS2C = self.read_typed();
        let _finish: FinishConfiguration = self.read_typed();
        self.send(&AcknowledgeFinishConfiguration);

        let login: VanillaPlayLoginS2C = self.read_typed();
        let _spawn: SetDefaultSpawnPositionS2C = self.read_typed();
        let held: SetHeldItemS2C = self.read_typed();
        let _event: GameEventS2C = self.read_typed();
        let _center: SetCenterChunk = self.read_typed();
        let _bs: ChunkBatchStartS2C = self.read_typed();
        loop {
            let (id, payload) = self.read_raw();
            if id == ChunkBatchFinishedS2C::ID {
                let _bf = ChunkBatchFinishedS2C::decode(&payload).expect("ChunkBatchFinished");
                break;
            }
            assert_eq!(id, ChunkDataPacket::ID);
        }
        let sync_pos: SynchronizePlayerPosition = self.read_typed();
        let keep_alive: PlayKeepAliveS2C = self.read_typed();
        let health: SetHealthS2C = self.read_typed();
        let xp: SetExperienceS2C = self.read_typed();
        let time: UpdateTimeS2C = self.read_typed();
        let player_info: PlayerInfoUpdateS2C = self.read_typed();
        let mut spawned_peers = Vec::with_capacity(expected_peers);
        for _ in 0..expected_peers {
            spawned_peers.push(self.read_typed::<SpawnEntityS2C>());
        }

        self.send(&ConfirmTeleportationC2S {
            teleport_id: sync_pos.teleport_id,
        });
        self.send(&ChunkBatchReceivedC2S {
            chunks_per_tick: 5.0,
        });
        self.send(&PlayKeepAliveC2S {
            keep_alive_id: keep_alive.keep_alive_id,
        });

        JoinSnapshot {
            entity_id: login.entity_id,
            held_slot: held.slot,
            sync_pos,
            health,
            xp,
            time,
            player_info,
            spawned_peers,
        }
    }

    fn read_until_packet<P: Packet>(&mut self, what: &str) -> P {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let (id, payload) = self.read_raw();
            if id == P::ID {
                return P::decode(&payload).expect("decode target packet");
            }
        }
        panic!("timed out waiting for {what}");
    }

    fn disconnect(self) {
        if self.stream.shutdown(Shutdown::Both).is_err() {
            // Socket closes on drop.
        }
    }
}

#[test]
fn two_player_visibility_chat_movement_and_playerdata_cow_persistence() {
    let world = temp_world_dir("live");
    let uuid_a: [u8; 16] = [
        0x11, 0x11, 0x11, 0x11, 0x22, 0x22, 0x33, 0x33, 0x44, 0x44, 0x55, 0x55, 0x55, 0x55, 0x55,
        0x55,
    ];
    let uuid_b: [u8; 16] = [
        0xaa, 0xaa, 0xaa, 0xaa, 0xbb, 0xbb, 0xcc, 0xcc, 0xdd, 0xdd, 0xee, 0xee, 0xee, 0xee, 0xee,
        0xee,
    ];

    let orig_root = build_modded_player_root(&uuid_a);
    let path_a = write_playerdata(&world.0, &uuid_a, &orig_root);

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(world.0.clone()),
        desktop_join: true,
        save_world: true,
        multiplayer_visibility: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start multiplayer VanillaSessionServer");

    let addr = server.addr();

    // 1) PlayerA connects -> receives saved pose, held slot, health, and XP.
    let mut client_a = LiveClient::connect(addr);
    let snap_a = client_a.join_play(addr, "PlayerA", uuid_a, 0);
    assert_eq!(
        (snap_a.sync_pos.x, snap_a.sync_pos.y, snap_a.sync_pos.z),
        (12.5, 70.0, -8.5),
        "PlayerA must spawn at saved playerdata pos"
    );
    assert_eq!(snap_a.held_slot, 3, "PlayerA must spawn with saved SelectedItemSlot=3");
    assert_eq!(snap_a.health.health, 18.0, "PlayerA must receive saved Health=18.0");
    assert_eq!(snap_a.health.food, 16, "PlayerA must receive saved foodLevel=16");
    assert_eq!(snap_a.xp.level, 7, "PlayerA must receive saved XpLevel=7");
    assert_eq!(snap_a.xp.experience_bar, 0.5);
    assert_eq!(snap_a.time.time_of_day, 6000);
    assert!(
        snap_a.player_info.entries.iter().any(|e| e.uuid == uuid_a && e.name == "PlayerA" && e.listed),
        "PlayerA must appear in own PlayerInfoUpdateS2C"
    );

    // 2) PlayerB connects concurrently -> both receive mutual Tab + SpawnEntityS2C!
    let mut client_b = LiveClient::connect(addr);
    let snap_b = client_b.join_play(addr, "PlayerB", uuid_b, 1);
    assert!(
        snap_b.player_info.entries.iter().any(|e| e.uuid == uuid_a && e.name == "PlayerA")
            && snap_b.player_info.entries.iter().any(|e| e.uuid == uuid_b && e.name == "PlayerB"),
        "PlayerB Tab list must include both PlayerA and PlayerB"
    );
    assert_eq!(snap_b.spawned_peers.len(), 1);
    let spawn_a_on_b = &snap_b.spawned_peers[0];
    assert_eq!(spawn_a_on_b.entity_id, snap_a.entity_id);
    assert_eq!(spawn_a_on_b.entity_uuid, uuid_a);
    assert_eq!(spawn_a_on_b.entity_type, ENTITY_TYPE_PLAYER);
    assert_eq!((spawn_a_on_b.x, spawn_a_on_b.y, spawn_a_on_b.z), (12.5, 70.0, -8.5));

    let info_b_on_a: PlayerInfoUpdateS2C = client_a.read_typed();
    assert!(
        info_b_on_a.entries.iter().any(|e| e.uuid == uuid_b && e.name == "PlayerB"),
        "PlayerA must receive PlayerInfoUpdateS2C for PlayerB"
    );
    let spawn_b_on_a: SpawnEntityS2C = client_a.read_typed();
    assert_eq!(spawn_b_on_a.entity_id, snap_b.entity_id);
    assert_eq!(spawn_b_on_a.entity_uuid, uuid_b);
    assert_eq!(spawn_b_on_a.entity_type, ENTITY_TYPE_PLAYER);

    // 3) PlayerA moves + switches hotbar -> PlayerB receives live TeleportEntityS2C.
    client_a.send(&SetPlayerPositionAndRotationC2S {
        x: 25.0,
        y: 72.0,
        z: 4.0,
        yaw: 90.0,
        pitch: -15.0,
        on_ground: true,
    });
    client_a.send(&SetHeldItemC2S { slot: 5 });

    let teleport_on_b: TeleportEntityS2C =
        client_b.read_until_packet("TeleportEntityS2C for PlayerA");
    assert_eq!(teleport_on_b.entity_id, snap_a.entity_id);
    assert_eq!((teleport_on_b.x, teleport_on_b.y, teleport_on_b.z), (25.0, 72.0, 4.0));
    assert!(teleport_on_b.on_ground);

    // 4) PlayerA chats -> BOTH PlayerA and PlayerB receive "<PlayerA> base 1 pipes online!".
    client_a.send(&ChatMessageC2S {
        message: "base 1 pipes online!".to_owned(),
        timestamp: 1_700_000_000_000,
        salt: 42,
        signature: None,
        message_count: 0,
        acknowledged: [0; 3],
    });
    let chat_on_a: SystemChatMessageS2C = client_a.read_until_packet("SystemChatMessageS2C on PlayerA");
    let chat_on_b: SystemChatMessageS2C = client_b.read_until_packet("SystemChatMessageS2C on PlayerB");
    assert!(
        String::from_utf8_lossy(&chat_on_a.content_nbt).contains("<PlayerA> base 1 pipes online!"),
        "PlayerA chat mismatch: {:?}",
        String::from_utf8_lossy(&chat_on_a.content_nbt)
    );
    assert!(
        String::from_utf8_lossy(&chat_on_b.content_nbt).contains("<PlayerA> base 1 pipes online!"),
        "PlayerB chat mismatch: {:?}",
        String::from_utf8_lossy(&chat_on_b.content_nbt)
    );

    // 5) PlayerA disconnects -> PlayerB receives RemoveEntitiesS2C + PlayerInfoRemoveS2C.
    client_a.disconnect();
    let remove_ent: RemoveEntitiesS2C = client_b.read_until_packet("RemoveEntitiesS2C for PlayerA");
    assert_eq!(remove_ent.entity_ids, vec![snap_a.entity_id]);
    let remove_info: PlayerInfoRemoveS2C =
        client_b.read_until_packet("PlayerInfoRemoveS2C for PlayerA");
    assert_eq!(remove_info.uuids, vec![uuid_a]);

    client_b.disconnect();
    server.shutdown();

    // 6) Reload playerdata/<uuid_a>.dat and prove CoW save + 0 unexpected diffs.
    let reloaded = PlayerSave::read_from_file(&path_a).expect("reload saved playerdata");
    assert_eq!(reloaded.pos, [25.0, 72.0, 4.0]);
    assert_eq!(reloaded.selected_item_slot, 5);
    assert_eq!(reloaded.health, 18.0);
    assert_eq!(reloaded.xp_level, 7);

    let mut unexpected_diffs = Vec::new();
    for key in [
        "DataVersion",
        "UUID",
        "abilities",
        "ForgeData",
        "neoforge:attachments",
        "Inventory",
        "EnderItems",
    ] {
        match (orig_root.get(key), reloaded.raw_root.get(key)) {
            (Some(exp), Some(act)) => {
                if let Some(d) = diff_nbt(exp, act, key) {
                    unexpected_diffs.push(d);
                }
            }
            _ => unexpected_diffs.push(format!("missing key {key}")),
        }
    }
    assert!(
        unexpected_diffs.is_empty(),
        "unexpected_diffs={unexpected_diffs:?}"
    );
    let leftover_tmp: Vec<_> = std::fs::read_dir(world.0.join("playerdata"))
        .expect("read playerdata dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(leftover_tmp.is_empty(), "leftover tmp files: {leftover_tmp:?}");
}

#[test]
fn read_only_never_writes_playerdata_and_save_all_flushes_live() {
    let world = temp_world_dir("save-all");
    let uuid_a: [u8; 16] = [
        0x22, 0x22, 0x22, 0x22, 0x33, 0x33, 0x44, 0x44, 0x55, 0x55, 0x66, 0x66, 0x66, 0x66, 0x66,
        0x66,
    ];
    let orig_root = build_modded_player_root(&uuid_a);
    let path_a = write_playerdata(&world.0, &uuid_a, &orig_root);
    let orig_bytes = std::fs::read(&path_a).expect("read original bytes");

    // 1) save_world = false MUST never touch playerdata/<uuid_a>.dat.
    {
        let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
            world_dir: Some(world.0.clone()),
            desktop_join: true,
            save_world: false,
            multiplayer_visibility: true,
            ..VanillaSessionConfig::default()
        })
        .expect("start read-only session");
        let mut client = LiveClient::connect(server.addr());
        let snap = client.join_play(server.addr(), "ReadOnlyA", uuid_a, 0);
        assert_eq!((snap.sync_pos.x, snap.sync_pos.y, snap.sync_pos.z), (12.5, 70.0, -8.5));
        client.send(&SetPlayerPositionAndRotationC2S {
            x: 99.0,
            y: 80.0,
            z: 99.0,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
        });
        client.send(&SetHeldItemC2S { slot: 7 });
        client.send(&ChatCommandC2S {
            command: "save-all".to_owned(),
        });
        let reply: SystemChatMessageS2C = client.read_until_packet("read-only /save-all reply");
        assert!(String::from_utf8_lossy(&reply.content_nbt).contains("read-only mode"));
        client.disconnect();
        server.shutdown();
    }
    assert_eq!(
        std::fs::read(&path_a).expect("read bytes after read-only run"),
        orig_bytes,
        "save_world=false must leave playerdata byte-identical"
    );

    // 2) save_world = true + /save-all flushes playerdata atomically while connected.
    {
        let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
            world_dir: Some(world.0.clone()),
            desktop_join: true,
            save_world: true,
            multiplayer_visibility: true,
            ..VanillaSessionConfig::default()
        })
        .expect("start writable session");
        let mut client = LiveClient::connect(server.addr());
        let _snap = client.join_play(server.addr(), "LiveSaverA", uuid_a, 0);
        client.send(&SetPlayerPositionAndRotationC2S {
            x: 40.0,
            y: 75.0,
            z: -12.0,
            yaw: 180.0,
            pitch: 5.0,
            on_ground: true,
        });
        client.send(&SetHeldItemC2S { slot: 6 });
        client.send(&ChatCommandC2S {
            command: "save-all".to_owned(),
        });
        let reply: SystemChatMessageS2C = client.read_until_packet("/save-all reply");
        let reply_text = String::from_utf8_lossy(&reply.content_nbt);
        assert!(
            reply_text.contains("players=1"),
            "expected players=1 in /save-all reply, got: {reply_text}"
        );

        let flushed = PlayerSave::read_from_file(&path_a).expect("read flushed playerdata");
        assert_eq!(flushed.pos, [40.0, 75.0, -12.0]);
        assert_eq!(flushed.selected_item_slot, 6);
        assert_eq!(
            orig_root.get("neoforge:attachments"),
            flushed.raw_root.get("neoforge:attachments")
        );
        assert_eq!(orig_root.get("ForgeData"), flushed.raw_root.get("ForgeData"));

        client.disconnect();
        server.shutdown();
    }
}
