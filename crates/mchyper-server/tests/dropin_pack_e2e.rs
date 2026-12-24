//! Drop-in pack proofs: an existing-server folder (custom
//! `server.properties`, `config/`, `kubejs/`, a plugin jar, a source
//! mod) is inspected read-only, then booted in place — status ping
//! echoes the pack MOTD/cap, a compressed vanilla login streams real
//! chunks into Play, client input mutates live server state, and the
//! pre-existing pack files stay byte-for-byte untouched. The real
//! ATM10 8.7 / RLCraft 2.9.3 packs on the Linux build host are doctor-inspected
//! read-only with independently counted jar/Map-row cross-checks.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mchyper_core::BlockPos;
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, encode_compressed_frame, encode_frame,
    read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, ClientInformation,
    FinishConfiguration, Handshake, KeepAliveClientbound, KeepAliveServerbound, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, PingRequest, PlayDisconnect, PlayLogin, PongResponse,
    ProtocolVersion, SetBlockAction, SetCenterChunk, SetCompression, SetPlayerPosition,
    StatusRequest, StatusResponse, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GameEventS2C, PlayKeepAliveC2S, PlayKeepAliveS2C,
    PlayerActionC2S, RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C,
    SetDefaultSpawnPositionS2C, SetHeldItemS2C, SystemChatMessageS2C, UpdateTagsS2C, UseItemOnC2S,
    VanillaPlayLoginS2C,
};
use mchyper_server::layouts_1_21_1;
use mchyper_server::pack_runner::{
    format_dropin_report, inspect_pack_dir, start_dropin_server,
    start_dropin_vanilla_server_with_cache, start_dropin_vanilla_server_with_options,
};
use mchyper_server::world_store::WorldStore;
use mchyper_world::nbt::{NbtCompound, NbtRoot, NbtTag, encode_nbt};

const ATM10_PACK: &str = concat!(env!("HOME"), "/.mmt/packs/atm10-8.7/server");
const RLCRAFT_PACK: &str = concat!(env!("HOME"), "/.mmt/packs/rlcraft-2.9.3/server");
const USERNAME: &str = "DropInSteve";

fn temp_pack_root(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!(
        "mchyper-dropin-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

fn wait_until<F>(what: &str, mut condition: F)
where
    F: FnMut() -> bool,
{
    // 15s safety bound for parallel-load scheduling stalls.
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn stone_state() -> i32 {
    layouts_1_21_1::DEFAULT_BLOCK_STATES
        .iter()
        .find(|&&(name, _)| name == "minecraft:stone")
        .map_or_else(
            || panic!("minecraft:stone missing from DEFAULT_BLOCK_STATES"),
            |&(_, id)| i32::try_from(id).expect("stone state id fits i32"),
        )
}

/// IEEE CRC-32 for the stored-zip fixture builder below.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Builds a minimal stored (method 0) zip archive in memory.
fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let size = u32::try_from(data.len()).expect("fixture entry fits u32");
        let name_len = u16::try_from(name.len()).expect("fixture name fits u16");
        let local_offset = u32::try_from(out.len()).expect("fixture offset fits u32");
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("fixture cd offset fits u32");
    let cd_size = u32::try_from(central.len()).expect("fixture cd size fits u32");
    let count = u16::try_from(entries.len()).expect("fixture count fits u16");
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Minimal two-socket wire client mirroring the compressed login flow:
/// plain framing until SetCompression, threshold framing afterwards.
struct DropInClient {
    writer: TcpStream,
    reader: TcpStream,
    threshold: i32,
}

impl DropInClient {
    fn connect(addr: SocketAddr) -> Self {
        let writer = TcpStream::connect(addr).expect("connect drop-in client");
        writer
            .set_read_timeout(Some(Duration::from_secs(15)))
            .expect("read timeout");
        writer
            .set_write_timeout(Some(Duration::from_secs(15)))
            .expect("write timeout");
        writer.set_nodelay(true).expect("nodelay");
        let reader = writer.try_clone().expect("clone socket for reader");
        Self {
            writer,
            reader,
            threshold: -1,
        }
    }

    fn send_plain<P: Packet>(&mut self, packet: &P) {
        let frame = encode_frame(P::ID, &packet.encode());
        self.writer.write_all(&frame).expect("send plain packet");
        self.writer.flush().expect("flush plain packet");
    }

    fn send_compressed<P: Packet>(&mut self, packet: &P) {
        let frame = encode_compressed_frame(P::ID, &packet.encode(), self.threshold)
            .expect("encode compressed packet");
        self.writer
            .write_all(&frame)
            .expect("send compressed packet");
        self.writer.flush().expect("flush compressed packet");
    }

    fn read_plain(&mut self) -> (i32, Vec<u8>) {
        let frame =
            read_frame_from(&mut self.reader, DEFAULT_MAX_PACKET_BYTES).expect("read plain frame");
        (frame.packet_id, frame.payload)
    }

    fn read_compressed(&mut self) -> (i32, Vec<u8>) {
        let frame =
            read_compressed_frame_from(&mut self.reader, self.threshold, DEFAULT_MAX_PACKET_BYTES)
                .expect("read compressed frame");
        (frame.packet_id, frame.payload)
    }

    fn handshake(&mut self, addr: SocketAddr, next_state: i32) {
        self.send_plain(&Handshake {
            protocol_version: ProtocolVersion::V1_21_1.get(),
            server_addr: "127.0.0.1".to_owned(),
            server_port: addr.port(),
            next_state,
        });
    }

    fn close(&mut self) {
        if self.writer.shutdown(Shutdown::Both).is_err() {
            // Socket fully closes on drop.
        }
        if self.reader.shutdown(Shutdown::Both).is_err() {
            // Socket fully closes on drop.
        }
    }
}

struct LoginOutcome {
    max_players: i32,
    view_distance: i32,
    entity_id: i32,
    chunks_received: usize,
    saw_center: bool,
    saw_sync: bool,
}

#[test]
fn dropin_existing_server_preserves_files_and_serves_live_tcp() {
    let root = temp_pack_root("existing");
    let pack = root.join("server");
    for sub in [
        "config",
        "kubejs/server_scripts",
        "plugins",
        "mods",
        "my_world",
    ] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }
    let properties_text = "\
# existing pack server.properties\ndummy=from-a-real-pack\nserver-port=25566\nmotd=My Existing ATM Pack\nmax-players=42\nlevel-name=my_world\nnetwork-compression-threshold=256\nview-distance=6\nonline-mode=false\n";
    let config_bytes = b"[existing]\nanswer=42\n";
    let kubejs_bytes = b"ServerEvents.generatedDropIn = 'preserved'\n";
    std::fs::write(pack.join("server.properties"), properties_text).expect("write properties");
    std::fs::write(pack.join("config/custom.toml"), config_bytes).expect("write config");
    std::fs::write(pack.join("kubejs/server_scripts/init.js"), kubejs_bytes).expect("write kubejs");
    let plugin_jar = stored_zip(&[(
        "plugin.yml",
        b"name: SamplePlugin\nversion: 1.0\nmain: example.SamplePlugin\n",
    )]);
    std::fs::write(pack.join("plugins/sample-plugin.jar"), &plugin_jar).expect("write plugin jar");
    std::fs::write(
        pack.join("mods/sample-mod.java"),
        "package example;\n\n@Mod(\"sampledropin\")\npublic class SampleDropIn {}\n",
    )
    .expect("write source mod");

    let before_properties = std::fs::read(pack.join("server.properties")).expect("read before");
    let before_config = std::fs::read(pack.join("config/custom.toml")).expect("read before");
    let before_kubejs =
        std::fs::read(pack.join("kubejs/server_scripts/init.js")).expect("read before");

    // Read-only inspection first: inherited properties and inventory.
    let report = inspect_pack_dir(&pack, None).expect("inspect existing pack");
    assert_eq!(report.properties.motd, "My Existing ATM Pack");
    assert_eq!(report.properties.max_players, 42);
    assert_eq!(report.properties.server_port, 25566);
    assert_eq!(report.properties.view_distance, 6);
    assert_eq!(report.properties.network_compression_threshold, 256);
    assert_eq!(report.properties.level_name, "my_world");
    assert!(!report.properties.online_mode);
    assert_eq!(report.plugin_jars, 1);
    assert_eq!(report.mod_java_files, 1);
    assert_eq!(report.mod_jars, 0);
    assert_eq!(report.mixin_configs_found, 0);
    assert!(report.has_config, "config/ must be detected");
    assert!(report.has_kubejs, "kubejs/ must be detected");
    assert!(!report.has_datapacks);
    assert!(report.world_exists);
    assert_eq!(report.dimension_dirs, vec!["my_world".to_string()]);
    assert!(
        report.loader_summary.contains("source=1"),
        "loader_summary={}",
        report.loader_summary
    );
    assert!(
        report.loader_summary.contains("plugins=1"),
        "loader_summary={}",
        report.loader_summary
    );
    // Inspection itself must not have touched the pack files.
    assert_eq!(
        std::fs::read(pack.join("server.properties")).expect("reread"),
        before_properties
    );

    // Boot drop-in on the existing folder and serve real TCP clients.
    let (boot_report, server) =
        start_dropin_server(&pack, Some("127.0.0.1:0"), true).expect("start drop-in server");
    assert_eq!(boot_report.properties.motd, "My Existing ATM Pack");
    let addr = server.addr();
    assert_ne!(addr.port(), 0, "ephemeral bind port must resolve");

    // Fresh world handling: spawn region generated under my_world/ only.
    let generated_region = pack.join("my_world/region");
    assert!(
        generated_region.is_dir(),
        "spawn region dir must be generated"
    );
    let region_files: Vec<String> = std::fs::read_dir(&generated_region)
        .expect("read generated region dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".mca"))
        .collect();
    assert!(
        !region_files.is_empty(),
        "fresh world must receive a real .mca spawn region: {region_files:?}"
    );

    // Status ping echoes the pack MOTD and inherited player cap.
    let mut status = DropInClient::connect(addr);
    status.handshake(addr, 1);
    status.send_plain(&StatusRequest);
    let (id, payload) = status.read_plain();
    assert_eq!(id, StatusResponse::ID);
    let response = StatusResponse::decode(&payload).expect("decode StatusResponse");
    assert!(
        response.json.contains("My Existing ATM Pack"),
        "status json must echo pack motd: {}",
        response.json
    );
    assert!(
        response.json.contains("\"max\":42"),
        "status json must echo inherited max_players=42: {}",
        response.json
    );
    assert!(
        response.json.contains("\"protocol\":767"),
        "status json must speak 1.21.1: {}",
        response.json
    );
    let nonce: i64 = 0x1122_3344_5566_7788;
    status.send_plain(&PingRequest { payload: nonce });
    let (id, payload) = status.read_plain();
    assert_eq!(id, PongResponse::ID);
    assert_eq!(
        PongResponse::decode(&payload)
            .expect("decode PongResponse")
            .payload,
        nonce
    );
    status.close();

    // Compressed vanilla login -> config -> play with chunk streaming.
    let mut client = DropInClient::connect(addr);
    client.handshake(addr, 2);
    let uuid = [9u8; 16];
    client.send_plain(&LoginStart {
        name: USERNAME.to_owned(),
        uuid,
    });
    let (id, payload) = client.read_plain();
    assert_eq!(
        id,
        SetCompression::ID,
        "first login packet must be SetCompression"
    );
    let compression = SetCompression::decode(&payload).expect("decode SetCompression");
    assert_eq!(
        compression.threshold, 256,
        "compression must be inherited from server.properties"
    );
    client.threshold = compression.threshold;
    let (id, payload) = client.read_compressed();
    assert_eq!(id, LoginSuccess::ID);
    let success = LoginSuccess::decode(&payload).expect("decode LoginSuccess");
    assert_eq!(success.username, USERNAME);
    assert_eq!(success.uuid, uuid);
    client.send_compressed(&LoginAcknowledged);
    client.send_compressed(&ClientInformation {
        locale: "en_US".to_string(),
        view_distance: 6,
        chat_mode: 0,
        chat_colors: true,
        skin_parts: 0x7F,
        main_hand: 1,
    });
    let (id, payload) = client.read_compressed();
    assert_eq!(id, FinishConfiguration::ID);
    let finish = FinishConfiguration::decode(&payload).expect("decode FinishConfiguration");
    assert_eq!(finish, FinishConfiguration);
    client.send_compressed(&AcknowledgeFinishConfiguration);

    let mut outcome = LoginOutcome {
        max_players: 0,
        view_distance: 0,
        entity_id: 0,
        chunks_received: 0,
        saw_center: false,
        saw_sync: false,
    };
    let mut any_chunk_data = false;
    loop {
        let (id, payload) = client.read_compressed();
        if id == PlayLogin::ID {
            let login = PlayLogin::decode(&payload).expect("decode PlayLogin");
            assert_ne!(login.entity_id, 0);
            outcome.entity_id = login.entity_id;
            outcome.max_players = login.max_players;
            outcome.view_distance = login.view_distance;
        } else if id == SetCenterChunk::ID {
            let center = SetCenterChunk::decode(&payload).expect("decode SetCenterChunk");
            assert_eq!((center.chunk_x, center.chunk_z), (0, 0));
            outcome.saw_center = true;
        } else if id == ChunkDataPacket::ID {
            assert!(outcome.saw_center, "chunks must follow SetCenterChunk");
            assert!(
                !outcome.saw_sync,
                "chunks must precede SynchronizePlayerPosition"
            );
            let packet = ChunkDataPacket::decode(&payload).expect("decode ChunkDataPacket");
            any_chunk_data |= !packet.section_data.is_empty();
            outcome.chunks_received += 1;
        } else if id == SynchronizePlayerPosition::ID {
            let sync = SynchronizePlayerPosition::decode(&payload)
                .expect("decode SynchronizePlayerPosition");
            assert_eq!((sync.x, sync.y, sync.z), (0.0, 64.0, 0.0));
            outcome.saw_sync = true;
        } else if id == KeepAliveClientbound::ID {
            let keep_alive =
                KeepAliveClientbound::decode(&payload).expect("decode KeepAliveClientbound");
            assert_ne!(keep_alive.id, 0);
            client.send_compressed(&KeepAliveServerbound { id: keep_alive.id });
            break;
        } else {
            panic!("unexpected packet id {id:#04X} during login burst");
        }
    }
    assert_eq!(
        outcome.max_players, 42,
        "PlayLogin must inherit max-players=42"
    );
    assert_eq!(
        outcome.view_distance, 6,
        "PlayLogin must inherit view-distance=6"
    );
    assert!(outcome.saw_center && outcome.saw_sync);
    assert!(
        outcome.chunks_received > 0 && any_chunk_data,
        "spawn chunks must stream to the joining client"
    );

    // Client input mutates live server state (non-zero -> state -> out).
    wait_until("player spawned in drop-in server", || {
        server.player_snapshot(USERNAME).is_some()
    });
    let spawned = server.player_snapshot(USERNAME).expect("spawned player");
    assert_eq!(spawned.wire_entity_id, outcome.entity_id);
    assert_eq!(spawned.uuid, uuid);
    assert!(
        spawned.inventory_items > 0,
        "login must grant the starter inventory item"
    );
    client.send_compressed(&SetPlayerPosition {
        x: -10.5,
        y: 70.0,
        z: 20.25,
        on_ground: true,
    });
    wait_until("player move applied on drop-in server", || {
        server
            .player_snapshot(USERNAME)
            .is_some_and(|p| p.position == [-10.5, 70.0, 20.25] && p.on_ground)
    });

    let stone = stone_state();
    assert!(stone > 0, "stone state id must be non-zero");
    let target_wire = WireBlockPos::new(3, 64, 5);
    client.send_compressed(&SetBlockAction {
        pos: target_wire,
        block_state_id: stone,
    });
    let (id, payload) = client.read_compressed();
    assert_eq!(id, BlockUpdate::ID, "block action must echo a BlockUpdate");
    let echoed = BlockUpdate::decode(&payload).expect("decode BlockUpdate");
    assert_eq!(echoed.pos, target_wire);
    assert_eq!(echoed.block_state_id, stone);
    wait_until("block mutation applied in drop-in world overlay", || {
        server.get_block(BlockPos::new(3, 64, 5)) == Some(stone)
    });

    client.send_compressed(&PlayDisconnect {
        reason: "drop-in proof done".to_string(),
    });
    client.close();
    wait_until("player despawned after drop-in disconnect", || {
        server.player_snapshot(USERNAME).is_none()
    });
    server.shutdown();

    // Existing pack files are 100% byte-for-byte untouched.
    assert_eq!(
        std::fs::read(pack.join("server.properties")).expect("reread after"),
        before_properties,
        "server.properties must be untouched"
    );
    assert_eq!(
        std::fs::read(pack.join("config/custom.toml")).expect("reread after"),
        before_config,
        "config/custom.toml must be untouched"
    );
    assert_eq!(
        std::fs::read(pack.join("kubejs/server_scripts/init.js")).expect("reread after"),
        before_kubejs,
        "kubejs/server_scripts/init.js must be untouched"
    );
    let reparsed = inspect_pack_dir(&pack, None).expect("re-inspect after boot");
    assert_eq!(reparsed.properties.motd, "My Existing ATM Pack");
    assert_eq!(reparsed.properties.max_players, 42);

    eprintln!(
        "drop-in E2E: chunks={} entity={} max={} view={} region_files={:?}",
        outcome.chunks_received,
        outcome.entity_id,
        outcome.max_players,
        outcome.view_distance,
        region_files
    );
    let removed = std::fs::remove_dir_all(&root);
    assert!(removed.is_ok(), "cleanup temp pack failed: {removed:?}");
}

fn walk_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn independent_jar_count(pack: &Path) -> usize {
    let mut files = Vec::new();
    walk_files(&pack.join("mods"), &mut files);
    files
        .iter()
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .to_ascii_lowercase()
                    .ends_with(".jar")
            })
        })
        .count()
}

/// (root entry names, mods file count, mods total bytes, world present)
fn pack_snapshot(pack: &Path) -> (BTreeSet<String>, usize, u64, bool) {
    let names: BTreeSet<String> = std::fs::read_dir(pack)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let mut mod_files = Vec::new();
    walk_files(&pack.join("mods"), &mut mod_files);
    let total_bytes: u64 = mod_files
        .iter()
        .map(|path| path.metadata().map_or(0, |meta| meta.len()))
        .sum();
    let world_present = ["world", "World", "my_world"]
        .iter()
        .any(|name| pack.join(name).is_dir());
    (names, mod_files.len(), total_bytes, world_present)
}

#[test]
fn real_atm10_and_rlcraft_doctor_read_only() {
    let atm = Path::new(ATM10_PACK);
    let rlcraft = Path::new(RLCRAFT_PACK);
    if !atm.is_dir() || !rlcraft.is_dir() {
        eprintln!("skipping real-pack doctor: {ATM10_PACK} / {RLCRAFT_PACK} not present");
        return;
    }
    let map_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../map/atm10-8.7.jsonl");
    let expected_map_rows = {
        let file = std::fs::File::open(&map_path).expect("open ATM10 server map");
        BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .filter(|line| !line.trim().is_empty())
            .count()
    };
    assert!(expected_map_rows > 0, "ATM10 server map must be non-empty");

    // --- ATM10 8.7 (NeoForge 1.21.1) ---
    let atm_before = pack_snapshot(atm);
    let atm_report = inspect_pack_dir(atm, Some(&map_path)).expect("doctor ATM10");
    let atm_after = pack_snapshot(atm);
    assert_eq!(atm_report.mod_jars, 468, "ATM10 pinned jar count");
    assert_eq!(
        atm_report.mod_jars,
        independent_jar_count(atm),
        "ATM10 jar count must match an independent recursive walk"
    );
    assert!(atm_report.has_config && atm_report.has_kubejs && atm_report.has_datapacks);
    assert!(
        !atm_report.world_exists,
        "ATM10 download ships no world folder"
    );
    assert!(atm_report.dimension_dirs.is_empty());
    assert_eq!(atm_report.server_map_rows, expected_map_rows);
    assert!(atm_report.server_map_rows > 0);
    assert!(
        atm_report.loader_summary.contains("neoforge="),
        "ATM10 loader_summary={}",
        atm_report.loader_summary
    );
    assert!(atm_report.mixin_configs_found > 0);
    assert!(
        atm_report.elapsed_ms < 15_000,
        "ATM10 doctor exceeded 15s safety bound under parallel load, elapsed_ms={}",
        atm_report.elapsed_ms
    );
    assert!(format_dropin_report(&atm_report).len() <= 1536);
    assert!(
        format_dropin_report(&atm_report).contains("active_families="),
        "ATM10 doctor must print the coexistence summary"
    );
    assert_eq!(
        atm_after, atm_before,
        "ATM10 pack must be untouched by doctor"
    );
    assert!(
        !atm_after.3,
        "doctor must not create a world folder in ATM10"
    );

    // --- RLCraft 2.9.3 (Forge 1.12.2) ---
    let rl_before = pack_snapshot(rlcraft);
    let rl_report = inspect_pack_dir(rlcraft, None).expect("doctor RLCraft");
    let rl_after = pack_snapshot(rlcraft);
    // 178 top-level jars + 2 jars under mods/memory_repo = 180 recursive.
    assert_eq!(rl_report.mod_jars, 180, "RLCraft recursive jar count");
    assert_eq!(
        rl_report.mod_jars,
        independent_jar_count(rlcraft),
        "RLCraft jar count must match an independent recursive walk"
    );
    assert_eq!(rl_report.properties.motd, "2.9 :)");
    assert_eq!(rl_report.properties.level_name, "World");
    assert_eq!(rl_report.properties.max_players, 20);
    assert_eq!(rl_report.properties.server_port, 25565);
    assert_eq!(rl_report.properties.network_compression_threshold, 256);
    assert_eq!(rl_report.properties.view_distance, 10);
    assert!(rl_report.properties.online_mode);
    assert!(rl_report.has_config);
    assert!(!rl_report.has_kubejs, "RLCraft uses scripts/, not kubejs/");
    assert!(!rl_report.has_datapacks);
    assert!(!rl_report.world_exists);
    assert!(
        rl_report.loader_summary.contains("forge="),
        "RLCraft loader_summary={}",
        rl_report.loader_summary
    );
    assert!(
        rl_report.elapsed_ms < 15_000,
        "RLCraft doctor exceeded 15s safety bound under parallel load, elapsed_ms={}",
        rl_report.elapsed_ms
    );
    assert!(format_dropin_report(&rl_report).len() <= 1536);
    assert!(
        format_dropin_report(&rl_report).contains("active_families="),
        "RLCraft doctor must print the coexistence summary"
    );
    assert_eq!(
        rl_after, rl_before,
        "RLCraft pack must be untouched by doctor"
    );
    assert!(
        !rl_after.3,
        "doctor must not create a world folder in RLCraft"
    );

    eprintln!("ATM10 doctor:\n{}", format_dropin_report(&atm_report));
    eprintln!("RLCraft doctor:\n{}", format_dropin_report(&rl_report));
}

/// Full recursive file snapshot (relative path -> bytes) of a pack.
fn pack_file_snapshot(pack: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut files = Vec::new();
    walk_files(pack, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let rel = path
                .strip_prefix(pack)
                .expect("walked under pack")
                .to_path_buf();
            let bytes = std::fs::read(&path).expect("read pack file");
            (rel, bytes)
        })
        .collect()
}

#[test]
fn dropin_vanilla_pack_with_coexistence_yield() {
    let root = temp_pack_root("vanilla-yield");
    let pack = root.join("server");
    for sub in ["config", "kubejs/server_scripts", "mods", "plugins"] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }
    std::fs::write(
        pack.join("server.properties"),
        "motd=Jon's ATM10 Drop-In\nmax-players=42\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25567\nview-distance=6\nonline-mode=false\n",
    )
    .expect("write properties");
    std::fs::write(
        pack.join("config/test.toml"),
        b"[synthetic]\nenabled=true\n",
    )
    .expect("write config");
    std::fs::write(
        pack.join("kubejs/server_scripts/recipes.js"),
        b"ServerEvents.generatedRecipes = 'preserved'\n",
    )
    .expect("write kubejs");
    let synthetic_jar = stored_zip(&[
        (
            "fabric.mod.json",
            br#"{"id":"synthetic-opt","version":"1.0.0","name":"Synthetic Opt","depends":{"minecraft":"1.21.1"}}"#,
        ),
        (
            "synthetic.mixins.json",
            br#"{"required":true,"package":"com.example.synthetic.mixin","compatibilityLevel":"JAVA_21","mixins":["LightingEngineMixin","EntityAiMixin"]}"#,
        ),
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\nCreated-By: fixture\n",
        ),
    ]);
    std::fs::write(pack.join("mods/synthetic-opt.jar"), &synthetic_jar).expect("write mod jar");
    // Synthetic Bukkit plugin declaring /hello (alias /hi); the
    // live drop-in boot must route /hi back from this plugin while
    // the pack folder stays byte-identical.
    let hello_jar = stored_zip(&[(
        "plugin.yml",
        b"name: HelloPlugin\nversion: 1.0\nmain: example.HelloPlugin\ncommands:\n  hello:\n    description: Hello from the HelloPlugin plugin\n    aliases:\n      - hi\n",
    )]);
    std::fs::write(pack.join("plugins/hello-plugin.jar"), &hello_jar)
        .expect("write hello plugin jar");

    let before = pack_file_snapshot(&pack);
    assert!(!before.is_empty(), "fixture pack must contain files");

    // Structural precedence: MC Hyper trumps overlapping perf mixins
    // while keeping all 12/12 MC Hyper families active and preserving
    // the jar's mod identity.
    let started = Instant::now();
    let report = inspect_pack_dir(&pack, None).expect("inspect synthetic pack");
    eprintln!(
        "synthetic inspect elapsed_ms={} verdict={}",
        report.elapsed_ms,
        report.coexistence.verdict.label()
    );
    assert_eq!(
        report.coexistence.verdict.label(),
        "ReadyMcHyperTrumps",
        "claims={:?}",
        report.coexistence.claims
    );
    assert_eq!(
        report.coexistence.active_families.len(),
        12,
        "all 12 MC Hyper families must stay active under McHyperTrumps"
    );
    assert!(
        report.coexistence.yielded.is_empty(),
        "zero MC Hyper families should yield under default McHyperTrumps: {:?}",
        report.coexistence.yielded
    );
    assert!(
        !report.coexistence.superseded.is_empty(),
        "overlapping perf mod must be superseded: {:?}",
        report.coexistence.superseded
    );
    assert!(
        !report.coexistence.suppressed_mixin_entries.is_empty(),
        "overlapping perf mixins must be listed for suppression"
    );
    let formatted = format_dropin_report(&report);
    assert!(
        formatted.contains("verdict=ReadyMcHyperTrumps"),
        "doctor report must print verdict: {formatted}"
    );
    assert!(
        formatted.contains("superseded_detail:"),
        "doctor report must list superseded perf mods: {formatted}"
    );
    assert_eq!(
        pack_file_snapshot(&pack),
        before,
        "inspect must be read-only"
    );

    // Unified vanilla drop-in boot: AOT cache lives outside the pack.
    let cache_dir = root.join("aot-cache");
    let session =
        start_dropin_vanilla_server_with_cache(&pack, Some("127.0.0.1:0"), Some(&cache_dir))
            .expect("start drop-in vanilla server");
    assert!(
        session.aot_cache_marker().is_file(),
        "aot readiness marker must be recorded externally"
    );
    assert!(
        session.banner().contains("verdict=ReadyMcHyperTrumps"),
        "startup banner must print coexistence verdict: {}",
        session.banner()
    );
    assert_eq!(
        session.loaded_plugins(),
        1,
        "hello-plugin.jar must load via the plugin bridge"
    );
    assert_eq!(
        session.plugin_commands().len(),
        2,
        "hello + alias hi must register"
    );
    assert!(
        session
            .plugin_commands()
            .keys()
            .all(|key| key == "hello" || key == "hi"),
        "plugin command keys: {:?}",
        session.plugin_commands()
    );
    assert!(
        session
            .banner()
            .contains("loaded_plugins=1 plugin_commands=2"),
        "startup banner must report loaded plugins/commands: {}",
        session.banner()
    );
    assert_eq!(
        session.server().registry_count(),
        11,
        "desktop path sends all 11 registries"
    );
    let addr = session.addr();
    let chunk_count = session.server().chunk_packets().len();
    assert!(chunk_count > 0, "vanilla session must stream chunks");

    // Status ping echoes pack MOTD + cap.
    let mut status = DropInClient::connect(addr);
    status.handshake(addr, 1);
    status.send_plain(&StatusRequest);
    let (id, payload) = status.read_plain();
    assert_eq!(id, StatusResponse::ID);
    let response = StatusResponse::decode(&payload).expect("decode StatusResponse");
    assert!(
        response.json.contains("Jon's ATM10 Drop-In"),
        "status must echo pack motd: {}",
        response.json
    );
    assert!(
        response.json.contains("\"max\":42"),
        "status must echo max-players=42: {}",
        response.json
    );
    status.close();

    // Full vanilla login -> configuration -> play.
    let mut client = DropInClient::connect(addr);
    client.handshake(addr, 2);
    let uuid = [11u8; 16];
    client.send_plain(&LoginStart {
        name: "VanillaSteve".to_owned(),
        uuid,
    });
    let (id, payload) = client.read_plain();
    assert_eq!(id, SetCompression::ID);
    let compression = SetCompression::decode(&payload).expect("decode SetCompression");
    assert_eq!(compression.threshold, 256);
    client.threshold = compression.threshold;
    let (id, payload) = client.read_compressed();
    assert_eq!(id, LoginSuccess::ID);
    let success = LoginSuccess::decode(&payload).expect("decode LoginSuccess");
    assert_eq!(success.username, "VanillaSteve");
    client.send_compressed(&LoginAcknowledged);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SelectKnownPacksS2C::ID, "KnownPacks must be offered");
    let packs = SelectKnownPacksS2C::decode(&payload).expect("decode SelectKnownPacks");
    assert!(!packs.packs.is_empty());
    client.send_compressed(&SelectKnownPacksC2S { packs: packs.packs });
    for _ in 0..11 {
        let (id, payload) = client.read_compressed();
        assert_eq!(
            id,
            RegistryDataS2C::ID,
            "all 11 RegistryData packets expected"
        );
        let registry = RegistryDataS2C::decode(&payload).expect("decode RegistryData");
        assert!(!registry.entries.is_empty());
    }
    let (id, payload) = client.read_compressed();
    assert_eq!(id, UpdateTagsS2C::ID);
    let _tags = UpdateTagsS2C::decode(&payload).expect("decode UpdateTags");
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, FinishConfiguration::ID);
    client.send_compressed(&AcknowledgeFinishConfiguration);

    let (id, payload) = client.read_compressed();
    assert_eq!(id, VanillaPlayLoginS2C::ID);
    let play_login = VanillaPlayLoginS2C::decode(&payload).expect("decode VanillaPlayLogin");
    assert_ne!(play_login.entity_id, 0);
    assert_eq!(
        play_login.max_players, 42,
        "PlayLogin must inherit max-players"
    );
    // Exact desktop burst: spawn -> held item -> GameEvent(13) ->
    // center -> chunk batch -> sync(y=82) -> keep-alive.
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SetDefaultSpawnPositionS2C::ID);
    let spawn = SetDefaultSpawnPositionS2C::decode(&payload).expect("decode spawn position");
    assert_eq!(spawn.location, WireBlockPos::new(0, 80, 0));
    assert_eq!(spawn.angle, 0.0);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SetHeldItemS2C::ID);
    assert_eq!(
        SetHeldItemS2C::decode(&payload)
            .expect("decode held item")
            .slot,
        0
    );
    let (id, payload) = client.read_compressed();
    assert_eq!(id, GameEventS2C::ID);
    let game_event = GameEventS2C::decode(&payload).expect("decode game event");
    assert_eq!(game_event.event, 13, "waiting-for-level-chunks");
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SetCenterChunk::ID);
    let _center = SetCenterChunk::decode(&payload).expect("decode SetCenterChunk");
    let (id, payload) = client.read_compressed();
    assert_eq!(id, ChunkBatchStartS2C::ID);
    let _batch_start = ChunkBatchStartS2C::decode(&payload).expect("decode chunk batch start");
    for _ in 0..chunk_count {
        let (id, payload) = client.read_compressed();
        assert_eq!(id, ChunkDataPacket::ID, "compressed chunk burst expected");
        let chunk = ChunkDataPacket::decode(&payload).expect("decode ChunkData");
        assert!(
            !chunk.section_data.is_empty(),
            "chunk must carry section data"
        );
    }
    let (id, payload) = client.read_compressed();
    assert_eq!(id, ChunkBatchFinishedS2C::ID);
    let finished = ChunkBatchFinishedS2C::decode(&payload).expect("decode chunk batch finished");
    assert_eq!(
        finished.batch_size,
        i32::try_from(chunk_count).expect("chunk count fits i32")
    );
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SynchronizePlayerPosition::ID);
    let sync = SynchronizePlayerPosition::decode(&payload).expect("decode sync position");
    assert_eq!((sync.x, sync.y, sync.z), (0.5, 82.0, 0.5));
    assert_eq!(sync.teleport_id, 1);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, PlayKeepAliveS2C::ID);
    let keep_alive = PlayKeepAliveS2C::decode(&payload).expect("decode play keep-alive");
    assert_eq!(keep_alive.keep_alive_id, 0x1211_CAFE_0001);
    client.send_compressed(&ConfirmTeleportationC2S {
        teleport_id: sync.teleport_id,
    });
    client.send_compressed(&ChunkBatchReceivedC2S {
        chunks_per_tick: 5.0,
    });
    client.send_compressed(&PlayKeepAliveC2S {
        keep_alive_id: keep_alive.keep_alive_id,
    });
    wait_until("drop-in desktop confirmations counted", || {
        session.server().teleports_confirmed() >= 1
            && session.server().chunk_batches_acked() >= 1
            && session.server().keep_alives_acked() >= 1
    });

    // Break a block -> ack + BlockUpdate(air), live state mutation.
    let break_pos = WireBlockPos::new(1, 64, 2);
    client.send_compressed(&PlayerActionC2S {
        status: 2,
        location: break_pos,
        face: 1,
        sequence: 7,
    });
    let (id, payload) = client.read_compressed();
    assert_eq!(id, AcknowledgeBlockChangeS2C::ID);
    let ack = AcknowledgeBlockChangeS2C::decode(&payload).expect("decode ack break");
    assert_eq!(ack.sequence, 7);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, BlockUpdate::ID);
    let update = BlockUpdate::decode(&payload).expect("decode break BlockUpdate");
    assert_eq!(update.pos, break_pos);
    assert_eq!(update.block_state_id, 0);
    assert_eq!(session.server().block_state(break_pos), Some(0));

    // Place a block -> ack + BlockUpdate(stone=1), live state mutation.
    let place_pos = WireBlockPos::new(3, 64, 4);
    client.send_compressed(&UseItemOnC2S {
        hand: 0,
        location: place_pos,
        face: 1,
        cursor_x: 0.5,
        cursor_y: 0.5,
        cursor_z: 0.5,
        inside_block: false,
        sequence: 8,
    });
    let (id, payload) = client.read_compressed();
    assert_eq!(id, AcknowledgeBlockChangeS2C::ID);
    let ack = AcknowledgeBlockChangeS2C::decode(&payload).expect("decode ack place");
    assert_eq!(ack.sequence, 8);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, BlockUpdate::ID);
    let update = BlockUpdate::decode(&payload).expect("decode place BlockUpdate");
    assert_eq!(update.pos, place_pos);
    assert_eq!(update.block_state_id, 1);
    assert_eq!(session.server().block_state(place_pos), Some(1));

    // Chat command /tps answered, counter mutated.
    client.send_compressed(&ChatCommandC2S {
        command: "tps".to_owned(),
    });
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SystemChatMessageS2C::ID);
    let reply = SystemChatMessageS2C::decode(&payload).expect("decode SystemChat");
    assert!(
        String::from_utf8_lossy(&reply.content_nbt).contains("tps"),
        "chat reply must echo the command"
    );
    assert_eq!(session.server().chat_commands(), 1);

    // Live plugin command: /hi (alias of /hello) routed from the
    // loaded HelloPlugin jar over the same TCP connection.
    client.send_compressed(&ChatCommandC2S {
        command: "hi".to_owned(),
    });
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SystemChatMessageS2C::ID);
    let reply = SystemChatMessageS2C::decode(&payload).expect("decode plugin SystemChat");
    let reply_text = String::from_utf8_lossy(&reply.content_nbt);
    assert!(
        reply_text.contains("HelloPlugin")
            && reply_text.contains("Hello from the HelloPlugin plugin"),
        "plugin reply must route from HelloPlugin: {reply_text}"
    );
    assert_eq!(session.server().chat_commands(), 2);

    client.close();
    session.shutdown();

    // 100% byte-identical non-destructive preservation.
    assert_eq!(
        pack_file_snapshot(&pack),
        before,
        "pack folder must be byte-identical after vanilla drop-in session"
    );
    assert!(
        !pack.join("world").exists(),
        "read-only vanilla boot must generate its world in temp, not the pack"
    );
    eprintln!(
        "dropin_vanilla_pack_with_coexistence_yield: chunks={chunk_count} elapsed_ms={}",
        started.elapsed().as_millis()
    );
    let removed = std::fs::remove_dir_all(&root);
    assert!(removed.is_ok(), "cleanup temp pack failed: {removed:?}");
}

// ------------------------------------------------------------- AOT + world

/// Minimal constant-pool builder for the synthetic class fixture.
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
            return u16::try_from(pos).expect("cp index fits u16");
        }
        self.entries.push(entry);
        u16::try_from(self.entries.len() - 1).expect("cp index fits u16")
    }

    fn utf8(&mut self, text: &str) -> u16 {
        let mut entry = vec![1u8];
        entry.extend_from_slice(
            &u16::try_from(text.len())
                .expect("utf8 len fits u16")
                .to_be_bytes(),
        );
        entry.extend_from_slice(text.as_bytes());
        self.add(entry)
    }

    fn class(&mut self, name: &str) -> u16 {
        let name_idx = self.utf8(name);
        let mut entry = vec![7u8];
        entry.extend_from_slice(&name_idx.to_be_bytes());
        self.add(entry)
    }
}

fn code_attribute(code: &[u8], max_stack: u16, max_locals: u16) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&max_stack.to_be_bytes());
    body.extend_from_slice(&max_locals.to_be_bytes());
    body.extend_from_slice(
        &u32::try_from(code.len())
            .expect("code fits u32")
            .to_be_bytes(),
    );
    body.extend_from_slice(code);
    body.extend_from_slice(&0u16.to_be_bytes());
    body.extend_from_slice(&0u16.to_be_bytes());
    body
}

/// A real compilable class: `val()I` (2+3) and `add(II)I` (iloads).
fn aot_fixture_class(class_name: &str) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let code_idx = cp.utf8("Code");
    let val_name = cp.utf8("val");
    let val_desc = cp.utf8("()I");
    let add_name = cp.utf8("add");
    let add_desc = cp.utf8("(II)I");
    // iconst_2; iconst_3; iadd; ireturn
    let val_attr = code_attribute(&[0x05, 0x06, 0x60, 0xac], 2, 1);
    // iload_0; iload_1; iadd; ireturn
    let add_attr = code_attribute(&[0x15, 0, 0x15, 1, 0x60, 0xac], 2, 2);
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&0xcafe_babe_u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&52u16.to_be_bytes());
    out.extend_from_slice(
        &u16::try_from(cp.entries.len())
            .expect("cp count fits u16")
            .to_be_bytes(),
    );
    for entry in cp.entries.iter().skip(1) {
        out.extend_from_slice(entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes());
    out.extend_from_slice(&this_idx.to_be_bytes());
    out.extend_from_slice(&super_idx.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes());
    for (name_idx, desc_idx, body) in [
        (val_name, val_desc, &val_attr),
        (add_name, add_desc, &add_attr),
    ] {
        out.extend_from_slice(&0x0009u16.to_be_bytes()); // public static
        out.extend_from_slice(&name_idx.to_be_bytes());
        out.extend_from_slice(&desc_idx.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&code_idx.to_be_bytes());
        out.extend_from_slice(
            &u32::try_from(body.len())
                .expect("body fits u32")
                .to_be_bytes(),
        );
        out.extend_from_slice(body);
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    out
}

fn is_object_magic(bytes: &[u8]) -> bool {
    (bytes.len() >= 4 && bytes[..4] == [0x7f, b'E', b'L', b'F'])
        || (bytes.len() >= 2 && bytes[0] == 0x64 && matches!(bytes[1], 0x86 | 0xaa))
}

/// Live AOT proof: a real `.class` inside a synthetic mod jar under
/// `<pack>/mods/` compiles to a native `.o` in the *external* cache
/// on boot #1 (`aot_cache_hits == 0`), boot #2 over the same pack +
/// cache hits warm (`aot_cache_hits == aot_jars_compiled`), limit
/// `0` is marker-only, and the pack stays 100% byte-identical.
#[test]
fn dropin_live_aot_compiles_real_class_and_warm_cache_hits_on_reboot() {
    let root = temp_pack_root("live-aot");
    let pack = root.join("server");
    for sub in ["config", "kubejs", "mods", "plugins"] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }
    std::fs::write(
        pack.join("server.properties"),
        "motd=Live AOT Drop-In\nmax-players=20\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25568\nonline-mode=false\n",
    )
    .expect("write properties");
    std::fs::write(pack.join("config/aot.toml"), b"aot=true\n").expect("write config");
    let class_bytes = aot_fixture_class("com/example/aotfixture/Adder");
    assert_eq!(
        &class_bytes[..4],
        &[0xca, 0xfe, 0xba, 0xbe],
        "fixture is a real classfile"
    );
    let jar = stored_zip(&[
        ("com/example/aotfixture/Adder.class", class_bytes.as_slice()),
        (
            "fabric.mod.json",
            br#"{"id":"aot-fixture","version":"1.0.0","name":"AOT Fixture"}"#,
        ),
    ]);
    std::fs::write(pack.join("mods/aot-fixture.jar"), &jar).expect("write mod jar");

    let before = pack_file_snapshot(&pack);
    assert!(!before.is_empty(), "fixture pack must contain files");
    let cache_dir = root.join("external-aot-cache");

    // Boot #1: cold cache compiles real native .o output.
    let started1 = Instant::now();
    let session1 = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        None,
        4,
    )
    .expect("boot #1 with live AOT");
    let boot1_ms = started1.elapsed().as_millis();
    assert_eq!(
        session1.aot_jars_compiled(),
        1,
        "one mod jar must compile: stats={:?}",
        session1.aot_stats()
    );
    assert!(
        session1.aot_methods_compiled() >= 1,
        "boot #1 must emit >= 1 native method: stats={:?}",
        session1.aot_stats()
    );
    assert_eq!(
        session1.aot_cache_hits(),
        0,
        "cold cache must miss: stats={:?}",
        session1.aot_stats()
    );
    assert!(
        session1.aot_total_o_bytes() > 0,
        "boot #1 must produce native .o bytes: stats={:?}",
        session1.aot_stats()
    );
    let marker1 = format!(
        "aot_jars={} aot_methods={} aot_cache_hits={} aot_o_bytes={}",
        session1.aot_jars_compiled(),
        session1.aot_methods_compiled(),
        session1.aot_cache_hits(),
        session1.aot_total_o_bytes()
    );
    assert!(
        session1.banner().contains(&marker1),
        "startup banner must print exact AOT stats: {}",
        session1.banner()
    );
    let objects1: Vec<PathBuf> = {
        let mut files = Vec::new();
        walk_files(&cache_dir, &mut files);
        files
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "o"))
            .collect()
    };
    assert_eq!(
        objects1.len(),
        1,
        "exactly one native .o in the external cache: {objects1:?}"
    );
    let object_bytes = std::fs::read(&objects1[0]).expect("read cached .o");
    assert!(
        is_object_magic(&object_bytes),
        ".o must carry ELF/COFF magic"
    );
    assert_eq!(object_bytes.len(), session1.aot_total_o_bytes());
    eprintln!(
        "live AOT boot#1: jars={} methods={} hits={} o_bytes={} boot_ms={boot1_ms} object={}",
        session1.aot_jars_compiled(),
        session1.aot_methods_compiled(),
        session1.aot_cache_hits(),
        session1.aot_total_o_bytes(),
        objects1[0].display()
    );
    let methods1 = session1.aot_methods_compiled();
    let bytes1 = session1.aot_total_o_bytes();
    session1.shutdown();
    assert_eq!(
        pack_file_snapshot(&pack),
        before,
        "pack must be byte-identical after boot #1"
    );

    // Boot #2: same pack + external cache -> warm hits, no recompile.
    let started2 = Instant::now();
    let session2 = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        None,
        4,
    )
    .expect("boot #2 warm AOT cache");
    let boot2_ms = started2.elapsed().as_millis();
    assert_eq!(
        session2.aot_jars_compiled(),
        1,
        "warm boot stats: {:?}",
        session2.aot_stats()
    );
    assert!(
        session2.aot_cache_hits() >= 1 && session2.aot_cache_hits() == session2.aot_jars_compiled(),
        "warm reboot must hit for every jar: stats={:?}",
        session2.aot_stats()
    );
    assert_eq!(
        session2.aot_methods_compiled(),
        methods1,
        "warm methods must match boot #1"
    );
    assert_eq!(
        session2.aot_total_o_bytes(),
        bytes1,
        "warm .o bytes must match boot #1"
    );
    eprintln!(
        "live AOT boot#2 (warm): jars={} methods={} hits={} o_bytes={} boot_ms={boot2_ms}",
        session2.aot_jars_compiled(),
        session2.aot_methods_compiled(),
        session2.aot_cache_hits(),
        session2.aot_total_o_bytes()
    );
    session2.shutdown();
    assert_eq!(
        pack_file_snapshot(&pack),
        before,
        "pack must be byte-identical after boot #2"
    );

    // Limit 0: marker-only (readiness recorded, nothing compiled).
    let session0 = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        None,
        0,
    )
    .expect("boot with aot-limit 0");
    assert_eq!(session0.aot_compile_limit(), 0);
    assert_eq!(
        session0.aot_stats(),
        mchyper_server::pack_runner::AotCompileStats::default()
    );
    assert!(
        session0.aot_cache_marker().is_file(),
        "limit 0 still records the readiness marker"
    );
    session0.shutdown();
    assert_eq!(
        pack_file_snapshot(&pack),
        before,
        "pack must be byte-identical after marker-only boot"
    );

    let removed = std::fs::remove_dir_all(&root);
    assert!(removed.is_ok(), "cleanup temp pack failed: {removed:?}");
}

/// `--world` override proof: `--serve --pack` paired with an
/// existing external `.mca` world streams its real chunks to a
/// joining client, opening the world strictly read-only (pack and
/// external world both byte-identical afterwards).
#[test]
fn dropin_pack_with_external_world_override_streams_real_mca_chunks() {
    let root = temp_pack_root("world-override");
    let pack = root.join("server");
    for sub in ["config", "mods"] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }
    std::fs::write(
        pack.join("server.properties"),
        "motd=World Override Drop-In\nmax-players=7\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25569\nonline-mode=false\n",
    )
    .expect("write properties");
    let pack_before = pack_file_snapshot(&pack);
    assert!(!pack.join("world").exists(), "pack ships no world folder");

    // Existing external .mca world (9 chunks incl. (0,0), one region).
    let external_world = root.join("external-world");
    let store = WorldStore::generate_and_save(&external_world, 0xA110_1D00, 1)
        .expect("generate external world");
    assert_eq!(
        store.loaded_chunk_positions().len(),
        9,
        "radius-1 world holds 9 chunks"
    );
    drop(store);
    let mut region_files = Vec::new();
    walk_files(&external_world, &mut region_files);
    let mca_files: Vec<&PathBuf> = region_files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "mca"))
        .collect();
    assert!(
        !mca_files.is_empty(),
        "external world must hold .mca regions: {mca_files:?}"
    );
    let world_before = pack_file_snapshot(&external_world);

    let cache_dir = root.join("aot-cache");
    let session = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        Some(&external_world),
        0,
    )
    .expect("boot pack with external world override");
    assert_eq!(session.world_override(), Some(external_world.as_path()));
    assert_eq!(
        session.server().world_dir(),
        external_world.as_path(),
        "session must be backed by the external world, not the pack level"
    );
    let chunk_count = session.server().chunk_packets().len();
    assert!(
        chunk_count > 0,
        "external world must yield streamable chunks"
    );
    let addr = session.addr();

    // Compressed vanilla login -> configuration -> play streams the
    // external world's real .mca chunks.
    let mut client = DropInClient::connect(addr);
    client.handshake(addr, 2);
    client.send_plain(&LoginStart {
        name: "WorldSteve".to_owned(),
        uuid: [31u8; 16],
    });
    let (id, payload) = client.read_plain();
    assert_eq!(id, SetCompression::ID);
    let compression = SetCompression::decode(&payload).expect("decode SetCompression");
    assert_eq!(compression.threshold, 256);
    client.threshold = compression.threshold;
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, LoginSuccess::ID);
    client.send_compressed(&LoginAcknowledged);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SelectKnownPacksS2C::ID);
    let packs = SelectKnownPacksS2C::decode(&payload).expect("decode SelectKnownPacks");
    client.send_compressed(&SelectKnownPacksC2S { packs: packs.packs });
    for _ in 0..11 {
        let (id, payload) = client.read_compressed();
        assert_eq!(id, RegistryDataS2C::ID, "all 11 registries expected");
        let registry = RegistryDataS2C::decode(&payload).expect("decode RegistryData");
        assert!(!registry.entries.is_empty());
    }
    let (id, payload) = client.read_compressed();
    assert_eq!(id, UpdateTagsS2C::ID);
    let _tags = UpdateTagsS2C::decode(&payload).expect("decode UpdateTags");
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, FinishConfiguration::ID);
    client.send_compressed(&AcknowledgeFinishConfiguration);

    let mut chunks_received = 0usize;
    loop {
        let (id, payload) = client.read_compressed();
        if id == ChunkDataPacket::ID {
            let chunk = ChunkDataPacket::decode(&payload).expect("decode ChunkData");
            assert!(
                !chunk.section_data.is_empty(),
                "external .mca chunk must carry section data"
            );
            chunks_received += 1;
        } else if id == PlayKeepAliveS2C::ID {
            break;
        }
    }
    assert_eq!(
        chunks_received, chunk_count,
        "every external-world chunk must stream to the joining client"
    );
    assert!(
        chunks_received > 0,
        "external .mca chunks streamed: {chunks_received}"
    );
    eprintln!(
        "world override: dir={} chunks={chunks_received} region={}",
        external_world.display(),
        mca_files[0].display()
    );
    client.close();
    session.shutdown();

    assert_eq!(
        pack_file_snapshot(&pack),
        pack_before,
        "pack must be byte-identical"
    );
    assert!(
        !pack.join("world").exists(),
        "override must not create a pack world"
    );
    assert_eq!(
        pack_file_snapshot(&external_world),
        world_before,
        "external world must be opened strictly read-only (byte-identical)"
    );
    let removed = std::fs::remove_dir_all(&root);
    assert!(removed.is_ok(), "cleanup temp root failed: {removed:?}");
}

/// Minimal real GZip wrapper (stored DEFLATE blocks) so the fixture
/// `level.dat` is genuine gzip bytes, decodable by any gzip reader.
fn gzip_stored(data: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    let mut chunks: Vec<&[u8]> = data.chunks(65_535).collect();
    if chunks.is_empty() {
        chunks.push(&[]);
    }
    let last = chunks.len() - 1;
    for (i, chunk) in chunks.iter().enumerate() {
        out.push(u8::from(i == last));
        let len = u16::try_from(chunk.len()).expect("stored block fits u16");
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(
        &u32::try_from(data.len())
            .expect("level.dat fits u32")
            .to_le_bytes(),
    );
    out
}

fn write_gzip_level_dat(world_dir: &Path, spawn: (i32, i32, i32)) {
    let root = NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![(
            "Data".to_string(),
            NbtTag::Compound(NbtCompound::from_entries(vec![
                ("LevelName".to_string(), NbtTag::String("fixture".to_string())),
                ("SpawnX".to_string(), NbtTag::Int(spawn.0)),
                ("SpawnY".to_string(), NbtTag::Int(spawn.1)),
                ("SpawnZ".to_string(), NbtTag::Int(spawn.2)),
                ("DataVersion".to_string(), NbtTag::Int(3953)),
            ])),
        )]),
    };
    let gz = gzip_stored(&encode_nbt(&root));
    assert_eq!(&gz[..3], &[0x1f, 0x8b, 8], "fixture level.dat must be real gzip");
    std::fs::write(world_dir.join("level.dat"), gz).expect("write gzip level.dat");
}

/// Phase 16D proof: a world with a real GZip `level.dat`
/// (Spawn 48,73,-32 -> chunk (3,-2)) boots via `--world` override,
/// spawns the TCP client at the real coordinates with the real
/// chunk, compiles pack jars through parallel AOT cold -> warm,
/// and leaves pack + world byte-identical.
#[test]
fn dropin_reads_real_level_dat_spawn_and_parallel_aot() {
    let root = temp_pack_root("leveldat-aot");
    let pack = root.join("server");
    for sub in ["config", "mods"] {
        std::fs::create_dir_all(pack.join(sub)).expect("create pack dirs");
    }
    std::fs::write(
        pack.join("server.properties"),
        "motd=LevelDat Drop-In\nview-distance=4\nmax-players=20\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25570\nonline-mode=false\n",
    )
    .expect("write properties");
    let jar = stored_zip(&[
        (
            "com/example/aotfixture/Adder.class",
            aot_fixture_class("com/example/aotfixture/Adder").as_slice(),
        ),
        (
            "fabric.mod.json",
            br#"{"id":"aot-fixture","version":"1.0.0","name":"AOT Fixture"}"#,
        ),
    ]);
    std::fs::write(pack.join("mods/aot-fixture.jar"), &jar).expect("write mod jar");

    // External world: generated .mca chunks incl. (3,-2), plus a real
    // GZip level.dat pointing spawn at chunk (3,-2).
    let external_world = root.join("external-world");
    let store = WorldStore::generate_and_save(&external_world, 0x1E9E_1DA7, 3)
        .expect("generate external world");
    assert!(
        store.loaded_chunk_positions().contains(&mchyper_core::ChunkPos::new(3, -2)),
        "generated world must hold chunk (3,-2)"
    );
    drop(store);
    write_gzip_level_dat(&external_world, (48, 73, -32));

    let pack_before = pack_file_snapshot(&pack);
    let world_before = pack_file_snapshot(&external_world);
    let cache_dir = root.join("aot-cache");

    // Boot #1: cold parallel AOT + real level.dat spawn window.
    let session = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        Some(&external_world),
        4,
    )
    .expect("boot drop-in with level.dat world");
    assert_eq!(session.server().spawn_pos(), (48, 73, -32));
    assert_eq!(session.aot_jars_compiled(), 1, "cold parallel AOT jars: {:?}", session.aot_stats());
    assert_eq!(session.aot_cache_hits(), 0, "cold cache must miss: {:?}", session.aot_stats());
    assert!(session.aot_methods_compiled() >= 1, "methods: {:?}", session.aot_stats());
    assert!(session.aot_total_o_bytes() > 0, "o bytes: {:?}", session.aot_stats());
    assert_eq!(session.aot_classes_suppressed(), session.aot_stats().classes_suppressed);
    assert!(
        session.banner().contains("aot_classes_suppressed="),
        "banner must print suppressed count: {}",
        session.banner()
    );
    let packets = session.server().chunk_packets();
    assert!(!packets.is_empty(), "spawn window must stream chunks");
    assert_eq!(
        (packets[0].chunk_x, packets[0].chunk_z),
        (3, -2),
        "spawn-center chunk must stream first"
    );
    assert!(
        packets.iter().any(|p| (p.chunk_x, p.chunk_z) == (3, -2) && !p.section_data.is_empty()),
        "real chunk (3,-2) with section data must be in the window"
    );
    assert!(packets.iter().any(|p| (p.chunk_x, p.chunk_z) == (-1, -2)));
    assert!(packets.iter().all(|p| (p.chunk_x - 3).abs() <= 4 && (p.chunk_z + 2).abs() <= 4));
    let chunk_count = packets.len();
    let addr = session.addr();

    // Live TCP: real spawn burst at (48,73,-32).
    let mut client = DropInClient::connect(addr);
    client.handshake(addr, 2);
    client.send_plain(&LoginStart { name: "LevelSteve".to_owned(), uuid: [41u8; 16] });
    let (id, payload) = client.read_plain();
    assert_eq!(id, SetCompression::ID);
    client.threshold = SetCompression::decode(&payload).expect("decode compression").threshold;
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, LoginSuccess::ID);
    client.send_compressed(&LoginAcknowledged);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SelectKnownPacksS2C::ID);
    let packs = SelectKnownPacksS2C::decode(&payload).expect("decode known packs");
    client.send_compressed(&SelectKnownPacksC2S { packs: packs.packs });
    for _ in 0..11 {
        let (id, _payload) = client.read_compressed();
        assert_eq!(id, RegistryDataS2C::ID);
    }
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, UpdateTagsS2C::ID);
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, FinishConfiguration::ID);
    client.send_compressed(&AcknowledgeFinishConfiguration);

    let (id, payload) = client.read_compressed();
    assert_eq!(id, VanillaPlayLoginS2C::ID);
    assert_eq!(VanillaPlayLoginS2C::decode(&payload).unwrap().view_distance, 4);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SetDefaultSpawnPositionS2C::ID);
    let spawn = SetDefaultSpawnPositionS2C::decode(&payload).expect("decode default spawn");
    assert_eq!(spawn.location, WireBlockPos::new(48, 73, -32));
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, SetHeldItemS2C::ID);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, GameEventS2C::ID);
    assert_eq!(GameEventS2C::decode(&payload).expect("decode game event").event, 13);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SetCenterChunk::ID);
    let center = SetCenterChunk::decode(&payload).expect("decode center chunk");
    assert_eq!((center.chunk_x, center.chunk_z), (3, -2));
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, ChunkBatchStartS2C::ID);
    let mut received: Vec<(i32, i32)> = Vec::new();
    for _ in 0..chunk_count {
        let (id, payload) = client.read_compressed();
        assert_eq!(id, ChunkDataPacket::ID);
        let chunk = ChunkDataPacket::decode(&payload).expect("decode chunk");
        assert!(!chunk.section_data.is_empty(), "real chunk section data");
        received.push((chunk.chunk_x, chunk.chunk_z));
    }
    assert!(received.contains(&(3, -2)), "client must receive real chunk (3,-2): {received:?}");
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, ChunkBatchFinishedS2C::ID);
    let (id, payload) = client.read_compressed();
    assert_eq!(id, SynchronizePlayerPosition::ID);
    let sync = SynchronizePlayerPosition::decode(&payload).expect("decode sync position");
    assert_eq!((sync.x, sync.y, sync.z), (48.5, 75.0, -31.5));
    let (id, _payload) = client.read_compressed();
    assert_eq!(id, PlayKeepAliveS2C::ID);
    client.close();
    let (methods1, bytes1) = (session.aot_methods_compiled(), session.aot_total_o_bytes());
    session.shutdown();

    // Boot #2: warm parallel AOT hits, same spawn.
    let session2 = start_dropin_vanilla_server_with_options(
        &pack,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        Some(&external_world),
        4,
    )
    .expect("warm boot");
    assert_eq!(session2.server().spawn_pos(), (48, 73, -32));
    assert_eq!(session2.aot_jars_compiled(), 1, "warm jars: {:?}", session2.aot_stats());
    assert_eq!(session2.aot_cache_hits(), 1, "warm parallel AOT must hit: {:?}", session2.aot_stats());
    assert_eq!(session2.aot_methods_compiled(), methods1);
    assert_eq!(session2.aot_total_o_bytes(), bytes1);
    session2.shutdown();

    assert_eq!(pack_file_snapshot(&pack), pack_before, "pack must be byte-identical");
    assert_eq!(
        pack_file_snapshot(&external_world),
        world_before,
        "world must be byte-identical (level.dat read-only)"
    );
    eprintln!(
        "level.dat+AOT: spawn=(48,73,-32) chunks={chunk_count} methods={methods1} o_bytes={bytes1}"
    );
    let removed = std::fs::remove_dir_all(&root);
    assert!(removed.is_ok(), "cleanup temp root failed: {removed:?}");
}

/// Real build host smoke: the captured ATM10 world boots read-only at
/// its real `level.dat` spawn (-32,67,0) streaming the full
/// configured view, including the inner 25 spawn-centered chunks.
#[test]
fn real_atm10_world_level_dat_spawn_smoke() {
    let pack_root = Path::new(concat!(env!("HOME"), "/.mmt/mc-hyper/worlds/pack-atm10-8.7-3c9667083d"));
    let world = pack_root.join("world");
    if !world.join("level.dat").is_file() || !world.join("region").is_dir() {
        eprintln!("skipping ATM10 level.dat smoke: {pack_root:?} not present");
        return;
    }
    let cache_dir = temp_pack_root("atm10-smoke-cache");
    let session = start_dropin_vanilla_server_with_options(
        pack_root,
        Some("127.0.0.1:0"),
        Some(&cache_dir),
        Some(&world),
        0,
    )
    .expect("boot real ATM10 world");
    assert_eq!(session.server().spawn_pos(), (-32, 67, 0));
    let packets = session.server().chunk_packets();
    let distance = mchyper_server::pack_runner::DropInProperties::load(pack_root)
        .view_distance.clamp(2, 32);
    assert_eq!(packets.iter().filter(|p| (-4..=0).contains(&p.chunk_x) && (-2..=2).contains(&p.chunk_z)).count(), 25);
    assert_eq!((packets[0].chunk_x, packets[0].chunk_z), (-2, 0), "spawn chunk streams first");
    assert!(
        packets.iter().all(|p| (p.chunk_x + 2).abs() <= distance && p.chunk_z.abs() <= distance),
        "every packet must sit in the configured window around (-2,0)"
    );
    eprintln!(
        "ATM10 level.dat smoke: spawn={:?} chunks={} first=({},{})",
        session.server().spawn_pos(),
        packets.len(),
        packets[0].chunk_x,
        packets[0].chunk_z
    );
    session.shutdown();
    let _removed = std::fs::remove_dir_all(&cache_dir);
}
