//! Live pure-Rust Minecraft 1.21.1 TCP server.
//!
//! [`HyperServer`] binds a real `TcpListener` (including `127.0.0.1:0`
//! ephemeral ports for tests), speaks the `mchyper-proto` wire protocol
//! through Handshaking -> Status and Handshaking -> Login ->
//! Configuration -> Play, and keeps live server state behind
//! `Arc<Mutex<ServerState>>`: tick counter, the generational
//! `mchyper_core::EntityTable` with its chunk index, per-player
//! `mchyper_core::Inventory`s, and the `.mca` [`WorldStore`].

use std::collections::HashMap;
use std::fmt;
use std::io::{self, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mchyper_core::entity::{EntityId, EntityTable};
use mchyper_core::inventory::{Inventory, ItemId};
use mchyper_core::{BlockPos, ChunkPos, TickId};
use mchyper_proto::codec::{
    DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame, encode_frame,
    read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, ClientInformation,
    ConnectionState, FinishConfiguration, Handshake, KeepAliveClientbound, KeepAliveServerbound,
    LoginAcknowledged, LoginStart, LoginSuccess, Packet, PingRequest, PlayDisconnect, PlayLogin,
    PongResponse, ProtocolVersion, SetBlockAction, SetCenterChunk, SetCompression,
    SetPlayerPosition, StatusRequest, StatusResponse, SynchronizePlayerPosition,
};

use mchyper_jvmrt::host_abi::RuntimeContext;

use crate::layouts_1_21_1;
use crate::mod_runtime::{ModMethodTickStat, ModRuntime, ModRuntimeError, WorldStoreBridge};
use crate::tick_engine::{ModTickHook, TickEngine, TickMetrics};
use crate::world_store::{SaveReceipt, WorldStats, WorldStore, WorldStoreError};

/// Keep-alive id issued to every player right after PlayLogin.
pub const KEEP_ALIVE_ID: i64 = 0x5A5A_1234_9ABC_DEF0u64.cast_signed();

/// First wire entity id handed out by a fresh server.
pub const FIRST_WIRE_ENTITY_ID: i32 = 42;

/// Why starting or running the server failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerError {
    /// Socket or filesystem I/O failed.
    Io(String),
    /// The world store failed.
    World(String),
    /// Loading or attaching native mods failed.
    Mod(String),
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(f, "server I/O error: {message}"),
            Self::World(message) => write!(f, "server world error: {message}"),
            Self::Mod(message) => write!(f, "server mod error: {message}"),
        }
    }
}

impl std::error::Error for ServerError {}

impl From<io::Error> for ServerError {
    fn from(err: io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<WorldStoreError> for ServerError {
    fn from(err: WorldStoreError) -> Self {
        Self::World(err.to_string())
    }
}

impl From<ModRuntimeError> for ServerError {
    fn from(err: ModRuntimeError) -> Self {
        Self::Mod(err.to_string())
    }
}

/// Server configuration. `bind_addr` may be `127.0.0.1:0` for an
/// ephemeral test port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    /// Address to bind, e.g. `127.0.0.1:25565`.
    pub bind_addr: String,
    /// World directory to open; `None` uses a per-process temp directory.
    pub world_dir: Option<PathBuf>,
    /// Server-list MOTD shown in the status JSON.
    pub motd: String,
    /// Advertised (and enforced at status) player capacity.
    pub max_players: i32,
    /// View distance in chunks, sent in PlayLogin.
    pub view_distance: i32,
    /// Live mod path (`.jar`/`.class`/`.java` file or directory);
    /// `None` runs vanilla-only, preserving existing callers.
    pub mods_dir: Option<PathBuf>,
    /// Server Map `map.jsonl` path for F1 corpus binding.
    pub server_map: Option<PathBuf>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:25565".to_string(),
            world_dir: None,
            motd: "MC Hyper pure-Rust zero-JVM Minecraft 1.21.1".to_string(),
            max_players: 20,
            view_distance: 10,
            mods_dir: None,
            server_map: None,
        }
    }
}

/// Threshold-compression chunk-streaming options for a joining client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamConfig {
    /// zlib threshold sent in `SetCompression` (login 0x03).
    pub compression_threshold: i32,
    /// Chunk radius streamed around the spawn chunk after PlayLogin.
    pub chunk_radius: i32,
}

/// A snapshot of one connected player's server-side state.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSnapshot {
    /// Player username.
    pub username: String,
    /// Player UUID.
    pub uuid: [u8; 16],
    /// Generational entity handle in the entity table.
    pub entity_id: EntityId,
    /// Wire entity id sent in PlayLogin.
    pub wire_entity_id: i32,
    /// World position `(x, y, z)`.
    pub position: [f64; 3],
    /// Chunk column containing the player (kept in sync by the table).
    pub chunk: ChunkPos,
    /// Whether the player last reported being on the ground.
    pub on_ground: bool,
    /// Whether the player has answered the issued keep-alive.
    pub keep_alive_acked: bool,
    /// Most recent keep-alive id answered (0 if none yet).
    pub last_keep_alive_id: i64,
    /// Slots in the player's inventory.
    pub inventory_slots: usize,
    /// Total items across the player's inventory.
    pub inventory_items: u64,
}

/// A snapshot of the whole server state.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerSnapshot {
    /// Current tick.
    pub(crate) tick: TickId,
    /// Connected players, sorted by username.
    pub players: Vec<PlayerSnapshot>,
    /// Live entities in the entity table.
    pub live_entities: usize,
    /// `BlockUpdate` deliveries successfully broadcast to connected
    /// Play peers (one per recipient client per block change).
    pub total_broadcasts_sent: u64,
    /// World region/chunk/overlay counts.
    pub world: WorldStats,
}

#[derive(Debug, Clone)]
pub(crate) struct PlayerRecord {
    uuid: [u8; 16],
    entity_id: EntityId,
    wire_entity_id: i32,
    position: [f64; 3],
    on_ground: bool,
    keep_alive_acked: bool,
    last_keep_alive_id: i64,
}

/// Broadcast writer for one connected Play client: a cloned socket
/// behind a per-connection mutex, so any connection thread can push a
/// framed `BlockUpdate` to this client (with this client's own
/// compression threshold) without interleaving bytes on the wire.
#[derive(Debug)]
pub(crate) struct BroadcastPeer {
    writer: Arc<Mutex<TcpStream>>,
    compression_threshold: Option<i32>,
}

/// Shared mutable server state behind `Arc<Mutex<..>>`.
#[derive(Debug)]
pub struct ServerState {
    /// Monotonic tick counter, advanced on Play packets and serve loops.
    pub(crate) tick: TickId,
    /// Generational entity table with chunk index.
    pub(crate) entities: EntityTable,
    /// Per-player inventories keyed by username.
    pub(crate) inventories: HashMap<String, Inventory>,
    /// Connected players keyed by username.
    pub(crate) players: HashMap<String, PlayerRecord>,
    /// Next wire entity id to hand out.
    pub(crate) next_wire_entity_id: i32,
    /// The `.mca` world store.
    pub(crate) world: WorldStore,
    /// Deterministic tick engine with registered mod hooks.
    pub(crate) tick_engine: TickEngine,
    /// Counters recorded by the attached native mod tick hook.
    pub(crate) mod_tick_stats: Option<Arc<Mutex<Vec<ModMethodTickStat>>>>,
    /// Live Play broadcast peers keyed by wire entity id; registered
    /// right after the PlayLogin burst and removed on disconnect.
    pub(crate) broadcast_peers: HashMap<i32, BroadcastPeer>,
    /// Successful per-recipient `BlockUpdate` broadcast deliveries.
    pub(crate) total_broadcasts_sent: u64,
}

impl ServerState {
    fn snapshot(&self) -> ServerSnapshot {
        let mut players: Vec<PlayerSnapshot> = Vec::new();
        for (username, record) in &self.players {
            let chunk = self
                .entities
                .get(record.entity_id)
                .map_or_else(|| record_chunk(record.position), |entity| entity.chunk);
            let inventory = self.inventories.get(username);
            players.push(PlayerSnapshot {
                username: username.clone(),
                uuid: record.uuid,
                entity_id: record.entity_id,
                wire_entity_id: record.wire_entity_id,
                position: record.position,
                chunk,
                on_ground: record.on_ground,
                keep_alive_acked: record.keep_alive_acked,
                last_keep_alive_id: record.last_keep_alive_id,
                inventory_slots: inventory.map_or(0, Inventory::slot_count),
                inventory_items: inventory.map_or(0, |inv| inv.item_totals().values().sum()),
            });
        }
        players.sort_by(|a, b| a.username.cmp(&b.username));
        ServerSnapshot {
            tick: self.tick,
            players,
            live_entities: self.entities.live_count(),
            total_broadcasts_sent: self.total_broadcasts_sent,
            world: self.world.stats(),
        }
    }
}

fn record_chunk(position: [f64; 3]) -> ChunkPos {
    BlockPos::new(
        position[0].floor() as i32,
        position[1].floor() as i32,
        position[2].floor() as i32,
    )
    .chunk()
}

fn player_entity_kind() -> u16 {
    layouts_1_21_1::ENTITY_REGISTRY
        .iter()
        .find(|&&(_, name)| name == "minecraft:player")
        .map_or(0, |(id, _)| id.cast_unsigned() as u16)
}

fn stone_item_id() -> u32 {
    layouts_1_21_1::ITEM_REGISTRY
        .iter()
        .find(|&&(_, name)| name == "minecraft:stone")
        .map_or(0, |(id, _)| id.cast_unsigned())
}

fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn status_json(config: &ServerConfig, online: usize) -> String {
    format!(
        "{{\"version\":{{\"name\":\"1.21.1\",\"protocol\":{},\"block_states\":{}}},\
         \"players\":{{\"max\":{},\"online\":{}}},\
         \"description\":{{\"text\":\"{}\"}}}}",
        ProtocolVersion::V1_21_1.get(),
        layouts_1_21_1::BLOCK_STATE_COUNT,
        config.max_players,
        online,
        escape_json(&config.motd),
    )
}

fn send_packet<P: Packet>(stream: &mut TcpStream, packet: &P) -> bool {
    send_packet_with(stream, packet, None)
}

/// Sends `packet` plain, or threshold-compressed when `threshold` is set.
fn send_packet_with<P: Packet>(stream: &mut TcpStream, packet: &P, threshold: Option<i32>) -> bool {
    let frame = match threshold {
        Some(thr) => match encode_compressed_frame(P::ID, &packet.encode(), thr) {
            Ok(frame) => frame,
            Err(_) => return false,
        },
        None => encode_frame(P::ID, &packet.encode()),
    };
    stream.write_all(&frame).is_ok() && stream.flush().is_ok()
}

/// Per-connection context for the Play phase, cleaned up on disconnect.
struct Session {
    username: String,
    uuid: [u8; 16],
    entity_id: Option<EntityId>,
    /// Wire entity id once PlayLogin has been assigned.
    wire_entity_id: Option<i32>,
    /// Active compression threshold once SetCompression has been sent.
    compression_threshold: Option<i32>,
}

fn despawn_session(shared: &Arc<Mutex<ServerState>>, session: &Session) {
    if session.username.is_empty() {
        return;
    }
    if let Ok(mut state) = shared.lock() {
        if let Some(entity_id) = session.entity_id {
            state.entities.despawn(entity_id);
        }
        if let Some(wire_entity_id) = session.wire_entity_id {
            state.broadcast_peers.remove(&wire_entity_id);
        }
        state.players.remove(&session.username);
        state.inventories.remove(&session.username);
    }
}

/// Pushes `update` to every currently registered Play peer (originator
/// included) using each peer's own framing, skipping dead peers
/// without failing. Returns the number of successful deliveries.
///
/// Race fix: `total_broadcasts_sent` is incremented by the peer
/// count under the state lock *before* any bytes are flushed to a
/// socket (same lock acquisition that snapshots the peers). A client
/// that has already received its `BlockUpdate` over TCP can therefore
/// never observe a stale lower `broadcast_count()`. Failed writes
/// (dead peers nobody received from) are subtracted back afterwards.
fn broadcast_block_update(shared: &Arc<Mutex<ServerState>>, update: &BlockUpdate) -> u64 {
    let peers: Vec<(Arc<Mutex<TcpStream>>, Option<i32>)> = match shared.lock() {
        Ok(mut state) => {
            let peers: Vec<(Arc<Mutex<TcpStream>>, Option<i32>)> = state
                .broadcast_peers
                .values()
                .map(|peer| (Arc::clone(&peer.writer), peer.compression_threshold))
                .collect();
            state.total_broadcasts_sent += peers.len() as u64;
            peers
        }
        Err(_) => return 0,
    };
    let attempted = peers.len() as u64;
    let mut delivered: u64 = 0;
    for (writer, threshold) in peers {
        let sent = writer
            .lock()
            .is_ok_and(|mut stream| send_packet_with(&mut stream, update, threshold));
        if sent {
            delivered += 1;
        }
    }
    if delivered < attempted && let Ok(mut state) = shared.lock() {
        state.total_broadcasts_sent -= attempted - delivered;
    }
    delivered
}

fn handle_connection(
    mut stream: TcpStream,
    shared: Arc<Mutex<ServerState>>,
    config: Arc<ServerConfig>,
    stream_cfg: Option<StreamConfig>,
) {
    let configured = stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .is_ok()
        && stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .is_ok()
        && stream.set_nodelay(true).is_ok();
    if !configured {
        return;
    }
    let mut state = ConnectionState::Handshaking;
    let mut session = Session {
        username: String::new(),
        uuid: [0; 16],
        entity_id: None,
        wire_entity_id: None,
        compression_threshold: None,
    };
    // Clean EOF and read timeouts close the connection; any spawned
    // entity is despawned below either way. Once SetCompression has
    // been sent the reader switches to threshold-compressed framing.
    loop {
        let frame = match session.compression_threshold {
            Some(thr) => {
                read_compressed_frame_from(&mut stream, thr, DEFAULT_MAX_PACKET_BYTES)
            }
            None => read_frame_from(&mut stream, DEFAULT_MAX_PACKET_BYTES),
        };
        let Ok(frame) = frame else { break };
        let accepted = handle_frame(
            &mut stream,
            &shared,
            &config,
            stream_cfg,
            &frame,
            &mut state,
            &mut session,
        );
        if !accepted {
            break;
        }
    }
    despawn_session(&shared, &session);
    if stream.shutdown(Shutdown::Both).is_err() {
        // Socket will fully close on drop; nothing else to clean up.
    }
}

fn handle_frame(
    stream: &mut TcpStream,
    shared: &Arc<Mutex<ServerState>>,
    config: &ServerConfig,
    stream_cfg: Option<StreamConfig>,
    frame: &RawFrame,
    state: &mut ConnectionState,
    session: &mut Session,
) -> bool {
    match *state {
        ConnectionState::Handshaking => {
            if frame.packet_id != Handshake::ID {
                return false;
            }
            let Ok(handshake) = Handshake::decode(&frame.payload) else {
                return false;
            };
            match handshake.next_state {
                1 => *state = ConnectionState::Status,
                2 => *state = ConnectionState::Login,
                _ => return false,
            }
            true
        }
        ConnectionState::Status => match frame.packet_id {
            x if x == StatusRequest::ID => {
                if StatusRequest::decode(&frame.payload).is_err() {
                    return false;
                }
                let online = shared.lock().map_or(0, |s| s.players.len());
                send_packet(
                    stream,
                    &StatusResponse {
                        json: status_json(config, online),
                    },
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
                )
            }
            _ => false,
        },
        ConnectionState::Login => match frame.packet_id {
            x if x == LoginStart::ID => {
                let Ok(start) = LoginStart::decode(&frame.payload) else {
                    return false;
                };
                session.username.clone_from(&start.name);
                session.uuid = start.uuid;
                if let Ok(mut shared_state) = shared.lock() {
                    let mut inventory = Inventory::new(36);
                    let stone = stone_item_id();
                    if stone > 0 {
                        inventory.insert(ItemId(stone), 1, 64);
                    }
                    shared_state
                        .inventories
                        .insert(start.name.clone(), inventory);
                }
                if let Some(cfg) = stream_cfg {
                    // SetCompression goes out plain; every packet after
                    // it (incl. LoginSuccess) uses compressed framing.
                    if !send_packet(
                        stream,
                        &SetCompression {
                            threshold: cfg.compression_threshold,
                        },
                    ) {
                        return false;
                    }
                    session.compression_threshold = Some(cfg.compression_threshold);
                }
                send_packet_with(
                    stream,
                    &LoginSuccess {
                        uuid: start.uuid,
                        username: start.name,
                    },
                    session.compression_threshold,
                )
            }
            x if x == LoginAcknowledged::ID => {
                if LoginAcknowledged::decode(&frame.payload).is_err() {
                    return false;
                }
                *state = ConnectionState::Configuration;
                true
            }
            _ => false,
        },
        ConnectionState::Configuration => match frame.packet_id {
            x if x == ClientInformation::ID => {
                if ClientInformation::decode(&frame.payload).is_err() {
                    return false;
                }
                send_packet_with(
                    stream,
                    &FinishConfiguration,
                    session.compression_threshold,
                )
            }
            x if x == AcknowledgeFinishConfiguration::ID => {
                if AcknowledgeFinishConfiguration::decode(&frame.payload).is_err() {
                    return false;
                }
                // Dedicated broadcast writer clone for this client;
                // registered as a peer only after the welcome burst
                // below has been sent on this connection's own thread.
                let Ok(writer_stream) = stream.try_clone() else {
                    return false;
                };
                let broadcast_writer = Arc::new(Mutex::new(writer_stream));
                let (entity_id, wire_id) = {
                    let Ok(mut shared_state) = shared.lock() else {
                        return false;
                    };
                    let Ok(entity_id) = shared_state.entities.spawn(
                        player_entity_kind(),
                        [0.0, 64.0, 0.0],
                        [0.0; 3],
                    ) else {
                        return false;
                    };
                    let wire_id = shared_state.next_wire_entity_id;
                    shared_state.next_wire_entity_id += 1;
                    shared_state.players.insert(
                        session.username.clone(),
                        PlayerRecord {
                            uuid: session.uuid,
                            entity_id,
                            wire_entity_id: wire_id,
                            position: [0.0, 64.0, 0.0],
                            on_ground: false,
                            keep_alive_acked: false,
                            last_keep_alive_id: 0,
                        },
                    );
                    (entity_id, wire_id)
                };
                session.entity_id = Some(entity_id);
                session.wire_entity_id = Some(wire_id);
                *state = ConnectionState::Play;
                // Streaming burst: real decoded `.mca` chunks within
                // the configured radius of the spawn (or first loaded)
                // chunk, collected under the state lock before sending.
                let streaming_burst: Option<(ChunkPos, Vec<ChunkDataPacket>)> =
                    stream_cfg.map(|cfg| {
                        let Ok(state_guard) = shared.lock() else {
                            return (ChunkPos::new(0, 0), Vec::new());
                        };
                        let positions = state_guard.world.loaded_chunk_positions();
                        let center = if positions.contains(&ChunkPos::new(0, 0)) {
                            ChunkPos::new(0, 0)
                        } else {
                            positions.first().copied().unwrap_or_else(|| ChunkPos::new(0, 0))
                        };
                        let mut packets = Vec::new();
                        for dz in -cfg.chunk_radius..=cfg.chunk_radius {
                            for dx in -cfg.chunk_radius..=cfg.chunk_radius {
                                let pos = ChunkPos::new(center.x + dx, center.z + dz);
                                if let Some(packet) = state_guard.world.encode_chunk_packet(pos) {
                                    packets.push(packet);
                                }
                            }
                        }
                        (center, packets)
                    });
                let thr = session.compression_threshold;
                let mut ok = send_packet_with(
                    stream,
                    &PlayLogin {
                        entity_id: wire_id,
                        hardcore: false,
                        dimension_name: "minecraft:overworld".to_owned(),
                        max_players: config.max_players,
                        view_distance: config.view_distance,
                        simulation_distance: config.view_distance,
                    },
                    thr,
                );
                if ok && let Some((center, packets)) = &streaming_burst {
                    ok = send_packet_with(
                        stream,
                        &SetCenterChunk {
                            chunk_x: center.x,
                            chunk_z: center.z,
                        },
                        thr,
                    );
                    for packet in packets {
                        if !send_packet_with(stream, packet, thr) {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        ok = send_packet_with(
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
                            thr,
                        );
                    }
                }
                let welcome_sent = ok
                    && send_packet_with(
                        stream,
                        &KeepAliveClientbound { id: KEEP_ALIVE_ID },
                        thr,
                    );
                if welcome_sent && let Ok(mut shared_state) = shared.lock() {
                    shared_state.broadcast_peers.insert(
                        wire_id,
                        BroadcastPeer {
                            writer: Arc::clone(&broadcast_writer),
                            compression_threshold: session.compression_threshold,
                        },
                    );
                }
                welcome_sent
            }
            _ => false,
        },
        ConnectionState::Play => handle_play_frame(stream, shared, frame, session),
    }
}

fn handle_play_frame(
    stream: &mut TcpStream,
    shared: &Arc<Mutex<ServerState>>,
    frame: &RawFrame,
    session: &mut Session,
) -> bool {
    if frame.packet_id == PlayDisconnect::ID {
        // A client sending the disconnect packet leaves cleanly; the
        // outer loop despawns its entity.
        match PlayDisconnect::decode(&frame.payload) {
            Ok(disconnect) => {
                eprintln!("{} disconnected: {}", session.username, disconnect.reason);
            }
            Err(error) => {
                eprintln!("malformed disconnect packet: {error:?}");
            }
        }
        return false;
    }
    match frame.packet_id {
        x if x == KeepAliveServerbound::ID => {
            let Ok(reply) = KeepAliveServerbound::decode(&frame.payload) else {
                return false;
            };
            if reply.id != KEEP_ALIVE_ID {
                return false;
            }
            if let Ok(mut shared_state) = shared.lock() {
                shared_state.tick = shared_state.tick.next();
                if let Some(record) = shared_state.players.get_mut(&session.username) {
                    record.keep_alive_acked = true;
                    record.last_keep_alive_id = reply.id;
                }
            }
            true
        }
        x if x == SetPlayerPosition::ID => {
            let Ok(movement) = SetPlayerPosition::decode(&frame.payload) else {
                return false;
            };
            let Some(entity_id) = session.entity_id else {
                return false;
            };
            let Ok(mut shared_state) = shared.lock() else {
                return false;
            };
            if shared_state
                .entities
                .set_motion(entity_id, [movement.x, movement.y, movement.z], [0.0; 3])
                .is_err()
            {
                return false;
            }
            shared_state.tick = shared_state.tick.next();
            if let Some(record) = shared_state.players.get_mut(&session.username) {
                record.position = [movement.x, movement.y, movement.z];
                record.on_ground = movement.on_ground;
            }
            true
        }
        x if x == SetBlockAction::ID => {
            let Ok(action) = SetBlockAction::decode(&frame.payload) else {
                return false;
            };
            let core_pos = BlockPos::new(action.pos.x, action.pos.y, action.pos.z);
            if let Ok(mut shared_state) = shared.lock() {
                shared_state.tick = shared_state.tick.next();
                shared_state
                    .world
                    .set_block(core_pos, action.block_state_id);
            }
            let update = BlockUpdate {
                pos: action.pos,
                block_state_id: action.block_state_id,
            };
            // Live broadcast to EVERY connected Play client (originator
            // included), each with its own compression framing.
            if broadcast_block_update(shared, &update) == 0 {
                // No registered peer took delivery (e.g. registry not
                // yet populated): fall back to the direct echo.
                send_packet_with(stream, &update, session.compression_threshold);
            }
            true
        }
        _ => false,
    }
}

/// A running pure-Rust Minecraft server. Dropping it (or calling
/// [`HyperServer::shutdown`]) stops the accept loop.
pub struct HyperServer {
    addr: SocketAddr,
    config: Arc<ServerConfig>,
    stream_cfg: Option<StreamConfig>,
    state: Arc<Mutex<ServerState>>,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
}

impl HyperServer {
    /// Binds `config.bind_addr`, opens the world, and starts accepting
    /// connections on a background thread (uncompressed login/play).
    pub fn start(config: ServerConfig) -> Result<Self, ServerError> {
        Self::start_inner(config, None)
    }

    /// Like [`Self::start`], but joining clients get threshold
    /// compression plus real decoded `.mca` chunk streaming after
    /// PlayLogin (SetCenterChunk, ChunkData, SynchronizePlayerPosition).
    pub fn start_with_streaming(
        config: ServerConfig,
        stream: StreamConfig,
    ) -> Result<Self, ServerError> {
        Self::start_inner(config, Some(stream))
    }

    fn start_inner(
        config: ServerConfig,
        stream_cfg: Option<StreamConfig>,
    ) -> Result<Self, ServerError> {
        let listener = TcpListener::bind(&config.bind_addr)?;
        let addr = listener.local_addr()?;
        let world_dir = config.world_dir.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!("mchyper-server-{}", std::process::id()))
        });
        let world = WorldStore::open(&world_dir)?;
        let mods_path = config.mods_dir.clone();
        let map_path = config.server_map.clone();
        let state = Arc::new(Mutex::new(ServerState {
            tick: TickId::ZERO,
            entities: EntityTable::new(),
            inventories: HashMap::new(),
            players: HashMap::new(),
            next_wire_entity_id: FIRST_WIRE_ENTITY_ID,
            world,
            tick_engine: TickEngine::default(),
            mod_tick_stats: None,
            broadcast_peers: HashMap::new(),
            total_broadcasts_sent: 0,
        }));
        let config = Arc::new(config);
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_config = Arc::clone(&config);
        let thread_stream = stream_cfg;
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
                let conn_config = Arc::clone(&thread_config);
                std::thread::spawn(move || {
                    handle_connection(stream, conn_state, conn_config, thread_stream)
                });
            }
        });
        let mut server = Self {
            addr,
            config,
            stream_cfg,
            state,
            shutdown,
            accept_thread: Some(accept_thread),
        };
        if let Some(mods_dir) = mods_path {
            let runtime = ModRuntime::load_from_path(&mods_dir, map_path.as_deref())?;
            let summary = *runtime.summary();
            eprintln!(
                "mods loaded: mods={} methods={} f1={} native_bytes={} skipped={} map_rows={} map_enabled={}",
                summary.mods_loaded,
                summary.methods_compiled,
                summary.methods_f1_optimized,
                summary.total_native_bytes,
                runtime.skipped_methods(),
                summary.server_map_rows,
                summary.server_map_enabled,
            );
            let tick_method = runtime
                .methods()
                .first()
                .map(|method| method.method_name.clone())
                .ok_or_else(|| ServerError::Mod("no compilable mod methods".to_string()))?;
            server
                .attach_mod_runtime(runtime, &tick_method, 0)
                .map_err(ServerError::Mod)?;
        }
        Ok(server)
    }

    /// Starts a server with live native mods loaded from `mods_path`
    /// (with an optional Server Map corpus at `map_path`), ticking the
    /// first compiled method on every tick step.
    pub fn start_with_mods(
        config: ServerConfig,
        mods_path: &Path,
        map_path: Option<&Path>,
    ) -> Result<Self, ServerError> {
        let mut config = config;
        config.mods_dir = Some(mods_path.to_path_buf());
        config.server_map = map_path.map(Path::to_path_buf);
        Self::start(config)
    }

    /// The bound address (ephemeral port resolved when bound to `:0`).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The configuration this server was started with.
    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    /// The streaming options this server was started with, if any.
    pub fn stream_config(&self) -> Option<StreamConfig> {
        self.stream_cfg
    }

    /// Snapshot of tick, players, entities, and world counts.
    pub fn state_snapshot(&self) -> ServerSnapshot {
        self.state.lock().map_or_else(
            |_| ServerSnapshot {
                tick: TickId::ZERO,
                players: Vec::new(),
                live_entities: 0,
                total_broadcasts_sent: 0,
                world: WorldStats::default(),
            },
            |state| state.snapshot(),
        )
    }

    /// Snapshot of one player by username, if connected.
    pub fn player_snapshot(&self, username: &str) -> Option<PlayerSnapshot> {
        self.state_snapshot()
            .players
            .into_iter()
            .find(|player| player.username == username)
    }

    /// Verifies entity-table and inventory invariants.
    pub fn check_invariants(&self) -> Result<(), String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        state.entities.check_invariants()?;
        for inventory in state.inventories.values() {
            inventory.check_invariants()?;
        }
        Ok(())
    }

    /// Advances the tick counter by one.
    pub fn tick_once(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.tick = state.tick.next();
        }
    }

    /// Current tick.
    pub fn tick(&self) -> TickId {
        self.state_snapshot().tick
    }

    /// Successful per-recipient `BlockUpdate` broadcast deliveries to
    /// connected Play peers since startup.
    pub fn broadcast_count(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.total_broadcasts_sent)
    }

    /// Registers a pure-Rust / AOT mod tick hook, run in registration
    /// order on every deterministic tick step.
    pub fn register_tick_hook(
        &self,
        name: impl Into<String>,
        hook: ModTickHook,
    ) -> Result<(), String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        state.tick_engine.register_hook(name, hook);
        Ok(())
    }

    /// Attaches a live native [`ModRuntime`]: on every tick step, each
    /// compiled method named `tick_method` (one per mod origin) runs
    /// against a fresh host `RuntimeContext` bridged to this server's
    /// [`WorldStore`], and its result/counters are recorded.
    pub fn attach_mod_runtime(
        &mut self,
        runtime: ModRuntime,
        tick_method: &str,
        arg0: i32,
    ) -> Result<(), String> {
        // `CompiledNativeFn` owns a Cranelift JIT module that is `Send`
        // but not `Sync`; the tick hook therefore owns the runtime
        // behind a mutex (native calls never re-enter the runtime).
        let runtime = Arc::new(Mutex::new(runtime));
        let stats: Arc<Mutex<Vec<ModMethodTickStat>>> = Arc::new(Mutex::new(Vec::new()));
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "state lock poisoned".to_string())?;
            state.mod_tick_stats = Some(Arc::clone(&stats));
        }
        let hook_runtime = Arc::clone(&runtime);
        let hook_stats = Arc::clone(&stats);
        let hook_method = tick_method.to_string();
        self.register_tick_hook(
            format!("mod:{tick_method}"),
            Box::new(move |tick_ctx| {
                let tick = tick_ctx.tick.get();
                let runtime_guard = hook_runtime
                    .lock()
                    .map_err(|_| "mod runtime lock poisoned".to_string())?;
                for method in runtime_guard
                    .methods()
                    .iter()
                    .filter(|method| method.method_name == hook_method)
                {
                    let mut runtime_ctx = RuntimeContext::with_world(WorldStoreBridge::new(
                        tick_ctx.world as *mut WorldStore,
                        tick,
                    ));
                    let result = runtime_guard
                        .call_method_1_compiled(method, &mut runtime_ctx, arg0)
                        .map_err(|error| error.to_string())?;
                    if let Ok(mut entries) = hook_stats.lock() {
                        let entry = entries.iter_mut().find(|entry| {
                            entry.mod_id == method.mod_id
                                && entry.class_name == method.class_name
                                && entry.method_name == method.method_name
                        });
                        match entry {
                            Some(entry) => {
                                entry.invocations += 1;
                                entry.last_result = result;
                                entry.indexed_contains_calls +=
                                    runtime_ctx.indexed_contains_calls;
                                entry.linear_contains_calls +=
                                    runtime_ctx.linear_contains_calls;
                            }
                            None => entries.push(ModMethodTickStat {
                                mod_id: method.mod_id.clone(),
                                class_name: method.class_name.clone(),
                                method_name: method.method_name.clone(),
                                source_kind: method.source_kind,
                                invocations: 1,
                                last_result: result,
                                indexed_contains_calls: runtime_ctx.indexed_contains_calls,
                                linear_contains_calls: runtime_ctx.linear_contains_calls,
                            }),
                        }
                    }
                    tick_ctx.emitted_packets.push(format!(
                        "mod_tick:{}:{}={result}",
                        method.mod_id, method.method_name
                    ));
                }
                Ok(())
            }),
        )
    }

    /// Counters recorded by the attached native mod tick hook, in
    /// first-invocation order (empty when no runtime is attached).
    pub fn mod_tick_stats(&self) -> Vec<ModMethodTickStat> {
        let Ok(state) = self.state.lock() else {
            return Vec::new();
        };
        let Some(stats) = &state.mod_tick_stats else {
            return Vec::new();
        };
        stats.lock().map_or_else(|_| Vec::new(), |entries| entries.clone())
    }

    /// Steps the deterministic tick engine `n` times (entity velocity
    /// integration, then mod hooks) and returns percentile metrics.
    pub fn step_ticks(&self, n: u64) -> Result<TickMetrics, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        let ServerState {
            tick_engine,
            world,
            entities,
            tick: state_tick,
            ..
        } = &mut *state;
        let metrics = tick_engine.step_n(n, world, entities)?;
        *state_tick = tick_engine.tick();
        Ok(metrics)
    }

    /// Percentile metrics over ticks stepped through the tick engine.
    pub fn tick_metrics(&self) -> TickMetrics {
        self.state.lock().map_or_else(
            |_| TickMetrics::default(),
            |state| state.tick_engine.metrics(),
        )
    }

    /// Re-seeds the tick engine RNG (deterministic parity runs).
    pub fn set_tick_seed(&self, seed: u64) -> Result<(), String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        state.tick_engine.reseed(seed);
        Ok(())
    }

    /// Exports the recorded deterministic trace as `mchyper-trace-v1`
    /// JSON compatible with `bun tools/parity-diff.ts`.
    pub fn export_parity_trace_json(&self) -> String {
        self.state.lock().map_or_else(
            |_| TickEngine::default().export_parity_trace_json(),
            |state| state.tick_engine.export_parity_trace_json(),
        )
    }

    /// Spawns a live entity in the entity table (chunk-indexed).
    pub fn spawn_entity(
        &self,
        kind: u16,
        pos: [f64; 3],
        vel: [f64; 3],
    ) -> Result<EntityId, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        state
            .entities
            .spawn(kind, pos, vel)
            .map_err(|err| format!("spawn failed: {err:?}"))
    }

    /// Snapshot of one live entity record, if it resolves.
    pub fn entity_snapshot(&self, id: EntityId) -> Option<mchyper_core::entity::EntityRecord> {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.entities.get(id).copied())
    }

    /// The block state recorded in the world overlay at `pos`.
    pub fn get_block(&self, pos: BlockPos) -> Option<i32> {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.world.get_block(pos))
    }

    /// Flushes the world to disk and returns the save receipt.
    pub fn save_world(&self) -> Result<SaveReceipt, ServerError> {
        let state = self
            .state
            .lock()
            .map_err(|_| ServerError::Io("state lock poisoned".to_string()))?;
        Ok(state.world.save()?)
    }

    /// Stops accepting connections and joins the accept thread.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Ok(wake) = TcpStream::connect(self.addr) {
            drop(wake);
        }
        if let Some(thread) = self.accept_thread.take()
            && thread.join().is_err()
        {
            eprintln!("hyper server accept thread panicked during shutdown");
        }
    }
}

impl Drop for HyperServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Runs a server in the foreground: prints the bind address, ticks every
/// 50 ms, and (after `max_ticks` when given, otherwise forever) saves the
/// world and shuts down cleanly.
pub fn serve(config: ServerConfig, max_ticks: Option<u64>) -> Result<(), ServerError> {
    let server = HyperServer::start(config)?;
    println!(
        "mchyper-server listening on {} (pure Rust, zero JVM)",
        server.addr()
    );
    let mut ticks: u64 = 0;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        // Stepping the tick engine (not just the counter) runs any
        // attached native mod hooks against the live world each tick.
        if let Err(error) = server.step_ticks(1) {
            eprintln!("mchyper-server tick failed: {error}");
        }
        ticks += 1;
        if let Some(limit) = max_ticks
            && ticks >= limit
        {
            break;
        }
    }
    let receipt = server.save_world()?;
    println!(
        "world saved: regions={} chunks={} overrides={} bytes={}",
        receipt.regions, receipt.chunks, receipt.overrides, receipt.bytes
    );
    server.shutdown();
    Ok(())
}
