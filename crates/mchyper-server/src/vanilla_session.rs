//! Exact Vanilla Minecraft 1.21.1 (protocol 767) client session server.
//!
//! [`VanillaSessionServer`] binds `127.0.0.1:0` and speaks the real
//! 1.21.1 wire flow over TCP using `mchyper_proto::vanilla_1_21_1`
//! packets on top of the threshold-compressed framing from
//! `mchyper_proto::codec`:
//!
//! Handshaking -> LoginStart -> `SetCompression(256)` -> LoginSuccess
//! -> LoginAcknowledged -> Configuration (`SelectKnownPacks`, all 11
//! `full_vanilla_1_21_1_registries()`, `UpdateTags`,
//! `FinishConfiguration`; a modded client may additionally send a
//! Configuration `CustomPayloadC2S` (`0x02`) advertising plugin
//! channels at any point in this phase — advertised channels are
//! recorded in `negotiated_channels()` and answered with a
//! clientbound `CustomPayloadS2C` (`0x01`)) -> Play (`VanillaPlayLoginS2C`,
//! `SetDefaultSpawnPositionS2C`, `SetHeldItemS2C`, `GameEventS2C(13)`,
//! `SetCenterChunk`, `ChunkBatchStartS2C`, real `.mca`-decoded
//! compressed `ChunkDataPacket`s, `ChunkBatchFinishedS2C`,
//! `SynchronizePlayerPosition`, `PlayKeepAliveS2C`), then gameplay:
//! `PlayerActionC2S` block break (state 0), `UseItemOnC2S` block
//! place (state 1), each answered with `AcknowledgeBlockChangeS2C`
//! and `BlockUpdate`, and `ChatCommandC2S` answered with a
//! `SystemChatMessageS2C` (built-in `/tps`, `/mc-hyper`, `/plugins`
//! plus any `plugin_commands` from loaded plugins). The historical
//! `start()` / `start_with_world()` entry points keep the legacy
//! 5-registry burst (`desktop_join = false`) for embedded clients;
//! the configurable and drop-in paths use the complete sequence an
//! unmodified desktop client requires to leave "Loading terrain...".

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mchyper_core::BlockPos;
use mchyper_mmt::content_registry::{PackContentRegistry, RecipeIndex};
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::modded_sync::{
    ClickContainerC2S, CloseContainerC2S, ModdedRegistrySnapshot, ModdedRegistrySyncPayload,
    RegistryIdEntry, SyncLoader, UpdateRecipesS2C, WireRecipe,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, Handshake, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, PingRequest, PongResponse, SetCenterChunk, SetCompression,
    StatusRequest, StatusResponse, SynchronizePlayerPosition,
};
use mchyper_proto::plugin_channel::{
    CustomPayloadPacket, decode_register_channels, encode_register_channels,
};
use mchyper_proto::vanilla_1_21_1::{
    AcknowledgeBlockChangeS2C, ChatCommandC2S, ChunkBatchFinishedS2C, ChunkBatchReceivedC2S,
    ChunkBatchStartS2C, ConfirmTeleportationC2S, GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS,
    GameEventS2C, KnownPack, PROTOCOL_1_21_1, PlayKeepAliveC2S, PlayKeepAliveS2C, PlayerActionC2S,
    RegistryDataS2C, SelectKnownPacksC2S, SelectKnownPacksS2C, SetDefaultSpawnPositionS2C,
    SetHeldItemS2C, SystemChatMessageS2C, TagEntry, UpdateTagsS2C, UseItemOnC2S,
    VanillaPlayLoginS2C, full_vanilla_1_21_1_registries, minimal_vanilla_1_21_1_registries,
};

use mchyper_world::chunk::ChunkColumn;
use mchyper_world::chunk_save::{
    BlockMutation, ChunkSaveError, FlushReceipt, flush_mutations_cow,
};
use mchyper_world::level_dat::{LevelDat, load_spawn_chunk_window};
use mchyper_world::nbt::{NbtCompound, NbtRoot, encode_nbt};

use crate::container_gui::ContainerWindow;
use crate::layouts_1_21_1;
use crate::world_store::WorldStore;

/// Compression threshold negotiated during Login, as in vanilla.
pub const COMPRESSION_THRESHOLD: i32 = 256;
/// Block state written by a finished `PlayerAction` break (air).
pub const BREAK_BLOCK_STATE: i32 = 0;
/// Block state written by a `UseItemOn` place (stone state id 1).
pub const PLACE_BLOCK_STATE: i32 = 1;
/// Default 1.21.1 block state id for `minecraft:chest` (opens GUI on interact).
pub const CHEST_BLOCK_STATE: i32 = 2955;
/// Maximum entries per registry in Configuration `ModdedRegistrySyncPayload`.
pub const MAX_SYNC_REGISTRY_ENTRIES: usize = 256;
/// Maximum recipes sent in Play join `UpdateRecipesS2C`.
pub const MAX_SYNC_RECIPES: usize = 64;
/// Keep-alive id issued in the desktop Play join burst.
pub const PLAY_KEEP_ALIVE_ID: i64 = 0x1211_CAFE_0001;
/// Y coordinate of the desktop join `SynchronizePlayerPosition`.
pub const DESKTOP_JOIN_Y: f64 = 82.0;
/// Serverbound Configuration custom-payload packet id (`0x02`):
/// modded clients advertise plugin channels here during
/// Configuration without disturbing the vanilla registry flow.
pub const CONFIG_CUSTOM_PAYLOAD_C2S_ID: i32 = 0x02;
/// Clientbound Configuration custom-payload packet id (`0x01`):
/// server replies to a channel registration with its own
/// `minecraft:register` payload on this id.
pub const CONFIG_CUSTOM_PAYLOAD_S2C_ID: i32 = 0x01;
/// Vanilla/Bukkit channel-registration channel name.
pub const CHANNEL_MINECRAFT_REGISTER: &str = "minecraft:register";
/// NeoForge channel-registration channel name.
pub const CHANNEL_NEOFORGE_REGISTER: &str = "neoforge:register";
/// Fabric registry-sync channel name.
pub const CHANNEL_FABRIC_REGISTRY_SYNC: &str = "fabric:registry/sync";

#[derive(Debug, Default)]
struct VanillaState {
    blocks: HashMap<WireBlockPos, i32>,
    next_entity_id: i32,
    block_changes: u64,
    chat_commands: u64,
    online_players: u64,
    teleports_confirmed: u64,
    chunk_batches_acked: u64,
    keep_alives_acked: u64,
    /// Channels advertised by modded clients during Configuration,
    /// deduplicated in first-advertised order.
    negotiated_channels: Vec<String>,
    modded_registry_syncs_sent: u64,
    recipes_sent: u64,
    containers_opened: u64,
    container_clicks: u64,
    containers_closed: u64,
    last_container_total_items: Option<i64>,
    pending_mutations: Vec<BlockMutation>,
    last_flush_receipt: Option<FlushReceipt>,
    total_flushed_chunks: usize,
    total_flushed_blocks: usize,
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
    /// Plugin command handlers keyed by command name or alias
    /// (matching is case-insensitive, a leading `/` is optional);
    /// the value is the response text sent back in a
    /// `SystemChatMessageS2C` (drop-in loading stores a
    /// `"<plugin>: <description>"` response routed from the owning
    /// plugin). Built-in `/tps`, `/mc-hyper`, and `/plugins` are
    /// always answered and take precedence over this map.
    pub plugin_commands: BTreeMap<String, String>,
    /// When `true` (the default for [`VanillaSessionServer::start_with_config`]
    /// and the drop-in path), Configuration sends all 11
    /// `full_vanilla_1_21_1_registries()` and the Play burst uses
    /// the exact unmodified-desktop-client order ending in
    /// `PlayKeepAliveS2C`. When `false`, the historical legacy
    /// 5-registry burst is sent (used by `start()` /
    /// `start_with_world()` for existing embedded clients).
    pub desktop_join: bool,
    /// Spawn block position sent in the Play join burst. When the
    /// configured world holds a valid `level.dat`, this is replaced
    /// by its real `SpawnX/Y/Z` (default `(0, 80, 0)`).
    pub spawn_pos: (i32, i32, i32),
    /// Optional extracted modpack content registry for Configuration
    /// modded registry sync, Play `UpdateRecipesS2C`, and O(1)
    /// `/recipes <item_id>` lookups. `None` preserves pure Vanilla flow.
    pub content_registry: Option<Arc<PackContentRegistry>>,
    /// Opt-in atomic Copy-On-Write `.mca` persistence for player block
    /// breaks (`PlayerActionC2S` -> `"minecraft:air"`) and places
    /// (`UseItemOnC2S` -> `"minecraft:stone"`). Flushed on `/save-all`
    /// and clean `shutdown()` / `stop()`. Default is `false` (strictly
    /// read-only against existing `.mca` files).
    pub save_world: bool,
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
            plugin_commands: BTreeMap::new(),
            desktop_join: true,
            spawn_pos: (0, 80, 0),
            content_registry: None,
            save_world: false,
        }
    }
}

/// Settings threaded into every connection handler.
#[derive(Debug, Clone)]
struct SessionSettings {
    motd: String,
    max_players: i32,
    compression_threshold: i32,
    desktop_join: bool,
    spawn_pos: (i32, i32, i32),
    /// Normalized (lowercased, leading `/` stripped) plugin commands.
    plugin_commands: BTreeMap<String, String>,
    content_registry: Option<Arc<PackContentRegistry>>,
    recipe_index: Option<Arc<RecipeIndex>>,
    save_world: bool,
    region_dir: PathBuf,
    flush_lock: Arc<Mutex<()>>,
}

/// Live Vanilla 1.21.1 session server on an ephemeral loopback port.
pub struct VanillaSessionServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
    state: Arc<Mutex<VanillaState>>,
    chunk_packets: Vec<ChunkDataPacket>,
    world_dir: PathBuf,
    region_dir: PathBuf,
    flush_lock: Arc<Mutex<()>>,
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

/// Whether `dir` directly contains any `.mca` file.
fn dir_has_mca_direct(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mca"))
        })
    })
}

/// Resolves the Anvil region directory for `world_dir`.
fn resolve_region_dir(world_dir: &Path) -> PathBuf {
    let classic = world_dir.join("region");
    if classic.is_dir() {
        return classic;
    }
    let modern = world_dir
        .join("dimensions")
        .join("minecraft")
        .join("overworld")
        .join("region");
    if modern.is_dir() {
        return modern;
    }
    if dir_has_mca_direct(world_dir) {
        return world_dir.to_path_buf();
    }
    classic
}

/// Whether `dir` (or its `region/` subfolder) holds any `.mca` file.
fn dir_has_mca(dir: &Path) -> bool {
    dir_has_mca_direct(dir) || dir_has_mca_direct(&dir.join("region"))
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

/// Real 1.21.1 default block-state id for `block_name` (0 = air).
fn lookup_default_state_id(block_name: &str) -> i32 {
    match layouts_1_21_1::DEFAULT_BLOCK_STATES
        .binary_search_by(|(name, _)| (*name).cmp(block_name))
    {
        Ok(index) => i32::try_from(layouts_1_21_1::DEFAULT_BLOCK_STATES[index].1).unwrap_or(0),
        Err(_) => 0,
    }
}

/// Encodes decoded spawn-window columns as wire chunk packets,
/// sorted by Manhattan distance from `center` (center chunk first).
fn packets_from_columns(columns: &[ChunkColumn], center: mchyper_core::ChunkPos) -> Vec<ChunkDataPacket> {
    let heightmaps_nbt = encode_nbt(&NbtRoot {
        name: String::new(),
        value: NbtCompound::new(),
    });
    let mut packets: Vec<ChunkDataPacket> = columns
        .iter()
        .map(|column| ChunkDataPacket {
            chunk_x: column.pos.x,
            chunk_z: column.pos.z,
            heightmaps_nbt: heightmaps_nbt.clone(),
            section_data: column.encode_all_sections_wire_1_21_1(lookup_default_state_id),
            block_entity_count: 0,
            sky_light_mask: Vec::new(),
            block_light_mask: Vec::new(),
        })
        .collect();
    packets.sort_by_key(|p| {
        (
            (p.chunk_x - center.x).abs() + (p.chunk_z - center.z).abs(),
            p.chunk_x,
            p.chunk_z,
        )
    });
    packets
}

/// When `world_dir` holds a valid `level.dat`, sets `config.spawn_pos`
/// to its real spawn and returns wire packets for the spawn-centered
/// chunk window (radius 2). Read-only; `None` when absent/unreadable
/// or the window is empty so callers fall back to `WorldStore`.
fn level_dat_spawn_packets(
    world_dir: &Path,
    config: &mut VanillaSessionConfig,
) -> Option<Vec<ChunkDataPacket>> {
    let level = LevelDat::read_from_file(&world_dir.join("level.dat")).ok()?;
    config.spawn_pos = (level.spawn_x, level.spawn_y, level.spawn_z);
    let center = level.spawn_chunk();
    let columns = load_spawn_chunk_window(world_dir, center, 2).ok()?;
    if columns.is_empty() {
        return None;
    }
    let packets = packets_from_columns(&columns, center);
    if packets.is_empty() { None } else { Some(packets) }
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
        // Legacy embedded-client shape (5 registries); desktop
        // clients use `start_with_config` (desktop_join default).
        Self::start_with_config_inner(
            VanillaSessionConfig {
                desktop_join: false,
                ..VanillaSessionConfig::default()
            },
            0,
        )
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
        mut config: VanillaSessionConfig,
        spawn_radius: i32,
    ) -> Result<Self, io::Error> {
        // Real level.dat spawn + spawn-centered window when present
        // (read-only); sets config.spawn_pos for the join burst.
        let level_packets = match config.world_dir.clone() {
            Some(world_dir) => level_dat_spawn_packets(&world_dir, &mut config),
            None => None,
        };
        let (dir, own_world, packets) = if let Some(packets) = level_packets {
            (
                config.world_dir.clone().unwrap_or_default(),
                false,
                packets,
            )
        } else if config.read_only_pack {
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
        // Legacy embedded-client shape, as in `start()`.
        Self::start_with_config(VanillaSessionConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            world_dir: Some(world_dir.to_path_buf()),
            desktop_join: false,
            ..VanillaSessionConfig::default()
        })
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
        let region_dir = resolve_region_dir(&world_dir);
        let flush_lock = Arc::new(Mutex::new(()));
        let state = Arc::new(Mutex::new(VanillaState {
            blocks: HashMap::new(),
            next_entity_id: 42,
            block_changes: 0,
            chat_commands: 0,
            online_players: 0,
            teleports_confirmed: 0,
            chunk_batches_acked: 0,
            keep_alives_acked: 0,
            negotiated_channels: Vec::new(),
            modded_registry_syncs_sent: 0,
            recipes_sent: 0,
            containers_opened: 0,
            container_clicks: 0,
            containers_closed: 0,
            last_container_total_items: None,
            pending_mutations: Vec::new(),
            last_flush_receipt: None,
            total_flushed_chunks: 0,
            total_flushed_blocks: 0,
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_chunks = Arc::new(chunk_packets.clone());
        let recipe_index = config
            .content_registry
            .as_deref()
            .map(|reg| Arc::new(RecipeIndex::from_registry(reg)));
        let thread_settings = Arc::new(SessionSettings {
            motd: config.motd.clone(),
            max_players: config.max_players,
            compression_threshold: config.compression_threshold,
            desktop_join: config.desktop_join,
            spawn_pos: config.spawn_pos,
            plugin_commands: config
                .plugin_commands
                .iter()
                .map(|(name, response)| {
                    (
                        name.trim_start_matches('/').trim().to_ascii_lowercase(),
                        response.clone(),
                    )
                })
                .collect(),
            content_registry: config.content_registry.clone(),
            recipe_index,
            save_world: config.save_world,
            region_dir: region_dir.clone(),
            flush_lock: Arc::clone(&flush_lock),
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
            region_dir,
            flush_lock,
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

    /// The resolved Anvil `.mca` region directory for this server.
    pub fn region_dir(&self) -> &Path {
        &self.region_dir
    }

    /// Number of block mutations currently buffered for CoW flush.
    pub fn pending_mutations_len(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.pending_mutations.len())
    }

    /// Cumulative chunks patched by CoW flushes in this session.
    pub fn total_flushed_chunks(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.total_flushed_chunks)
    }

    /// Cumulative block mutations flushed via CoW in this session.
    pub fn total_flushed_blocks(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.total_flushed_blocks)
    }

    /// Receipt from the most recent non-empty CoW flush, if any.
    pub fn last_flush_receipt(&self) -> Option<FlushReceipt> {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.last_flush_receipt)
    }

    /// Flushes any pending block mutations atomically via CoW into
    /// [`Self::region_dir`]. When `save_world` is `false`, returns an
    /// empty [`FlushReceipt`] without touching disk.
    pub fn flush_world(&self) -> Result<FlushReceipt, ChunkSaveError> {
        if !self.config.save_world {
            return Ok(FlushReceipt::default());
        }
        flush_pending_mutations(&self.state, &self.region_dir, &self.flush_lock)
    }

    /// The configuration this server was started with.
    pub fn config(&self) -> &VanillaSessionConfig {
        &self.config
    }

    /// Spawn block position used in the Play join burst (real
    /// `level.dat` spawn when the world provided one).
    pub fn spawn_pos(&self) -> (i32, i32, i32) {
        self.config.spawn_pos
    }

    /// Players currently in Play (reported by status ping `online`).
    pub fn online_players(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.online_players)
    }

    /// Block state recorded at `pos` by break/place gameplay, if any.
    pub fn block_state(&self, pos: WireBlockPos) -> Option<i32> {
        self.state.lock().ok()?.blocks.get(&pos).copied()
    }

    /// Sets the block state recorded at `pos` (e.g. seeding a chest block
    /// before client interaction).
    pub fn set_block_state(&self, pos: WireBlockPos, block_state_id: i32) {
        if let Ok(mut guard) = self.state.lock() {
            guard.blocks.insert(pos, block_state_id);
        }
    }

    /// Optional extracted modpack content registry attached to this session.
    pub fn content_registry(&self) -> Option<&PackContentRegistry> {
        self.config.content_registry.as_deref()
    }

    /// Number of Configuration `ModdedRegistrySyncPayload` packets sent.
    pub fn modded_registry_syncs_sent(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.modded_registry_syncs_sent)
    }

    /// Number of Play join `UpdateRecipesS2C` packets sent.
    pub fn recipes_sent(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.recipes_sent)
    }

    /// Number of interactive container windows opened so far.
    pub fn containers_opened(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.containers_opened)
    }

    /// Number of validated container clicks processed so far.
    pub fn container_clicks(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.container_clicks)
    }

    /// Number of container windows closed via `CloseContainerC2S`.
    pub fn containers_closed(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.containers_closed)
    }

    /// Total items in the most recently opened/clicked container window.
    pub fn last_container_total_items(&self) -> Option<i64> {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.last_container_total_items)
    }

    /// Number of block mutations applied so far.
    pub fn block_changes(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.block_changes)
    }

    /// Number of chat commands answered so far.
    pub fn chat_commands(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.chat_commands)
    }

    /// `ConfirmTeleportationC2S` packets acknowledged by clients.
    pub fn teleports_confirmed(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.teleports_confirmed)
    }

    /// `ChunkBatchReceivedC2S` packets acknowledged by clients.
    pub fn chunk_batches_acked(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.chunk_batches_acked)
    }

    /// `PlayKeepAliveC2S` replies acknowledged by clients.
    pub fn keep_alives_acked(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.keep_alives_acked)
    }

    /// Custom channels advertised by connecting clients during
    /// Configuration (`minecraft:register` / `neoforge:register`
    /// registration lists and direct channel payloads such as
    /// `fabric:registry/sync`), deduplicated in first-advertised
    /// order. Empty for vanilla clients that send no custom payloads.
    pub fn negotiated_channels(&self) -> Vec<String> {
        self.state
            .lock()
            .map_or_else(|_| Vec::new(), |state| state.negotiated_channels.clone())
    }

    /// Number of `RegistryDataS2C` packets sent in Configuration
    /// (11 on the desktop path, 5 on the legacy path).
    pub fn registry_count(&self) -> usize {
        if self.config.desktop_join {
            full_vanilla_1_21_1_registries().len()
        } else {
            minimal_vanilla_1_21_1_registries().len()
        }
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
        if self.config.save_world
            && !self.own_world
            && let Err(err) =
                flush_pending_mutations(&self.state, &self.region_dir, &self.flush_lock)
        {
            eprintln!("vanilla session CoW save on shutdown failed: {err}");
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

/// Sends one raw packet (id + payload bytes) with threshold framing.
fn send_raw_packet(
    stream: &mut TcpStream,
    packet_id: i32,
    payload: &[u8],
    threshold: Option<i32>,
) -> bool {
    let frame = match threshold {
        Some(thr) => match encode_compressed_frame(packet_id, payload, thr) {
            Ok(frame) => frame,
            Err(_) => return false,
        },
        None => encode_frame(packet_id, payload),
    };
    stream.write_all(&frame).is_ok() && stream.flush().is_ok()
}

struct ConnState {
    phase: Phase,
    threshold: Option<i32>,
    negotiated_channels: Vec<String>,
    registry_sync_sent: bool,
    active_container: Option<ContainerWindow>,
    next_window_id: u8,
}

impl ConnState {
    fn new() -> Self {
        Self {
            phase: Phase::Handshaking,
            threshold: None,
            negotiated_channels: Vec::new(),
            registry_sync_sent: false,
            active_container: None,
            next_window_id: 1,
        }
    }

    fn alloc_window_id(&mut self) -> u8 {
        let id = self.next_window_id;
        self.next_window_id = if self.next_window_id >= 127 {
            1
        } else {
            self.next_window_id + 1
        };
        id
    }
}

/// Whether `channel` carries a NUL-delimited registration list.
fn is_register_channel(channel: &str) -> bool {
    channel.eq_ignore_ascii_case(CHANNEL_MINECRAFT_REGISTER)
        || channel.eq_ignore_ascii_case(CHANNEL_NEOFORGE_REGISTER)
        || channel == "REGISTER"
}

fn is_valid_namespaced(value: &str) -> bool {
    let Some((namespace, path)) = value.split_once(':') else {
        return false;
    };
    if namespace.is_empty() || path.is_empty() || path.contains(':') {
        return false;
    }
    let namespace_ok = namespace
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    let path_ok = path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'));
    namespace_ok && path_ok
}

fn negotiated_sync_loader(channels: &[String]) -> Option<SyncLoader> {
    if channels
        .iter()
        .any(|ch| ch == CHANNEL_NEOFORGE_REGISTER || ch.starts_with("neoforge:"))
    {
        Some(SyncLoader::NeoForge)
    } else if channels
        .iter()
        .any(|ch| ch == CHANNEL_FABRIC_REGISTRY_SYNC || ch.starts_with("fabric:"))
    {
        Some(SyncLoader::Fabric)
    } else {
        None
    }
}

fn build_registry_entries(ids: &[String]) -> Vec<RegistryIdEntry> {
    ids.iter()
        .filter(|name| is_valid_namespaced(name))
        .take(MAX_SYNC_REGISTRY_ENTRIES)
        .enumerate()
        .map(|(idx, name)| RegistryIdEntry {
            id: i32::try_from(idx).unwrap_or(i32::MAX),
            name: name.clone(),
        })
        .collect()
}

fn build_modded_registry_sync(
    loader: SyncLoader,
    registry: &PackContentRegistry,
) -> ModdedRegistrySyncPayload {
    ModdedRegistrySyncPayload {
        loader,
        snapshots: vec![
            ModdedRegistrySnapshot {
                registry_name: "minecraft:block".to_owned(),
                entries: build_registry_entries(&registry.blocks),
            },
            ModdedRegistrySnapshot {
                registry_name: "minecraft:item".to_owned(),
                entries: build_registry_entries(&registry.items),
            },
        ],
    }
}

fn build_update_recipes(registry: &PackContentRegistry) -> UpdateRecipesS2C {
    let recipes = registry
        .recipes
        .iter()
        .filter(|entry| is_valid_namespaced(&entry.id) && is_valid_namespaced(&entry.result_item))
        .take(MAX_SYNC_RECIPES)
        .map(|entry| {
            let recipe_type = if is_valid_namespaced(&entry.recipe_type) {
                entry.recipe_type.clone()
            } else {
                "minecraft:crafting_special".to_owned()
            };
            let result_count = i32::try_from(entry.result_count.max(1)).unwrap_or(1);
            let ingredients = entry
                .ingredient_keys
                .iter()
                .map(|key| key.trim_start_matches('#').to_owned())
                .filter(|key| is_valid_namespaced(key))
                .collect();
            WireRecipe {
                id: entry.id.clone(),
                recipe_type,
                result_item: entry.result_item.clone(),
                result_count,
                ingredients,
            }
        })
        .collect();
    UpdateRecipesS2C { recipes }
}

/// Handles one Configuration `CustomPayloadC2S` (`0x02`) from a
/// modded client: parses the advertised channels with
/// `mchyper_proto::plugin_channel`, records them in
/// [`VanillaState::negotiated_channels`], replies with a valid
/// clientbound `CustomPayloadS2C` (`0x01`) `minecraft:register`
/// packet, and when `content_registry` is present + NeoForge/Fabric
/// sync was negotiated, immediately sends `ModdedRegistrySyncPayload`.
fn handle_configuration_custom_payload(
    stream: &mut TcpStream,
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    conn: &mut ConnState,
    payload: &[u8],
) -> bool {
    let Ok(packet) = CustomPayloadPacket::decode(payload) else {
        return true;
    };
    let advertised: Vec<String> = if is_register_channel(&packet.channel) {
        decode_register_channels(&packet.data).unwrap_or_else(|_| vec![packet.channel.clone()])
    } else {
        vec![packet.channel.clone()]
    };
    for channel in &advertised {
        if !channel.is_empty() && !conn.negotiated_channels.contains(channel) {
            conn.negotiated_channels.push(channel.clone());
        }
    }
    if let Ok(mut guard) = state.lock() {
        for channel in &advertised {
            if !channel.is_empty() && !guard.negotiated_channels.contains(channel) {
                guard.negotiated_channels.push(channel.clone());
            }
        }
    }
    let refs: Vec<&str> = advertised.iter().map(String::as_str).collect();
    let reply =
        CustomPayloadPacket::new(CHANNEL_MINECRAFT_REGISTER, encode_register_channels(&refs));
    if !send_raw_packet(
        stream,
        CONFIG_CUSTOM_PAYLOAD_S2C_ID,
        &reply.encode(),
        conn.threshold,
    ) {
        return false;
    }
    if !conn.registry_sync_sent
        && let Some(registry) = settings.content_registry.as_deref()
        && let Some(loader) = negotiated_sync_loader(&conn.negotiated_channels)
    {
        let sync_payload = build_modded_registry_sync(loader, registry);
        if !send_raw_packet(
            stream,
            CONFIG_CUSTOM_PAYLOAD_S2C_ID,
            &sync_payload.to_custom_payload_bytes(),
            conn.threshold,
        ) {
            return false;
        }
        conn.registry_sync_sent = true;
        if let Ok(mut guard) = state.lock() {
            guard.modded_registry_syncs_sent += 1;
        }
    }
    true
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
    let mut conn = ConnState::new();
    loop {
        let frame = match conn.threshold {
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
            &mut conn,
        ) {
            break;
        }
    }
    if conn.phase == Phase::Play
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
    conn: &mut ConnState,
) -> bool {
    match conn.phase {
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
                1 => conn.phase = Phase::Status,
                2 => conn.phase = Phase::Login,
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
        Phase::Login => handle_login_frame(
            stream,
            settings,
            frame,
            &mut conn.phase,
            &mut conn.threshold,
        ),
        Phase::AwaitKnownPacks => {
            // Modded clients may advertise plugin channels during
            // Configuration before selecting known packs; negotiate
            // and stay in this phase (vanilla clients never send it).
            if frame.packet_id == CONFIG_CUSTOM_PAYLOAD_C2S_ID {
                return handle_configuration_custom_payload(
                    stream,
                    state,
                    settings,
                    conn,
                    &frame.payload,
                );
            }
            if frame.packet_id != SelectKnownPacksC2S::ID {
                return false;
            }
            if SelectKnownPacksC2S::decode(&frame.payload).is_err() {
                return false;
            }
            // Desktop path: all 11 full vanilla registries an
            // unmodified 1.21.1 client requires; legacy path: the
            // historical 5 minimal registries. Then tags, then finish.
            let registries = if settings.desktop_join {
                full_vanilla_1_21_1_registries()
            } else {
                minimal_vanilla_1_21_1_registries()
            };
            for registry in &registries {
                let packet: &RegistryDataS2C = registry;
                if !send_packet(stream, packet, conn.threshold) {
                    return false;
                }
            }
            if !send_packet(stream, &update_tags(), conn.threshold) {
                return false;
            }
            conn.phase = Phase::AwaitFinishAck;
            send_packet(
                stream,
                &mchyper_proto::packets::FinishConfiguration,
                conn.threshold,
            )
        }
        Phase::AwaitFinishAck => {
            // Late modded channel advertisements (after the registry
            // burst) negotiate the same way, without disturbing the
            // finish-acknowledge transition into Play.
            if frame.packet_id == CONFIG_CUSTOM_PAYLOAD_C2S_ID {
                return handle_configuration_custom_payload(
                    stream,
                    state,
                    settings,
                    conn,
                    &frame.payload,
                );
            }
            if frame.packet_id != AcknowledgeFinishConfiguration::ID {
                return false;
            }
            if AcknowledgeFinishConfiguration::decode(&frame.payload).is_err() {
                return false;
            }
            conn.phase = Phase::Play;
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
            let join_ok = if settings.desktop_join {
                // Exact unmodified 1.21.1 desktop-client join burst:
                // login, spawn position, held item, waiting-for-chunk
                // game event, center chunk, batched chunks, sync
                // position (y=82, teleport 1), keep-alive.
                let batch_size = i32::try_from(chunks.len()).unwrap_or(i32::MAX);
                send_packet(stream, &login, conn.threshold)
                    && send_packet(
                        stream,
                        &SetDefaultSpawnPositionS2C {
                            location: WireBlockPos::new(
                                settings.spawn_pos.0,
                                settings.spawn_pos.1,
                                settings.spawn_pos.2,
                            ),
                            angle: 0.0,
                        },
                        conn.threshold,
                    )
                    && send_packet(stream, &SetHeldItemS2C { slot: 0 }, conn.threshold)
                    && send_packet(
                        stream,
                        &GameEventS2C {
                            event: GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS,
                            value: 0.0,
                        },
                        conn.threshold,
                    )
                    && send_packet(
                        stream,
                        &SetCenterChunk {
                            chunk_x: settings.spawn_pos.0.div_euclid(16),
                            chunk_z: settings.spawn_pos.2.div_euclid(16),
                        },
                        conn.threshold,
                    )
                    && send_packet(stream, &ChunkBatchStartS2C, conn.threshold)
                    && chunks
                        .iter()
                        .all(|chunk| send_packet(stream, chunk, conn.threshold))
                    && send_packet(stream, &ChunkBatchFinishedS2C { batch_size }, conn.threshold)
                    && send_packet(
                        stream,
                        &SynchronizePlayerPosition {
                            x: f64::from(settings.spawn_pos.0) + 0.5,
                            y: f64::from(settings.spawn_pos.1.saturating_add(2)),
                            z: f64::from(settings.spawn_pos.2) + 0.5,
                            yaw: 0.0,
                            pitch: 0.0,
                            flags: 0,
                            teleport_id: 1,
                        },
                        conn.threshold,
                    )
                    && send_packet(
                        stream,
                        &PlayKeepAliveS2C {
                            keep_alive_id: PLAY_KEEP_ALIVE_ID,
                        },
                        conn.threshold,
                    )
            } else {
                send_packet(stream, &login, conn.threshold)
                    && send_packet(
                        stream,
                        &SetCenterChunk {
                            chunk_x: settings.spawn_pos.0.div_euclid(16),
                            chunk_z: settings.spawn_pos.2.div_euclid(16),
                        },
                        conn.threshold,
                    )
                    && chunks
                        .iter()
                        .all(|chunk| send_packet(stream, chunk, conn.threshold))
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
                        conn.threshold,
                    )
            };
            if !join_ok {
                return false;
            }
            if let Some(registry) = settings.content_registry.as_deref()
                && negotiated_sync_loader(&conn.negotiated_channels).is_some()
            {
                let recipes = build_update_recipes(registry);
                if !send_packet(stream, &recipes, conn.threshold) {
                    return false;
                }
                if let Ok(mut guard) = state.lock() {
                    guard.recipes_sent += 1;
                }
            }
            true
        }
        Phase::Play => handle_play_frame(stream, state, settings, frame, conn),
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

/// Builds the `SystemChatMessageS2C` reply text for one chat
/// command: built-ins `/tps`, `/mc-hyper`, `/plugins`, `/recipes` first,
/// then any loaded-plugin handler, then the historical echo fallback.
fn command_reply(command: &str, settings: &SessionSettings) -> String {
    let mut parts = command.split_whitespace();
    let token = parts
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    match token.as_str() {
        "tps" => "[MC Hyper] /tps: TPS 20.0 (pure-Rust zero-JVM)".to_string(),
        "mc-hyper" => "[MC Hyper] /mc-hyper: pure-Rust zero-JVM Minecraft 1.21.1".to_string(),
        "plugins" => {
            if settings.plugin_commands.is_empty() {
                "[MC Hyper] /plugins: none loaded (built-in: tps, mc-hyper, plugins)".to_string()
            } else {
                let mut responses: Vec<String> =
                    settings.plugin_commands.values().cloned().collect();
                responses.sort();
                responses.dedup();
                format!(
                    "[MC Hyper] /plugins: {} plugin command(s): {}",
                    responses.len(),
                    responses.join(", ")
                )
            }
        }
        "recipes" => {
            let query = parts.next().unwrap_or("").trim();
            if query.is_empty() {
                "[MC Hyper] /recipes <item_id>: provide an item id".to_string()
            } else if let (Some(registry), Some(index)) =
                (settings.content_registry.as_deref(), settings.recipe_index.as_deref())
            {
                let result_hits = index.lookup_by_result(query);
                if !result_hits.is_empty() {
                    let first = &registry.recipes[result_hits[0]];
                    format!(
                        "[MC Hyper] /recipes {query}: {} recipe(s), first={} (type={}, result={}x{})",
                        result_hits.len(),
                        first.id,
                        first.recipe_type,
                        first.result_item,
                        first.result_count,
                    )
                } else {
                    let ing_hits = index.lookup_by_ingredient(query);
                    if !ing_hits.is_empty() {
                        let first = &registry.recipes[ing_hits[0]];
                        format!(
                            "[MC Hyper] /recipes {query}: {} ingredient recipe(s), first={} (result={})",
                            ing_hits.len(),
                            first.id,
                            first.result_item,
                        )
                    } else {
                        format!("[MC Hyper] /recipes {query}: 0 recipe(s)")
                    }
                }
            } else {
                format!("[MC Hyper] /recipes {query}: 0 recipe(s) (no pack content registry)")
            }
        }
        _ => match settings.plugin_commands.get(&token) {
            Some(response) => format!("{response} (/{token} via MC Hyper plugin bridge)"),
            None => format!("command received: {command}"),
        },
    }
}

fn open_chest_window(
    stream: &mut TcpStream,
    state: &Arc<Mutex<VanillaState>>,
    conn: &mut ConnState,
) -> bool {
    let window_id = conn.alloc_window_id();
    let mut window = ContainerWindow::new(window_id, "MC Hyper Chest");
    if window.seed_slot(0, 1, 16).is_err() || window.seed_slot(1, 2, 8).is_err() {
        return false;
    }
    let (open_pkt, slot_pkts) = window.to_open_packets();
    let total = window.total_items();
    conn.active_container = Some(window);
    if let Ok(mut guard) = state.lock() {
        guard.containers_opened += 1;
        guard.last_container_total_items = Some(total);
    }
    if !send_packet(stream, &open_pkt, conn.threshold) {
        return false;
    }
    slot_pkts
        .iter()
        .all(|pkt| send_packet(stream, pkt, conn.threshold))
}

fn handle_play_frame(
    stream: &mut TcpStream,
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    let threshold = conn.threshold;
    match frame.packet_id {
        x if x == ConfirmTeleportationC2S::ID => {
            if ConfirmTeleportationC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.teleports_confirmed += 1;
            }
            true
        }
        x if x == ChunkBatchReceivedC2S::ID => {
            if ChunkBatchReceivedC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.chunk_batches_acked += 1;
            }
            true
        }
        x if x == PlayKeepAliveC2S::ID => {
            if PlayKeepAliveC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == PlayerActionC2S::ID => {
            let Ok(action) = PlayerActionC2S::decode(&frame.payload) else {
                return false;
            };
            // Status 2 = finish destroy (block break -> air, state 0).
            // Other statuses are acknowledged without a block change.
            if action.status == 2 {
                apply_block_change(state, action.location, BREAK_BLOCK_STATE);
                if settings.save_world {
                    record_block_mutation(
                        state,
                        BlockMutation::plain(
                            BlockPos::new(action.location.x, action.location.y, action.location.z),
                            "minecraft:air",
                        ),
                    );
                }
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
            let existing = state
                .lock()
                .ok()
                .and_then(|guard| guard.blocks.get(&place.location).copied());
            if existing == Some(CHEST_BLOCK_STATE) {
                return send_packet(
                    stream,
                    &AcknowledgeBlockChangeS2C {
                        sequence: place.sequence,
                    },
                    threshold,
                ) && open_chest_window(stream, state, conn);
            }
            // Block place at the clicked location (stone, state 1).
            apply_block_change(state, place.location, PLACE_BLOCK_STATE);
            if settings.save_world {
                record_block_mutation(
                    state,
                    BlockMutation::plain(
                        BlockPos::new(place.location.x, place.location.y, place.location.z),
                        "minecraft:stone",
                    ),
                );
            }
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
            let token = command
                .command
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches('/')
                .to_ascii_lowercase();
            if token == "chest" {
                return open_chest_window(stream, state, conn);
            }
            if token == "save-all" {
                let text = if settings.save_world {
                    match flush_pending_mutations(
                        state,
                        &settings.region_dir,
                        &settings.flush_lock,
                    ) {
                        Ok(receipt) => format!(
                            "[MC Hyper] /save-all: saved chunks={} blocks={} (regions={}, preserved={}, elapsed_ms={})",
                            receipt.chunks_modified,
                            receipt.blocks_mutated,
                            receipt.region_files_written,
                            receipt.chunks_preserved_untouched,
                            receipt.elapsed_ms,
                        ),
                        Err(err) => format!("[MC Hyper] /save-all failed: {err}"),
                    }
                } else {
                    "[MC Hyper] /save-all: read-only mode (pass --save-world to persist mutations)"
                        .to_owned()
                };
                let reply = SystemChatMessageS2C::from_plain_text(&text, false);
                return send_packet(stream, &reply, threshold);
            }
            let reply = SystemChatMessageS2C::from_plain_text(
                &command_reply(&command.command, settings),
                false,
            );
            send_packet(stream, &reply, threshold)
        }
        x if x == ClickContainerC2S::ID => {
            let Ok(click) = ClickContainerC2S::decode(&frame.payload) else {
                return false;
            };
            let Some(window) = conn.active_container.as_mut() else {
                return true;
            };
            let Ok(updates) = window.handle_click(&click) else {
                return true;
            };
            let total = window.total_items();
            if let Ok(mut guard) = state.lock() {
                guard.container_clicks += 1;
                guard.last_container_total_items = Some(total);
            }
            updates
                .iter()
                .all(|pkt| send_packet(stream, pkt, threshold))
        }
        x if x == CloseContainerC2S::ID => {
            let Ok(close) = CloseContainerC2S::decode(&frame.payload) else {
                return false;
            };
            if conn
                .active_container
                .as_ref()
                .is_some_and(|w| w.window_id == close.window_id)
            {
                conn.active_container = None;
                if let Ok(mut guard) = state.lock() {
                    guard.containers_closed += 1;
                }
            }
            true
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

fn record_block_mutation(state: &Arc<Mutex<VanillaState>>, mutation: BlockMutation) {
    if let Ok(mut guard) = state.lock() {
        guard.pending_mutations.push(mutation);
    }
}

fn flush_pending_mutations(
    state: &Arc<Mutex<VanillaState>>,
    region_dir: &Path,
    flush_lock: &Arc<Mutex<()>>,
) -> Result<FlushReceipt, ChunkSaveError> {
    let _flush_guard = flush_lock
        .lock()
        .map_err(|_| ChunkSaveError::Io("world flush lock poisoned".to_owned()))?;
    let pending = {
        let mut guard = state
            .lock()
            .map_err(|_| ChunkSaveError::Io("session state lock poisoned".to_owned()))?;
        if guard.pending_mutations.is_empty() {
            return Ok(FlushReceipt::default());
        }
        std::mem::take(&mut guard.pending_mutations)
    };
    match flush_mutations_cow(region_dir, &pending) {
        Ok(receipt) => {
            if let Ok(mut guard) = state.lock() {
                guard.last_flush_receipt = Some(receipt);
                guard.total_flushed_chunks += receipt.chunks_modified;
                guard.total_flushed_blocks += receipt.blocks_mutated;
            }
            Ok(receipt)
        }
        Err(err) => {
            if let Ok(mut guard) = state.lock() {
                let newer = std::mem::take(&mut guard.pending_mutations);
                guard.pending_mutations = pending;
                guard.pending_mutations.extend(newer);
            }
            Err(err)
        }
    }
}
