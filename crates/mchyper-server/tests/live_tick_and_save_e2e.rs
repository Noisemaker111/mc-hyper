//! Phase 24 Wave 24B end-to-end proofs:
//! 1. Live 20-TPS-capable background ticker (`VanillaSessionConfig::live_tick_interval_ms`)
//!    feeding genuine `ParallelIslandWorld` + `NativeModExecutor` `TickSample`s
//!    into `TickTelemetry` (`/tps`, `/profiler`, `telemetry_snapshot`), with clean
//!    prompt `stop()`/`shutdown()`.
//! 2. Transactional `WorldSaveCoordinator` (`flush_world_atomic`) via `/save-all`
//!    persisting block mutations, chest `BlockEntityRecord` item moves, and player
//!    position atomically into `.mca` + `playerdata/<uuid>.dat` with zero `.tmp`
//!    files and zero unexpected diffs.
//! 3. External F1–F12 Server Map auto-generation wired into `DropInServer`
//!    (`DropInOptions::auto_map_limit`), emitting valid JSONL into `aot_cache_dir`
//!    without adding or modifying a single file inside `pack_dir`.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mchyper_core::BlockPos;
use mchyper_mmt::map_jsonl::ServerMapCorpus;
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::gameplay_1_21_1::SetPlayerPositionAndRotationC2S;
use mchyper_proto::interaction_1_21_1::{BlockEntityDataS2C, ContainerSetContentS2C, HAND_MAIN};
use mchyper_proto::modded_sync::{
    ClickContainerC2S, CloseContainerC2S, ContainerSetSlotS2C, OpenScreenS2C,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, FinishConfiguration, Handshake,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, ProtocolVersion, SetCenterChunk,
    SetCompression, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchStartS2C,
    GameEventS2C, PlayKeepAliveS2C, RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C,
    SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S,
    VanillaPlayLoginS2C,
};
use mchyper_server::pack_runner::{DropInOptions, start_dropin_with_options};
use mchyper_server::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::block_entities::BlockEntityStore;
use mchyper_world::chunk::ChunkColumn;
use mchyper_world::mca::{COMPRESSION_ZLIB, RegionChunk, RegionFile};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag, diff_nbt};
use mchyper_world::palette::{bits_per_entry_for_palette, pack_section_indices};
use mchyper_world::playerdata::PlayerSave;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("temp cleanup failed for {}: {err}", self.0.display());
        }
    }
}

fn temp_dir(tag: &str) -> TempDir {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!(
        "mchyper-live-tick-save-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create temp dir");
    TempDir(path)
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

struct LiveClient {
    stream: TcpStream,
    threshold: Option<i32>,
}

impl LiveClient {
    fn connect_and_join(
        addr: SocketAddr,
        chunk_count: usize,
        username: &str,
        uuid: [u8; 16],
    ) -> Self {
        let stream = TcpStream::connect(addr).expect("connect live client");
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("write timeout");
        stream.set_nodelay(true).expect("set nodelay");

        let mut client = Self {
            stream,
            threshold: None,
        };

        client.send(&Handshake {
            protocol_version: ProtocolVersion::V1_21_1.get(),
            server_addr: "127.0.0.1".to_owned(),
            server_port: addr.port(),
            next_state: 2,
        });
        client.send(&LoginStart {
            name: username.to_owned(),
            uuid,
        });
        let compression: SetCompression = client.read_typed();
        client.threshold = Some(compression.threshold);
        let _login_success: LoginSuccess = client.read_typed();
        client.send(&LoginAcknowledged);

        let packs: SelectKnownPacksS2C = client.read_typed();
        client.send(&SelectKnownPacksC2S { packs: packs.packs });
        for _ in 0..11 {
            let _: RegistryDataS2C = client.read_typed();
        }
        let _: UpdateTagsS2C = client.read_typed();
        let _: FinishConfiguration = client.read_typed();
        client.send(&AcknowledgeFinishConfiguration);

        let _: VanillaPlayLoginS2C = client.read_typed();
        let _: SetDefaultSpawnPositionS2C = client.read_typed();
        let _: SetHeldItemS2C = client.read_typed();
        let _: GameEventS2C = client.read_typed();
        let _: SetCenterChunk = client.read_typed();
        let _: ChunkBatchStartS2C = client.read_typed();
        for _ in 0..chunk_count {
            let _: ChunkDataPacket = client.read_typed();
        }
        let _: ChunkBatchFinishedS2C = client.read_typed();
        let _: SynchronizePlayerPosition = client.read_typed();
        let _: PlayKeepAliveS2C = client.read_typed();

        client
    }

    fn send<P: Packet>(&mut self, packet: &P) {
        let frame = match self.threshold {
            Some(thr) => {
                encode_compressed_frame(P::ID, &packet.encode(), thr).expect("encode compressed")
            }
            None => encode_frame(P::ID, &packet.encode()),
        };
        self.stream.write_all(&frame).expect("send packet");
        self.stream.flush().expect("flush packet");
    }

    fn read_raw(&mut self) -> RawFrame {
        match self.threshold {
            Some(thr) => {
                read_compressed_frame_from(&mut self.stream, thr, DEFAULT_MAX_PACKET_BYTES)
                    .expect("read compressed frame")
            }
            None => {
                read_frame_from(&mut self.stream, DEFAULT_MAX_PACKET_BYTES).expect("read frame")
            }
        }
    }

    fn read_until_packet<P: Packet>(&mut self, what: &str) -> P {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let frame = self.read_raw();
            if frame.packet_id == P::ID {
                return P::decode(&frame.payload).unwrap_or_else(|e| {
                    panic!("decode {what} (id=0x{:02x}): {e:?}", P::ID);
                });
            }
        }
        panic!("timed out waiting for {what}");
    }

    fn read_typed<P: Packet>(&mut self) -> P {
        self.read_until_packet::<P>(std::any::type_name::<P>())
    }

    fn send_command(&mut self, command: &str) -> String {
        self.send(&ChatCommandC2S {
            command: command.to_owned(),
        });
        let chat: SystemChatMessageS2C = self.read_until_packet("SystemChatMessageS2C");
        String::from_utf8_lossy(&chat.content_nbt).into_owned()
    }

    fn disconnect(self) {
        if self.stream.shutdown(Shutdown::Both).is_err() {
            // Socket closes on drop.
        }
    }
}

fn parse_u64_field(text: &str, prefix: &str) -> Option<u64> {
    let idx = text.find(prefix)?;
    let rest = &text[idx + prefix.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

// ---------------------------------------------------------------------------
// Test 1: Live 20-TPS background ticker -> /tps & /profiler -> clean stop
// ---------------------------------------------------------------------------

#[test]
fn live_20tps_background_ticker_feeds_tps_and_profiler() {
    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        live_tick_interval_ms: Some(5),
        ..VanillaSessionConfig::default()
    })
    .expect("start server with background ticker");

    wait_until("live_ticks_executed >= 5", || {
        server.live_ticks_executed() >= 5
    });

    let snap = server.telemetry_snapshot(3);
    assert!(
        snap.window_ticks >= 5,
        "expected telemetry window_ticks >= 5, got {}",
        snap.window_ticks
    );
    assert!(
        snap.subsystem_avg_us.world_islands_us >= 1,
        "expected non-zero world_islands_us average, got {}",
        snap.subsystem_avg_us.world_islands_us
    );
    assert!(
        snap.subsystem_avg_us.total_us >= 1,
        "expected non-zero total_us average, got {}",
        snap.subsystem_avg_us.total_us
    );

    let chunk_count = server.chunk_packets().len();
    let mut client =
        LiveClient::connect_and_join(server.addr(), chunk_count, "TickObserver", [0x41u8; 16]);

    let tps_reply = client.send_command("tps");
    assert!(
        tps_reply.contains("MC Hyper /tps:") && tps_reply.contains("TPS:"),
        "unexpected /tps reply: {tps_reply}"
    );
    let tps_live_ticks =
        parse_u64_field(&tps_reply, "live_ticks=").expect("live_ticks= field in /tps");
    assert!(
        tps_live_ticks >= 5,
        "expected non-zero live_ticks >= 5 in /tps reply, got {tps_live_ticks}: {tps_reply}"
    );

    let profiler_reply = client.send_command("profiler");
    assert!(
        profiler_reply.contains("MC Hyper profiler:"),
        "unexpected /profiler reply: {profiler_reply}"
    );
    let prof_live_ticks =
        parse_u64_field(&profiler_reply, "live_ticks=").expect("live_ticks= field in /profiler");
    let prof_islands =
        parse_u64_field(&profiler_reply, "islands=").expect("islands= field in /profiler");
    let _prof_mods = parse_u64_field(&profiler_reply, "mods=").expect("mods= field in /profiler");
    assert!(
        prof_live_ticks >= 5 && prof_islands >= 1,
        "expected live_ticks>=5 and islands>=1 in /profiler: {profiler_reply}"
    );

    client.disconnect();
    let stop_start = Instant::now();
    server.shutdown();
    let stop_elapsed = stop_start.elapsed();
    assert!(
        stop_elapsed < Duration::from_millis(200),
        "shutdown() must terminate background ticker promptly, took {:?}",
        stop_elapsed
    );
}

// ---------------------------------------------------------------------------
// Test 2: Transactional WorldSaveCoordinator (/save-all, zero .tmp, zero diffs)
// ---------------------------------------------------------------------------

fn compound(entries: Vec<(&str, NbtTag)>) -> NbtTag {
    let mut c = NbtCompound::new();
    for (k, v) in entries {
        c.insert(k, v);
    }
    NbtTag::Compound(c)
}

fn palette_entry_tag(name: &str, props: &[(&str, &str)]) -> NbtTag {
    let mut c = NbtCompound::new();
    c.insert("Name", NbtTag::String(name.to_owned()));
    if !props.is_empty() {
        let mut p = NbtCompound::new();
        for (k, v) in props {
            p.insert(k, NbtTag::String((*v).to_owned()));
        }
        c.insert("Properties", NbtTag::Compound(p));
    }
    NbtTag::Compound(c)
}

fn section_with_palette(
    y: i8,
    palette: Vec<NbtTag>,
    indices: Option<[u16; SECTION_VOLUME]>,
) -> NbtTag {
    let mut block_states = NbtCompound::new();
    let len = palette.len();
    block_states.insert("palette", NbtTag::List(NbtList::new(10, palette)));
    if let Some(idx) = indices
        && len > 1
    {
        let bits = bits_per_entry_for_palette(len);
        block_states.insert("data", NbtTag::LongArray(pack_section_indices(&idx, bits)));
    }
    let mut section = NbtCompound::new();
    section.insert("Y", NbtTag::Byte(y));
    section.insert("block_states", NbtTag::Compound(block_states));
    section.insert(
        "BlockLight",
        NbtTag::ByteArray(vec![0x77; SECTION_VOLUME / 2]),
    );
    NbtTag::Compound(section)
}

fn build_upgrade_modules_tag() -> NbtTag {
    compound(vec![
        ("CapacityTier", NbtTag::Int(4)),
        ("AutoSort", NbtTag::Byte(1)),
        (
            "FilterRules",
            NbtTag::List(NbtList::new(
                8,
                vec![
                    NbtTag::String("testmod:flux_crystal".to_owned()),
                    NbtTag::String("minecraft:stone".to_owned()),
                ],
            )),
        ),
        ("Checksum", NbtTag::Long(0x0123_4567_89AB_CDEF)),
    ])
}

fn build_test_world(world_dir: &Path, player_uuid: &[u8; 16]) -> (PathBuf, PathBuf, NbtRoot) {
    let region_dir = world_dir.join("region");
    let playerdata_dir = world_dir.join("playerdata");
    std::fs::create_dir_all(&region_dir).expect("create region dir");
    std::fs::create_dir_all(&playerdata_dir).expect("create playerdata dir");

    let chest_item = compound(vec![
        ("Slot", NbtTag::Byte(0)),
        ("id", NbtTag::String("testmod:flux_crystal".to_owned())),
        ("count", NbtTag::Int(32)),
        (
            "components",
            compound(vec![("testmod:purity", NbtTag::Int(99))]),
        ),
    ]);
    let chest_entity = compound(vec![
        ("id", NbtTag::String("minecraft:chest".to_owned())),
        ("x", NbtTag::Int(4)),
        ("y", NbtTag::Int(64)),
        ("z", NbtTag::Int(4)),
        ("keepPacked", NbtTag::Byte(0)),
        ("Items", NbtTag::List(NbtList::new(10, vec![chest_item]))),
        ("UpgradeModules", build_upgrade_modules_tag()),
    ]);

    let mut chunk0_indices = [0u16; SECTION_VOLUME];
    chunk0_indices[4 + 4 * 16] = 1;
    let chunk0_sections = vec![
        section_with_palette(0, vec![palette_entry_tag("minecraft:stone", &[])], None),
        section_with_palette(
            4,
            vec![
                palette_entry_tag("minecraft:air", &[]),
                palette_entry_tag("minecraft:chest", &[("facing", "north")]),
            ],
            Some(chunk0_indices),
        ),
    ];
    let mut root0 = NbtCompound::new();
    root0.insert("DataVersion", NbtTag::Int(3955));
    root0.insert("xPos", NbtTag::Int(0));
    root0.insert("yPos", NbtTag::Int(-4));
    root0.insert("zPos", NbtTag::Int(0));
    root0.insert("Status", NbtTag::String("minecraft:full".to_owned()));
    root0.insert("InhabitedTime", NbtTag::Long(12_345));
    root0.insert("sections", NbtTag::List(NbtList::new(10, chunk0_sections)));
    root0.insert(
        "block_entities",
        NbtTag::List(NbtList::new(10, vec![chest_entity])),
    );

    let chunk1_sections = vec![section_with_palette(
        0,
        vec![palette_entry_tag("minecraft:grass_block", &[])],
        None,
    )];
    let mut root1 = NbtCompound::new();
    root1.insert("DataVersion", NbtTag::Int(3955));
    root1.insert("xPos", NbtTag::Int(1));
    root1.insert("yPos", NbtTag::Int(-4));
    root1.insert("zPos", NbtTag::Int(0));
    root1.insert("Status", NbtTag::String("minecraft:full".to_owned()));
    root1.insert("InhabitedTime", NbtTag::Long(99_999));
    root1.insert("sections", NbtTag::List(NbtList::new(10, chunk1_sections)));
    root1.insert(
        "NeoForgeData",
        compound(vec![(
            "Marker",
            NbtTag::String("untouched_chunk_1_0".to_owned()),
        )]),
    );

    let mut region = RegionFile::new();
    region.chunks[0] = Some(RegionChunk {
        index: 0,
        timestamp: 1000,
        compression: COMPRESSION_ZLIB,
        root: NbtRoot {
            name: String::new(),
            value: root0,
        },
    });
    region.timestamps[0] = 1000;
    region.chunks[1] = Some(RegionChunk {
        index: 1,
        timestamp: 2000,
        compression: COMPRESSION_ZLIB,
        root: NbtRoot {
            name: String::new(),
            value: root1,
        },
    });
    region.timestamps[1] = 2000;
    let mca_path = region_dir.join("r.0.0.mca");
    std::fs::write(&mca_path, region.to_bytes().expect("encode r.0.0.mca")).expect("write mca");

    let mut p_root = NbtCompound::new();
    p_root.insert("DataVersion", NbtTag::Int(3955));
    p_root.insert(
        "UUID",
        NbtTag::IntArray(vec![
            i32::from_be_bytes([player_uuid[0], player_uuid[1], player_uuid[2], player_uuid[3]]),
            i32::from_be_bytes([player_uuid[4], player_uuid[5], player_uuid[6], player_uuid[7]]),
            i32::from_be_bytes([
                player_uuid[8],
                player_uuid[9],
                player_uuid[10],
                player_uuid[11],
            ]),
            i32::from_be_bytes([
                player_uuid[12],
                player_uuid[13],
                player_uuid[14],
                player_uuid[15],
            ]),
        ]),
    );
    p_root.insert(
        "Pos",
        NbtTag::List(NbtList::new(
            6,
            vec![
                NbtTag::Double(0.5),
                NbtTag::Double(80.0),
                NbtTag::Double(0.5),
            ],
        )),
    );
    p_root.insert(
        "Rotation",
        NbtTag::List(NbtList::new(
            5,
            vec![NbtTag::Float(0.0), NbtTag::Float(0.0)],
        )),
    );
    p_root.insert("Dimension", NbtTag::String("minecraft:overworld".to_owned()));
    p_root.insert("playerGameType", NbtTag::Int(0));
    p_root.insert("Health", NbtTag::Float(20.0));
    p_root.insert("foodLevel", NbtTag::Int(20));
    p_root.insert("XpLevel", NbtTag::Int(5));
    p_root.insert("XpP", NbtTag::Float(0.25));
    p_root.insert("SelectedItemSlot", NbtTag::Int(0));
    p_root.insert(
        "neoforge:attachments",
        compound(vec![("custom_mod:mana", NbtTag::Int(420))]),
    );
    let player_root = NbtRoot {
        name: String::new(),
        value: p_root,
    };
    let uuid_dashed = format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        player_uuid[0],
        player_uuid[1],
        player_uuid[2],
        player_uuid[3],
        player_uuid[4],
        player_uuid[5],
        player_uuid[6],
        player_uuid[7],
        player_uuid[8],
        player_uuid[9],
        player_uuid[10],
        player_uuid[11],
        player_uuid[12],
        player_uuid[13],
        player_uuid[14],
        player_uuid[15],
    );
    let player_path = playerdata_dir.join(format!("{uuid_dashed}.dat"));
    let save = PlayerSave::from_root(player_root.clone()).expect("PlayerSave from root");
    save.save_atomic(&player_path).expect("seed playerdata");

    (mca_path, player_path, player_root)
}

fn find_tmp_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            find_tmp_files(&p, out);
        } else if p
            .file_name()
            .is_some_and(|n| n.to_string_lossy().contains(".tmp"))
        {
            out.push(p);
        }
    }
}

#[test]
fn transactional_save_coordinator_flushes_blocks_chests_and_players() {
    let world = temp_dir("world-save");
    let player_uuid = [0x33u8; 16];
    let (mca_path, player_path, initial_player_root) = build_test_world(&world.0, &player_uuid);
    let initial_region =
        RegionFile::from_bytes(&std::fs::read(&mca_path).expect("read initial mca"))
            .expect("parse initial mca");
    let untouched_chunk1_before = initial_region
        .chunk(1)
        .expect("chunk 1 before")
        .root
        .clone();

    let server = VanillaSessionServer::start_with_config(VanillaSessionConfig {
        world_dir: Some(world.0.clone()),
        save_world: true,
        multiplayer_visibility: true,
        ..VanillaSessionConfig::default()
    })
    .expect("start server with save_world=true");
    assert_eq!(server.hydrated_block_entities(), 1);

    let chunk_count = server.chunk_packets().len();
    let mut client = LiveClient::connect_and_join(
        server.addr(),
        chunk_count,
        "CoordinatorTester",
        player_uuid,
    );

    // 1) Update player position
    client.send(&SetPlayerPositionAndRotationC2S {
        x: 24.5,
        y: 71.0,
        z: -14.5,
        yaw: 90.0,
        pitch: -10.0,
        on_ground: true,
    });

    // 2) Place a stone block at (2, 65, 2) in chunk (0, 0)
    let place_pos = WireBlockPos::new(2, 65, 2);
    client.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: place_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 1.0,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 1,
    });
    let ack_place: AcknowledgeBlockChangeS2C = client.read_until_packet("ack place");
    assert_eq!(ack_place.sequence, 1);
    let upd_place: BlockUpdate = client.read_until_packet("BlockUpdate place");
    assert_eq!((upd_place.pos, upd_place.block_state_id), (place_pos, 1));

    // 3) Open hydrated chest at (4, 64, 4) and move 32 flux_crystals from slot 0 -> slot 2
    let chest_wire_pos = WireBlockPos::new(4, 64, 4);
    client.send(&UseItemOnC2S {
        hand: HAND_MAIN,
        location: chest_wire_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 2,
    });
    let ack_chest: AcknowledgeBlockChangeS2C = client.read_until_packet("ack chest");
    assert_eq!(ack_chest.sequence, 2);
    let open: OpenScreenS2C = client.read_until_packet("OpenScreenS2C");
    let window_id = u8::try_from(open.window_id).expect("window_id fits u8");
    let content: ContainerSetContentS2C = client.read_until_packet("ContainerSetContentS2C");
    assert_eq!(content.slots[0].count, 32);
    let crystal_wire_id = content.slots[0].item_id.expect("crystal wire id");
    let _: BlockEntityDataS2C = client.read_until_packet("BlockEntityDataS2C");

    client.send(&ClickContainerC2S {
        window_id,
        state_id: content.state_id,
        slot: 0,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let slot0: ContainerSetSlotS2C = client.read_until_packet("slot0 cleared");
    assert_eq!((slot0.slot, slot0.item_count), (0, 0));

    client.send(&ClickContainerC2S {
        window_id,
        state_id: slot0.state_id,
        slot: 2,
        button: 0,
        mode: 0,
        changed_slots: Vec::new(),
        carried_count: 0,
        carried_item_id: None,
    });
    let slot2: ContainerSetSlotS2C = client.read_until_packet("slot2 placed");
    assert_eq!(
        (slot2.slot, slot2.item_count, slot2.item_id),
        (2, 32, Some(crystal_wire_id))
    );

    client.send(&CloseContainerC2S { window_id });
    wait_until("container close counted", || {
        server.containers_closed() == 1
    });

    // 4) Unified /save-all routed through WorldSaveCoordinator::flush_world_atomic
    let save_reply = client.send_command("save-all");
    assert!(
        save_reply.contains("blocks=1")
            && save_reply.contains("block_entities=1")
            && save_reply.contains("players=1"),
        "expected unified save counts in /save-all reply, got: {save_reply}"
    );

    let mut tmp_files = Vec::new();
    find_tmp_files(&world.0, &mut tmp_files);
    assert!(
        tmp_files.is_empty(),
        "zero .tmp files must remain after atomic save, found: {tmp_files:?}"
    );

    client.disconnect();
    server.shutdown();

    // 5) Reload .mca + BlockEntityStore + playerdata from disk and verify zero unexpected diffs
    let saved_region =
        RegionFile::from_bytes(&std::fs::read(&mca_path).expect("read saved mca"))
            .expect("parse saved mca");
    let chunk0 = ChunkColumn::from_nbt(&saved_region.chunk(0).expect("chunk 0 after").root)
        .expect("decode chunk 0");
    assert_eq!(
        chunk0.get_block_at(2, 65, 2).map(|b| b.name.as_str()),
        Some("minecraft:stone"),
        "placed block at (2, 65, 2) must persist in .mca"
    );

    let chunk1_after = &saved_region.chunk(1).expect("chunk 1 after").root;
    let chunk1_diff = diff_nbt(
        &NbtTag::Compound(untouched_chunk1_before.value),
        &NbtTag::Compound(chunk1_after.value.clone()),
        "chunk1",
    );
    assert!(
        chunk1_diff.is_none(),
        "untouched chunk (1,0) must have unexpected_diffs == 0, got: {chunk1_diff:?}"
    );

    let rehydrated = BlockEntityStore::load_from_region_dir(&world.0.join("region"), 256)
        .expect("rehydrate saved block entities");
    assert_eq!(rehydrated.len(), 1);
    assert_eq!(rehydrated.total_items(), 32);
    let saved_chest = rehydrated
        .get(BlockPos::new(4, 64, 4))
        .expect("chest record at (4,64,4)");
    assert_eq!(saved_chest.items.len(), 1);
    assert_eq!(saved_chest.items[0].slot, 2);
    assert_eq!(saved_chest.items[0].id, "testmod:flux_crystal");
    assert_eq!(saved_chest.items[0].count, 32);
    let upgrade_diff = diff_nbt(
        &build_upgrade_modules_tag(),
        saved_chest
            .raw_compound
            .get("UpgradeModules")
            .expect("UpgradeModules preserved"),
        "UpgradeModules",
    );
    assert!(
        upgrade_diff.is_none(),
        "chest UpgradeModules NBT must have unexpected_diffs == 0, got: {upgrade_diff:?}"
    );

    let saved_player = PlayerSave::read_from_file(&player_path).expect("reload playerdata");
    assert_eq!(saved_player.pos, [24.5, 71.0, -14.5]);
    assert_eq!(saved_player.rotation, [90.0, -10.0]);
    assert_eq!(
        initial_player_root.value.get("neoforge:attachments"),
        saved_player.raw_root.value.get("neoforge:attachments")
    );
}

// ---------------------------------------------------------------------------
// Test 3: DropInServer external F1-F12 auto-map generation (pack_dir untouched)
// ---------------------------------------------------------------------------

fn build_stored_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut jar: Vec<u8> = Vec::new();
    let mut central: Vec<(String, usize, usize)> = Vec::new();
    for (name, data) in entries {
        let offset = jar.len();
        jar.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
        jar.extend_from_slice(data);
        central.push(((*name).to_string(), offset, data.len()));
    }
    let cd_offset = jar.len();
    for (name, offset, size) in &central {
        jar.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(*size as u32).to_le_bytes());
        jar.extend_from_slice(&(*size as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(*offset as u32).to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
    }
    let cd_size = jar.len() - cd_offset;
    jar.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&(central.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(central.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(cd_size as u32).to_le_bytes());
    jar.extend_from_slice(&(cd_offset as u32).to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar
}

struct CpBuilder {
    entries: Vec<Vec<u8>>,
}

impl CpBuilder {
    fn new() -> Self {
        Self {
            entries: vec![Vec::new()],
        }
    }

    fn add(&mut self, entry: Vec<u8>) -> u16 {
        if let Some(pos) = self.entries.iter().position(|e| *e == entry) {
            return pos as u16;
        }
        self.entries.push(entry);
        (self.entries.len() - 1) as u16
    }

    fn utf8(&mut self, text: &str) -> u16 {
        let mut entry = vec![1u8];
        entry.extend_from_slice(&(text.len() as u16).to_be_bytes());
        entry.extend_from_slice(text.as_bytes());
        self.add(entry)
    }

    fn class(&mut self, name: &str) -> u16 {
        let name_idx = self.utf8(name);
        let mut entry = vec![7u8];
        entry.extend_from_slice(&name_idx.to_be_bytes());
        self.add(entry)
    }

    fn name_and_type(&mut self, name: &str, desc: &str) -> u16 {
        let n = self.utf8(name);
        let d = self.utf8(desc);
        let mut entry = vec![12u8];
        entry.extend_from_slice(&n.to_be_bytes());
        entry.extend_from_slice(&d.to_be_bytes());
        self.add(entry)
    }

    fn methodref(&mut self, class_name: &str, name: &str, desc: &str) -> u16 {
        let c = self.class(class_name);
        let nt = self.name_and_type(name, desc);
        let mut entry = vec![10u8];
        entry.extend_from_slice(&c.to_be_bytes());
        entry.extend_from_slice(&nt.to_be_bytes());
        self.add(entry)
    }
}

fn code_attribute(code: &[u8], max_locals: u16) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&4u16.to_be_bytes());
    body.extend_from_slice(&max_locals.to_be_bytes());
    body.extend_from_slice(&(code.len() as u32).to_be_bytes());
    body.extend_from_slice(code);
    body.extend_from_slice(&0u16.to_be_bytes());
    body.extend_from_slice(&0u16.to_be_bytes());
    body
}

fn build_loop_poll_class(class_name: &str, method_name: &str, extra_nops: usize) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let code_idx = cp.utf8("Code");
    let poll_ref = cp.methodref(class_name, "poll", "(I)I");
    let poll_name = cp.utf8("poll");
    let poll_desc = cp.utf8("(I)I");
    let scan_name = cp.utf8(method_name);
    let scan_desc = cp.utf8("(I)I");

    let poll_code: [u8; 2] = [0x1a, 0xac];
    let poll_body = code_attribute(&poll_code, 1);

    let jump_out = (14 + extra_nops) as i16;
    let jump_back = -((13 + extra_nops) as i16);
    let mut scan_code = vec![
        0x1a,
        0x9d,
        0x00,
        0x05,
        0x03,
        0xac,
        0x03,
        0x3c,
        0x1b,
        0x1a,
        0xa2,
        jump_out.to_be_bytes()[0],
        jump_out.to_be_bytes()[1],
        0x1b,
        0xb8,
        poll_ref.to_be_bytes()[0],
        poll_ref.to_be_bytes()[1],
        0x57,
    ];
    scan_code.resize(scan_code.len() + extra_nops, 0x00);
    scan_code.extend_from_slice(&[
        0x84,
        0x01,
        0x01,
        0xa7,
        jump_back.to_be_bytes()[0],
        jump_back.to_be_bytes()[1],
        0x1a,
        0xac,
    ]);
    let scan_body = code_attribute(&scan_code, 2);

    let mut out = Vec::new();
    out.extend_from_slice(&0xcafe_babe_u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&52u16.to_be_bytes());
    out.extend_from_slice(&(cp.entries.len() as u16).to_be_bytes());
    for entry in cp.entries.iter().skip(1) {
        out.extend_from_slice(entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes());
    out.extend_from_slice(&this_idx.to_be_bytes());
    out.extend_from_slice(&super_idx.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes());
    for (n_idx, d_idx, body) in [
        (poll_name, poll_desc, &poll_body),
        (scan_name, scan_desc, &scan_body),
    ] {
        out.extend_from_slice(&0x0009u16.to_be_bytes());
        out.extend_from_slice(&n_idx.to_be_bytes());
        out.extend_from_slice(&d_idx.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&code_idx.to_be_bytes());
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    out
}

fn snapshot_dir_tree(root: &Path, rel_base: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    let mut entries: Vec<_> = std::fs::read_dir(root)
        .expect("read dir")
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let p = entry.path();
        if p.is_dir() {
            snapshot_dir_tree(&p, rel_base, out);
        } else {
            let rel = p.strip_prefix(rel_base).expect("strip prefix").to_path_buf();
            let bytes = std::fs::read(&p).expect("read file bytes");
            out.insert(rel, bytes);
        }
    }
}

#[test]
fn dropin_server_generates_external_auto_map_without_touching_pack_dir() {
    let root = temp_dir("dropin-automap");
    let pack_dir = root.0.join("pack");
    let mods_dir = pack_dir.join("mods");
    let cache_dir = root.0.join("external-aot-cache");
    std::fs::create_dir_all(&mods_dir).expect("create mods dir");
    std::fs::create_dir_all(&cache_dir).expect("create external cache dir");
    std::fs::write(
        pack_dir.join("server.properties"),
        "motd=AutoMap Synthetic Pack\nmax-players=12\nnetwork-compression-threshold=256\n",
    )
    .expect("write server.properties");

    let class_a = build_loop_poll_class("com/example/probe/AlphaLoop", "scanAlpha", 0);
    let class_b = build_loop_poll_class("com/example/probe/BetaLoop", "scanBeta", 2);
    let jar_a = build_stored_jar(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"alpha_probe\"\nversion=\"1.0.0\"\n",
        ),
        ("com/example/probe/AlphaLoop.class", &class_a),
    ]);
    let jar_b = build_stored_jar(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"beta_probe\"\nversion=\"1.0.0\"\n",
        ),
        ("com/example/probe/BetaLoop.class", &class_b),
    ]);
    std::fs::write(mods_dir.join("alpha-probe.jar"), jar_a).expect("write jar_a");
    std::fs::write(mods_dir.join("beta-probe.jar"), jar_b).expect("write jar_b");

    let mut before_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut before_tree);

    let session = start_dropin_with_options(
        &pack_dir,
        DropInOptions {
            bind_override: Some("127.0.0.1:0".to_owned()),
            aot_cache_dir: Some(cache_dir.clone()),
            aot_compile_limit: 0,
            auto_map_limit: 4,
            sync_content: true,
            live_tick_interval_ms: Some(5),
            ..DropInOptions::default()
        },
    )
    .expect("start DropInServer with auto_map_limit=4");

    wait_until("DropInServer forwarded live_tick_interval_ms", || {
        session.server().live_ticks_executed() >= 1
    });

    let summary = session
        .auto_map_summary()
        .expect("auto_map_summary must be populated when auto_map_limit > 0");
    assert!(
        summary.jars_scanned >= 1,
        "expected jars_scanned >= 1, got {}",
        summary.jars_scanned
    );
    assert!(
        summary.rows_generated >= 1,
        "expected rows_generated >= 1, got {}",
        summary.rows_generated
    );

    let jsonl_path = session
        .auto_map_jsonl_path()
        .expect("auto_map_jsonl_path must be populated");
    assert!(
        jsonl_path.is_file(),
        "external JSONL file must exist at {}",
        jsonl_path.display()
    );
    assert!(
        jsonl_path.starts_with(&cache_dir) && !jsonl_path.starts_with(&pack_dir),
        "auto-map JSONL must reside in external cache_dir ({}), got {}",
        cache_dir.display(),
        jsonl_path.display()
    );

    let jsonl_text = std::fs::read_to_string(jsonl_path).expect("read external auto-map jsonl");
    let corpus = ServerMapCorpus::from_jsonl(&jsonl_text).expect("parse external auto-map JSONL");
    assert_eq!(
        corpus.rows().len(),
        summary.rows_generated,
        "parsed JSONL row count must match AutoMapSummary.rows_generated"
    );

    session.shutdown();

    let mut after_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut after_tree);
    assert_eq!(
        before_tree, after_tree,
        "DropInServer must not add, delete, or modify any file inside pack_dir"
    );
}
