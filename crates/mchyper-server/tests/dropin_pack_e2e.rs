//! Drop-in pack proofs: an existing-server folder (custom
//! `server.properties`, `config/`, `kubejs/`, a plugin jar, a source
//! mod) is inspected read-only, then booted in place — status ping
//! echoes the pack MOTD/cap, a compressed vanilla login streams real
//! chunks into Play, client input mutates live server state, and the
//! pre-existing pack files stay byte-for-byte untouched. The real
//! ATM10 8.7 / RLCraft 2.9.3 packs on `dev-box` are doctor-inspected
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
use mchyper_server::layouts_1_21_1;
use mchyper_server::pack_runner::{
    format_dropin_report, inspect_pack_dir, start_dropin_server,
};

const ATM10_PACK: &str = "/srv/t3/.mmt/packs/atm10-8.7/server";
const RLCRAFT_PACK: &str = "/srv/t3/.mmt/packs/rlcraft-2.9.3/server";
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
    let deadline = Instant::now() + Duration::from_secs(5);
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
        let frame = read_frame_from(&mut self.reader, DEFAULT_MAX_PACKET_BYTES)
            .expect("read plain frame");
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
    std::fs::write(
        pack.join("kubejs/server_scripts/init.js"),
        kubejs_bytes,
    )
    .expect("write kubejs");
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
    assert!(generated_region.is_dir(), "spawn region dir must be generated");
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
        PongResponse::decode(&payload).expect("decode PongResponse").payload,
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
    assert_eq!(id, SetCompression::ID, "first login packet must be SetCompression");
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
            assert!(!outcome.saw_sync, "chunks must precede SynchronizePlayerPosition");
            let packet = ChunkDataPacket::decode(&payload).expect("decode ChunkDataPacket");
            any_chunk_data |= !packet.section_data.is_empty();
            outcome.chunks_received += 1;
        } else if id == SynchronizePlayerPosition::ID {
            let sync =
                SynchronizePlayerPosition::decode(&payload).expect("decode SynchronizePlayerPosition");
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
    assert_eq!(outcome.max_players, 42, "PlayLogin must inherit max-players=42");
    assert_eq!(outcome.view_distance, 6, "PlayLogin must inherit view-distance=6");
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
        outcome.chunks_received, outcome.entity_id, outcome.max_players, outcome.view_distance,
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
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().to_ascii_lowercase().ends_with(".jar"))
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
    assert!(!atm_report.world_exists, "ATM10 download ships no world folder");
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
        atm_report.elapsed_ms < 5000,
        "ATM10 doctor must finish <5s, took {}ms",
        atm_report.elapsed_ms
    );
    assert!(format_dropin_report(&atm_report).len() <= 1536);
    assert_eq!(atm_after, atm_before, "ATM10 pack must be untouched by doctor");
    assert!(!atm_after.3, "doctor must not create a world folder in ATM10");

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
        rl_report.elapsed_ms < 5000,
        "RLCraft doctor must finish <5s, took {}ms",
        rl_report.elapsed_ms
    );
    assert!(format_dropin_report(&rl_report).len() <= 1536);
    assert_eq!(rl_after, rl_before, "RLCraft pack must be untouched by doctor");
    assert!(!rl_after.3, "doctor must not create a world folder in RLCraft");

    eprintln!("ATM10 doctor:\n{}", format_dropin_report(&atm_report));
    eprintln!("RLCraft doctor:\n{}", format_dropin_report(&rl_report));
}
