//! Exact Vanilla Minecraft 1.21.1 (protocol 767) client session server.
//!
//! [`VanillaSessionServer`] binds `127.0.0.1:0` and speaks the real
//! 1.21.1 wire flow over TCP using `mchyper_proto::vanilla_1_21_1`
//! packets on top of the threshold-compressed framing from
//! `mchyper_proto::codec`:
//!
//! Handshaking -> LoginStart -> `SetCompression(256)` -> LoginSuccess
//! -> LoginAcknowledged -> Configuration (`SelectKnownPacks`,
//! all 5 `minimal_vanilla_1_21_1_registries()`, `UpdateTags`,
//! `FinishConfiguration`) -> Play (`VanillaPlayLoginS2C`,
//! `SetCenterChunk`, a real `.mca`-decoded compressed `ChunkDataPacket`,
//! `SynchronizePlayerPosition`), then gameplay: `PlayerActionC2S`
//! block break (state 0), `UseItemOnC2S` block place (state 1), each
//! answered with `AcknowledgeBlockChangeS2C` + `BlockUpdate`, and
//! `ChatCommandC2S` answered with a `SystemChatMessageS2C`.

use std::collections::HashMap;
use std::io::{self, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, Handshake, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, PingRequest, PongResponse, SetCenterChunk, SetCompression,
    StatusRequest, StatusResponse, SynchronizePlayerPosition,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, KnownPack, PROTOCOL_1_21_1, PlayerActionC2S,
    RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C, SystemChatMessageS2C, TagEntry,
    UpdateTagsS2C, UseItemOnC2S, VanillaPlayLoginS2C, minimal_vanilla_1_21_1_registries,
};

use crate::world_store::WorldStore;

/// Compression threshold negotiated during Login, as in vanilla.
pub const COMPRESSION_THRESHOLD: i32 = 256;
/// Block state written by a finished `PlayerAction` break (air).
pub const BREAK_BLOCK_STATE: i32 = 0;
/// Block state written by a `UseItemOn` place (stone state id 1).
pub const PLACE_BLOCK_STATE: i32 = 1;

#[derive(Debug, Default)]
struct VanillaState {
    blocks: HashMap<WireBlockPos, i32>,
    next_entity_id: i32,
    block_changes: u64,
    chat_commands: u64,
    online_players: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Handshaking,
    Status,
    Login,
    AwaitKnownPacks,
    AwaitFinishAck,
    Play,
}

/// Configuration for [`VanillaSessionServer::start_with_config`].
/// Defaults reproduce the historical hardcoded session exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VanillaSessionConfig {
    /// Listen address, e.g. `127.0.0.1:0` or `0.0.0.0:25565`.
    pub bind_addr: String,
    /// Server-list MOTD text (JSON-escaped into the status reply).
    pub motd: String,
    /// Player cap reported by status ping and PlayLogin.
    pub max_players: i32,
    /// Login compression threshold (256 default; negative disables —
    /// no `SetCompression` is sent and framing stays plain).
    pub compression_threshold: i32,
    /// World folder to stream from; `None` generates a fresh
    /// procedural temp world.
    pub world_dir: Option<PathBuf>,
    /// When `true`, never write anything inside `world_dir` (or its
    /// pack): `server.properties`, `config/`, `kubejs/`,
    /// `playerdata/`, and `level.dat` are never touched, spawn chunks
    /// are generated only in a temp world when the pack world holds
    /// zero `.mca` files, and an existing `.mca` world is opened
    /// read-only without ensuring/generating chunks into it.
    pub read_only_pack: bool,
}

impl Default for VanillaSessionConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:0".to_string(),
            motd: "MC Hyper pure-Rust zero-JVM 1.21.1".to_string(),
            max_players: 20,
            compression_threshold: COMPRESSION_THRESHOLD,
            world_dir: None,
            read_only_pack: false,
        }
    }
}

/// Settings threaded into every connection handler.
#[derive(Debug, Clone)]
struct SessionSettings {
    motd: String,
    max_players: i32,
    compression_threshold: i32,
}

/// Live Vanilla 1.21.1 session server on an ephemeral loopback port.
pub struct VanillaSessionServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
    state: Arc<Mutex<VanillaState>>,
    chunk_packets: Vec<ChunkDataPacket>,
    world_dir: PathBuf,
    own_world: bool,
    stopped: bool,
    config: VanillaSessionConfig,
}

/// JSON-escapes a string for embedding in status JSON.
fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out
}

/// Server-list status JSON for protocol 767 (`online` is live).
fn status_json(online: u64, motd: &str, max_players: i32) -> String {
    format!(
        "{{\"version\":{{\"name\":\"1.21.1\",\"protocol\":767}},\"players\":{{\"max\":{max_players},\"online\":{online}}},\"description\":{{\"text\":\"{}\"}}}}",
        json_escape(motd)
    )
}

/// Whether `dir` (or its `region/` subfolder) holds any `.mca` file.
fn dir_has_mca(dir: &Path) -> bool {
    [dir.to_path_buf(), dir.join("region")]
        .iter()
        .any(|candidate| {
            std::fs::read_dir(candidate).is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    entry
                        .path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("mca"))
                })
            })
        })
}

fn packets_from_store(store: &WorldStore) -> Vec<ChunkDataPacket> {
    let mut packets = Vec::new();
    for pos in store.loaded_chunk_positions() {
        if let Some(packet) = store.encode_chunk_packet(pos) {
            packets.push(packet);
        }
    }
    // Center chunk first so SetCenterChunk matches the first burst.
    packets.sort_by_key(|p| (p.chunk_x.abs() + p.chunk_z.abs(), p.chunk_x, p.chunk_z));
    packets
}

/// Generates a procedural spawn neighborhood into a fresh temp world
/// and returns its directory plus streamable chunk packets.
fn temp_world_packets(spawn_radius: i32) -> Result<(PathBuf, Vec<ChunkDataPacket>), io::Error> {
    let dir = temp_world_dir();
    let mut store = WorldStore::open(&dir).map_err(|e| io::Error::other(e.to_string()))?;
    store
        .ensure_spawn_chunks(0x05EE_D767, spawn_radius)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let packets = packets_from_store(&store);
    if packets.is_empty() {
        return Err(io::Error::other("world produced no streamable chunks"));
    }
    Ok((dir, packets))
}

fn temp_world_dir() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!(
        "mchyper-vanilla-session-{}-{nanos}",
        std::process::id()
    ))
}

impl VanillaSessionServer {
    /// Binds `127.0.0.1:0`, generates a one-chunk real `.mca` world for
    /// the join chunk burst, and starts accepting connections.
    pub fn start() -> Result<Self, io::Error> {
        Self::start_with_config_inner(VanillaSessionConfig::default(), 0)
    }

    /// Binds `config.bind_addr` with the full configurable session:
    /// status MOTD/player cap, login compression threshold (negative
    /// disables compression), and the configured world. With
    /// `read_only_pack`, a chunk-less pack world is streamed from a
    /// procedural temp world instead of being written into.
    pub fn start_with_config(config: VanillaSessionConfig) -> Result<Self, io::Error> {
        Self::start_with_config_inner(config, 2)
    }

    fn start_with_config_inner(
        config: VanillaSessionConfig,
        spawn_radius: i32,
    ) -> Result<Self, io::Error> {
        let (dir, own_world, packets) = if config.read_only_pack {
            match config.world_dir.as_deref().filter(|dir| dir_has_mca(dir)) {
                Some(pack_world) => {
                    // Read-only open: existing .mca chunks only, no
                    // ensure/generate writes into the pack folder.
                    let store = WorldStore::open(pack_world)
                        .map_err(|e| io::Error::other(e.to_string()))?;
                    let packets = packets_from_store(&store);
                    if packets.is_empty() {
                        let (dir, packets) = temp_world_packets(spawn_radius)?;
                        (dir, true, packets)
                    } else {
                        (pack_world.to_path_buf(), false, packets)
                    }
                }
                None => {
                    let (dir, packets) = temp_world_packets(spawn_radius)?;
                    (dir, true, packets)
                }
            }
        } else if let Some(world_dir) = config.world_dir.as_deref() {
            let mut store =
                WorldStore::open(world_dir).map_err(|e| io::Error::other(e.to_string()))?;
            store
                .ensure_spawn_chunks(0x05EE_D767, spawn_radius)
                .map_err(|e| io::Error::other(e.to_string()))?;
            let packets = packets_from_store(&store);
            if packets.is_empty() {
                return Err(io::Error::other("world produced no streamable chunks"));
            }
            (world_dir.to_path_buf(), false, packets)
        } else {
            let (dir, packets) = temp_world_packets(spawn_radius)?;
            (dir, true, packets)
        };
        let bind = config.bind_addr.clone();
        Self::bind_with_chunks(&bind, config, dir, own_world, packets)
    }

    /// Binds `127.0.0.1:0` backed by the real world at `world_dir`:
    /// opens it with [`WorldStore`], auto-generating spawn chunks via
    /// `ensure_spawn_chunks` when the directory is empty, and streams
    /// every loaded (procedural or `.mca`) chunk to joining clients.
    /// The directory is left in place on shutdown.
    pub fn start_with_world(world_dir: &Path) -> Result<Self, io::Error> {
        Self::start_on("127.0.0.1:0", Some(world_dir))
    }

    /// Binds `bind` (e.g. `127.0.0.1:25565`) for the `--serve --vanilla`
    /// CLI. With `world_dir`, that directory is opened and spawn chunks
    /// ensured as in [`VanillaSessionServer::start_with_world`]; without
    /// one, a fresh procedural temp world is generated.
    pub fn start_on(bind: &str, world_dir: Option<&Path>) -> Result<Self, io::Error> {
        Self::start_with_config(VanillaSessionConfig {
            bind_addr: bind.to_string(),
            world_dir: world_dir.map(Path::to_path_buf),
            ..VanillaSessionConfig::default()
        })
    }

    fn bind_with_chunks(
        bind: &str,
        config: VanillaSessionConfig,
        world_dir: PathBuf,
        own_world: bool,
        chunk_packets: Vec<ChunkDataPacket>,
    ) -> Result<Self, io::Error> {
        let listener = TcpListener::bind(bind)?;
        let addr = listener.local_addr()?;
        let state = Arc::new(Mutex::new(VanillaState {
            blocks: HashMap::new(),
            next_entity_id: 42,
            block_changes: 0,
            chat_commands: 0,
            online_players: 0,
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_chunks = Arc::new(chunk_packets.clone());
        let thread_settings = Arc::new(SessionSettings {
            motd: config.motd.clone(),
            max_players: config.max_players,
            compression_threshold: config.compression_threshold,
        });
        let thread_shutdown = Arc::clone(&shutdown);
        let accept_thread = std::thread::spawn(move || {
            while !thread_shutdown.load(Ordering::SeqCst) {
                let Ok((stream, _)) = listener.accept() else {
                    break;
                };
                if thread_shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let conn_state = Arc::clone(&thread_state);
                let conn_chunks = Arc::clone(&thread_chunks);
                let conn_settings = Arc::clone(&thread_settings);
                std::thread::spawn(move || {
                    handle_connection(stream, conn_state, conn_chunks, conn_settings)
                });
            }
        });
        Ok(Self {
            addr,
            shutdown,
            accept_thread: Some(accept_thread),
            state,
            chunk_packets,
            world_dir,
            own_world,
            stopped: false,
            config,
        })
    }

    /// The bound address (ephemeral port resolved).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The chunk packet sent to every joining client.
    pub fn chunk_packet(&self) -> &ChunkDataPacket {
        &self.chunk_packets[0]
    }

    /// Every chunk packet streamed to joining clients, center first.
    pub fn chunk_packets(&self) -> &[ChunkDataPacket] {
        &self.chunk_packets
    }

    /// The world directory backing this server.
    pub fn world_dir(&self) -> &Path {
        &self.world_dir
    }

    /// The configuration this server was started with.
    pub fn config(&self) -> &VanillaSessionConfig {
        &self.config
    }

    /// Players currently in Play (reported by status ping `online`).
    pub fn online_players(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.online_players)
    }

    /// Block state recorded at `pos` by break/place gameplay, if any.
    pub fn block_state(&self, pos: WireBlockPos) -> Option<i32> {
        self.state.lock().ok()?.blocks.get(&pos).copied()
    }

    /// Number of block mutations applied so far.
    pub fn block_changes(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.block_changes)
    }

    /// Number of chat commands answered so far.
    pub fn chat_commands(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.chat_commands)
    }

    /// Stops accepting connections and joins the accept thread.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        self.shutdown.store(true, Ordering::SeqCst);
        if let Ok(wake) = TcpStream::connect(self.addr) {
            drop(wake);
        }
        if let Some(thread) = self.accept_thread.take()
            && thread.join().is_err()
        {
            eprintln!("vanilla session accept thread panicked during shutdown");
        }
        if self.own_world && std::fs::remove_dir_all(&self.world_dir).is_err() {
            eprintln!(
                "vanilla session temp world cleanup failed: {}",
                self.world_dir.display()
            );
        }
    }
}

impl Drop for VanillaSessionServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn send_packet<P: Packet>(stream: &mut TcpStream, packet: &P, threshold: Option<i32>) -> bool {
    let frame = match threshold {
        Some(thr) => match encode_compressed_frame(P::ID, &packet.encode(), thr) {
            Ok(frame) => frame,
            Err(_) => return false,
        },
        None => encode_frame(P::ID, &packet.encode()),
    };
    stream.write_all(&frame).is_ok() && stream.flush().is_ok()
}

fn known_packs() -> Vec<KnownPack> {
    vec![KnownPack {
        namespace: "minecraft".to_owned(),
        id: "core".to_owned(),
        version: "1.21.1".to_owned(),
    }]
}

fn update_tags() -> UpdateTagsS2C {
    UpdateTagsS2C {
        registries: vec![
            (
                "minecraft:dimension_type".to_owned(),
                vec![TagEntry {
                    name: "minecraft:overworld".to_owned(),
                    ids: vec![0],
                }],
            ),
            (
                "minecraft:worldgen/biome".to_owned(),
                vec![TagEntry {
                    name: "plains".to_owned(),
                    ids: vec![0],
                }],
            ),
        ],
    }
}

fn handle_connection(
    mut stream: TcpStream,
    state: Arc<Mutex<VanillaState>>,
    chunks: Arc<Vec<ChunkDataPacket>>,
    settings: Arc<SessionSettings>,
) {
    if stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .is_err()
        || stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .is_err()
        || stream.set_nodelay(true).is_err()
    {
        return;
    }
    let mut phase = Phase::Handshaking;
    let mut threshold: Option<i32> = None;
    loop {
        let frame = match threshold {
            Some(thr) => read_compressed_frame_from(&mut stream, thr, DEFAULT_MAX_PACKET_BYTES),
            None => read_frame_from(&mut stream, DEFAULT_MAX_PACKET_BYTES),
        };
        let Ok(frame) = frame else { break };
        if !handle_frame(
            &mut stream,
            &state,
            &chunks,
            &settings,
            &frame,
            &mut phase,
            &mut threshold,
        ) {
            break;
        }
    }
    if phase == Phase::Play
        && let Ok(mut guard) = state.lock()
    {
        guard.online_players = guard.online_players.saturating_sub(1);
    }
    if stream.shutdown(Shutdown::Both).is_err() {
        // Socket fully closes on drop.
    }
}

fn handle_frame(
    stream: &mut TcpStream,
    state: &Arc<Mutex<VanillaState>>,
    chunks: &[ChunkDataPacket],
    settings: &SessionSettings,
    frame: &RawFrame,
    phase: &mut Phase,
    threshold: &mut Option<i32>,
) -> bool {
    match *phase {
        Phase::Handshaking => {
            if frame.packet_id != Handshake::ID {
                return false;
            }
            let Ok(handshake) = Handshake::decode(&frame.payload) else {
                return false;
            };
            if handshake.protocol_version != PROTOCOL_1_21_1 {
                return false;
            }
            match handshake.next_state {
                1 => *phase = Phase::Status,
                2 => *phase = Phase::Login,
                _ => return false,
            }
            true
        }
        Phase::Status => match frame.packet_id {
            x if x == StatusRequest::ID => {
                if StatusRequest::decode(&frame.payload).is_err() {
                    return false;
                }
                let online = state.lock().map_or(0, |guard| guard.online_players);
                send_packet(
                    stream,
                    &StatusResponse {
                        json: status_json(online, &settings.motd, settings.max_players),
                    },
                    None,
                )
            }
            x if x == PingRequest::ID => {
                let Ok(ping) = PingRequest::decode(&frame.payload) else {
                    return false;
                };
                send_packet(
                    stream,
                    &PongResponse {
                        payload: ping.payload,
                    },
                    None,
                )
            }
            _ => false,
        },
        Phase::Login => handle_login_frame(stream, settings, frame, phase, threshold),
        Phase::AwaitKnownPacks => {
            if frame.packet_id != SelectKnownPacksC2S::ID {
                return false;
            }
            if SelectKnownPacksC2S::decode(&frame.payload).is_err() {
                return false;
            }
            // All 5 minimal vanilla registries, then tags, then finish.
            for registry in minimal_vanilla_1_21_1_registries() {
                let packet: &RegistryDataS2C = &registry;
                if !send_packet(stream, packet, *threshold) {
                    return false;
                }
            }
            if !send_packet(stream, &update_tags(), *threshold) {
                return false;
            }
            *phase = Phase::AwaitFinishAck;
            send_packet(
                stream,
                &mchyper_proto::packets::FinishConfiguration,
                *threshold,
            )
        }
        Phase::AwaitFinishAck => {
            if frame.packet_id != AcknowledgeFinishConfiguration::ID {
                return false;
            }
            if AcknowledgeFinishConfiguration::decode(&frame.payload).is_err() {
                return false;
            }
            *phase = Phase::Play;
            let entity_id = {
                let Ok(mut guard) = state.lock() else {
                    return false;
                };
                let id = guard.next_entity_id;
                guard.next_entity_id += 1;
                guard.online_players += 1;
                id
            };
            let login = VanillaPlayLoginS2C {
                entity_id,
                is_hardcore: false,
                dimension_names: vec!["minecraft:overworld".to_owned()],
                max_players: settings.max_players,
                view_distance: 10,
                simulation_distance: 10,
                reduced_debug_info: false,
                enable_respawn_screen: true,
                do_limited_crafting: false,
                dimension_type_id: 0,
                dimension_name: "minecraft:overworld".to_owned(),
                hashed_seed: 0x05EE_D767,
                game_mode: 0,
                previous_game_mode: -1,
                is_debug: false,
                is_flat: false,
                has_death_location: false,
                portal_cooldown: 0,
                enforces_secure_chat: false,
            };
            let center = chunks.first();
            send_packet(stream, &login, *threshold)
                && send_packet(
                    stream,
                    &SetCenterChunk {
                        chunk_x: center.map_or(0, |c| c.chunk_x),
                        chunk_z: center.map_or(0, |c| c.chunk_z),
                    },
                    *threshold,
                )
                && chunks
                    .iter()
                    .all(|chunk| send_packet(stream, chunk, *threshold))
                && send_packet(
                    stream,
                    &SynchronizePlayerPosition {
                        x: 0.0,
                        y: 64.0,
                        z: 0.0,
                        yaw: 0.0,
                        pitch: 0.0,
                        flags: 0,
                        teleport_id: 1,
                    },
                    *threshold,
                )
        }
        Phase::Play => handle_play_frame(stream, state, frame, *threshold),
    }
}

fn handle_login_frame(
    stream: &mut TcpStream,
    settings: &SessionSettings,
    frame: &RawFrame,
    phase: &mut Phase,
    threshold: &mut Option<i32>,
) -> bool {
    if frame.packet_id == LoginStart::ID {
        let Ok(start) = LoginStart::decode(&frame.payload) else {
            return false;
        };
        // Negative configured threshold disables compression: no
        // SetCompression packet and plain framing throughout.
        if settings.compression_threshold >= 0 {
            if !send_packet(
                stream,
                &SetCompression {
                    threshold: settings.compression_threshold,
                },
                None,
            ) {
                return false;
            }
            *threshold = Some(settings.compression_threshold);
        }
        send_packet(
            stream,
            &LoginSuccess {
                uuid: start.uuid,
                username: start.name,
            },
            *threshold,
        )
    } else if frame.packet_id == LoginAcknowledged::ID {
        if LoginAcknowledged::decode(&frame.payload).is_err() {
            return false;
        }
        *phase = Phase::AwaitKnownPacks;
        send_packet(
            stream,
            &SelectKnownPacksS2C {
                packs: known_packs(),
            },
            *threshold,
        )
    } else {
        false
    }
}

fn handle_play_frame(
    stream: &mut TcpStream,
    state: &Arc<Mutex<VanillaState>>,
    frame: &RawFrame,
    threshold: Option<i32>,
) -> bool {
    match frame.packet_id {
        x if x == PlayerActionC2S::ID => {
            let Ok(action) = PlayerActionC2S::decode(&frame.payload) else {
                return false;
            };
            // Status 2 = finish destroy (block break -> air, state 0).
            // Other statuses are acknowledged without a block change.
            if action.status == 2 {
                apply_block_change(state, action.location, BREAK_BLOCK_STATE);
                if !send_packet(
                    stream,
                    &AcknowledgeBlockChangeS2C {
                        sequence: action.sequence,
                    },
                    threshold,
                ) {
                    return false;
                }
                send_packet(
                    stream,
                    &BlockUpdate {
                        pos: action.location,
                        block_state_id: BREAK_BLOCK_STATE,
                    },
                    threshold,
                )
            } else {
                send_packet(
                    stream,
                    &AcknowledgeBlockChangeS2C {
                        sequence: action.sequence,
                    },
                    threshold,
                )
            }
        }
        x if x == UseItemOnC2S::ID => {
            let Ok(place) = UseItemOnC2S::decode(&frame.payload) else {
                return false;
            };
            // Block place at the clicked location (stone, state 1).
            apply_block_change(state, place.location, PLACE_BLOCK_STATE);
            send_packet(
                stream,
                &AcknowledgeBlockChangeS2C {
                    sequence: place.sequence,
                },
                threshold,
            ) && send_packet(
                stream,
                &BlockUpdate {
                    pos: place.location,
                    block_state_id: PLACE_BLOCK_STATE,
                },
                threshold,
            )
        }
        x if x == ChatCommandC2S::ID => {
            let Ok(command) = ChatCommandC2S::decode(&frame.payload) else {
                return false;
            };
            if let Ok(mut guard) = state.lock() {
                guard.chat_commands += 1;
            }
            let reply = SystemChatMessageS2C::from_plain_text(
                &format!("command received: {}", command.command),
                false,
            );
            send_packet(stream, &reply, threshold)
        }
        _ => true,
    }
}

fn apply_block_change(state: &Arc<Mutex<VanillaState>>, pos: WireBlockPos, block_state: i32) {
    if let Ok(mut guard) = state.lock() {
        guard.blocks.insert(pos, block_state);
        guard.block_changes += 1;
    }
}
