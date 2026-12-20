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
//! `SystemChatMessageS2C` (built-in `/tps`, `/profiler`, `/spark`,
//! `/entities`, `/mc-hyper`, `/plugins` plus any `plugin_commands` from loaded
//! plugins). The historical
//! `start()` / `start_with_world()` entry points keep the legacy
//! 5-registry burst (`desktop_join = false`) for embedded clients;
//! the configurable and drop-in paths use the complete sequence an
//! unmodified desktop client requires to leave "Loading terrain...".

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use mchyper_aot::cranelift_jit::register_mc_and_extended_hooks;
use mchyper_aot::mod_executor::NativeModExecutor;
use mchyper_core::telemetry::{TelemetrySnapshot, TickSample, TickTelemetry};
use mchyper_core::{BlockPos, ChunkPos};
use mchyper_jvmrt::capability_thunks::register_all_extended_hooks;
use mchyper_jvmrt::mc_thunks::{McRuntime, mc_thunk_hooks};
use mchyper_jvmrt::opt_hooks::opt_host_hooks;
use mchyper_jvmrt::mc_thunks::ModdedBlockStateLayout;
use mchyper_jvmrt::platform_loader::PlatformClassIndex;
use mchyper_mmt::item_limits::ItemLimits;
use mchyper_mmt::content_registry::{
    PackContentRegistry, RecipeIndex, discover_vanilla_base_jars,
    extract_pack_content_registry_with_base_jars,
};
use mchyper_proto::codec::{
    BlockPos as WireBlockPos, DEFAULT_MAX_PACKET_BYTES, RawFrame, WireReader, encode_compressed_frame,
    encode_frame, read_compressed_frame_from, read_frame_from,
};
use mchyper_proto::era_anchors::{
    ChatMessage1710C2S, ChatMessage1710S2C, ClientInfo26xC2S, JoinGame1710S2C, KeepAlive1710,
    LoginStart26xC2S, LoginStart1710C2S, LoginSuccess26xS2C, LoginSuccess1710S2C,
    PROTOCOL_1_7_10, PROTOCOL_26_X_MIN, SpawnPosition1710S2C, build_1_7_10_status_json,
};
use mchyper_proto::gameplay_1_21_1::{
    ChatMessageC2S, ENTITY_TYPE_PLAYER, PlayerInfoEntry, PlayerInfoRemoveS2C, PlayerInfoUpdateS2C,
    RemoveEntitiesS2C, SetExperienceS2C, SetHealthS2C, SetHeldItemC2S,
    SetPlayerPositionAndRotationC2S, SetPlayerPositionC2S, SetPlayerRotationC2S, SpawnEntityS2C,
    TeleportEntityS2C, UpdateTimeS2C,
};
use mchyper_proto::interaction_1_21_1::{
    BlockEntityDataS2C, ContainerSetContentS2C, InteractAction, InteractEntityC2S, PlayerCommandC2S,
    SetCreativeModeSlotC2S, SwingArmC2S, WireSlot,
};
use mchyper_proto::legacy_1_12_2::{
    ChatMessage112C2S, ChatMessage112S2C, FML_HANDSHAKE_MARKER, ForgeModInfoEntry, Handshake112,
    JoinGame112S2C, KeepAlive112C2S, KeepAlive112S2C, LoginStart112C2S, LoginSuccess112S2C,
    PROTOCOL_1_12_2, PlayerPosLook112S2C, RespawnS2C, SetCompression112S2C, SpawnPosition112S2C,
    build_1_12_2_status_json,
};
use mchyper_proto::modded_sync::{
    ClickContainerC2S, CloseContainerC2S, ContainerSetSlotS2C, OpenScreenS2C, SyncLoader,
};
use mchyper_proto::packets::{
    AcknowledgeFinishConfiguration, BlockUpdate, ChunkDataPacket, Handshake, LoginAcknowledged,
    LoginStart, LoginSuccess, Packet, PingRequest, PongResponse, SetCenterChunk, SetCompression,
    StatusRequest, StatusResponse, SynchronizePlayerPosition,
};
use mchyper_proto::neoforge_1_21_1::{
    CHANNEL_NEOFORGE_CONFIG_FILE, CHANNEL_NEOFORGE_FROZEN_REGISTRY,
    CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED, CHANNEL_NEOFORGE_KNOWN_DATA_MAPS,
    CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY, CHANNEL_NEOFORGE_NETWORK, CommonRegisterPayload,
    CommonVersionPayload, ConfigFilePayload, ConnectionProtocol, FrozenRegistryPayload,
    FrozenRegistrySyncCompletedPayload,
    KnownRegistryDataMapsReplyPayload, ModdedNetworkQueryPayload,
    neoforge_1_21_1_negotiated_burst_with_configs,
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
use mchyper_proto::wire_1_20_1::{
    ChatCommand763C2S, FML3_HANDSHAKE_MARKER, Forge763ModEntry, KeepAlive763C2S, KeepAlive763S2C,
    LoginPlay763S2C, LoginStart763C2S, LoginSuccess763S2C, PROTOCOL_1_20_1, SetCompression763S2C,
    SetDefaultSpawnPosition763S2C, SynchronizePlayerPosition763S2C, SystemChat763S2C,
    build_1_20_1_status_json, minimal_1_20_1_registry_codec_nbt,
};

use mchyper_world::block_entities::{
    BlockEntityItem, BlockEntityRecord, BlockEntityStore, flush_block_entities_cow,
};
use mchyper_world::chunk::{ChunkColumn, PaletteEntry};
use mchyper_world::chunk_save::{
    BlockMutation, ChunkSaveError, FlushReceipt, flush_mutations_cow,
};
use mchyper_world::dimension::DimensionId;
use mchyper_world::entity_sim::{EntityKind, EntityTickReport, EntityWorldSim};
use mchyper_world::islands::{IslandId, IslandRegion, ParallelIslandWorld};
use mchyper_world::level_dat::{LevelDat, load_spawn_chunk_window};
use mchyper_world::lighting::{
    ChunkLightData, block_light_props_for_name, compute_chunk_light, update_light_on_block_change,
};
use mchyper_world::multi_dim_loader::{MultiDimWorld, apply_mutation_to_loaded_chunk};
use mchyper_world::nbt::{NbtCompound, NbtRoot, NbtTag, encode_nbt};
use mchyper_world::playerdata::{PlayerItemStack, PlayerSave};
use mchyper_world::save_coordinator::{
    DimensionSaveBatch, PlayerSaveEntry, WorldSaveReport, WorldSaveRequest, flush_world_atomic,
};
use mchyper_world::sim::{PosKey, WorldSim, pos_key};
use mchyper_world::survival::{
    FurnaceState, ItemStack as SurvivalItemStack, SurvivalPlayer, SurvivalWorld, can_harvest,
    fuel_burn_ticks, smelt_result,
};
use mchyper_world::terrain::TerrainGenerator;

use crate::container_gui::{CHEST_SLOT_COUNT, ContainerWindow};
use crate::pack_runner::DROPIN_SPAWN_SEED;
use crate::layouts_1_21_1;
use crate::mod_be_ticker::{ModBeJarLoadReceipt, ModBeStats, ModBeTicker};
use crate::world_store::WorldStore;

pub use crate::pack_data_sync::{
    BlockStateProtocolTable, ItemProtocolTable, MAX_SYNC_RECIPES, MAX_SYNC_REGISTRY_ENTRIES,
    build_frozen_registry_payloads, build_frozen_registry_payloads_with_layouts,
    build_modded_registry_sync, build_real_1_21_1_recipes, build_real_1_21_1_recipes_with_items,
    build_real_1_21_1_registries, build_real_1_21_1_tags, build_update_recipes,
    discover_dynamic_item_server_configs, registry_entry_counts, vanilla_block_protocol_id,
    vanilla_fluid_protocol_id, vanilla_item_protocol_id,
};
use crate::pack_data_sync::{is_valid_namespaced, trace_wire};

/// Compression threshold negotiated during Login, as in vanilla.
pub const COMPRESSION_THRESHOLD: i32 = 256;
/// Block state written by a finished `PlayerAction` break (air).
pub const BREAK_BLOCK_STATE: i32 = 0;
/// Block state written by a `UseItemOn` place (stone state id 1).
pub const PLACE_BLOCK_STATE: i32 = 1;
/// Default 1.21.1 block state id for `minecraft:chest` (opens GUI on interact).
pub const CHEST_BLOCK_STATE: i32 = 2955;
/// Protocol 1.21.1 window type id for `minecraft:crafting` crafting table.
const CRAFTING_WINDOW_TYPE: i32 = 11;
/// Protocol 1.21.1 window type id for `minecraft:furnace`.
const FURNACE_WINDOW_TYPE: i32 = 13;
/// Keep-alive id issued in the desktop Play join burst.
pub const PLAY_KEEP_ALIVE_ID: i64 = 0x1211_CAFE_0001;
/// Keep-alive id issued in the 1.7.10 Play join burst (32-bit `i32`).
const PLAY_KEEP_ALIVE_1710_ID: i32 = 0x1710_CAFE;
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
/// NeoForge modded-network setup channel name (`neoforge:network`).
pub const CHANNEL_NEOFORGE_NETWORK_NAME: &str = "neoforge:network";
/// Common-networking version channel name.
pub const CHANNEL_COMMON_VERSION_NAME: &str = "c:version";
/// Common-networking register channel name.
pub const CHANNEL_COMMON_REGISTER_NAME: &str = "c:register";
/// Client brand channel name.
pub const CHANNEL_MINECRAFT_BRAND: &str = "minecraft:brand";
/// Fabric registry-sync channel name.
pub const CHANNEL_FABRIC_REGISTRY_SYNC: &str = "fabric:registry/sync";

mod fabric_sync;
#[cfg(test)]
mod fabric_wire;
mod menu;

#[derive(Clone)]
struct PeerEntry {
    menu: menu::Menu,
    entity_id: i32,
    uuid: [u8; 16],
    username: String,
    pos: [f64; 3],
    rotation: [f32; 2],
    on_ground: bool,
    sneaking: bool,
    sprinting: bool,
    selected_item_slot: i32,
    creative_slots: BTreeMap<i16, WireSlot>,
    health: f32,
    xp_level: i32,
    writer: PeerWriter,
    player_save: Option<PlayerSave>,
    is_real_client: bool,
}

struct VanillaState {
    blocks_by_dim: BTreeMap<DimensionId, HashMap<WireBlockPos, i32>>,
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
    pending_mutations_by_dim: BTreeMap<DimensionId, Vec<BlockMutation>>,
    last_flush_receipt: Option<FlushReceipt>,
    total_flushed_chunks: usize,
    total_flushed_blocks: usize,
    block_entities_by_dim: BTreeMap<DimensionId, BlockEntityStore>,
    dirty_be_by_dim: BTreeMap<DimensionId, BTreeSet<PosKey>>,
    total_flushed_block_entities: usize,
    item_id_to_wire: HashMap<String, i32>,
    wire_to_item_id: HashMap<i32, String>,
    arm_swings: u64,
    player_commands: u64,
    entity_interactions: u64,
    creative_slot_updates: u64,
    peers: HashMap<i32, PeerEntry>,
    telemetry: TickTelemetry,
    next_telemetry_tick: u64,
    live_ticks_executed: u64,
    joins_1_7_10: u64,
    legacy_1_12_2_joins: u64,
    fml_handshakes: u64,
    joins_1_20_1: u64,
    fml3_handshakes: u64,
    joins_26_x: u64,
    pings_26_x: u64,
    lighting_updates: u64,
    loaded_chunks: HashMap<ChunkPos, ChunkColumn>,
    chunk_lights: HashMap<ChunkPos, ChunkLightData>,
    dimension_switches: u64,
    dim_chunks_streamed: u64,
    dynamic_chunks_streamed: u64,
    multi_dim_world_dir: Option<PathBuf>,
    multi_dim_attempted: bool,
    multi_dim: Option<MultiDimWorld>,
    entity_sim: EntityWorldSim,
    last_entity_report: Option<EntityTickReport>,
    total_entity_f10_skips: u64,
    total_entity_moves: u64,
    survival: SurvivalWorld,
    survival_keep_alive_seq: i64,
    mod_be_ticker: ModBeTicker,
}

impl VanillaState {
    fn record_internal_tick(
        &mut self,
        world_islands_us: u64,
        native_mods_us: u64,
        network_us: u64,
        lighting_us: u64,
        save_flush_us: u64,
    ) {
        let tick = self.next_telemetry_tick;
        self.next_telemetry_tick = self.next_telemetry_tick.saturating_add(1);
        let total_us = world_islands_us
            .saturating_add(native_mods_us)
            .saturating_add(network_us)
            .saturating_add(lighting_us)
            .saturating_add(save_flush_us)
            .max(1);
        self.telemetry.record_tick(TickSample {
            tick,
            total_us,
            world_islands_us,
            native_mods_us,
            network_us,
            lighting_us,
            save_flush_us,
        });
    }

    fn record_chunk_activity(&mut self, dim: &DimensionId, chunk: ChunkPos, cost_us: u64) {
        let entities = u32::try_from(self.peers.len()).unwrap_or(u32::MAX);
        let block_entities = u32::try_from(
            self.block_entities_by_dim
                .get(dim)
                .map_or(0, |store| {
                    store
                        .records
                        .keys()
                        .filter(|key| BlockPos::new(key.0, key.1, key.2).chunk() == chunk)
                        .count()
                }),
        )
        .unwrap_or(u32::MAX);
        self.telemetry
            .record_chunk_cost(chunk, cost_us.max(1), entities, block_entities);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Handshaking,
    Status,
    Status1710,
    Status112,
    Status763,
    Status26x,
    Login,
    Login1710,
    Login112,
    Login763,
    AwaitKnownPacks,
    AwaitFinishAck,
    Play,
    Play1710,
    Play112,
    Play763,
}

/// Configuration for [`VanillaSessionServer::start_with_config`].
/// Defaults reproduce the historical hardcoded session exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VanillaSessionConfig {
    /// Mod payloads backed by installed handlers. Client offers cannot add handlers.
    pub mod_payloads: Vec<(ConnectionProtocol, mchyper_proto::neoforge_1_21_1::ModdedNetworkComponent)>,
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
    /// plugin). Built-in `/tps`, `/profiler`, `/spark`, `/entities`, `/mc-hyper`, and
    /// `/plugins` are always answered and take precedence over this map.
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
    /// (`UseItemOnC2S` -> `"minecraft:stone"`), plus `playerdata/<uuid>.dat`
    /// saving. Flushed on `/save-all`, player disconnect, and clean
    /// `shutdown()` / `stop()`. Default is `false` (strictly read-only).
    pub save_world: bool,
    /// Enables live multiplayer visibility (`PlayerInfoUpdateS2C`,
    /// `SpawnEntityS2C`, `TeleportEntityS2C`, `RemoveEntitiesS2C`,
    /// `PlayerInfoRemoveS2C`), survival status packets (`SetHealthS2C`,
    /// `SetExperienceS2C`, `UpdateTimeS2C`), and broadcast `ChatMessageC2S`.
    /// Default is `false` so single-client exact packet-sequence tests
    /// remain unchanged.
    pub multiplayer_visibility: bool,
    /// Opt-in background tick loop interval in milliseconds (e.g.
    /// `Some(50)` for real 20 TPS, or `Some(5)` in tests). When `Some(ms)`
    /// (clamped to `>= 1`), spawns a background ticker thread that steps a
    /// lightweight `ParallelIslandWorld` + `NativeModExecutor` and records
    /// live `TickSample`s into [`TickTelemetry`]. Default is `None`.
    pub live_tick_interval_ms: Option<u64>,
    /// Enables live Survival broadcasts (periodic `PlayKeepAliveS2C` /
    /// `UpdateTimeS2C`, dropped-item `SpawnEntityS2C` / `RemoveEntitiesS2C`,
    /// and hotbar `ContainerSetSlotS2C` pickup sync) from the background
    /// ticker and block-break handling. Default is `false` so existing
    /// exact packet-sequence tests see no unsolicited packets; peers with
    /// `saw_real_client_config` (real Mojang clients) are always eligible
    /// when a live ticker is running.
    pub survival_broadcasts: bool,
    /// Mod `.jar` paths loaded on startup into the live block-entity
    /// ticker (`ModBeTicker`). Empty by default.
    pub mod_jars: Vec<PathBuf>,
    /// All jars were selected from the installed Fabric server profile.
    pub discovered_fabric: bool,
    /// Launch directory supplied to the installed Fabric Loader.
    pub fabric_game_dir: Option<PathBuf>,
    /// Directories of jars indexed lazily by `PlatformClassIndex` so
    /// unshimmed sibling mod and platform library classes lift on demand.
    /// Empty by default.
    pub platform_lib_dirs: Vec<PathBuf>,
    /// Additional structurally discovered server config names (e.g.
    /// `"<ns>/<item>.toml"`) seeded with minimal `b"\n"` defaults during
    /// NeoForge config sync. Real on-disk files always take precedence.
    pub extra_server_configs: Vec<String>,
}

impl Default for VanillaSessionConfig {
    fn default() -> Self {
        Self {
            mod_payloads: Vec::new(),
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
            multiplayer_visibility: false,
            live_tick_interval_ms: None,
            survival_broadcasts: false,
            mod_jars: Vec::new(),
            discovered_fabric: false,
            fabric_game_dir: None,
            platform_lib_dirs: Vec::new(),
            extra_server_configs: Vec::new(),
        }
    }
}

/// Settings threaded into every connection handler.
#[derive(Debug, Clone)]
#[cfg_attr(test, derive(Default))]
struct SessionSettings {
    mod_payloads: Vec<(ConnectionProtocol, mchyper_proto::neoforge_1_21_1::ModdedNetworkComponent)>,
    loader_network: Option<mchyper_mmt::network::Network>,
    view_distance: i32,
    limits: Arc<ItemLimits>,
    catalog: Option<Vec<RegistryDataS2C>>,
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
    multiplayer_visibility: bool,
    survival_broadcasts: bool,
    world_dir: PathBuf,
    /// Original configured pack/world directory (`None` for a generated
    /// temp world); used to discover on-disk server configs.
    configured_world_dir: Option<PathBuf>,
    /// Structurally derived additional server config names seeded with
    /// minimal defaults when no on-disk file exists.
    extra_server_configs: Vec<String>,
    /// Server config names captured from live mod `<clinit>` calls to
    /// `ModContainer.registerConfig` during startup.
    registered_server_configs: Vec<String>,
    /// Executed `DeferredRegister` entries captured from live mod
    /// `<clinit>` calls during startup, grouped by canonical registry
    /// id. Used to build per-connection frozen registry payloads and
    /// item protocol tables; empty when no executed mod registrations
    /// were captured.
    captured_mod_registries: BTreeMap<String, Vec<String>>,
    direct_placements: BTreeMap<String, Option<String>>,
    /// Materialized `StateDefinition` layouts (`state_count`, `default_offset`)
    /// captured by running each registered modded block's constructor and
    /// `createBlockStateDefinition`.
    captured_block_states: BTreeMap<String, ModdedBlockStateLayout>,
    own_world: bool,
    region_dir: PathBuf,
    flush_lock: Arc<Mutex<()>>,
}

/// Live Vanilla 1.21.1 session server on an ephemeral loopback port.
pub struct VanillaSessionServer {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
    ticker_thread: Option<std::thread::JoinHandle<()>>,
    ticker_wake: Arc<(Mutex<bool>, Condvar)>,
    live_ticks_executed: Arc<AtomicU64>,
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
        "{{\"version\":{{\"name\":\"1.21.1\",\"protocol\":767}},\"players\":{{\"max\":{max_players},\"online\":{online}}},\"description\":{{\"text\":\"{}\"}},\"enforcesSecureChat\":false}}",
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
    let nested_world = world_dir.join("world").join("region");
    if nested_world.is_dir() {
        return nested_world;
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

/// Clientbound `ForgetLevelChunk` packet id (1.21.1 Play `0x21`).
const FORGET_LEVEL_CHUNK_PACKET_ID: i32 = 0x21;
/// Lowest wire section Y in the 1.21.1 `-4..=19` section order.
const MIN_WIRE_SECTION_Y: i32 = -4;
/// Number of wire light-mask sections (`-5..=20`).
const WIRE_SECTION_COUNT: i32 = 26;

/// Builds a wire chunk packet whose sky/block light masks are derived
/// directly from the baked [`compute_chunk_light`] nibble arrays, in
/// exact Minecraft 1.21.1 light-section order (`light_sec -5..=20`,
/// bit `light_sec - (MIN_WIRE_SECTION_Y - 1)` = `0..26`): a present
/// section carries its 2,048-byte nibble array, an all-zero or absent
/// section is marked empty, section `20` above the world is full
/// skylight (`0xFF` x 2048) when skylight exists, and section `-5`
/// below bedrock is empty.
fn chunk_packet_from_column(column: &ChunkColumn, has_skylight: bool) -> ChunkDataPacket {
    chunk_packet_from_column_with_lookup(column, has_skylight, 0, |entry| {
        lookup_default_state_id(&entry.name)
    })
}

fn chunk_packet_from_column_with_table(
    column: &ChunkColumn,
    has_skylight: bool,
    plains_id: i32,
    table: &BlockStateProtocolTable,
) -> ChunkDataPacket {
    chunk_packet_from_column_with_lookup(column, has_skylight, plains_id, |entry| {
        let vanilla = lookup_default_state_id(&entry.name);
        if vanilla > 0 || entry.name == "minecraft:air" {
            vanilla
        } else {
            table.mod_state_id(&entry.name, &entry.properties).unwrap_or(0)
        }
    })
}

fn chunk_packet_from_column_with_lookup<F>(
    column: &ChunkColumn,
    has_skylight: bool,
    plains_id: i32,
    lookup: F,
) -> ChunkDataPacket
where
    F: Fn(&PaletteEntry) -> i32,
{
    let light = compute_chunk_light(column, has_skylight);
    let mut sky_word: i64 = 0;
    let mut empty_sky_word: i64 = 0;
    let mut block_word: i64 = 0;
    let mut empty_block_word: i64 = 0;
    let mut sky_light_arrays: Vec<Vec<u8>> = Vec::new();
    let mut block_light_arrays: Vec<Vec<u8>> = Vec::new();
    for light_sec in MIN_WIRE_SECTION_Y - 1..=20 {
        let bit = light_sec - (MIN_WIRE_SECTION_Y - 1);
        debug_assert!((0..WIRE_SECTION_COUNT).contains(&bit));
        let mask = 1i64 << bit;
        // Sky light.
        if light_sec == 20 && has_skylight {
            sky_word |= mask;
            sky_light_arrays.push(vec![0xFFu8; 2048]);
        } else if light_sec == -5 {
            empty_sky_word |= mask;
        } else if let Some(section) = light
            .sky
            .iter()
            .find(|(idx, _)| idx.get() == light_sec)
            .map(|(_, section)| section)
        {
            if section.as_bytes().iter().any(|byte| *byte != 0) {
                sky_word |= mask;
                sky_light_arrays.push(section.as_bytes().to_vec());
            } else {
                empty_sky_word |= mask;
            }
        } else {
            empty_sky_word |= mask;
        }
        // Block light.
        if light_sec == -5 || light_sec == 20 {
            empty_block_word |= mask;
        } else if let Some(section) = light
            .block
            .iter()
            .find(|(idx, _)| idx.get() == light_sec)
            .map(|(_, section)| section)
        {
            if section.as_bytes().iter().any(|byte| *byte != 0) {
                block_word |= mask;
                block_light_arrays.push(section.as_bytes().to_vec());
            } else {
                empty_block_word |= mask;
            }
        } else {
            empty_block_word |= mask;
        }
    }
    debug_assert_eq!(sky_light_arrays.len(), sky_word.count_ones() as usize);
    debug_assert_eq!(block_light_arrays.len(), block_word.count_ones() as usize);
    debug_assert_eq!(sky_word & empty_sky_word, 0);
    debug_assert_eq!(block_word & empty_block_word, 0);
    fn word_vec(word: i64) -> Vec<i64> {
        if word == 0 { Vec::new() } else { vec![word] }
    }
    ChunkDataPacket {
        chunk_x: column.pos.x,
        chunk_z: column.pos.z,
        heightmaps_nbt: vec![0x0A, 0x00],
        section_data: column.sections.iter()
            .flat_map(|section| section.encode_wire_states_1_21_1(&lookup, plains_id))
            .collect(),
        block_entity_count: 0,
        sky_light_mask: word_vec(sky_word),
        block_light_mask: word_vec(block_word),
        empty_sky_light_mask: word_vec(empty_sky_word),
        empty_block_light_mask: word_vec(empty_block_word),
        sky_light_arrays,
        block_light_arrays,
    }
}

fn packets_and_columns_from_store(store: &WorldStore) -> (Vec<ChunkDataPacket>, Vec<ChunkColumn>) {
    let mut packets = Vec::new();
    let mut columns = Vec::new();
    for pos in store.loaded_chunk_positions() {
        if let Some(column) = store.decode_chunk(pos) {
            packets.push(chunk_packet_from_column(&column, true));
            columns.push(column);
        }
    }
    // Center chunk first so SetCenterChunk matches the first burst.
    packets.sort_by_key(|p| (p.chunk_x.abs() + p.chunk_z.abs(), p.chunk_x, p.chunk_z));
    (packets, columns)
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

fn packets_from_columns_with_table(
    columns: &[ChunkColumn],
    center: mchyper_core::ChunkPos,
    has_skylight: bool,
    plains_id: i32,
    table: &BlockStateProtocolTable,
) -> Vec<ChunkDataPacket> {
    let mut packets: Vec<ChunkDataPacket> = columns
        .iter()
        .map(|column| chunk_packet_from_column_with_table(column, has_skylight, plains_id, table))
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

/// Encodes decoded spawn-window columns as wire chunk packets,
/// sorted by Manhattan distance from `center` (center chunk first).
fn packets_from_columns(
    columns: &[ChunkColumn],
    center: mchyper_core::ChunkPos,
    has_skylight: bool,
) -> Vec<ChunkDataPacket> {
    let mut packets: Vec<ChunkDataPacket> = columns
        .iter()
        .map(|column| chunk_packet_from_column(column, has_skylight))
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
/// chunk window. Read-only; `None` when absent/unreadable
/// or the window is empty so callers fall back to `WorldStore`.
fn level_dat_spawn_packets(
    world_dir: &Path,
    config: &mut VanillaSessionConfig,
    radius: i32,
) -> Option<(Vec<ChunkDataPacket>, Vec<ChunkColumn>)> {
    let level = LevelDat::read_from_file(&world_dir.join("level.dat")).ok()?;
    config.spawn_pos = (level.spawn_x, level.spawn_y, level.spawn_z);
    let center = level.spawn_chunk();
    let columns = load_spawn_chunk_window(world_dir, center, radius).ok()?;
    if columns.is_empty() {
        return None;
    }
    let packets = packets_from_columns(&columns, center, true);
    if packets.is_empty() {
        None
    } else {
        Some((packets, columns))
    }
}

/// Generates a procedural spawn neighborhood into a fresh temp world
/// and returns its directory, streamable chunk packets, and columns.
fn temp_world_packets(
    spawn_radius: i32,
) -> Result<(PathBuf, Vec<ChunkDataPacket>, Vec<ChunkColumn>), io::Error> {
    let dir = temp_world_dir();
    let mut store = WorldStore::open(&dir).map_err(|e| io::Error::other(e.to_string()))?;
    store
        .ensure_spawn_chunks(0x05EE_D767, spawn_radius)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let (packets, columns) = packets_and_columns_from_store(&store);
    if packets.is_empty() {
        return Err(io::Error::other("world produced no streamable chunks"));
    }
    Ok((dir, packets, columns))
}

/// Generic smelting output lookup: prefers `minecraft:smelting` recipes
/// present in the extracted content registry (mod/JAR data), falling back
/// to the built-in 1.21.1 survival table when absent.
fn furnace_smelt_output(
    registry: Option<&PackContentRegistry>,
    item_id: &str,
) -> Option<String> {
    if let Some(registry) = registry {
        for entry in &registry.recipes {
            if entry.recipe_type != "minecraft:smelting" || entry.result_item.is_empty() {
                continue;
            }
            let matches = entry.ingredient_keys.iter().any(|key| {
                registry
                    .resolve_ingredient_items(key)
                    .iter()
                    .any(|resolved| resolved == item_id)
            });
            if matches {
                return Some(entry.result_item.clone());
            }
        }
    }
    smelt_result(item_id).map(str::to_owned)
}

/// One furnace tick using the content-registry smelting lookup with the
/// built-in table as fallback. Mirrors `FurnaceState::tick` state machine.
fn tick_furnace_generic(
    furnace: &mut FurnaceState,
    registry: Option<&PackContentRegistry>,
) -> u32 {
    let Some(input) = furnace.input.as_ref() else {
        furnace.cook_ticks = 0;
        if furnace.burn_ticks_remaining > 0 {
            furnace.burn_ticks_remaining -= 1;
        }
        return 0;
    };
    let Some(result) = furnace_smelt_output(registry, &input.item_id) else {
        furnace.cook_ticks = 0;
        if furnace.burn_ticks_remaining > 0 {
            furnace.burn_ticks_remaining -= 1;
        }
        return 0;
    };
    let can_accept = match &furnace.output {
        None => true,
        Some(out) => out.item_id == result && out.count < out.max_stack,
    };
    if !can_accept {
        return 0;
    }
    if furnace.burn_ticks_remaining == 0 {
        let Some(fuel) = furnace.fuel.as_mut() else {
            furnace.cook_ticks = 0;
            return 0;
        };
        let burn = fuel_burn_ticks(&fuel.item_id);
        if burn == 0 {
            furnace.cook_ticks = 0;
            return 0;
        }
        fuel.count -= 1;
        if fuel.count == 0 {
            furnace.fuel = None;
        }
        furnace.burn_ticks_remaining = burn;
        furnace.burn_ticks_total = burn;
    }
    furnace.burn_ticks_remaining -= 1;
    furnace.cook_ticks += 1;
    if furnace.cook_ticks < furnace.cook_ticks_total.max(1) {
        return 0;
    }
    furnace.cook_ticks = 0;
    if let Some(input) = furnace.input.as_mut() {
        input.count -= 1;
        if input.count == 0 {
            furnace.input = None;
        }
    }
    match furnace.output.as_mut() {
        Some(out) => out.count += 1,
        None => furnace.output = Some(SurvivalItemStack::new(result, 1)),
    }
    1
}

fn tick_furnaces_with_registry(
    furnaces: &mut HashMap<BlockPos, FurnaceState>,
    registry: Option<&PackContentRegistry>,
) -> u32 {
    let mut smelted = 0_u32;
    for furnace in furnaces.values_mut() {
        smelted += tick_furnace_generic(furnace, registry);
    }
    smelted
}

/// Extracts a base-JAR-only content registry (no pack folder scanned) by
/// pointing the extractor at a fresh empty temporary pack directory.
fn extract_base_only_content_registry(base_jars: &[PathBuf]) -> Option<PackContentRegistry> {
    static NEXT_BASE_EXTRACT_SEQ: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(0);
    let seq = NEXT_BASE_EXTRACT_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-vanilla-base-content-{}-{nanos}-{seq}",
        std::process::id()
    ));
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }
    let result = extract_pack_content_registry_with_base_jars(&dir, base_jars);
    let _ = std::fs::remove_dir_all(&dir);
    match result {
        Ok(registry) => Some(registry),
        Err(err) => {
            eprintln!("vanilla base content extraction failed soft: {err}");
            None
        }
    }
}

fn temp_world_dir() -> PathBuf {
    static NEXT_TEMP_WORLD_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = NEXT_TEMP_WORLD_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!(
        "mchyper-vanilla-session-{}-{nanos}-{seq}",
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

    pub(crate) fn start_dropin(config: VanillaSessionConfig, distance: i32) -> Result<Self, io::Error> {
        Self::start_with_config_inner(config, distance.clamp(2, 32))
    }

    fn start_with_config_inner(
        mut config: VanillaSessionConfig,
        spawn_radius: i32,
    ) -> Result<Self, io::Error> {
        // `--serve --vanilla` boots without an explicit registry still ingest
        // real vanilla/loader base data JARs when present on disk, so vanilla
        // mode streams real JAR recipes/tags instead of hand-typed starter lists.
        if config.content_registry.is_none() {
            let base_jars =
                discover_vanilla_base_jars(config.world_dir.as_deref(), &config.platform_lib_dirs);
            if !base_jars.is_empty()
                && let Some(registry) = extract_base_only_content_registry(&base_jars)
            {
                config.content_registry = Some(Arc::new(registry));
            }
        }
        // Real level.dat spawn + spawn-centered window when present
        // (read-only); sets config.spawn_pos for the join burst.
        let level_packets = match config.world_dir.clone() {
            Some(world_dir) => level_dat_spawn_packets(&world_dir, &mut config, spawn_radius),
            None => None,
        };
        // A missing save uses the small temporary fallback, never writes generated
        // terrain into a player's installation.
        let spawn_radius = if level_packets.is_some() { spawn_radius } else { spawn_radius.min(2) };
        let (dir, own_world, packets, columns) = if let Some((packets, columns)) = level_packets {
            (
                config.world_dir.clone().unwrap_or_default(),
                false,
                packets,
                columns,
            )
        } else if config.read_only_pack {
            match config.world_dir.as_deref().filter(|dir| dir_has_mca(dir)) {
                Some(pack_world) => {
                    // Read-only open: existing .mca chunks only, no
                    // ensure/generate writes into the pack folder.
                    let store = WorldStore::open(pack_world)
                        .map_err(|e| io::Error::other(e.to_string()))?;
                    let (packets, columns) = packets_and_columns_from_store(&store);
                    if packets.is_empty() {
                        let (dir, packets, columns) = temp_world_packets(spawn_radius)?;
                        (dir, true, packets, columns)
                    } else {
                        (pack_world.to_path_buf(), false, packets, columns)
                    }
                }
                None => {
                    let (dir, packets, columns) = temp_world_packets(spawn_radius)?;
                    (dir, true, packets, columns)
                }
            }
        } else if let Some(world_dir) = config.world_dir.as_deref() {
            let mut store =
                WorldStore::open(world_dir).map_err(|e| io::Error::other(e.to_string()))?;
            store
                .ensure_spawn_chunks(0x05EE_D767, spawn_radius)
                .map_err(|e| io::Error::other(e.to_string()))?;
            let (packets, columns) = packets_and_columns_from_store(&store);
            if packets.is_empty() {
                return Err(io::Error::other("world produced no streamable chunks"));
            }
            (world_dir.to_path_buf(), false, packets, columns)
        } else {
            let (dir, packets, columns) = temp_world_packets(spawn_radius)?;
            (dir, true, packets, columns)
        };
        let bind = config.bind_addr.clone();
        Self::bind_with_chunks(&bind, config, dir, own_world, packets, columns, spawn_radius.max(2))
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
        initial_columns: Vec<ChunkColumn>,
        view_distance: i32,
    ) -> Result<Self, io::Error> {
        let boot_start = Instant::now();
        let catalog = crate::pack_data_sync::load_inline_registries()?;
        let report = std::env::current_exe()?.with_file_name("1.21.1.items.json");
        let limits = match ItemLimits::load(&report) {
            Ok(limits) => limits,
            Err(error) if error.kind() == io::ErrorKind::NotFound => ItemLimits::default(),
            Err(error) => return Err(error),
        };
        let listener = TcpListener::bind(bind)?;
        let addr = listener.local_addr()?;
        let region_dir = resolve_region_dir(&world_dir);
        let block_entities = if region_dir.is_dir() {
            match BlockEntityStore::load_from_region_dir(&region_dir, 256) {
                Ok(store) => store,
                Err(err) => {
                    eprintln!(
                        "vanilla session block entity hydration from {} failed: {err}",
                        region_dir.display()
                    );
                    BlockEntityStore::new()
                }
            }
        } else {
            BlockEntityStore::new()
        };
        let boot_us = u64::try_from(boot_start.elapsed().as_micros())
            .unwrap_or(u64::MAX)
            .max(1);
        let mut telemetry = TickTelemetry::new(100);
        telemetry.record_tick(TickSample {
            tick: 0,
            total_us: boot_us,
            world_islands_us: boot_us,
            native_mods_us: 0,
            network_us: 0,
            lighting_us: 0,
            save_flush_us: 0,
        });
        let multi_dim_world_dir = config
            .world_dir
            .as_deref()
            .filter(|dir| dir.is_dir())
            .map(Path::to_path_buf);
        let mut block_entities_by_dim = BTreeMap::new();
        block_entities_by_dim.insert(DimensionId::overworld(), block_entities);
        let loaded_chunks: HashMap<ChunkPos, ChunkColumn> = initial_columns
            .into_iter()
            .map(|col| (col.pos, col))
            .collect();
        let flush_lock = Arc::new(Mutex::new(()));
        let mut mod_be_ticker = ModBeTicker::for_game(
            mchyper_proto::version_adapter::SupportedProtocol::V1_21_1,
        );
        if !config.mod_jars.is_empty() && !config.platform_lib_dirs.is_empty() {
            let dirs: Vec<&Path> = config
                .platform_lib_dirs
                .iter()
                .map(PathBuf::as_path)
                .collect();
            let index = PlatformClassIndex::from_dirs(&dirs);
            mod_be_ticker
                .set_platform_index(Arc::new(index))
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        }
        if !config.mod_jars.is_empty() && let Some(path) = &config.fabric_game_dir {
            mod_be_ticker
                .bind_fabric_game_directory(path)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        }
        mod_be_ticker
            .load_session_jars(&config.mod_jars, config.discovered_fabric)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        let _mod_init_receipt = mod_be_ticker.run_loaded_mod_initializers();
        let registered_server_configs = mod_be_ticker.registered_server_configs().to_vec();
        let captured_mod_registries = mod_be_ticker.session_registry_entries();
        let captured_block_states = mod_be_ticker.registered_block_states().clone();
        let direct_placements = mod_be_ticker.direct_placements();
        let state = Arc::new(Mutex::new(VanillaState {
            blocks_by_dim: BTreeMap::new(),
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
            pending_mutations_by_dim: BTreeMap::new(),
            last_flush_receipt: None,
            total_flushed_chunks: 0,
            total_flushed_blocks: 0,
            block_entities_by_dim,
            dirty_be_by_dim: BTreeMap::new(),
            total_flushed_block_entities: 0,
            item_id_to_wire: HashMap::new(),
            wire_to_item_id: HashMap::new(),
            arm_swings: 0,
            player_commands: 0,
            entity_interactions: 0,
            creative_slot_updates: 0,
            peers: HashMap::new(),
            telemetry,
            next_telemetry_tick: 1,
            live_ticks_executed: 0,
            joins_1_7_10: 0,
            legacy_1_12_2_joins: 0,
            fml_handshakes: 0,
            joins_1_20_1: 0,
            fml3_handshakes: 0,
            joins_26_x: 0,
            pings_26_x: 0,
            lighting_updates: 0,
            loaded_chunks,
            chunk_lights: HashMap::new(),
            dimension_switches: 0,
            dim_chunks_streamed: 0,
            dynamic_chunks_streamed: 0,
            multi_dim_world_dir,
            multi_dim_attempted: false,
            multi_dim: None,
            entity_sim: EntityWorldSim::new(),
            last_entity_report: None,
            total_entity_f10_skips: 0,
            total_entity_moves: 0,
            survival: SurvivalWorld::new(),
            survival_keep_alive_seq: 0,
            mod_be_ticker,
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let ticker_wake = Arc::new((Mutex::new(false), Condvar::new()));
        let live_ticks_executed = Arc::new(AtomicU64::new(0));
        let ticker_thread = config.live_tick_interval_ms.map(|raw_ms| {
            let interval = Duration::from_millis(raw_ms.max(1));
            let ticker_shutdown = Arc::clone(&shutdown);
            let ticker_state = Arc::clone(&state);
            let ticker_wake_handle = Arc::clone(&ticker_wake);
            let ticker_counter = Arc::clone(&live_ticks_executed);
            let ticker_survival_broadcasts = config.survival_broadcasts;
            let ticker_content_registry = config.content_registry.clone();
            let spawn_chunk = ChunkPos::new(
                config.spawn_pos.0.div_euclid(16),
                config.spawn_pos.2.div_euclid(16),
            );
            std::thread::spawn(move || {
                let mut island_world = ParallelIslandWorld::new(vec![IslandRegion::new(
                    IslandId(0),
                    vec![spawn_chunk],
                    WorldSim::new(),
                    Vec::new(),
                )]);
                let hooks = register_mc_and_extended_hooks(
                    mc_thunk_hooks(),
                    opt_host_hooks(),
                    register_all_extended_hooks(),
                );
                let mut native_executor =
                    NativeModExecutor::with_host_hooks(BTreeSet::new(), hooks);
                let mut mc_runtime = McRuntime::new();

                while !ticker_shutdown.load(Ordering::SeqCst) {
                    let island_start = Instant::now();
                    let _island_report = island_world.step_sequential();
                    let world_islands_us = u64::try_from(island_start.elapsed().as_micros())
                        .unwrap_or(u64::MAX)
                        .max(1);

                    let mod_start = Instant::now();
                    let _mod_report = native_executor.step_tick(&mut mc_runtime);
                    let native_mods_us = u64::try_from(mod_start.elapsed().as_micros())
                        .unwrap_or(u64::MAX)
                        .max(1);

                    // Survival outbound packets collected under the state
                    // lock and sent only after it is released.
                    let mut survival_removes: Vec<(PeerWriter, Vec<i32>)> = Vec::new();
                    let mut survival_slots: Vec<(PeerWriter, ContainerSetSlotS2C)> = Vec::new();
                    let mut survival_healths: Vec<(PeerWriter, SetHealthS2C)> = Vec::new();
                    let mut survival_times: Vec<PeerWriter> = Vec::new();
                    let mut survival_time_packet: Option<UpdateTimeS2C> = None;
                    let mut survival_keep_alives: Vec<(PeerWriter, i64)> = Vec::new();
                    if let Ok(mut guard) = ticker_state.lock() {
                        let mut total_islands_us = world_islands_us;
                        // Live Survival tick: snapshot drops/inventories,
                        // tick with chunk-backed solidity, then diff for
                        // magnet pickups to sync hotbars + despawn drops.
                        {
                            let drops_before: Vec<i32> =
                                guard.survival.drops.iter().map(|d| d.entity_id).collect();
                            let vitals_before: BTreeMap<i32, (f32, i32)> = guard
                                .survival
                                .players
                                .iter()
                                .map(|(id, p)| (*id, (p.health, p.food)))
                                .collect();
                            let inv_before: BTreeMap<i32, Vec<Option<(String, u32)>>> = guard
                                .survival
                                .players
                                .iter()
                                .map(|(id, p)| {
                                    (
                                        *id,
                                        p.inventory
                                            .iter()
                                            .map(|s| {
                                                s.as_ref()
                                                    .filter(|st| !st.is_empty())
                                                    .map(|st| (st.item_id.clone(), st.count))
                                            })
                                            .collect(),
                                    )
                                })
                                .collect();
                            // `SurvivalWorld::tick` advances the world clock,
                            // calls `tick_hunger_and_regen` for every player,
                            // and steps drop physics/pickup. Furnaces tick
                            // locally with content-registry smelting lookup.
                            let furnaces = std::mem::take(&mut guard.survival.furnaces);
                            let mut survival = std::mem::take(&mut guard.survival);
                            let mut events =
                                survival.tick(|x, y, z| block_is_solid(&guard, x, y, z));
                            survival.furnaces = furnaces;
                            events.smelted_items += tick_furnaces_with_registry(
                                &mut survival.furnaces,
                                ticker_content_registry.as_deref(),
                            );
                            guard.survival = survival;
                            let eligible_writers: Vec<PeerWriter> = guard
                                .peers
                                .values()
                                .filter(|p| ticker_survival_broadcasts || p.is_real_client)
                                .map(|p| p.writer.clone())
                                .collect();
                            // Unsolicited SetHealthS2C only when health/food
                            // actually changed, for eligible peers.
                            for (player_id, (health_before, food_before)) in &vitals_before {
                                let Some(player) = guard.survival.players.get(player_id) else {
                                    continue;
                                };
                                if (player.health - health_before).abs() <= f32::EPSILON
                                    && player.food == *food_before
                                {
                                    continue;
                                }
                                let packet = SetHealthS2C {
                                    health: player.health,
                                    food: player.food,
                                    saturation: player.saturation,
                                };
                                let Some(writer) = guard
                                    .peers
                                    .get_mut(player_id)
                                    .filter(|p| {
                                        ticker_survival_broadcasts || p.is_real_client
                                    })
                                    .map(|p| {
                                        p.health = packet.health;
                                        p.writer.clone()
                                    })
                                else {
                                    continue;
                                };
                                survival_healths.push((writer, packet));
                            }
                            if events.picked_up_items > 0 || events.despawned_drops > 0 {
                                let after_ids: BTreeSet<i32> = guard
                                    .survival
                                    .drops
                                    .iter()
                                    .map(|d| d.entity_id)
                                    .collect();
                                let removed: Vec<i32> = drops_before
                                    .iter()
                                    .copied()
                                    .filter(|id| !after_ids.contains(id))
                                    .collect();
                                if !removed.is_empty() {
                                    for writer in &eligible_writers {
                                        survival_removes.push((writer.clone(), removed.clone()));
                                    }
                                }
                                for (player_id, before_slots) in &inv_before {
                                    let Some(player) =
                                        guard.survival.players.get(player_id).cloned()
                                    else {
                                        continue;
                                    };
                                    let Some(peer_writer) = guard
                                        .peers
                                        .get(player_id)
                                        .filter(|p| ticker_survival_broadcasts || p.is_real_client)
                                        .map(|p| p.writer.clone())
                                    else {
                                        continue;
                                    };
                                    for (idx, (now, was)) in player
                                        .inventory
                                        .iter()
                                        .zip(before_slots.iter())
                                        .enumerate()
                                    {
                                        let now_pair = now
                                            .as_ref()
                                            .filter(|s| !s.is_empty())
                                            .map(|s| (s.item_id.clone(), s.count));
                                        if now_pair.as_ref() != was.as_ref() {
                                            let wire_slot = container_slot_for_inventory(idx);
                                            let (count, item_id) = match now {
                                                Some(s) if !s.is_empty() => (
                                                    i32::try_from(s.count).unwrap_or(i32::MAX),
                                                    Some(resolve_or_register_wire_item_id(
                                                        &mut guard,
                                                        &s.item_id,
                                                    )),
                                                ),
                                                _ => (0, None),
                                            };
                                            survival_slots.push((
                                                peer_writer.clone(),
                                                ContainerSetSlotS2C {
                                                    window_id: 0,
                                                    state_id: 0,
                                                    slot: wire_slot,
                                                    item_count: count,
                                                    item_id,
                                                },
                                            ));
                                        }
                                    }
                                }
                            }
                            // Periodic clock/keep-alive for eligible peers
                            // only (real clients always, others only when
                            // survival_broadcasts is on). `tick_no` is the
                            // tick about to be counted below.
                            let tick_no = guard.live_ticks_executed.saturating_add(1);
                            if tick_no.is_multiple_of(20) && !eligible_writers.is_empty() {
                                survival_time_packet = Some(UpdateTimeS2C {
                                    world_age: i64::try_from(guard.survival.clock.world_age)
                                        .unwrap_or(i64::MAX),
                                    time_of_day: i64::try_from(guard.survival.clock.time_of_day)
                                        .unwrap_or(i64::MAX),
                                });
                                for writer in &eligible_writers {
                                    survival_times.push(writer.clone());
                                }
                            }
                            if tick_no.is_multiple_of(200) && !eligible_writers.is_empty() {
                                guard.survival_keep_alive_seq =
                                    guard.survival_keep_alive_seq.saturating_add(1);
                                let ka_id = PLAY_KEEP_ALIVE_ID
                                    .saturating_add(guard.survival_keep_alive_seq);
                                for writer in &eligible_writers {
                                    survival_keep_alives.push((writer.clone(), ka_id));
                                }
                            }
                        }
                        if !guard.entity_sim.is_empty() {
                            let entity_start = Instant::now();
                            let report = guard.entity_sim.tick_optimized();
                            let entity_us = u64::try_from(entity_start.elapsed().as_micros())
                                .unwrap_or(u64::MAX)
                                .max(report.elapsed_us);
                            guard.total_entity_f10_skips = guard.total_entity_f10_skips.saturating_add(
                                u64::try_from(report.path_skips_f10).unwrap_or(u64::MAX),
                            );
                            guard.total_entity_moves = guard
                                .total_entity_moves
                                .saturating_add(u64::try_from(report.moved).unwrap_or(u64::MAX));
                            guard.last_entity_report = Some(report);
                            total_islands_us = total_islands_us.saturating_add(entity_us);
                        }
                        if !guard.mod_be_ticker.is_empty() {
                            let tick_no = guard.live_ticks_executed.saturating_add(1);
                            let _mod_be_summary = guard.mod_be_ticker.tick_all(tick_no);
                        }
                        guard.record_internal_tick(total_islands_us, native_mods_us, 0, 0, 0);
                        guard.record_chunk_activity(
                            &DimensionId::overworld(),
                            spawn_chunk,
                            total_islands_us.saturating_add(native_mods_us),
                        );
                        guard.live_ticks_executed = guard.live_ticks_executed.saturating_add(1);
                    }
                    for (writer, ids) in &survival_removes {
                        let _ = writer.send(&RemoveEntitiesS2C { entity_ids: ids.clone() });
                    }
                    for (writer, pkt) in &survival_slots {
                        let _ = writer.send(pkt);
                    }
                    for (writer, pkt) in &survival_healths {
                        let _ = writer.send(pkt);
                    }
                    if let Some(pkt) = &survival_time_packet {
                        for writer in &survival_times {
                            let _ = writer.send(pkt);
                        }
                    }
                    for (writer, ka_id) in &survival_keep_alives {
                        let _ = writer.send(&PlayKeepAliveS2C { keep_alive_id: *ka_id });
                    }
                    ticker_counter.fetch_add(1, Ordering::SeqCst);

                    let (lock, cvar) = &*ticker_wake_handle;
                    if let Ok(stopped) = lock.lock()
                        && !*stopped
                        && !ticker_shutdown.load(Ordering::SeqCst)
                        && cvar.wait_timeout(stopped, interval).is_err()
                    {
                        break;
                    }
                }
            })
        });
        let thread_state = Arc::clone(&state);
        let thread_chunks = Arc::new(chunk_packets.clone());
        let recipe_index = config
            .content_registry
            .as_deref()
            .map(|reg| Arc::new(RecipeIndex::from_registry(reg)));
        let thread_settings = Arc::new(SessionSettings {
            mod_payloads: config.mod_payloads.clone(),
            loader_network: mchyper_mmt::network::Network::load().ok(),
            view_distance,
            limits: Arc::new(limits),
            catalog,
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
            multiplayer_visibility: config.multiplayer_visibility,
            survival_broadcasts: config.survival_broadcasts,
            world_dir: world_dir.clone(),
            configured_world_dir: config.world_dir.clone(),
            extra_server_configs: config.extra_server_configs.clone(),
            registered_server_configs: registered_server_configs.clone(),
            captured_mod_registries: captured_mod_registries.clone(),
            direct_placements,
            captured_block_states: captured_block_states.clone(),
            own_world,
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
            ticker_thread,
            ticker_wake,
            live_ticks_executed,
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
        self.state.lock().map_or(0, |state| {
            state.pending_mutations_by_dim.values().map(Vec::len).sum()
        })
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
    /// [`Self::region_dir`] and flushes connected `playerdata/<uuid>.dat`
    /// saves when `save_world` is `true`. When `save_world` is `false`,
    /// returns an empty [`FlushReceipt`] without touching disk.
    pub fn flush_world(&self) -> Result<FlushReceipt, ChunkSaveError> {
        if !self.config.save_world {
            return Ok(FlushReceipt::default());
        }
        let report = flush_pending_world_saves(
            &self.state,
            &self.world_dir,
            &self.region_dir,
            self.own_world,
            &self.flush_lock,
        )
        .map_err(ChunkSaveError::Io)?;
        Ok(FlushReceipt {
            region_files_written: report.region_files_written,
            chunks_modified: report.chunks_modified,
            chunks_preserved_untouched: 0,
            blocks_mutated: report.blocks_mutated,
            elapsed_ms: report.elapsed_ms,
        })
    }

    /// Number of background live ticks executed when
    /// `VanillaSessionConfig::live_tick_interval_ms` is enabled (`0` otherwise).
    pub fn live_ticks_executed(&self) -> u64 {
        self.live_ticks_executed.load(Ordering::SeqCst)
    }

    /// Loads one mod `.jar` byte stream into the live block-entity ticker.
    pub fn register_mod_be_bytes(
        &self,
        jar_bytes: &[u8],
    ) -> Result<ModBeJarLoadReceipt, String> {
        self.state
            .lock()
            .map_err(|_| "vanilla state lock poisoned".to_owned())?
            .mod_be_ticker
            .load_mod_jar_bytes(jar_bytes)
    }

    /// Registers one active mod block-entity tick target at `pos`.
    pub fn register_mod_be_instance(
        &self,
        pos: BlockPos,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
    ) -> Result<usize, String> {
        self.state
            .lock()
            .map_err(|_| "vanilla state lock poisoned".to_owned())?
            .mod_be_ticker
            .register_live_instance(pos, class_name, method_name, descriptor)
    }

    /// Cumulative live loaded-mod block-entity ticker statistics.
    pub fn mod_be_stats(&self) -> ModBeStats {
        self.state
            .lock()
            .map_or_else(|_| ModBeStats::default(), |state| state.mod_be_ticker.stats())
    }

    /// Runs `f` with a read-only view of the live mod block-entity
    /// ticker while holding the session state lock.
    pub fn with_mod_be_ticker<R>(&self, f: impl FnOnce(&ModBeTicker) -> R) -> Option<R> {
        self.state
            .lock()
            .ok()
            .map(|state| f(&state.mod_be_ticker))
    }

    /// Spawns a simulated entity into the live `EntityWorldSim` and returns its slot index.
    pub fn spawn_sim_entity(
        &self,
        kind: EntityKind,
        x: i32,
        y: i32,
        z: i32,
        goal_x: i32,
        goal_z: i32,
    ) -> usize {
        self.state
            .lock()
            .map_or(0, |mut state| state.entity_sim.spawn(kind, x, y, z, goal_x, goal_z))
    }

    /// Places or clears a solid obstacle block in the live `EntityWorldSim`.
    pub fn set_sim_obstacle(&self, x: i32, y: i32, z: i32, solid: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.entity_sim.set_obstacle(x, y, z, solid);
        }
    }

    /// Returns `(alive, total_moves, total_f10_skips)` for the live `EntityWorldSim`.
    pub fn entity_sim_stats(&self) -> (usize, u64, u64) {
        self.state.lock().map_or((0, 0, 0), |state| {
            let alive = state.entity_sim.alive.iter().filter(|&&a| a).count();
            (alive, state.total_entity_moves, state.total_entity_f10_skips)
        })
    }

    /// Total items conserved across survival inventories, drops, and furnaces.
    pub fn survival_conserved_items(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.survival.total_conserved_items())
    }

    /// Live survival world age in ticks.
    pub fn survival_world_age(&self) -> i64 {
        self.state.lock().map_or(0, |state| {
            i64::try_from(state.survival.clock.world_age).unwrap_or(i64::MAX)
        })
    }

    /// Live survival time of day in ticks (`0..24_000`, 0 = dawn).
    pub fn survival_time_of_day(&self) -> i64 {
        self.state.lock().map_or(0, |state| {
            i64::try_from(state.survival.clock.time_of_day).unwrap_or(i64::MAX)
        })
    }

    /// Number of live dropped-item entities.
    pub fn survival_drop_count(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.survival.drops.len())
    }

    /// One-line live survival summary (clock, drops, conserved items).
    pub fn survival_summary(&self) -> String {
        self.state.lock().map_or_else(
            |_| "survival unavailable".to_owned(),
            |state| {
                format!(
                    "world_age={} time_of_day={} drops={} conserved={} players={}",
                    state.survival.clock.world_age,
                    state.survival.clock.time_of_day,
                    state.survival.drops.len(),
                    state.survival.total_conserved_items(),
                    state.survival.players.len(),
                )
            },
        )
    }

    /// Number of legacy Minecraft 1.7.10 (protocol 5) clients that completed login into Play.
    pub fn joins_1_7_10(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.joins_1_7_10)
    }

    /// Number of legacy Minecraft 1.12.2 (protocol 340) clients that completed login into Play.
    pub fn legacy_1_12_2_joins(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.legacy_1_12_2_joins)
    }

    /// Number of 1.7.10 / 1.12.2 Forge FML handshakes (`\0FML\0`) observed.
    pub fn fml_handshakes(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.fml_handshakes)
    }

    /// Number of Minecraft 1.20.1 (protocol 763) clients that completed login into Play.
    pub fn joins_1_20_1(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.joins_1_20_1)
    }

    /// Number of 1.20.1 Forge FML3 handshakes (`\0FML3\0`) observed.
    pub fn fml3_handshakes(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.fml3_handshakes)
    }

    /// Number of Minecraft 26.x modern (`protocol >= 770`) clients that completed login into Play.
    pub fn joins_26_x(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.joins_26_x)
    }

    /// Number of Minecraft 26.x modern (`protocol >= 770`) status/ping requests handled.
    pub fn pings_26_x(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.pings_26_x)
    }

    /// Number of incremental chunk lighting updates performed on live block edits.
    pub fn lighting_updates(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.lighting_updates)
    }

    /// Number of live `/dim` portal dimension switches completed.
    pub fn dimension_switches(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.dimension_switches)
    }

    /// Number of real `.mca` chunks streamed across live `/dim` switches.
    pub fn dim_chunks_streamed(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.dim_chunks_streamed)
    }

    /// Number of chunks streamed by walk-driven movement since boot.
    pub fn dynamic_chunks_streamed(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.dynamic_chunks_streamed)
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
        self.block_state_in(&DimensionId::overworld(), pos)
    }

    /// Block state recorded at `pos` in `dim` by break/place gameplay, if any.
    pub fn block_state_in(&self, dim: &DimensionId, pos: WireBlockPos) -> Option<i32> {
        self.state
            .lock()
            .ok()?
            .blocks_by_dim
            .get(dim)?
            .get(&pos)
            .copied()
    }

    /// Sets the block state recorded at `pos` (e.g. seeding a chest block
    /// before client interaction).
    pub fn set_block_state(&self, pos: WireBlockPos, block_state_id: i32) {
        if let Ok(mut guard) = self.state.lock() {
            guard
                .blocks_by_dim
                .entry(DimensionId::overworld())
                .or_default()
                .insert(pos, block_state_id);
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

    /// Number of real `.mca` block entities hydrated across dimensions.
    pub fn hydrated_block_entities(&self) -> usize {
        self.state.lock().map_or(0, |state| {
            state
                .block_entities_by_dim
                .values()
                .map(BlockEntityStore::len)
                .sum()
        })
    }

    /// Cumulative block entities persisted via CoW in this session.
    pub fn total_flushed_block_entities(&self) -> usize {
        self.state
            .lock()
            .map_or(0, |state| state.total_flushed_block_entities)
    }

    /// `SwingArmC2S` packets handled in Play.
    pub fn arm_swings(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.arm_swings)
    }

    /// `PlayerCommandC2S` packets handled in Play.
    pub fn player_commands(&self) -> u64 {
        self.state.lock().map_or(0, |state| state.player_commands)
    }

    /// `InteractEntityC2S` packets handled in Play.
    pub fn entity_interactions(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.entity_interactions)
    }

    /// `SetCreativeModeSlotC2S` packets handled in Play.
    pub fn creative_slot_updates(&self) -> u64 {
        self.state
            .lock()
            .map_or(0, |state| state.creative_slot_updates)
    }

    /// Whether any connected player currently has `sneaking` active.
    pub fn any_player_sneaking(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| state.peers.values().any(|peer| peer.sneaking))
    }

    /// Whether any connected player currently has `sprinting` active.
    pub fn any_player_sprinting(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| state.peers.values().any(|peer| peer.sprinting))
    }

    /// Most recent creative slot stack recorded for any connected player at `slot`.
    pub fn creative_slot(&self, slot: i16) -> Option<WireSlot> {
        self.state.lock().ok().and_then(|state| {
            state
                .peers
                .values()
                .find_map(|peer| peer.creative_slots.get(&slot).copied())
        })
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

    /// Records one server tick sample into the live [`TickTelemetry`] ring buffer.
    pub fn record_tick_sample(&self, sample: TickSample) {
        if let Ok(mut guard) = self.state.lock() {
            guard.next_telemetry_tick = guard
                .next_telemetry_tick
                .max(sample.tick.saturating_add(1));
            guard.telemetry.record_tick(sample);
        }
    }

    /// Records execution cost and object counts for a chunk column in [`TickTelemetry`].
    pub fn record_chunk_hotspot(
        &self,
        chunk: ChunkPos,
        cost_us: u64,
        entities: u32,
        block_entities: u32,
    ) {
        if let Ok(mut guard) = self.state.lock() {
            guard
                .telemetry
                .record_chunk_cost(chunk, cost_us, entities, block_entities);
        }
    }

    /// Returns a point-in-time [`TelemetrySnapshot`] with up to `top_n` hottest chunks.
    pub fn telemetry_snapshot(&self, top_n: usize) -> TelemetrySnapshot {
        self.state.lock().map_or_else(
            |_| TickTelemetry::new(1).snapshot(top_n),
            |guard| guard.telemetry.snapshot(top_n),
        )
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
        {
            let (lock, cvar) = &*self.ticker_wake;
            if let Ok(mut stopped) = lock.lock() {
                *stopped = true;
            }
            cvar.notify_all();
        }
        if let Some(thread) = self.ticker_thread.take()
            && thread.join().is_err()
        {
            eprintln!("vanilla session ticker thread panicked during shutdown");
        }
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
            && let Err(err) = flush_pending_world_saves(
                &self.state,
                &self.world_dir,
                &self.region_dir,
                self.own_world,
                &self.flush_lock,
            )
        {
            eprintln!("vanilla session coordinated save on shutdown failed: {err}");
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

#[derive(Clone)]
struct PeerWriter {
    stream: Arc<Mutex<TcpStream>>,
    threshold: Option<i32>,
}

impl PeerWriter {
    fn new(stream: TcpStream) -> Self {
        Self {
            stream: Arc::new(Mutex::new(stream)),
            threshold: None,
        }
    }

    fn send<P: Packet>(&self, packet: &P) -> bool {
        let Ok(mut guard) = self.stream.lock() else {
            return false;
        };
        send_packet(&mut guard, packet, self.threshold)
    }

    fn send_raw(&self, packet_id: i32, payload: &[u8]) -> bool {
        let Ok(mut guard) = self.stream.lock() else {
            return false;
        };
        send_raw_packet(&mut guard, packet_id, payload, self.threshold)
    }

    fn send_pair<P1: Packet, P2: Packet>(&self, first: &P1, second: &P2) -> bool {
        let Ok(mut guard) = self.stream.lock() else {
            return false;
        };
        send_packet(&mut guard, first, self.threshold)
            && send_packet(&mut guard, second, self.threshold)
    }
}

struct ActiveBlockEntityContext {
    dim: DimensionId,
    pos: BlockPos,
    item_extra_tags: HashMap<String, Vec<(String, NbtTag)>>,
    preserved_out_of_range: Vec<BlockEntityItem>,
}

/// Open furnace GUI tracked on a connection. The authoritative slots live
/// in `VanillaState::survival.furnaces[pos]`; `carried` mirrors the cursor.
struct ActiveFurnaceWindow {
    window_id: u8,
    pos: BlockPos,
    state_id: i32,
    carried: Option<SurvivalItemStack>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegistrySync {
    Idle,
    AwaitFabricRegistration,
    AwaitFabricComplete,
    FabricComplete,
    Done,
}

struct ConnState {
    phase: Phase,
    threshold: Option<i32>,
    writer: PeerWriter,
    player_uuid: [u8; 16],
    username: String,
    entity_id: Option<i32>,
    current_dimension: DimensionId,
    next_teleport_id: i32,
    negotiated_channels: Vec<String>,
    registry_sync: RegistrySync,
    active_container: Option<ContainerWindow>,
    active_be: Option<ActiveBlockEntityContext>,
    active_furnace: Option<ActiveFurnaceWindow>,
    active_crafting_window: Option<u8>,
    next_window_id: u8,
    client_protocol: i32,
    status_ping_counted: bool,
    current_chunk: Option<ChunkPos>,
    sent_chunks: BTreeSet<ChunkPos>,
    known_pack_vanilla: bool,
    saw_real_client_config: bool,
    move_trace_count: u64,
    is_neoforge_client: bool,
    neoforge_query_sent: bool,
    neoforge_query_recv: bool,
    neoforge_setup_sent: bool,
    select_known_packs_received: bool,
    neoforge_query: Option<ModdedNetworkQueryPayload>,
    /// Per-connection item protocol table built for this client's
    /// negotiated namespaces (vanilla ids plus executed modded items
    /// at `max_vanilla + 1..`). Vanilla by default.
    item_protocol_table: ItemProtocolTable,
    /// Per-connection baked `BlockState` wire-id table matching
    /// `NeoForgeRegistryCallbacks$BlockCallbacks.onBake()`.
    plains_id: i32,
    block_state_table: BlockStateProtocolTable,
}

impl ConnState {
    fn new(writer: PeerWriter) -> Self {
        Self {
            phase: Phase::Handshaking,
            threshold: None,
            writer,
            player_uuid: [0u8; 16],
            username: "Player".to_owned(),
            entity_id: None,
            current_dimension: DimensionId::overworld(),
            next_teleport_id: 1,
            negotiated_channels: Vec::new(),
            registry_sync: RegistrySync::Idle,
            active_container: None,
            active_be: None,
            active_furnace: None,
            active_crafting_window: None,
            next_window_id: 1,
            client_protocol: PROTOCOL_1_21_1,
            status_ping_counted: false,
            current_chunk: None,
            sent_chunks: BTreeSet::new(),
            known_pack_vanilla: false,
            saw_real_client_config: false,
            move_trace_count: 0,
            is_neoforge_client: false,
            neoforge_query_sent: false,
            neoforge_query_recv: false,
            neoforge_setup_sent: false,
            select_known_packs_received: false,
            neoforge_query: None,
            item_protocol_table: ItemProtocolTable::vanilla(),
            plains_id: 0,
            block_state_table: BlockStateProtocolTable::vanilla(),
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

fn playerdata_file_path(world_dir: &Path, uuid: &[u8; 16]) -> PathBuf {
    world_dir
        .join("playerdata")
        .join(format!("{}.dat", format_uuid_dashed(uuid)))
}

fn quantize_angle(degrees: f32) -> i8 {
    if !degrees.is_finite() {
        return 0;
    }
    let scaled = (degrees * (256.0 / 360.0)).rem_euclid(256.0).round();
    #[allow(clippy::cast_possible_truncation)]
    let quantized = (scaled as i32).rem_euclid(256);
    u8::try_from(quantized).unwrap_or(0).cast_signed()
}

fn build_player_info_entry(uuid: [u8; 16], username: &str) -> PlayerInfoEntry {
    PlayerInfoEntry {
        uuid,
        name: username.to_owned(),
        game_mode: 0,
        listed: true,
        ping_ms: 1,
    }
}

fn build_spawn_entity(
    entity_id: i32,
    entity_uuid: [u8; 16],
    pos: [f64; 3],
    rotation: [f32; 2],
) -> SpawnEntityS2C {
    let yaw = quantize_angle(rotation[0]);
    let pitch = quantize_angle(rotation[1]);
    SpawnEntityS2C {
        entity_id,
        entity_uuid,
        entity_type: ENTITY_TYPE_PLAYER,
        x: pos[0],
        y: pos[1],
        z: pos[2],
        pitch,
        yaw,
        head_yaw: yaw,
        data: 0,
        vel_x: 0,
        vel_y: 0,
        vel_z: 0,
    }
}

fn default_player_save(
    pos: [f64; 3],
    rotation: [f32; 2],
    selected_item_slot: i32,
    health: f32,
    food_level: i32,
    xp_level: i32,
    xp_progress: f32,
) -> PlayerSave {
    PlayerSave {
        pos,
        rotation,
        dimension: "minecraft:overworld".to_owned(),
        game_type: 0,
        health,
        food_level,
        xp_level,
        xp_progress,
        selected_item_slot,
        inventory: Vec::new(),
        ender_items: Vec::new(),
        raw_root: NbtRoot {
            name: String::new(),
            value: NbtCompound::new(),
        },
    }
}

fn update_player_save_fields(
    save: &mut PlayerSave,
    pos: [f64; 3],
    rotation: [f32; 2],
    selected_item_slot: i32,
    health: f32,
    xp_level: i32,
) {
    save.pos = pos;
    save.rotation = rotation;
    save.selected_item_slot = selected_item_slot;
    save.health = health;
    save.xp_level = xp_level;
}

/// Only the main 36 slots belong to the survival inventory. Keep equipment,
/// offhand and unrecognised slots, plus components on surviving stacks.
fn snapshot_inventory(save: &mut PlayerSave, player: &SurvivalPlayer) {
    save.inventory.retain_mut(|saved| {
        let Ok(index) = usize::try_from(saved.slot) else { return true };
        let Some(slot) = player.inventory.get(index) else { return true };
        let Some(stack) = slot.as_ref().filter(|s| !s.is_empty() && s.item_id == saved.id) else {
            return false;
        };
        saved.count = i32::try_from(stack.count).unwrap_or(i32::MAX);
        true
    });
    for (index, slot) in player.inventory.iter().enumerate() {
        let Some(stack) = slot.as_ref().filter(|s| !s.is_empty()) else { continue };
        let slot = i8::try_from(index).expect("36 main inventory slots");
        if !save.inventory.iter().any(|saved| saved.slot == slot) {
            save.inventory.push(PlayerItemStack {
                slot,
                id: stack.item_id.clone(),
                count: i32::try_from(stack.count).unwrap_or(i32::MAX),
                extra_tags: Vec::new(),
            });
        }
    }
}

fn save_peer_playerdata_atomic(
    world_dir: &Path,
    flush_lock: &Arc<Mutex<()>>,
    peer: &mut PeerEntry,
) -> Result<(), String> {
    let pos = peer.pos;
    let rotation = peer.rotation;
    let selected_item_slot = peer.selected_item_slot;
    let health = peer.health;
    let xp_level = peer.xp_level;
    let uuid = peer.uuid;
    let Some(save) = peer.player_save.as_mut() else {
        return Ok(());
    };
    update_player_save_fields(save, pos, rotation, selected_item_slot, health, xp_level);
    let _guard = flush_lock
        .lock()
        .map_err(|_| "playerdata flush lock poisoned".to_owned())?;
    let req = WorldSaveRequest {
        world_dir: world_dir.to_path_buf(),
        dimensions: Vec::new(),
        players: vec![PlayerSaveEntry {
            uuid_dashed: format_uuid_dashed(&uuid),
            save: save.clone(),
        }],
    };
    flush_world_atomic(&req).map(|_| ()).map_err(|e| e.to_string())
}

/// Whether `channel` carries a NUL-delimited registration list.
fn is_register_channel(channel: &str) -> bool {
    channel.eq_ignore_ascii_case(CHANNEL_MINECRAFT_REGISTER)
        || channel.eq_ignore_ascii_case(CHANNEL_NEOFORGE_REGISTER)
        || channel == "REGISTER"
}


fn negotiated_sync_loader(channels: &[String]) -> Option<SyncLoader> {
    if channels
        .iter()
        .any(|ch| ch == CHANNEL_NEOFORGE_REGISTER || ch.starts_with("neoforge:"))
    {
        Some(SyncLoader::NeoForge)
    } else if channels.iter().any(|ch| ch == CHANNEL_FABRIC_REGISTRY_SYNC) {
        Some(SyncLoader::Fabric)
    } else {
        None
    }
}



/// Derives negotiated namespaces structurally from a connection's
/// Configuration + Play channels (e.g. `"<ns>:sync"` ->
/// `"<ns>"`), including every component of a structured
/// NeoForge negotiation query. No channel names are hardcoded.
fn negotiated_namespaces(conn: &ConnState) -> BTreeSet<String> {
    let mut namespaces = BTreeSet::new();
    for channel in &conn.negotiated_channels {
        if let Some((namespace, _rest)) = channel.split_once(':')
            && !namespace.is_empty()
        {
            namespaces.insert(namespace.to_owned());
        }
    }
    if let Some(query) = &conn.neoforge_query {
        for (_, components) in &query.by_protocol {
            for component in components {
                if let Some((namespace, _rest)) = component.id.split_once(':')
                    && !namespace.is_empty()
                {
                    namespaces.insert(namespace.to_owned());
                }
            }
        }
    }
    namespaces
}


/// Rebuilds this connection's item protocol table from the executed
/// `DeferredRegister` captures for the client's currently negotiated
/// namespaces, storing it on the connection for the Play recipe sync.
/// Vanilla (or namespace-less) clients get the vanilla table.
fn refresh_item_protocol_table(settings: &SessionSettings, conn: &mut ConnState) {
    let namespaces = if conn.registry_sync == RegistrySync::FabricComplete {
        fabric_sync::namespaces(settings)
    } else {
        negotiated_namespaces(conn)
    };
    conn.item_protocol_table = ItemProtocolTable::for_captured(
        &settings.captured_mod_registries,
        &namespaces,
    );
    conn.block_state_table = BlockStateProtocolTable::for_materialized(
        &settings.captured_mod_registries,
        &namespaces,
        &settings.captured_block_states,
    );
}

/// Records advertised channels on both the connection and the shared
/// state, deduplicated in first-advertised order.
fn record_negotiated_channels(
    state: &Arc<Mutex<VanillaState>>,
    conn: &mut ConnState,
    advertised: &[String],
) {
    for channel in advertised {
        if !channel.is_empty() && !conn.negotiated_channels.contains(channel) {
            conn.negotiated_channels.push(channel.clone());
        }
    }
    if let Ok(mut guard) = state.lock() {
        for channel in advertised {
            if !channel.is_empty() && !guard.negotiated_channels.contains(channel) {
                guard.negotiated_channels.push(channel.clone());
            }
        }
    }
}

/// Decodes a `minecraft:brand` payload body as a UTF-8 string, falling
/// back to a lossy raw interpretation when the strict string decode fails.
fn decode_brand(data: &[u8]) -> String {
    let mut reader = WireReader::new(data);
    if let Ok(value) = reader.read_string()
        && reader.is_empty()
    {
        return value;
    }
    String::from_utf8_lossy(data).into_owned()
}

/// Legacy Configuration channel handling: records the advertised
/// channels, replies with a `minecraft:register` registration echo,
/// and sends the modded registry sync when a content registry is
/// configured. Used for `minecraft:register` / `fabric:*` payloads and
/// as the fallback for legacy NUL-delimited `neoforge:register` bodies
/// that are not structured `ModdedNetworkQueryPayload`s.
fn handle_legacy_configuration_custom_payload(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    conn: &mut ConnState,
    packet: &CustomPayloadPacket,
) -> bool {
    let advertised: Vec<String> = if is_register_channel(&packet.channel) {
        decode_register_channels(&packet.data).unwrap_or_else(|_| vec![packet.channel.clone()])
    } else {
        vec![packet.channel.clone()]
    };
    record_negotiated_channels(state, conn, &advertised);
    // Never transmit Configuration S2C packets after FinishConfiguration
    // has already been sent to a real desktop/NeoForge client: the client
    // switches its inbound decoder to Play on FinishConfiguration, where
    // packet id 0x01 is AddEntity rather than Configuration CustomPayload.
    if conn.is_neoforge_client
        || (conn.phase == Phase::AwaitFinishAck && conn.saw_real_client_config)
    {
        return true;
    }
    if conn.client_protocol == PROTOCOL_1_21_1 && packet.channel == CHANNEL_MINECRAFT_REGISTER {
        if advertised.iter().any(|ch| ch == fabric_sync::DIRECT) {
            return fabric_sync::start(state, settings, conn);
        }
        if conn.registry_sync == RegistrySync::AwaitFabricRegistration {
            return fabric_sync::without_direct(settings, conn);
        }
    }
    let refs: Vec<&str> = advertised.iter().map(String::as_str).collect();
    let reply =
        CustomPayloadPacket::new(CHANNEL_MINECRAFT_REGISTER, encode_register_channels(&refs));
    if !conn
        .writer
        .send_raw(CONFIG_CUSTOM_PAYLOAD_S2C_ID, &reply.encode())
    {
        return false;
    }
    if conn.registry_sync == RegistrySync::Idle
        && let Some(registry) = settings.content_registry.as_deref()
        && let Some(loader) = negotiated_sync_loader(&conn.negotiated_channels)
    {
        let sync_payload = build_modded_registry_sync(loader, registry);
        if !conn.writer.send_raw(
            CONFIG_CUSTOM_PAYLOAD_S2C_ID,
            &sync_payload.to_custom_payload_bytes(),
        ) {
            return false;
        }
        conn.registry_sync = RegistrySync::Done;
        if let Ok(mut guard) = state.lock() {
            guard.modded_registry_syncs_sent += 1;
        }
    }
    true
}

fn is_core_config_namespace(namespace: &str) -> bool {
    matches!(namespace, "minecraft" | "neoforge" | "c")
}

/// Collects unique non-core namespaces offered across every protocol
/// in `query`.
fn collect_query_config_namespaces(
    query: &ModdedNetworkQueryPayload,
    out: &mut BTreeSet<String>,
) {
    for (_, components) in &query.by_protocol {
        for component in components {
            if let Some((namespace, _)) = component.id.split_once(':') {
                let namespace = namespace.trim();
                if !namespace.is_empty() && !is_core_config_namespace(namespace) {
                    out.insert(namespace.to_owned());
                }
            }
        }
    }
}

/// Whether a relative `.toml` config filename looks like a client,
/// common, or startup config that must never be overwritten by server
/// config sync.
fn is_non_server_config_name(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    let Some(stem) = lower.strip_suffix(".toml") else {
        return true;
    };
    matches!(stem, "client" | "common" | "startup")
        || stem.ends_with("-client")
        || stem.ends_with("_client")
        || stem.ends_with("-common")
        || stem.ends_with("_common")
        || stem.ends_with("-startup")
        || stem.ends_with("_startup")
}

/// Recursively collects `.toml` files under `root`, keyed by their
/// forward-slash relative path (e.g. `"mymod-server.toml"` or
/// `"Subdir/general.toml"`), sorted deterministically. When
/// `include_all_top_level` is `false`, top-level files must end with
/// `"-server.toml"` while nested `<subdir>/*.toml` files are included
/// whenever they are not client/common/startup configs.
fn read_server_toml_tree(root: &Path, include_all_top_level: bool) -> Vec<(String, Vec<u8>)> {
    fn walk(
        base: &Path,
        dir: &Path,
        depth: usize,
        include_all_top_level: bool,
        out: &mut Vec<(String, PathBuf)>,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 4 {
                    walk(base, &path, depth + 1, include_all_top_level, out);
                }
                continue;
            }
            if !path.is_file() {
                continue;
            }
            let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            if !file_name.to_ascii_lowercase().ends_with(".toml") {
                continue;
            }
            if is_non_server_config_name(&file_name) {
                continue;
            }
            if depth == 0 && !include_all_top_level && !file_name.ends_with("-server.toml") {
                continue;
            }
            let Ok(rel) = path.strip_prefix(base) else {
                continue;
            };
            let rel_key = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if !rel_key.is_empty() {
                out.push((rel_key, path));
            }
        }
    }

    let mut files = Vec::new();
    walk(root, root, 0, include_all_top_level, &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
        .into_iter()
        .filter_map(|(name, path)| std::fs::read(&path).ok().map(|bytes| (name, bytes)))
        .collect()
}

/// Structurally discovers every server config file to sync to a
/// NeoForge client: `neoforge-server.toml`, `<ns>-server.toml` for every
/// non-core namespace offered in `query` or present in the pack content
/// registry, then real on-disk server `.toml` files from
/// `<world_dir>/../config/` (top-level `*-server.toml` + nested
/// non-client/common/startup `.toml`), `<world_dir>/../defaultconfigs/`,
/// `<world_dir>/../serverconfig/`, and `<world_dir>/serverconfig/`
/// (highest precedence).
fn discover_neoforge_config_payloads(
    settings: &SessionSettings,
    query: &ModdedNetworkQueryPayload,
) -> Vec<ConfigFilePayload> {
    let mut configs: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    configs.insert("neoforge-server.toml".to_owned(), b"\n".to_vec());
    let mut namespaces = BTreeSet::new();
    collect_query_config_namespaces(query, &mut namespaces);
    for namespace in collect_mod_namespaces(settings.content_registry.as_deref()) {
        if !is_core_config_namespace(&namespace) {
            namespaces.insert(namespace);
        }
    }
    for namespace in namespaces {
        configs
            .entry(format!("{namespace}-server.toml"))
            .or_insert_with(|| b"\n".to_vec());
    }
    for name in &settings.extra_server_configs {
        configs.entry(name.clone()).or_insert_with(|| b"\n".to_vec());
    }
    for name in &settings.registered_server_configs {
        configs.entry(name.clone()).or_insert_with(|| b"\n".to_vec());
    }
    if let Some(configured_world_dir) = settings.configured_world_dir.as_deref() {
        if let Some(parent) = configured_world_dir.parent() {
            for (name, bytes) in read_server_toml_tree(&parent.join("config"), false) {
                configs.insert(name, bytes);
            }
            for (name, bytes) in read_server_toml_tree(&parent.join("defaultconfigs"), false) {
                configs.insert(name, bytes);
            }
            for (name, bytes) in read_server_toml_tree(&parent.join("serverconfig"), true) {
                configs.insert(name, bytes);
            }
        }
        for (name, bytes) in read_server_toml_tree(&configured_world_dir.join("serverconfig"), true)
        {
            configs.insert(name, bytes);
        }
    }
    configs
        .into_iter()
        .map(|(file_name, contents)| ConfigFilePayload { file_name, contents })
        .collect()
}

/// Sends the NeoForge negotiation burst answering a client's
/// `neoforge:register` query: `neoforge:network` first, then
/// `c:version` + `c:register`, plus an empty frozen-registry sync
/// pair and/or empty known-data-maps payload when the client offered
/// those channels, and `neoforge-server.toml` plus structurally
/// derived/on-disk `<ns>-server.toml` files when it offered
/// `neoforge:config_file`. Marks `neoforge_setup_sent` on success.
fn send_neoforge_negotiation(
    settings: &SessionSettings,
    conn: &mut ConnState,
    query: &ModdedNetworkQueryPayload,
) -> bool {
    let extra_configs = if query.offers(
        ConnectionProtocol::Configuration,
        CHANNEL_NEOFORGE_CONFIG_FILE,
    ) {
        discover_neoforge_config_payloads(settings, query)
    } else {
        Vec::new()
    };
    let negotiated_namespaces = negotiated_namespaces(conn);
    let frozen_registries = build_frozen_registry_payloads_with_layouts(
        &settings.captured_mod_registries,
        &negotiated_namespaces,
        &settings.captured_block_states,
    );
    refresh_item_protocol_table(settings, conn);
    for packet in
        neoforge_1_21_1_negotiated_burst_with_configs(query, &extra_configs, &frozen_registries)
    {
        let label = match packet.channel.as_str() {
            x if x == CHANNEL_NEOFORGE_NETWORK => "neoforge_network_sent",
            x if x == CHANNEL_COMMON_VERSION_NAME => "c_version_sent",
            x if x == CHANNEL_COMMON_REGISTER_NAME => "c_register_sent",
            x if x == CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED => {
                "neoforge_frozen_registry_sync_completed_sent"
            }
            x if x == CHANNEL_NEOFORGE_FROZEN_REGISTRY => "neoforge_frozen_registry_sent",
            x if x == CHANNEL_NEOFORGE_KNOWN_DATA_MAPS => "neoforge_known_registry_data_maps_sent",
            x if x == CHANNEL_NEOFORGE_CONFIG_FILE => "neoforge_config_file_sent",
            _ => "neoforge_setup_sent",
        };
        trace_wire(format!(
            "{label} channel={} len={} user={}",
            packet.channel,
            packet.data.len(),
            conn.username
        ));
        if packet.channel == CHANNEL_COMMON_VERSION_NAME {
            trace_wire(format!("c_version channel={} user={}", packet.channel, conn.username));
        }
        if packet.channel == CHANNEL_COMMON_REGISTER_NAME {
            trace_wire(format!(
                "c_register channel={} user={}",
                packet.channel, conn.username
            ));
        }
        if packet.channel == CHANNEL_NEOFORGE_NETWORK {
            trace_wire(format!(
                "neoforge_network channel={} user={}",
                packet.channel, conn.username
            ));
        }
        if packet.channel == CHANNEL_NEOFORGE_CONFIG_FILE
            && let Ok(config) = ConfigFilePayload::decode(&packet.data)
        {
            trace_wire(format!(
                "neoforge_config_file file_name={} bytes={} channel={} user={}",
                config.file_name,
                config.contents.len(),
                packet.channel,
                conn.username
            ));
        }
        if packet.channel == CHANNEL_NEOFORGE_FROZEN_REGISTRY {
            match FrozenRegistryPayload::decode(&packet.data) {
                Ok(registry) => trace_wire(format!(
                    "neoforge_frozen_registry registry={} ids={} aliases={} channel={} user={}",
                    registry.registry_name,
                    registry.ids.len(),
                    registry.aliases.len(),
                    packet.channel,
                    conn.username
                )),
                Err(_) => trace_wire(format!(
                    "neoforge_frozen_registry channel={} len={} user={}",
                    packet.channel,
                    packet.data.len(),
                    conn.username
                )),
            }
        }
        if !conn
            .writer
            .send_raw(CONFIG_CUSTOM_PAYLOAD_S2C_ID, &packet.encode())
        {
            return false;
        }
    }
    conn.neoforge_setup_sent = true;
    true
}

/// Sends the Configuration registry burst (full or legacy shape, then
/// tags, then `FinishConfiguration`) and moves to `AwaitFinishAck`.
/// Fabric can receive the known-pack selection before registration or
/// sync completes. Resume here once both sides of the exchange are ready.
fn send_configuration_registries_and_finish(
    settings: &SessionSettings,
    conn: &mut ConnState,
) -> bool {
    if matches!(
        conn.registry_sync,
        RegistrySync::AwaitFabricRegistration | RegistrySync::AwaitFabricComplete
    ) {
        return true;
    }
    refresh_item_protocol_table(settings, conn);
    let namespaces = negotiated_namespaces(conn);
    let registries = if settings.desktop_join {
        let catalog = if conn.client_protocol == PROTOCOL_1_21_1 {
            settings.catalog.as_deref()
        } else {
            None
        };
        crate::pack_data_sync::build_with_catalog(
            settings.content_registry.as_deref(),
            conn.known_pack_vanilla && conn.saw_real_client_config,
            &namespaces,
            catalog,
        )
    } else {
        minimal_vanilla_1_21_1_registries()
    };
    let Some(plains) = registries.iter()
        .find(|r| r.registry_id == "minecraft:worldgen/biome")
        .and_then(|r| r.entries.iter().position(|e| e.id == "minecraft:plains"))
        .and_then(|id| i32::try_from(id).ok())
    else {
        return false;
    };
    conn.plains_id = plains;
    for registry in &registries {
        let packet: &RegistryDataS2C = registry;
        if !conn.writer.send(packet) {
            return false;
        }
    }
    let tags = if conn.saw_real_client_config {
        build_real_1_21_1_tags(settings.content_registry.as_deref())
    } else {
        update_tags()
    };
    if !conn.writer.send(&tags) {
        return false;
    }
    conn.phase = Phase::AwaitFinishAck;
    conn.writer
        .send(&mchyper_proto::packets::FinishConfiguration)
}

/// Handles one Configuration `CustomPayloadC2S` (`0x02`).
///
/// Vanilla clients are left 100% untouched: no `neoforge:*` or `c:*`
/// packet is ever sent unless the client identified as NeoForge
/// (brand containing `"neoforge"`, or a direct `neoforge:register` /
/// `c:version` / `c:register` payload). Structured NeoForge handshake
/// channels are negotiated without any bogus `minecraft:register`
/// echo. Fabric negotiates its direct stream via `minecraft:register`
/// and acknowledges it on a separate serverbound channel. Legacy
/// registration lists retain their historical echo.
fn handle_configuration_custom_payload(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    conn: &mut ConnState,
    payload: &[u8],
) -> bool {
    let Ok(packet) = CustomPayloadPacket::decode(payload) else {
        return true;
    };
    trace_wire(format!(
        "config_custom_payload channel={} len={} user={}",
        packet.channel,
        packet.data.len(),
        conn.username
    ));

    // A brand is only a hint. A vanilla-branded peer may support Fabric
    // channels and wait for our registration before offering its own.
    if packet.channel == CHANNEL_MINECRAFT_BRAND {
        conn.saw_real_client_config = true;
        let brand = decode_brand(&packet.data);
        trace_wire(format!(
            "minecraft_brand brand={brand} user={}",
            conn.username
        ));
        if conn.client_protocol == PROTOCOL_1_21_1
            && (brand.eq_ignore_ascii_case("fabric")
                || (brand.eq_ignore_ascii_case("vanilla")
                    && (settings.captured_mod_registries
                        .get("minecraft:item")
                        .is_some_and(|ids| !ids.is_empty())
                        || !settings.captured_block_states.is_empty())))
        {
            return fabric_sync::advertise(conn);
        }
        if brand.to_ascii_lowercase().contains("neoforge") {
            conn.is_neoforge_client = true;
            trace_wire(format!("neoforge_brand user={}", conn.username));
            if conn.phase == Phase::AwaitKnownPacks
                && !conn.neoforge_query_sent
                && !conn.neoforge_setup_sent
            {
                let query = ModdedNetworkQueryPayload::empty_query_packet();
                trace_wire(format!(
                    "neoforge_query_sent channel={} len={} user={}",
                    query.channel,
                    query.data.len(),
                    conn.username
                ));
                if !conn
                    .writer
                    .send_raw(CONFIG_CUSTOM_PAYLOAD_S2C_ID, &query.encode())
                {
                    return false;
                }
                conn.neoforge_query_sent = true;
            }
        }
        return true;
    }

    if conn.client_protocol == PROTOCOL_1_21_1 {
        match packet.channel.as_str() {
            fabric_sync::COMPLETE => return fabric_sync::complete(settings, conn, &packet.data),
            // Only a registration can offer this clientbound channel.
            fabric_sync::DIRECT => return true,
            _ => {}
        }
    }

    // Structured NeoForge negotiation channel.
    if packet.channel == CHANNEL_NEOFORGE_REGISTER {
        match ModdedNetworkQueryPayload::decode(&packet.data) {
            Ok(query) => {
                conn.is_neoforge_client = true;
                conn.neoforge_query_recv = true;
                let mut query = query;
                {
                    use mchyper_proto::neoforge_1_21_1::{
                        PacketFlow, SetupFailure, setup_failure_packet,
                    };
                    let mut rejected = std::collections::BTreeMap::new();
                    for (phase, components) in &mut query.by_protocol {
                        let rules = settings.loader_network.as_ref().and_then(|n| n.channels.get(&phase.ordinal()));
                        components.retain(|c| {
                            if !c.id.starts_with("neoforge:") {
                                let installed = settings.mod_payloads.iter().any(|(p, local)| {
                                    p == phase && local.id == c.id && local.version == c.version
                                        && local.flow == c.flow
                                });
                                if !installed && !c.optional {
                                    rejected.insert(c.id.clone(), SetupFailure::Missing);
                                }
                                return installed;
                            }
                            if settings.loader_network.is_none() {
                                return true;
                            }
                            let rule = rules.and_then(|set| set.iter().find(|rule| rule.id == c.id));
                            let reason = match rule {
                                None if c.optional => return false,
                                None => SetupFailure::Missing,
                                Some(rule) if rule.version != c.version => {
                                    SetupFailure::Version(c.version.clone(), rule.version.clone())
                                }
                                Some(rule) if rule.flow != c.flow.map(|f| f.ordinal()) => {
                                    SetupFailure::Flow(
                                        rule.flow.and_then(|f| PacketFlow::from_ordinal(f).ok()),
                                        c.flow,
                                    )
                                }
                                Some(_) => return true,
                            };
                            rejected.insert(c.id.clone(), reason);
                            false
                        });
                    }
                    if !rejected.is_empty() {
                        trace_wire(format!("NeoForge negotiation failed: {rejected:?}"));
                        if let Some(packet) = setup_failure_packet(&rejected) {
                            conn.writer.send_raw(CONFIG_CUSTOM_PAYLOAD_S2C_ID, &packet.encode());
                        }
                        return false;
                    }
                }
                trace_wire(format!(
                    "neoforge_query_recv protocols={} components={} user={}",
                    query.by_protocol.len(),
                    query.offered_ids().len(),
                    conn.username
                ));
                let mut advertised = vec![packet.channel.clone()];
                advertised.extend(query.offered_ids());
                record_negotiated_channels(state, conn, &advertised);
                conn.neoforge_query = Some(query.clone());
                if !conn.neoforge_setup_sent
                    && !send_neoforge_negotiation(settings, conn, &query)
                {
                    return false;
                }
                if conn.phase == Phase::AwaitKnownPacks && conn.select_known_packs_received {
                    return send_configuration_registries_and_finish(settings, conn);
                }
                return true;
            }
            Err(err) => {
                // Legacy fallback: a NUL-delimited registration list on
                // this channel (pre-structured-handshake tests) keeps
                // the historical echo behaviour. Anything else is a
                // malformed binary payload: log it and stay connected.
                if decode_register_channels(&packet.data).is_ok() {
                    trace_wire(format!(
                        "neoforge_register_legacy_fallback user={}",
                        conn.username
                    ));
                    return handle_legacy_configuration_custom_payload(state, settings, conn, &packet);
                }
                let diagnostic = ModdedNetworkQueryPayload::decode_with_diagnostic(&packet.data)
                    .err()
                    .unwrap_or_else(|| format!("{err:?}"));
                trace_wire(format!(
                    "neoforge_register_malformed err={} len={} head={:02x?} user={}",
                    diagnostic,
                    packet.data.len(),
                    &packet.data[..packet.data.len().min(64)],
                    conn.username
                ));
                return true;
            }
        }
    }

    // Common-networking channels from the client: record and decode
    // for the trace log, never echo a minecraft:register reply.
    if packet.channel == CHANNEL_COMMON_VERSION_NAME {
        conn.is_neoforge_client = true;
        trace_wire(format!("c_version_recv user={}", conn.username));
        if let Ok(version) = CommonVersionPayload::decode(&packet.data) {
            trace_wire(format!(
                "c_version versions={:?} user={}",
                version.versions, conn.username
            ));
        }
        record_negotiated_channels(state, conn, std::slice::from_ref(&packet.channel));
        return true;
    }
    if packet.channel == CHANNEL_COMMON_REGISTER_NAME {
        conn.is_neoforge_client = true;
        trace_wire(format!("c_register_recv user={}", conn.username));
        let mut advertised = vec![packet.channel.clone()];
        if let Ok(register) = CommonRegisterPayload::decode(&packet.data) {
            trace_wire(format!(
                "c_register protocol={} channels={} user={}",
                register.protocol,
                register.channels.len(),
                conn.username
            ));
            advertised.extend(register.channels);
        }
        record_negotiated_channels(state, conn, &advertised);
        return true;
    }

    // Other structured NeoForge handshake replies: accept cleanly in
    // both Configuration sub-phases, with no registration echo.
    if packet.channel == CHANNEL_NEOFORGE_FROZEN_REGISTRY_SYNC_COMPLETED {
        conn.is_neoforge_client = true;
        let _ = FrozenRegistrySyncCompletedPayload::decode(&packet.data);
        trace_wire(format!(
            "neoforge_frozen_registry_sync_completed_recv len={} user={}",
            packet.data.len(),
            conn.username
        ));
        record_negotiated_channels(state, conn, std::slice::from_ref(&packet.channel));
        return true;
    }
    if packet.channel == CHANNEL_NEOFORGE_KNOWN_DATA_MAPS_REPLY {
        conn.is_neoforge_client = true;
        if let Ok(reply) = KnownRegistryDataMapsReplyPayload::decode(&packet.data) {
            trace_wire(format!(
                "neoforge_known_registry_data_maps_reply entries={} user={}",
                reply.data_maps.len(),
                conn.username
            ));
        } else {
            return false;
        }
        record_negotiated_channels(state, conn, std::slice::from_ref(&packet.channel));
        return true;
    }
    if packet.channel == CHANNEL_NEOFORGE_KNOWN_DATA_MAPS
        || packet.channel == CHANNEL_NEOFORGE_NETWORK
        || packet.channel.starts_with("neoforge:")
        || packet.channel.starts_with("c:")
    {
        conn.is_neoforge_client = true;
        trace_wire(format!(
            "neoforge_config_payload channel={} len={} user={}",
            packet.channel,
            packet.data.len(),
            conn.username
        ));
        record_negotiated_channels(state, conn, std::slice::from_ref(&packet.channel));
        return true;
    }

    // Legacy minecraft:register / fabric:* / any other channel.
    handle_legacy_configuration_custom_payload(state, settings, conn, &packet)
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
                    name: "minecraft:plains".to_owned(),
                    ids: vec![0],
                }],
            ),
        ],
    }
}


/// Throttled ground-landing trace for `0x1A`/`0x1B` position packets:
/// first 5 moves and every 20th thereafter, so logs stay tiny while
/// `real-client-test` can prove the client landed (`on_ground=true`).
fn trace_player_pos(conn: &mut ConnState, x: f64, y: f64, z: f64, on_ground: bool) {
    conn.move_trace_count = conn.move_trace_count.saturating_add(1);
    let n = conn.move_trace_count;
    if n <= 5 || n.is_multiple_of(20) {
        trace_wire(format!(
            "pos x={x:.2} y={y:.2} z={z:.2} on_ground={on_ground} user={}",
            conn.username
        ));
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
    let Ok(writer_stream) = stream.try_clone() else {
        return;
    };
    let peer = stream.peer_addr().map_or_else(
        |_| "unknown".to_string(),
        |addr| addr.to_string(),
    );
    trace_wire(format!("connect peer={peer}"));
    let mut conn = ConnState::new(PeerWriter::new(writer_stream));
    loop {
        let frame = match conn.threshold {
            Some(thr) => read_compressed_frame_from(&mut stream, thr, DEFAULT_MAX_PACKET_BYTES),
            None => read_frame_from(&mut stream, DEFAULT_MAX_PACKET_BYTES),
        };
        let Ok(frame) = frame else { break };
        trace_wire(format!(
            "recv phase={:?} id=0x{:02X} len={} user={}",
            conn.phase,
            frame.packet_id,
            frame.payload.len(),
            conn.username
        ));
        let phase_before = conn.phase;
        let keep_open = handle_frame(&state, &chunks, &settings, &frame, &mut conn);
        if conn.phase != phase_before {
            trace_wire(format!(
                "phase {:?} -> {:?} user={}",
                phase_before, conn.phase, conn.username
            ));
        }
        if !keep_open {
            break;
        }
    }
    trace_wire(format!(
        "disconnect phase={:?} user={}",
        conn.phase, conn.username
    ));
    handle_disconnect(&state, &settings, &conn);
    if stream.shutdown(Shutdown::Both).is_err() {
        // Socket fully closes on drop.
    }
}

fn handle_disconnect(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    conn: &ConnState,
) {
    if !matches!(
        conn.phase,
        Phase::Play | Phase::Play1710 | Phase::Play112 | Phase::Play763
    ) {
        return;
    }
    let (mut removed_peer, remaining_writers) = {
        let Ok(mut guard) = state.lock() else {
            return;
        };
        guard.online_players = guard.online_players.saturating_sub(1);
        let mut removed = conn.entity_id.and_then(|id| guard.peers.remove(&id));
        if let Some(player) = conn.entity_id.and_then(|id| guard.survival.players.remove(&id))
            && let Some(peer) = removed.as_mut()
            && let Some(save) = peer.player_save.as_mut()
        {
            let (returned, overflow) = peer.menu.returned(&player);
            for stack in overflow {
                guard.survival.spawn_drop(player.pos, stack);
            }
            snapshot_inventory(save, &returned);
        }
        let remaining: Vec<PeerWriter> = guard.peers.values().map(|p| p.writer.clone()).collect();
        (removed, remaining)
    };
    if let Some(peer) = removed_peer.as_mut() {
        if settings.save_world
            && !settings.own_world
            && let Err(err) =
                save_peer_playerdata_atomic(&settings.world_dir, &settings.flush_lock, peer)
        {
            eprintln!("playerdata save on disconnect failed: {err}");
        }
        if settings.multiplayer_visibility {
            let remove_entities = RemoveEntitiesS2C {
                entity_ids: vec![peer.entity_id],
            };
            let remove_info = PlayerInfoRemoveS2C {
                uuids: vec![peer.uuid],
            };
            for writer in &remaining_writers {
                if !writer.send_pair(&remove_entities, &remove_info) {
                    eprintln!("multiplayer disconnect broadcast to peer failed");
                }
            }
        }
    }
}

fn handle_frame(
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
            let Ok(handshake) = Handshake112::decode(&frame.payload) else {
                return false;
            };
            conn.client_protocol = handshake.protocol_version;
            if handshake.protocol_version == PROTOCOL_1_7_10 {
                if handshake.server_address.contains(FML_HANDSHAKE_MARKER)
                    && let Ok(mut guard) = state.lock()
                {
                    guard.fml_handshakes += 1;
                }
                match handshake.next_state {
                    1 => conn.phase = Phase::Status1710,
                    2 => conn.phase = Phase::Login1710,
                    _ => return false,
                }
                return true;
            }
            if handshake.protocol_version == PROTOCOL_1_12_2 {
                if handshake.server_address.contains(FML_HANDSHAKE_MARKER)
                    && let Ok(mut guard) = state.lock()
                {
                    guard.fml_handshakes += 1;
                }
                match handshake.next_state {
                    1 => conn.phase = Phase::Status112,
                    2 => conn.phase = Phase::Login112,
                    _ => return false,
                }
                return true;
            }
            if handshake.protocol_version == PROTOCOL_1_20_1 {
                if handshake.server_address.contains(FML3_HANDSHAKE_MARKER)
                    && let Ok(mut guard) = state.lock()
                {
                    guard.fml3_handshakes += 1;
                }
                match handshake.next_state {
                    1 => conn.phase = Phase::Status763,
                    2 => conn.phase = Phase::Login763,
                    _ => return false,
                }
                return true;
            }
            if handshake.protocol_version >= PROTOCOL_26_X_MIN {
                match handshake.next_state {
                    1 => conn.phase = Phase::Status26x,
                    2 => conn.phase = Phase::Login,
                    _ => return false,
                }
                return true;
            }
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
        Phase::Status1710 => handle_1_7_10_status(state, settings, frame, conn),
        Phase::Login1710 => handle_1_7_10_login(state, settings, frame, conn),
        Phase::Play1710 => handle_1_7_10_play(state, settings, frame, conn),
        Phase::Status112 => handle_legacy_1_12_2_status(state, settings, frame, conn),
        Phase::Login112 => handle_legacy_1_12_2_login(state, settings, frame, conn),
        Phase::Play112 => handle_legacy_1_12_2_play(state, settings, frame, conn),
        Phase::Status763 => handle_1_20_1_status(state, settings, frame, conn),
        Phase::Login763 => handle_1_20_1_login(state, settings, frame, conn),
        Phase::Play763 => handle_1_20_1_play(state, settings, frame, conn),
        Phase::Status26x => handle_26_x_status(state, settings, frame, conn),
        Phase::Status => match frame.packet_id {
            x if x == StatusRequest::ID => {
                if StatusRequest::decode(&frame.payload).is_err() {
                    return false;
                }
                let online = state.lock().map_or(0, |guard| guard.online_players);
                conn.writer.send(&StatusResponse {
                    json: status_json(online, &settings.motd, settings.max_players),
                })
            }
            x if x == PingRequest::ID => {
                let Ok(ping) = PingRequest::decode(&frame.payload) else {
                    return false;
                };
                conn.writer.send(&PongResponse {
                    payload: ping.payload,
                })
            }
            _ => false,
        },
        Phase::Login => handle_login_frame(settings, frame, conn),
        Phase::AwaitKnownPacks => {
            if frame.packet_id == ClientInfo26xC2S::ID {
                conn.saw_real_client_config = true;
                if conn.client_protocol >= PROTOCOL_26_X_MIN {
                    return ClientInfo26xC2S::decode(&frame.payload).is_ok();
                }
                return true;
            }
            // Modded clients may advertise plugin channels during
            // Configuration before selecting known packs; negotiate
            // and stay in this phase (vanilla clients never send it).
            if frame.packet_id == CONFIG_CUSTOM_PAYLOAD_C2S_ID {
                return handle_configuration_custom_payload(state, settings, conn, &frame.payload);
            }
            if frame.packet_id == 0x05
                && conn.client_protocol == PROTOCOL_1_21_1
                && conn.registry_sync != RegistrySync::Idle
                && frame.payload == fabric_sync::PING
            {
                return fabric_sync::without_direct(settings, conn);
            }
            if frame.packet_id != SelectKnownPacksC2S::ID {
                return false;
            }
            let Ok(selected) = SelectKnownPacksC2S::decode(&frame.payload) else {
                return false;
            };
            conn.known_pack_vanilla = selected.packs.iter().any(|pack| {
                pack.namespace == "minecraft" && pack.id == "core" && pack.version == "1.21.1"
            });
            conn.select_known_packs_received = true;
            // NeoForge negotiation in flight (empty query sent on
            // brand, client's neoforge:register not yet answered):
            // defer registries + FinishConfiguration until
            // neoforge:network has been sent. The neoforge:register
            // handler resumes this flow via
            // select_known_packs_received.
            if conn.is_neoforge_client && conn.neoforge_query_sent && !conn.neoforge_setup_sent {
                trace_wire(format!(
                    "neoforge_finish_deferred user={}",
                    conn.username
                ));
                return true;
            }
            // Desktop path: all 11 full vanilla registries an
            // unmodified 1.21.1 client requires; legacy path: the
            // historical 5 minimal registries. Then tags, then finish.
            send_configuration_registries_and_finish(settings, conn)
        }
        Phase::AwaitFinishAck => {
            if frame.packet_id == ClientInfo26xC2S::ID {
                return true;
            }
            if frame.packet_id == 0x04 || frame.packet_id == 0x05 {
                return true;
            }
            // Late modded channel advertisements (after the registry
            // burst) negotiate the same way, without disturbing the
            // finish-acknowledge transition into Play.
            if frame.packet_id == CONFIG_CUSTOM_PAYLOAD_C2S_ID {
                return handle_configuration_custom_payload(state, settings, conn, &frame.payload);
            }
            if frame.packet_id != AcknowledgeFinishConfiguration::ID {
                return false;
            }
            if AcknowledgeFinishConfiguration::decode(&frame.payload).is_err() {
                return false;
            }
            handle_play_join(state, chunks, settings, conn)
        }
        Phase::Play => handle_play_frame(state, settings, frame, conn),
    }
}

struct LoadedPlayerSpawn {
    pos: [f64; 3],
    rotation: [f32; 2],
    held_slot: i32,
    health: f32,
    food_level: i32,
    xp_level: i32,
    xp_progress: f32,
    player_save: Option<PlayerSave>,
}

fn load_or_init_player_save(
    settings: &SessionSettings,
    uuid: &[u8; 16],
    default_pos: [f64; 3],
) -> LoadedPlayerSpawn {
    let default_rot = [0.0_f32, 0.0_f32];
    let default_slot = 0_i32;
    let default_health = 20.0_f32;
    let default_food = 20_i32;
    let default_xp_level = 0_i32;
    let default_xp_progress = 0.0_f32;
    let path = playerdata_file_path(&settings.world_dir, uuid);
    if path.is_file() {
        match PlayerSave::read_from_file(&path) {
            Ok(save) => {
                return LoadedPlayerSpawn {
                    pos: save.pos,
                    rotation: save.rotation,
                    held_slot: save.selected_item_slot.clamp(0, 8),
                    health: save.health,
                    food_level: save.food_level.max(0),
                    xp_level: save.xp_level.max(0),
                    xp_progress: save.xp_progress.clamp(0.0, 1.0),
                    player_save: Some(save),
                };
            }
            Err(err) => {
                eprintln!(
                    "failed to read playerdata {}: {err} (falling back to defaults)",
                    path.display()
                );
                return LoadedPlayerSpawn {
                    pos: default_pos,
                    rotation: default_rot,
                    held_slot: default_slot,
                    health: default_health,
                    food_level: default_food,
                    xp_level: default_xp_level,
                    xp_progress: default_xp_progress,
                    player_save: None,
                };
            }
        }
    }
    let save = if settings.save_world && !settings.own_world {
        Some(default_player_save(
            default_pos,
            default_rot,
            default_slot,
            default_health,
            default_food,
            default_xp_level,
            default_xp_progress,
        ))
    } else {
        None
    };
    LoadedPlayerSpawn {
        pos: default_pos,
        rotation: default_rot,
        held_slot: default_slot,
        health: default_health,
        food_level: default_food,
        xp_level: default_xp_level,
        xp_progress: default_xp_progress,
        player_save: save,
    }
}

fn handle_play_join(
    state: &Arc<Mutex<VanillaState>>,
    chunks: &[ChunkDataPacket],
    settings: &SessionSettings,
    conn: &mut ConnState,
) -> bool {
    let default_pos = if settings.desktop_join {
        [
            f64::from(settings.spawn_pos.0) + 0.5,
            f64::from(settings.spawn_pos.1.saturating_add(2)),
            f64::from(settings.spawn_pos.2) + 0.5,
        ]
    } else {
        [0.0, 64.0, 0.0]
    };
    let LoadedPlayerSpawn {
        pos,
        rotation,
        held_slot,
        health,
        food_level,
        xp_level,
        xp_progress,
        player_save,
    } = load_or_init_player_save(settings, &conn.player_uuid, default_pos);

    let entity_id = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let id = guard.next_entity_id;
        guard.next_entity_id += 1;
        guard.online_players += 1;
        if conn.client_protocol >= PROTOCOL_26_X_MIN {
            guard.joins_26_x += 1;
        }
        id
    };
    conn.phase = Phase::Play;
    conn.entity_id = Some(entity_id);

    let login = VanillaPlayLoginS2C {
        entity_id,
        is_hardcore: false,
        dimension_names: vec!["minecraft:overworld".to_owned()],
        max_players: settings.max_players,
        view_distance: settings.view_distance,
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
    let held_slot_u8 = u8::try_from(held_slot.clamp(0, 8)).unwrap_or(0);
    let modded_chunks_owned: Option<Vec<ChunkDataPacket>> =
        if conn.plains_id != 0 || !conn.block_state_table.modded_defaults_sorted().is_empty() {
            state.lock().ok().map(|guard| {
                chunks
                    .iter()
                    .map(|pkt| {
                        guard
                            .loaded_chunks
                            .get(&ChunkPos::new(pkt.chunk_x, pkt.chunk_z))
                            .map_or_else(
                                || pkt.clone(),
                                |col| {
                                    chunk_packet_from_column_with_table(
                                        col,
                                        true,
                                        conn.plains_id,
                                        &conn.block_state_table,
                                    )
                                },
                            )
                    })
                    .collect()
            })
        } else {
            None
        };
    let send_chunks: &[ChunkDataPacket] = modded_chunks_owned.as_deref().unwrap_or(chunks);
    let join_ok = if settings.desktop_join {
        let batch_size = i32::try_from(send_chunks.len()).unwrap_or(i32::MAX);
        conn.writer.send(&login)
            && conn.writer.send(&SetDefaultSpawnPositionS2C {
                location: WireBlockPos::new(
                    settings.spawn_pos.0,
                    settings.spawn_pos.1,
                    settings.spawn_pos.2,
                ),
                angle: 0.0,
            })
            && conn.writer.send(&SetHeldItemS2C { slot: held_slot_u8 })
            && conn.writer.send(&GameEventS2C {
                event: GAME_EVENT_START_WAITING_FOR_LEVEL_CHUNKS,
                value: 0.0,
            })
            && conn.writer.send(&SetCenterChunk {
                chunk_x: settings.spawn_pos.0.div_euclid(16),
                chunk_z: settings.spawn_pos.2.div_euclid(16),
            })
            && conn.writer.send(&ChunkBatchStartS2C)
            && send_chunks.iter().all(|chunk| conn.writer.send(chunk))
            && conn.writer.send(&ChunkBatchFinishedS2C { batch_size })
            && conn.writer.send(&SynchronizePlayerPosition {
                x: pos[0],
                y: pos[1],
                z: pos[2],
                yaw: rotation[0],
                pitch: rotation[1],
                flags: 0,
                teleport_id: 1,
            })
            && conn.writer.send(&PlayKeepAliveS2C {
                keep_alive_id: PLAY_KEEP_ALIVE_ID,
            })
            && (!(conn.known_pack_vanilla && conn.saw_real_client_config)
                || conn.writer.send(&SystemChatMessageS2C::from_plain_text(
                    &format!("{} joined the game", conn.username),
                    false,
                )))
    } else {
        conn.writer.send(&login)
            && conn.writer.send(&SetCenterChunk {
                chunk_x: settings.spawn_pos.0.div_euclid(16),
                chunk_z: settings.spawn_pos.2.div_euclid(16),
            })
            && send_chunks.iter().all(|chunk| conn.writer.send(chunk))
            && conn.writer.send(&SynchronizePlayerPosition {
                x: pos[0],
                y: pos[1],
                z: pos[2],
                yaw: rotation[0],
                pitch: rotation[1],
                flags: 0,
                teleport_id: 1,
            })
    };
    if !join_ok {
        return false;
    }
    conn.current_chunk = Some(chunk_pos_for_world(pos[0], pos[2]));
    conn.sent_chunks = chunks
        .iter()
        .map(|chunk| ChunkPos::new(chunk.chunk_x, chunk.chunk_z))
        .collect();
    if let Some(registry) = settings.content_registry.as_deref()
        && (conn.saw_real_client_config
            || negotiated_sync_loader(&conn.negotiated_channels).is_some())
    {
        // Real 1.21.1 desktop clients decode exact RecipeHolder.STREAM_CODEC
        // numeric serializer IDs; headless probes keep the WireRecipe format.
        // The 1.21.1 recipe packet is only valid for 1.21.1-protocol
        // clients: newer-era clients (which also mark
        // `saw_real_client_config`, e.g. via ClientInfo) must never
        // receive it, so their recipe sync is skipped entirely.
        let sent = if conn.saw_real_client_config && conn.client_protocol != PROTOCOL_1_21_1 {
            true
        } else if conn.saw_real_client_config {
            let real_recipes =
                build_real_1_21_1_recipes_with_items(registry, &conn.item_protocol_table);
            trace_wire(format!(
                "update_recipes_1_21_1 count={} user={}",
                real_recipes.recipes.len(),
                conn.username
            ));
            conn.writer.send(&real_recipes)
        } else {
            let recipes = build_update_recipes(registry);
            conn.writer.send(&recipes)
        };
        if !sent {
            return false;
        }
        if let Ok(mut guard) = state.lock() {
            guard.recipes_sent += 1;
        }
    }

    if settings.multiplayer_visibility {
        let saturation = 5.0_f32.min(food_level as f32);
        if !conn.writer.send(&SetHealthS2C {
            health,
            food: food_level,
            saturation,
        }) || !conn.writer.send(&SetExperienceS2C {
            experience_bar: xp_progress,
            level: xp_level,
            total_experience: 0,
        }) || !conn.writer.send(&UpdateTimeS2C {
            world_age: 1000,
            time_of_day: 6000,
        }) {
            return false;
        }
    }

    let newcomer = PeerEntry {
        menu: menu::Menu::default(),
        entity_id,
        uuid: conn.player_uuid,
        username: conn.username.clone(),
        pos,
        rotation,
        on_ground: true,
        sneaking: false,
        sprinting: false,
        selected_item_slot: held_slot,
        creative_slots: BTreeMap::new(),
        health,
        xp_level,
        writer: conn.writer.clone(),
        player_save,
        is_real_client: conn.saw_real_client_config,
    };

    let mut restored_slots = Vec::new();
    let existing_peers: Vec<PeerEntry> = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let mut peers: Vec<PeerEntry> = guard.peers.values().cloned().collect();
        peers.sort_by_key(|p| p.entity_id);
        let mut survival_player = SurvivalPlayer::new(entity_id, pos);
        if let Some(save) = &newcomer.player_save {
            for saved in &save.inventory {
                let Ok(index) = usize::try_from(saved.slot) else { continue };
                let Some(slot) = survival_player.inventory.get_mut(index) else { continue };
                let Ok(count) = u32::try_from(saved.count) else { continue };
                *slot = Some(SurvivalItemStack::with_max_stack(saved.id.clone(), count, settings.limits.get(&saved.id)));
                if let Some(wire_id) = conn.item_protocol_table.lookup(&saved.id) {
                    restored_slots.push(ContainerSetSlotS2C {
                        window_id: 0,
                        state_id: 0,
                        slot: container_slot_for_inventory(index),
                        item_count: saved.count,
                        item_id: Some(wire_id),
                    });
                }
            }
        }
        guard.peers.insert(entity_id, newcomer);
        survival_player.health = health;
        survival_player.food = food_level;
        survival_player.held_slot = usize::try_from(held_slot.clamp(0, 8)).unwrap_or(0);
        guard.survival.players.insert(entity_id, survival_player);
        peers
    };
    for slot in restored_slots {
        if !conn.writer.send(&slot) {
            return false;
        }
    }

    if settings.multiplayer_visibility {
        let actions = PlayerInfoUpdateS2C::ADD_PLAYER
            | PlayerInfoUpdateS2C::UPDATE_GAME_MODE
            | PlayerInfoUpdateS2C::UPDATE_LISTED
            | PlayerInfoUpdateS2C::UPDATE_LATENCY;

        let mut all_entries = Vec::with_capacity(existing_peers.len() + 1);
        for peer in &existing_peers {
            all_entries.push(build_player_info_entry(peer.uuid, &peer.username));
        }
        all_entries.push(build_player_info_entry(conn.player_uuid, &conn.username));
        if !conn.writer.send(&PlayerInfoUpdateS2C {
            actions,
            entries: all_entries,
        }) {
            return false;
        }
        for peer in &existing_peers {
            if !conn.writer.send(&build_spawn_entity(
                peer.entity_id,
                peer.uuid,
                peer.pos,
                peer.rotation,
            )) {
                return false;
            }
        }

        let newcomer_info = PlayerInfoUpdateS2C {
            actions,
            entries: vec![build_player_info_entry(conn.player_uuid, &conn.username)],
        };
        let newcomer_spawn = build_spawn_entity(entity_id, conn.player_uuid, pos, rotation);
        for peer in &existing_peers {
            if !peer.writer.send_pair(&newcomer_info, &newcomer_spawn) {
                eprintln!("multiplayer join broadcast to peer {} failed", peer.entity_id);
            }
        }
    }
    if std::env::var_os("MCHYPER_JOIN_SHOWCASE_MODDED").is_some() && conn.saw_real_client_config {
        let mut per_ns: BTreeMap<String, usize> = BTreeMap::new();
        let mut showcase: Vec<(String, i32)> = Vec::new();
        for (block_name, state_id) in conn.block_state_table.modded_defaults_sorted() {
            let ns = block_name
                .split_once(':')
                .map_or("", |(n, _)| n)
                .to_owned();
            let count = per_ns.entry(ns).or_insert(0);
            if *count < 2 {
                *count += 1;
                showcase.push((block_name, state_id));
            }
        }
        let base_x = floor_i32(pos[0]);
        let base_y = floor_i32(pos[1]);
        let base_z = floor_i32(pos[2]).saturating_add(3);
        let mut placed_summary = Vec::new();
        for (idx, (block_name, state_id)) in showcase.into_iter().enumerate() {
            let bx = base_x.saturating_add(i32::try_from(idx).unwrap_or(0)).saturating_sub(1);
            let wire_pos = WireBlockPos::new(bx, base_y, base_z);
            let be_pos = BlockPos::new(bx, base_y, base_z);
            apply_block_change(state, &conn.current_dimension, wire_pos, state_id);
            if let Ok(mut guard) = state.lock() {
                let _ = guard
                    .mod_be_ticker
                    .attach_matching_target_for_block(be_pos, &block_name);
            }
            if !conn.writer.send(&BlockUpdate {
                pos: wire_pos,
                block_state_id: state_id,
            }) {
                return false;
            }
            placed_summary.push(format!("{block_name}@{bx},{base_y},{base_z}=state:{state_id}"));
        }
        if !placed_summary.is_empty() {
            eprintln!(
                "showcase_modded_placed count={} blocks=[{}]",
                placed_summary.len(),
                placed_summary.join(", ")
            );
        }
    }
    true
}

fn handle_login_frame(
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    if frame.packet_id == LoginStart::ID {
        let (name, uuid) = if conn.client_protocol >= PROTOCOL_26_X_MIN {
            let Ok(start) = LoginStart26xC2S::decode(&frame.payload) else {
                return false;
            };
            (start.username, start.uuid)
        } else {
            let Ok(start) = LoginStart::decode(&frame.payload) else {
                return false;
            };
            (start.name, start.uuid)
        };
        conn.player_uuid = uuid;
        conn.username = name.clone();
        // Negative configured threshold disables compression: no
        // SetCompression packet and plain framing throughout.
        if settings.compression_threshold >= 0 {
            if !conn.writer.send(&SetCompression {
                threshold: settings.compression_threshold,
            }) {
                return false;
            }
            conn.threshold = Some(settings.compression_threshold);
            conn.writer.threshold = conn.threshold;
        }
        if conn.client_protocol >= PROTOCOL_26_X_MIN {
            conn.writer.send(&LoginSuccess26xS2C {
                uuid,
                username: name,
                properties_count: 0,
            })
        } else {
            conn.writer.send(&LoginSuccess {
                uuid,
                username: name,
            })
        }
    } else if frame.packet_id == LoginAcknowledged::ID {
        if LoginAcknowledged::decode(&frame.payload).is_err() {
            return false;
        }
        conn.phase = Phase::AwaitKnownPacks;
        if conn.client_protocol == PROTOCOL_1_21_1 && settings.catalog.is_some() && settings.desktop_join {
            let mut brand = mchyper_proto::codec::WireWriter::new();
            brand.write_string("minecraft:brand");
            brand.write_string("MC Hyper");
            let mut flags = mchyper_proto::codec::WireWriter::new();
            flags.write_varint(1);
            flags.write_string("minecraft:vanilla");
            if !conn.writer.send_raw(CONFIG_CUSTOM_PAYLOAD_S2C_ID, &brand.into_bytes())
                || !conn.writer.send_raw(0x0c, &flags.into_bytes())
            {
                return false;
            }
        }
        conn.writer.send(&SelectKnownPacksS2C {
            packs: known_packs(),
        })
    } else {
        false
    }
}

fn offline_player_uuid(username: &str) -> [u8; 16] {
    let mut uuid = [0u8; 16];
    let (chunks, _) = uuid.as_chunks_mut::<4>();
    for (idx, chunk) in chunks.iter_mut().enumerate() {
        let word = fnv1a_32(&format!("OfflinePlayer:{idx}:{username}")).to_be_bytes();
        chunk.copy_from_slice(&word);
    }
    uuid[6] = (uuid[6] & 0x0F) | 0x30;
    uuid[8] = (uuid[8] & 0x3F) | 0x80;
    uuid
}

fn collect_non_minecraft_namespace(id: &str, out: &mut BTreeSet<String>) {
    if let Some((ns, _)) = id.split_once(':') {
        let ns = ns.trim();
        if !ns.is_empty() && ns != "minecraft" {
            out.insert(ns.to_owned());
        }
    }
}

fn collect_mod_namespaces(content_registry: Option<&PackContentRegistry>) -> BTreeSet<String> {
    let mut namespaces = BTreeSet::new();
    if let Some(reg) = content_registry {
        for id in &reg.blocks {
            collect_non_minecraft_namespace(id, &mut namespaces);
        }
        for id in &reg.items {
            collect_non_minecraft_namespace(id, &mut namespaces);
        }
        for id in &reg.dimensions {
            collect_non_minecraft_namespace(id, &mut namespaces);
        }
        for recipe in &reg.recipes {
            collect_non_minecraft_namespace(&recipe.id, &mut namespaces);
            collect_non_minecraft_namespace(&recipe.result_item, &mut namespaces);
        }
        for key in reg.tags.keys() {
            let id = key.split_once('/').map_or(key.as_str(), |(_, id)| id);
            collect_non_minecraft_namespace(id, &mut namespaces);
        }
    }
    namespaces
}

fn forge_modinfo_entries(content_registry: Option<&PackContentRegistry>) -> Vec<ForgeModInfoEntry> {
    let namespaces = collect_mod_namespaces(content_registry);
    if namespaces.is_empty() {
        vec![ForgeModInfoEntry {
            modid: "mchyper".to_owned(),
            version: "0.1.0".to_owned(),
        }]
    } else {
        namespaces
            .into_iter()
            .map(|modid| ForgeModInfoEntry {
                modid,
                version: "1.0.0".to_owned(),
            })
            .collect()
    }
}

fn forge_763_mod_entries(content_registry: Option<&PackContentRegistry>) -> Vec<Forge763ModEntry> {
    let namespaces = collect_mod_namespaces(content_registry);
    if namespaces.is_empty() {
        vec![Forge763ModEntry {
            mod_id: "mchyper".to_owned(),
            mod_marker: "0.1.0".to_owned(),
        }]
    } else {
        namespaces
            .into_iter()
            .map(|mod_id| Forge763ModEntry {
                mod_id,
                mod_marker: "1.0.0".to_owned(),
            })
            .collect()
    }
}

fn handle_modded_status(
    state: &Arc<Mutex<VanillaState>>,
    frame: &RawFrame,
    conn: &ConnState,
    build_json: impl FnOnce(i32) -> String,
) -> bool {
    match frame.packet_id {
        x if x == StatusRequest::ID => {
            if StatusRequest::decode(&frame.payload).is_err() {
                return false;
            }
            let online = i32::try_from(state.lock().map_or(0, |guard| guard.online_players))
                .unwrap_or(i32::MAX);
            let json = build_json(online);
            conn.writer.send(&StatusResponse { json })
        }
        x if x == PingRequest::ID => {
            let Ok(ping) = PingRequest::decode(&frame.payload) else {
                return false;
            };
            conn.writer.send(&PongResponse {
                payload: ping.payload,
            })
        }
        _ => false,
    }
}

fn handle_1_7_10_status(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    handle_modded_status(state, frame, conn, |online| {
        let mods = forge_modinfo_entries(settings.content_registry.as_deref());
        build_1_7_10_status_json(&settings.motd, settings.max_players, online, &mods)
    })
}

fn handle_1_7_10_login(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    if frame.packet_id != LoginStart1710C2S::ID {
        return false;
    }
    let Ok(start) = LoginStart1710C2S::decode(&frame.payload) else {
        return false;
    };
    conn.username = start.username;
    conn.player_uuid = offline_player_uuid(&conn.username);

    // Protocol 5 (1.7.10) has no Set Compression packet — framing stays plain.
    if !conn.writer.send(&LoginSuccess1710S2C {
        uuid_dashed: format_uuid_dashed(&conn.player_uuid),
        username: conn.username.clone(),
    }) {
        return false;
    }

    let entity_id = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let id = guard.next_entity_id;
        guard.next_entity_id += 1;
        guard.online_players += 1;
        guard.joins_1_7_10 += 1;
        id
    };
    conn.phase = Phase::Play1710;
    conn.entity_id = Some(entity_id);

    let join = JoinGame1710S2C {
        entity_id,
        gamemode: 0,
        dimension: 0,
        difficulty: 1,
        max_players: u8::try_from(settings.max_players.clamp(0, 255)).unwrap_or(20),
        level_type: "default".to_owned(),
    };
    let spawn = SpawnPosition1710S2C {
        x: settings.spawn_pos.0,
        y: settings.spawn_pos.1,
        z: settings.spawn_pos.2,
    };
    let keep_alive = KeepAlive1710 {
        id: PLAY_KEEP_ALIVE_1710_ID,
    };

    conn.writer.send(&join) && conn.writer.send(&spawn) && conn.writer.send(&keep_alive)
}

fn handle_1_7_10_play(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    match frame.packet_id {
        x if x == KeepAlive1710::ID => {
            if KeepAlive1710::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == ChatMessage1710C2S::ID => {
            let Ok(chat) = ChatMessage1710C2S::decode(&frame.payload) else {
                return false;
            };
            let trimmed = chat.message.trim();
            let json_data = if trimmed.starts_with('/') {
                if let Ok(mut guard) = state.lock() {
                    guard.chat_commands += 1;
                }
                let reply_text = command_reply(trimmed, state, settings, conn.entity_id);
                format!("{{\"text\":\"{}\"}}", json_escape(&reply_text))
            } else {
                let text = format!("<{}> {}", conn.username, chat.message);
                format!("{{\"text\":\"{}\"}}", json_escape(&text))
            };
            conn.writer.send(&ChatMessage1710S2C { json_data })
        }
        _ => true,
    }
}

fn handle_26_x_status(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    match frame.packet_id {
        x if x == StatusRequest::ID => {
            if StatusRequest::decode(&frame.payload).is_err() {
                return false;
            }
            let online = if let Ok(mut guard) = state.lock() {
                if !conn.status_ping_counted {
                    guard.pings_26_x += 1;
                    conn.status_ping_counted = true;
                }
                guard.online_players
            } else {
                0
            };
            // Adapter discovery needs the host protocol, even when the ping is newer.
            conn.writer.send(&StatusResponse {
                json: status_json(online, &settings.motd, settings.max_players),
            })
        }
        x if x == PingRequest::ID => {
            let Ok(ping) = PingRequest::decode(&frame.payload) else {
                return false;
            };
            if !conn.status_ping_counted
                && let Ok(mut guard) = state.lock()
            {
                guard.pings_26_x += 1;
                conn.status_ping_counted = true;
            }
            conn.writer.send(&PongResponse {
                payload: ping.payload,
            })
        }
        _ => false,
    }
}

fn handle_legacy_1_12_2_status(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    handle_modded_status(state, frame, conn, |online| {
        let mods = forge_modinfo_entries(settings.content_registry.as_deref());
        build_1_12_2_status_json(&settings.motd, settings.max_players, online, &mods)
    })
}

fn handle_1_20_1_status(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    handle_modded_status(state, frame, conn, |online| {
        let mods = forge_763_mod_entries(settings.content_registry.as_deref());
        build_1_20_1_status_json(&settings.motd, settings.max_players, online, &mods)
    })
}

fn handle_1_20_1_login(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    if frame.packet_id != LoginStart763C2S::ID {
        return false;
    }
    let Ok(start) = LoginStart763C2S::decode(&frame.payload) else {
        return false;
    };
    conn.username = start.username;
    conn.player_uuid = offline_player_uuid(&conn.username);

    if settings.compression_threshold >= 0 {
        if !conn.writer.send(&SetCompression763S2C {
            threshold: settings.compression_threshold,
        }) {
            return false;
        }
        conn.threshold = Some(settings.compression_threshold);
        conn.writer.threshold = conn.threshold;
    }

    if !conn.writer.send(&LoginSuccess763S2C {
        uuid: conn.player_uuid,
        username: conn.username.clone(),
        properties_count: 0,
    }) {
        return false;
    }

    let entity_id = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let id = guard.next_entity_id;
        guard.next_entity_id += 1;
        guard.online_players += 1;
        guard.joins_1_20_1 += 1;
        id
    };
    conn.phase = Phase::Play763;
    conn.entity_id = Some(entity_id);

    let join = LoginPlay763S2C {
        entity_id,
        is_hardcore: false,
        gamemode: 0,
        previous_gamemode: -1,
        dimension_names: vec![
            "minecraft:overworld".to_owned(),
            "minecraft:the_nether".to_owned(),
            "minecraft:the_end".to_owned(),
        ],
        registry_codec_nbt: minimal_1_20_1_registry_codec_nbt(),
        dimension_type: "minecraft:overworld".to_owned(),
        dimension_name: "minecraft:overworld".to_owned(),
        hashed_seed: 0x05EE_D763,
        max_players: settings.max_players,
        view_distance: 10,
        simulation_distance: 10,
        reduced_debug_info: false,
        enable_respawn_screen: true,
        is_debug: false,
        is_flat: false,
        has_death_location: false,
        portal_cooldown: 0,
    };
    let spawn = SetDefaultSpawnPosition763S2C {
        location: WireBlockPos::new(
            settings.spawn_pos.0,
            settings.spawn_pos.1,
            settings.spawn_pos.2,
        ),
        angle: 0.0,
    };
    let pos_look = SynchronizePlayerPosition763S2C {
        x: f64::from(settings.spawn_pos.0) + 0.5,
        y: f64::from(settings.spawn_pos.1.saturating_add(2)),
        z: f64::from(settings.spawn_pos.2) + 0.5,
        yaw: 0.0,
        pitch: 0.0,
        flags: 0,
        teleport_id: 1,
    };
    let keep_alive = KeepAlive763S2C {
        id: PLAY_KEEP_ALIVE_ID,
    };

    conn.writer.send(&join)
        && conn.writer.send(&spawn)
        && conn.writer.send(&pos_look)
        && conn.writer.send(&keep_alive)
}

fn handle_1_20_1_play(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    match frame.packet_id {
        x if x == KeepAlive763C2S::ID => {
            if KeepAlive763C2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == ChatCommand763C2S::ID => {
            let Ok(command) = ChatCommand763C2S::decode(&frame.payload) else {
                return false;
            };
            if let Ok(mut guard) = state.lock() {
                guard.chat_commands += 1;
            }
            let reply_text = command_reply(&command.command, state, settings, conn.entity_id);
            let json_content = format!("{{\"text\":\"{}\"}}", json_escape(&reply_text));
            conn.writer.send(&SystemChat763S2C {
                json_content,
                overlay: false,
            })
        }
        _ => true,
    }
}

fn handle_legacy_1_12_2_login(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    if frame.packet_id != LoginStart112C2S::ID {
        return false;
    }
    let Ok(start) = LoginStart112C2S::decode(&frame.payload) else {
        return false;
    };
    conn.username = start.username;
    conn.player_uuid = offline_player_uuid(&conn.username);

    if settings.compression_threshold >= 0 {
        if !conn.writer.send(&SetCompression112S2C {
            threshold: settings.compression_threshold,
        }) {
            return false;
        }
        conn.threshold = Some(settings.compression_threshold);
        conn.writer.threshold = conn.threshold;
    }

    if !conn.writer.send(&LoginSuccess112S2C {
        uuid_dashed: format_uuid_dashed(&conn.player_uuid),
        username: conn.username.clone(),
    }) {
        return false;
    }

    let entity_id = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let id = guard.next_entity_id;
        guard.next_entity_id += 1;
        guard.online_players += 1;
        guard.legacy_1_12_2_joins += 1;
        id
    };
    conn.phase = Phase::Play112;
    conn.entity_id = Some(entity_id);

    let join = JoinGame112S2C {
        entity_id,
        gamemode: 0,
        dimension: 0,
        difficulty: 1,
        max_players: u8::try_from(settings.max_players.clamp(0, 255)).unwrap_or(20),
        level_type: "default".to_owned(),
        reduced_debug_info: false,
    };
    let spawn = SpawnPosition112S2C {
        location: WireBlockPos::new(
            settings.spawn_pos.0,
            settings.spawn_pos.1,
            settings.spawn_pos.2,
        ),
    };
    let pos_look = PlayerPosLook112S2C {
        x: f64::from(settings.spawn_pos.0) + 0.5,
        y: f64::from(settings.spawn_pos.1.saturating_add(2)),
        z: f64::from(settings.spawn_pos.2) + 0.5,
        yaw: 0.0,
        pitch: 0.0,
        flags: 0,
        teleport_id: 1,
    };
    let keep_alive = KeepAlive112S2C {
        id: PLAY_KEEP_ALIVE_ID,
    };

    conn.writer.send(&join)
        && conn.writer.send(&spawn)
        && conn.writer.send(&pos_look)
        && conn.writer.send(&keep_alive)
}

fn handle_legacy_1_12_2_play(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &ConnState,
) -> bool {
    match frame.packet_id {
        x if x == KeepAlive112C2S::ID => {
            if KeepAlive112C2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == ChatMessage112C2S::ID => {
            let Ok(chat) = ChatMessage112C2S::decode(&frame.payload) else {
                return false;
            };
            let trimmed = chat.message.trim();
            if trimmed.starts_with('/') {
                if let Ok(mut guard) = state.lock() {
                    guard.chat_commands += 1;
                }
                let reply_text = command_reply(trimmed, state, settings, conn.entity_id);
                let json_data = format!("{{\"text\":\"{}\"}}", json_escape(&reply_text));
                conn.writer.send(&ChatMessage112S2C {
                    json_data,
                    position: 1,
                })
            } else {
                let text = format!("<{}> {}", conn.username, chat.message);
                let json_data = format!("{{\"text\":\"{}\"}}", json_escape(&text));
                conn.writer.send(&ChatMessage112S2C {
                    json_data,
                    position: 0,
                })
            }
        }
        _ => true,
    }
}

fn parse_target_dimension(raw: &str) -> Option<DimensionId> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "overworld" | "minecraft:overworld" => Some(DimensionId::overworld()),
        "nether" | "the_nether" | "minecraft:the_nether" => Some(DimensionId::the_nether()),
        "end" | "the_end" | "minecraft:the_end" => Some(DimensionId::the_end()),
        _ => {
            if is_valid_namespaced(trimmed) {
                DimensionId::parse(trimmed)
            } else {
                None
            }
        }
    }
}

fn dimension_type_id_for(dim: &DimensionId) -> i32 {
    if dim.namespace == "minecraft" {
        match dim.path.as_str() {
            "overworld" => 0,
            "the_nether" => 1,
            "the_end" => 2,
            _ => 0,
        }
    } else {
        0
    }
}

fn ensure_multi_dim(state: &mut VanillaState) -> Option<&mut MultiDimWorld> {
    if !state.multi_dim_attempted {
        state.multi_dim_attempted = true;
        if let Some(dir) = state.multi_dim_world_dir.as_deref()
            && dir.is_dir()
        {
            state.multi_dim = MultiDimWorld::open(dir).ok();
        }
    }
    state.multi_dim.as_mut()
}

fn collect_dim_window_columns(
    state: &mut VanillaState,
    target_dim: &DimensionId,
    dest_chunk: ChunkPos,
) -> Vec<ChunkColumn> {
    let mut columns = Vec::new();
    let mut hydrated_records = Vec::new();
    let window_loaded = {
        let Some(md) = ensure_multi_dim(state) else {
            return columns;
        };
        if md.dimension(target_dim).is_none() {
            return columns;
        }
        if let Err(err) = md.ensure_chunk_window(target_dim, dest_chunk, 1) {
            eprintln!("vanilla session /dim chunk window hydration for {target_dim} failed: {err}");
            return columns;
        }
        if let Some(dim_state) = md.dimension(target_dim) {
            for cz in (dest_chunk.z - 1)..=(dest_chunk.z + 1) {
                for cx in (dest_chunk.x - 1)..=(dest_chunk.x + 1) {
                    if let Some(col) = dim_state.chunks.get(&ChunkPos::new(cx, cz)) {
                        columns.push(col.clone());
                    }
                }
            }
            hydrated_records.extend(dim_state.block_entities.records.values().cloned());
        }
        true
    };
    if window_loaded && !hydrated_records.is_empty() {
        let dirty_keys = state
            .dirty_be_by_dim
            .entry(target_dim.clone())
            .or_default();
        let store = state
            .block_entities_by_dim
            .entry(target_dim.clone())
            .or_default();
        for record in hydrated_records {
            let key = pos_key(record.pos);
            if !dirty_keys.contains(&key) && !store.records.contains_key(&key) {
                store.insert(record);
            }
        }
    }
    columns
}

fn handle_dim_command(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    conn: &mut ConnState,
    command: &str,
) -> bool {
    let target_arg = command.split_whitespace().nth(1).unwrap_or("");
    let Some(target_dim) = parse_target_dimension(target_arg) else {
        let usage = SystemChatMessageS2C::from_plain_text(
            "MC Hyper /dim: usage /dim <overworld|nether|end|namespace:path>",
            false,
        );
        return conn.writer.send(&usage);
    };

    let current_dim = conn.current_dimension.clone();
    let default_pos = [
        f64::from(settings.spawn_pos.0),
        f64::from(settings.spawn_pos.1),
        f64::from(settings.spawn_pos.2),
    ];
    let (current_pos_f64, rot) = state.lock().ok().map_or((default_pos, [0.0_f32, 0.0_f32]), |guard| {
        conn.entity_id
            .and_then(|id| guard.peers.get(&id))
            .map_or((default_pos, [0.0, 0.0]), |peer| (peer.pos, peer.rotation))
    });

    let floor_coord = |v: f64| -> i32 {
        if v.is_finite() {
            #[allow(clippy::cast_possible_truncation)]
            let coord = v.floor() as i32;
            coord
        } else {
            0
        }
    };
    let current_block_pos = BlockPos::new(
        floor_coord(current_pos_f64[0]),
        floor_coord(current_pos_f64[1]),
        floor_coord(current_pos_f64[2]),
    );
    let dest_pos =
        MultiDimWorld::portal_coord_transform(&current_dim, &target_dim, current_block_pos);
    let dest_chunk = dest_pos.chunk();
    let dest_f64 = [
        f64::from(dest_pos.x),
        f64::from(dest_pos.y),
        f64::from(dest_pos.z),
    ];

    conn.current_dimension = target_dim.clone();
    conn.active_container = None;
    conn.active_be = None;
    conn.active_furnace = None;
    conn.active_crafting_window = None;
    conn.next_teleport_id = conn.next_teleport_id.saturating_add(1);
    let teleport_id = conn.next_teleport_id;
    let target_name = target_dim.as_canonical();

    let mut window_columns = Vec::new();
    if let Ok(mut guard) = state.lock() {
        guard.dimension_switches += 1;
        if let Some(entity_id) = conn.entity_id
            && let Some(peer) = guard.peers.get_mut(&entity_id)
        {
            peer.pos = dest_f64;
            if let Some(save) = peer.player_save.as_mut() {
                save.dimension = target_name.clone();
            }
        }
        window_columns = collect_dim_window_columns(&mut guard, &target_dim, dest_chunk);
        if !window_columns.is_empty() {
            guard.dim_chunks_streamed = guard
                .dim_chunks_streamed
                .saturating_add(u64::try_from(window_columns.len()).unwrap_or(u64::MAX));
        }
    }
    let dim_chunk_packets = if window_columns.is_empty() {
        Vec::new()
    } else {
        packets_from_columns_with_table(
            &window_columns,
            dest_chunk,
            target_dim.path != "the_nether",
            conn.plains_id,
            &conn.block_state_table,
        )
    };

    conn.current_chunk = Some(dest_chunk);
    conn.sent_chunks = dim_chunk_packets
        .iter()
        .map(|pkt| ChunkPos::new(pkt.chunk_x, pkt.chunk_z))
        .collect();
    let respawn = RespawnS2C {
        dimension_type: dimension_type_id_for(&target_dim),
        dimension_name: target_name.clone(),
        hashed_seed: 0x05EE_D767,
        gamemode: 0,
        previous_gamemode: -1,
        is_debug: false,
        is_flat: false,
        death_location: None,
        portal_cooldown: 0,
        data_kept: RespawnS2C::KEEP_ATTRIBUTES | RespawnS2C::KEEP_METADATA,
    };
    let center = SetCenterChunk {
        chunk_x: dest_chunk.x,
        chunk_z: dest_chunk.z,
    };
    let sync_pos = SynchronizePlayerPosition {
        x: dest_f64[0],
        y: dest_f64[1],
        z: dest_f64[2],
        yaw: rot[0],
        pitch: rot[1],
        flags: 0,
        teleport_id,
    };
    let confirm = SystemChatMessageS2C::from_plain_text(
        &format!(
            "MC Hyper /dim: switched to {} at ({}, {}, {})",
            target_name, dest_pos.x, dest_pos.y, dest_pos.z
        ),
        false,
    );

    if !(conn.writer.send(&respawn) && conn.writer.send(&center)) {
        return false;
    }
    if !dim_chunk_packets.is_empty() {
        if !conn.writer.send(&ChunkBatchStartS2C) {
            return false;
        }
        for pkt in &dim_chunk_packets {
            if !conn.writer.send(pkt) {
                return false;
            }
        }
        if !conn.writer.send(&ChunkBatchFinishedS2C {
            batch_size: i32::try_from(dim_chunk_packets.len()).unwrap_or(i32::MAX),
        }) {
            return false;
        }
    }
    conn.writer.send(&sync_pos) && conn.writer.send(&confirm)
}

/// Outbound Survival sync packets emitted by a chat command.
#[derive(Default)]
struct CommandEffects {
    health: Option<SetHealthS2C>,
    slots: Vec<ContainerSetSlotS2C>,
}

/// Normalizes an item id argument to a known vanilla 1.21.1 item/block or
/// a negotiated modded item present in `item_table` (exact `FrozenRegistryPayload`
/// protocol table for this connection).
fn normalize_item_for_table(arg: &str, item_table: &ItemProtocolTable) -> Option<String> {
    let lower = arg.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let name = if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    };
    if item_table.lookup(&name).is_some()
        || (name.starts_with("minecraft:")
            && (vanilla_item_protocol_id(&name).is_some() || lookup_default_state_id(&name) > 0))
    {
        Some(name)
    } else {
        None
    }
}

/// Normalizes an item id argument to `minecraft:<item>` when it resolves to
/// a known vanilla 1.21.1 item or placeable block.
fn normalize_minecraft_item(arg: &str) -> Option<String> {
    normalize_item_for_table(arg, &ItemProtocolTable::vanilla())
}

fn slot_sync_for_stack(
    state: &mut VanillaState,
    inv_idx: usize,
    stack: Option<(String, u32)>,
) -> ContainerSetSlotS2C {
    slot_sync_for_stack_with_table(state, None, inv_idx, stack)
}

fn slot_sync_for_stack_with_table(
    state: &mut VanillaState,
    item_table: Option<&ItemProtocolTable>,
    inv_idx: usize,
    stack: Option<(String, u32)>,
) -> ContainerSetSlotS2C {
    let slot = container_slot_for_inventory(inv_idx);
    match stack.filter(|(item_id, count)| *count > 0 && !item_id.is_empty()) {
        Some((item_id, count)) => {
            let wire_id = item_table
                .and_then(|table| table.lookup(&item_id))
                .unwrap_or_else(|| resolve_or_register_wire_item_id(state, &item_id));
            ContainerSetSlotS2C {
                window_id: 0,
                state_id: 0,
                slot,
                item_count: i32::try_from(count).unwrap_or(i32::MAX),
                item_id: Some(wire_id),
            }
        }
        None => ContainerSetSlotS2C {
            window_id: 0,
            state_id: 0,
            slot,
            item_count: 0,
            item_id: None,
        },
    }
}

fn inventory_changes(
    before: &[Option<SurvivalItemStack>; 36],
    after: &[Option<SurvivalItemStack>; 36],
) -> Vec<(usize, Option<(String, u32)>)> {
    let pair = |slot: &Option<SurvivalItemStack>| {
        slot.as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| (s.item_id.clone(), s.count))
    };
    before
        .iter()
        .zip(after.iter())
        .enumerate()
        .filter_map(|(idx, (b, a))| {
            let bp = pair(b);
            let ap = pair(a);
            (bp != ap).then_some((idx, ap))
        })
        .collect()
}

/// Handles live Survival chat commands (`/eat`, `/give`, `/furnace`),
/// returning the chat reply and any `SetHealthS2C` / `ContainerSetSlotS2C`
/// packets the 1.21.1 connection should send.
fn survival_command(
    command: &str,
    state: &Arc<Mutex<VanillaState>>,
    entity_id: Option<i32>,
    item_table: &ItemProtocolTable,
) -> (String, CommandEffects) {
    let mut parts = command.split_whitespace();
    let token = parts
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    match token.as_str() {
        "craft" => {
            let arg = parts.next().unwrap_or("").to_ascii_lowercase();
            let recipe = if arg == "table" { "crafting_table" } else { &arg };
            let mut effects = CommandEffects::default();
            if recipe.is_empty() {
                return ("[MC Hyper] /craft failed: usage /craft <planks|sticks|table|furnace|chest|torches>".to_owned(), effects);
            }
            let Ok(mut guard) = state.lock() else {
                return (format!("[MC Hyper] /craft {recipe} failed: state locked"), effects);
            };
            let Some(player) = entity_id.and_then(|id| guard.survival.players.get_mut(&id)) else {
                return (format!("[MC Hyper] /craft {recipe} failed: no survival player"), effects);
            };
            let before = player.total_item_count();
            let inventory = player.inventory.clone();
            let Some(out) = player.craft_shaped_or_shapeless(recipe) else {
                return (format!("[MC Hyper] /craft {recipe} failed: missing ingredients (inventory unchanged, items={before})"), effects);
            };
            let after = player.total_item_count();
            for (idx, stack) in inventory_changes(&inventory, &player.inventory) {
                effects.slots.push(slot_sync_for_stack_with_table(
                    &mut guard, Some(item_table), idx, stack,
                ));
            }
            (format!("[MC Hyper] /craft {recipe}: crafted {}x{} (items {before}->{after})", out.item_id, out.count), effects)
        }
        "eat" => {
            let Some(id) = entity_id else {
                return (
                    "[MC Hyper] /eat: no survival player".to_owned(),
                    CommandEffects::default(),
                );
            };
            let mut effects = CommandEffects::default();
            let reply = state.lock().map_or_else(
                |_| "[MC Hyper] /eat: state locked".to_owned(),
                |mut guard| match guard.survival.eat_food(id) {
                    Ok(result) => {
                        let Some((health, held_slot, held_stack)) =
                            guard.survival.players.get(&id).map(|player| {
                                let held = player.held_slot;
                                let stack = player
                                    .inventory
                                    .get(held)
                                    .and_then(Option::as_ref)
                                    .filter(|s| !s.is_empty())
                                    .map(|s| (s.item_id.clone(), s.count));
                                (player.health, held, stack)
                            })
                        else {
                            return "[MC Hyper] /eat: no survival player".to_owned();
                        };
                        let packet = SetHealthS2C {
                            health,
                            food: result.food,
                            saturation: result.saturation,
                        };
                        effects.health = Some(packet);
                        if let Some(peer) = guard.peers.get_mut(&id) {
                            peer.health = packet.health;
                        }
                        effects
                            .slots
                            .push(slot_sync_for_stack(&mut guard, held_slot, held_stack));
                        format!(
                            "[MC Hyper] /eat: ate {} food={}/20 sat={:.1} hp={:.1}",
                            result.item_id, result.food, result.saturation, health
                        )
                    }
                    Err(reason) => format!("[MC Hyper] /eat: {reason}"),
                },
            );
            (reply, effects)
        }
        "give" => {
            let item_arg = parts.next().unwrap_or("");
            let count_arg = parts.next();
            let Some(item_name) = normalize_item_for_table(item_arg, item_table) else {
                return (
                    format!(
                        "[MC Hyper] /give failed: invalid item '{}'",
                        item_arg.trim()
                    ),
                    CommandEffects::default(),
                );
            };
            let count = match count_arg {
                None => 1_u32,
                Some(raw) => match raw.parse::<u32>() {
                    Ok(n) if (1..=64).contains(&n) => n,
                    _ => {
                        return (
                            "[MC Hyper] /give failed: count must be 1..=64".to_owned(),
                            CommandEffects::default(),
                        );
                    }
                },
            };
            let Some(id) = entity_id else {
                return (
                    "[MC Hyper] /give failed: no survival player".to_owned(),
                    CommandEffects::default(),
                );
            };
            let mut effects = CommandEffects::default();
            let reply = state.lock().map_or_else(
                |_| "[MC Hyper] /give failed: state locked".to_owned(),
                |mut guard| {
                    let outcome = {
                        let Some(player) = guard.survival.players.get_mut(&id) else {
                            return "[MC Hyper] /give failed: no survival player".to_owned();
                        };
                        let backup = player.clone();
                        let before = player.total_item_count();
                        if player
                            .add_item(SurvivalItemStack::new(item_name.clone(), count))
                            .is_some()
                        {
                            *player = backup;
                            return "[MC Hyper] /give failed: inventory full".to_owned();
                        }
                        let after = player.total_item_count();
                        let changes = inventory_changes(&backup.inventory, &player.inventory);
                        (changes, before, after)
                    };
                    let (changes, before, after) = outcome;
                    for (idx, stack) in changes {
                        effects.slots.push(slot_sync_for_stack_with_table(
                            &mut guard,
                            Some(item_table),
                            idx,
                            stack,
                        ));
                    }
                    format!(
                        "[MC Hyper] /give: gave {count}x{item_name} (items {before}->{after})"
                    )
                },
            );
            (reply, effects)
        }
        "furnace" => {
            let sub = parts.next().unwrap_or("").to_ascii_lowercase();
            let Some(id) = entity_id else {
                return (
                    "[MC Hyper] /furnace failed: no survival player".to_owned(),
                    CommandEffects::default(),
                );
            };
            let mut effects = CommandEffects::default();
            let reply = state.lock().map_or_else(
                |_| "[MC Hyper] /furnace failed: state locked".to_owned(),
                |mut guard| {
                    let Some(pos) = guard.survival.players.get(&id).map(|p| p.pos) else {
                        return "[MC Hyper] /furnace failed: no survival player".to_owned();
                    };
                    let feet = BlockPos::new(
                        floor_i32(pos[0]),
                        floor_i32(pos[1]),
                        floor_i32(pos[2]),
                    );
                    match sub.as_str() {
                        "load" => {
                            let input_arg = parts.next().unwrap_or("");
                            let fuel_arg = parts.next().unwrap_or("");
                            let Some(input_name) = normalize_minecraft_item(input_arg) else {
                                return format!(
                                    "[MC Hyper] /furnace load failed: invalid input item '{}'",
                                    input_arg.trim()
                                );
                            };
                            let Some(fuel_name) = normalize_minecraft_item(fuel_arg) else {
                                return format!(
                                    "[MC Hyper] /furnace load failed: invalid fuel item '{}'",
                                    fuel_arg.trim()
                                );
                            };
                            let furnace = guard.survival.furnace_or_insert(feet);
                            furnace.input = Some(SurvivalItemStack::new(input_name.clone(), 1));
                            furnace.fuel = Some(SurvivalItemStack::new(fuel_name.clone(), 1));
                            format!(
                                "[MC Hyper] /furnace load: at ({},{},{}) input={} fuel={}",
                                feet.x, feet.y, feet.z, input_name, fuel_name
                            )
                        }
                        "status" => match guard.survival.furnaces.get(&feet) {
                            Some(f) => format!(
                                "[MC Hyper] /furnace status: at ({},{},{}) input={} fuel={} output={} output_count={} burn={}/{} cook={}/{}",
                                feet.x,
                                feet.y,
                                feet.z,
                                f.input
                                    .as_ref()
                                    .map_or("empty", |s| s.item_id.as_str()),
                                f.fuel.as_ref().map_or("empty", |s| s.item_id.as_str()),
                                f.output
                                    .as_ref()
                                    .map_or("empty", |s| s.item_id.as_str()),
                                f.output.as_ref().map_or(0, |s| s.count),
                                f.burn_ticks_remaining,
                                f.burn_ticks_total,
                                f.cook_ticks,
                                f.cook_ticks_total,
                            ),
                            None => format!(
                                "[MC Hyper] /furnace status: at ({},{},{}) input=empty fuel=empty output=empty output_count=0 burn=0/0 cook=0/200",
                                feet.x, feet.y, feet.z
                            ),
                        },
                        "take" => {
                            let output = guard
                                .survival
                                .furnaces
                                .get(&feet)
                                .and_then(|f| f.output.clone())
                                .filter(|s| !s.is_empty());
                            let Some(output) = output else {
                                return format!(
                                    "[MC Hyper] /furnace take failed: no smelted output at ({},{},{})",
                                    feet.x, feet.y, feet.z
                                );
                            };
                            let outcome = {
                                let Some(player) = guard.survival.players.get_mut(&id) else {
                                    return "[MC Hyper] /furnace take failed: no survival player"
                                        .to_owned();
                                };
                                let backup = player.clone();
                                let before = player.total_item_count();
                                let leftover = player.add_item(output.clone());
                                let leftover_count =
                                    leftover.as_ref().map_or(0, |s| s.count);
                                let taken = output.count.saturating_sub(leftover_count);
                                if taken == 0 {
                                    *player = backup;
                                    return "[MC Hyper] /furnace take failed: inventory full"
                                        .to_owned();
                                }
                                let after = player.total_item_count();
                                let changes =
                                    inventory_changes(&backup.inventory, &player.inventory);
                                (leftover.filter(|s| !s.is_empty()), taken, before, after, changes)
                            };
                            let (leftover, taken, before, after, changes) = outcome;
                            if let Some(furnace) = guard.survival.furnaces.get_mut(&feet) {
                                furnace.output = leftover;
                            }
                            for (idx, stack) in changes {
                                effects
                                    .slots
                                    .push(slot_sync_for_stack(&mut guard, idx, stack));
                            }
                            format!(
                                "[MC Hyper] /furnace take: took {}x{} (items {}->{})",
                                taken, output.item_id, before, after
                            )
                        }
                        other => format!(
                            "[MC Hyper] /furnace failed: usage /furnace <load <input> <fuel>|status|take> (got '{other}')"
                        ),
                    }
                },
            );
            (reply, effects)
        }
        _ => (String::new(), CommandEffects::default()),
    }
}

fn command_reply_with_effects(
    command: &str,
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    entity_id: Option<i32>,
    item_table: &ItemProtocolTable,
) -> (String, CommandEffects) {
    let token = command
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    if matches!(token.as_str(), "craft" | "eat" | "give" | "furnace") {
        survival_command(command, state, entity_id, item_table)
    } else {
        (
            command_reply(command, state, settings, entity_id),
            CommandEffects::default(),
        )
    }
}

/// Builds the `SystemChatMessageS2C` reply text for one chat
/// command: built-ins `/tps`, `/profiler`, `/spark`, `/entities`,
/// `/mc-hyper`, `/plugins`, `/recipes` first, then any loaded-plugin
/// handler, then the historical echo fallback.
fn command_reply(
    command: &str,
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    entity_id: Option<i32>,
) -> String {
    let mut parts = command.split_whitespace();
    let token = parts
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    match token.as_str() {
        "tps" => {
            let (line, window_ticks, live_ticks) = state.lock().map_or_else(
                |_| (TickTelemetry::new(1).format_tps_line(), 0, 0),
                |guard| {
                    let snap = guard.telemetry.snapshot(1);
                    (
                        guard.telemetry.format_tps_line(),
                        snap.window_ticks,
                        guard.live_ticks_executed,
                    )
                },
            );
            format!("MC Hyper /tps: {line} | ticks={window_ticks} live_ticks={live_ticks}")
        }
        "profiler" | "spark" => state.lock().map_or_else(
            |_| format_profiler_reply(&TickTelemetry::new(1), 0, None),
            |guard| {
                let entity_stats = if guard.entity_sim.is_empty() {
                    None
                } else {
                    let alive = guard.entity_sim.alive.iter().filter(|&&a| a).count();
                    Some((alive, guard.total_entity_moves, guard.total_entity_f10_skips))
                };
                format_profiler_reply(&guard.telemetry, guard.live_ticks_executed, entity_stats)
            },
        ),
        "entities" => state.lock().map_or_else(
            |_| "MC Hyper /entities: alive=0 moved=0 f10_skips=0 skip_pct=0.0%".to_owned(),
            |guard| format_entities_reply(&guard),
        ),
        "mods" => state.lock().map_or_else(
            |_| {
                "[MC Hyper] /mods: jars=0 classes=0 targets=0 active=0 ticks=0 ok=0 fail=0 lazy_classes=0 entries=0 configs=0 native_compiled=0 native_hits=0"
                    .to_owned()
            },
            |guard| {
                let stats = guard.mod_be_ticker.stats();
                let lazy_classes = guard.mod_be_ticker.lazy_loaded_class_count();
                let entries = guard.mod_be_ticker.registered_mod_entries_count();
                let configs = guard.mod_be_ticker.registered_server_configs().len();
                let (native_compiled, native_hits, _native_misses) =
                    guard.mod_be_ticker.native_exec_stats();
                format!(
                    "[MC Hyper] /mods: jars={} classes={} targets={} active={} ticks={} ok={} fail={} lazy_classes={} entries={} configs={} native_compiled={} native_hits={}",
                    stats.loaded_jars,
                    stats.loaded_classes,
                    stats.discovered_tick_targets,
                    stats.active_instances,
                    stats.total_ticks_executed,
                    stats.total_succeeded,
                    stats.total_failed,
                    lazy_classes,
                    entries,
                    configs,
                    native_compiled,
                    native_hits
                )
            },
        ),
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
        "inv" => {
            let Some(id) = entity_id else {
                return "[MC Hyper] /inv failed: no survival player".to_owned();
            };
            state.lock().map_or_else(
                |_| "[MC Hyper] /inv failed: state locked".to_owned(),
                |guard| match guard.survival.players.get(&id) {
                    Some(p) => {
                        let stacks: Vec<String> = p
                            .inventory
                            .iter()
                            .flatten()
                            .filter(|s| !s.is_empty())
                            .map(|s| format!("{}x{}", s.item_id, s.count))
                            .collect();
                        let non_empty = stacks.len();
                        let detail = if stacks.is_empty() {
                            "empty".to_owned()
                        } else {
                            stacks.join(", ")
                        };
                        format!(
                            "[MC Hyper] /inv: health={:.1} food={} items={} slots={} [{}]",
                            p.health,
                            p.food,
                            p.total_item_count(),
                            non_empty,
                            detail
                        )
                    }
                    None => "[MC Hyper] /inv failed: no survival player".to_owned(),
                },
            )
        }
        "smelt" => {
            let Some(id) = entity_id else {
                return "[MC Hyper] /smelt failed: no survival player".to_owned();
            };
            state.lock().map_or_else(
                |_| "[MC Hyper] /smelt failed: state locked".to_owned(),
                |mut guard| {
                    let Some(pos) = guard
                        .survival
                        .players
                        .get(&id)
                        .map(|p| p.pos)
                    else {
                        return "[MC Hyper] /smelt failed: no survival player".to_owned();
                    };
                    let feet = BlockPos::new(
                        floor_i32(pos[0]),
                        floor_i32(pos[1]),
                        floor_i32(pos[2]),
                    );
                    let has_iron = guard
                        .survival
                        .players
                        .get(&id)
                        .is_some_and(|p| p.count_of("minecraft:raw_iron") > 0);
                    if !has_iron {
                        let f: &FurnaceState = guard.survival.furnaces.get(&feet).map_or_else(
                            || {
                                static EMPTY_FURNACE: std::sync::OnceLock<FurnaceState> =
                                    std::sync::OnceLock::new();
                                EMPTY_FURNACE.get_or_init(FurnaceState::new)
                            },
                            |f| f,
                        );
                        return format!(
                            "[MC Hyper] /smelt failed: no raw_iron (furnace at ({},{},{}) input={} fuel={} output={})",
                            feet.x,
                            feet.y,
                            feet.z,
                            f.input.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                            f.fuel.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                            f.output.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                        );
                    }
                    // Load one raw_iron + first available fuel, then
                    // report the furnace at the player's feet.
                    if let Some(player) = guard.survival.players.get_mut(&id) {
                        player.remove_item("minecraft:raw_iron", 1);
                    }
                    let mut fuel_name: Option<String> = None;
                    if let Some(player) = guard.survival.players.get_mut(&id) {
                        for cand in [
                            "minecraft:coal",
                            "minecraft:charcoal",
                            "minecraft:stick",
                            "minecraft:oak_planks",
                        ] {
                            if player.count_of(cand) > 0 {
                                player.remove_item(cand, 1);
                                fuel_name = Some(cand.to_owned());
                                break;
                            }
                        }
                    }
                    let furnace = guard.survival.furnace_or_insert(feet);
                    if let Some(slot) = furnace.input.as_mut() {
                        slot.count += 1;
                    } else {
                        furnace.input =
                            Some(SurvivalItemStack::new("minecraft:raw_iron", 1));
                    }
                    if let Some(fuel) = fuel_name {
                        if let Some(slot) = furnace.fuel.as_mut() {
                            slot.count += 1;
                        } else {
                            furnace.fuel = Some(SurvivalItemStack::new(fuel, 1));
                        }
                    }
                    format!(
                        "[MC Hyper] /smelt: furnace at ({},{},{}) input={} fuel={} output={} burn={} cook={}",
                        feet.x,
                        feet.y,
                        feet.z,
                        furnace.input.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                        furnace.fuel.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                        furnace.output.as_ref().map_or("empty".into(), |s| s.item_id.clone()),
                        furnace.burn_ticks_remaining,
                        furnace.cook_ticks,
                    )
                },
            )
        }
        "time" => state.lock().map_or_else(
            |_| "[MC Hyper] /time failed: state locked".to_owned(),
            |guard| {
                let clock = &guard.survival.clock;
                format!(
                    "[MC Hyper] /time: world_age={} time_of_day={} {}",
                    clock.world_age,
                    clock.time_of_day,
                    if clock.is_night() { "night" } else { "day" }
                )
            },
        ),
        "craft" | "eat" | "give" | "furnace" => {
            survival_command(command, state, entity_id, &ItemProtocolTable::vanilla()).0
        }
        _ => match settings.plugin_commands.get(&token) {
            Some(response) => format!("{response} (/{token} via MC Hyper plugin bridge)"),
            None => format!("command received: {command}"),
        },
    }
}

fn format_entities_reply(state: &VanillaState) -> String {
    let alive = state.entity_sim.alive.iter().filter(|&&a| a).count();
    let moved = state.total_entity_moves;
    let skips = state.total_entity_f10_skips;
    let skip_pct = state.last_entity_report.map_or(0.0, |report| {
        let total_checks = report.path_skips_f10.saturating_add(report.path_evals);
        if total_checks == 0 {
            0.0
        } else {
            (report.path_skips_f10 as f64 / total_checks as f64) * 100.0
        }
    });
    format!(
        "MC Hyper /entities: alive={alive} moved={moved} f10_skips={skips} skip_pct={skip_pct:.1}%"
    )
}

fn format_profiler_reply(
    telemetry: &TickTelemetry,
    live_ticks: u64,
    entity_stats: Option<(usize, u64, u64)>,
) -> String {
    let snap = telemetry.snapshot(3);
    let top_chunks = if snap.top_hotspots.is_empty() {
        "none".to_owned()
    } else {
        snap.top_hotspots
            .iter()
            .map(|c| {
                format!(
                    "({},{}) {}us (e={},be={})",
                    c.chunk.x, c.chunk.z, c.total_us, c.entity_count, c.block_entity_count
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let entity_suffix = entity_stats.map_or_else(String::new, |(alive, moved, f10_skips)| {
        format!(" entities(alive={alive} moved={moved} f10_skips={f10_skips})")
    });
    format!(
        "MC Hyper profiler: tps={:.2} p50={:.2}ms p95={:.2}ms subsystems(islands={}us mods={}us net={}us save={}us) lighting_us={} top_chunks=[{}] ticks={} live_ticks={}{}",
        snap.tps,
        snap.p50_mspt,
        snap.p95_mspt,
        snap.subsystem_avg_us.world_islands_us,
        snap.subsystem_avg_us.native_mods_us,
        snap.subsystem_avg_us.network_us,
        snap.subsystem_avg_us.save_flush_us,
        snap.subsystem_avg_us.lighting_us,
        top_chunks,
        snap.window_ticks,
        live_ticks,
        entity_suffix,
    )
}

fn fnv1a_32(input: &str) -> u32 {
    let mut hash = 0x811C_9DC5u32;
    for byte in input.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn encode_anonymous_nbt_compound(compound: &NbtCompound) -> Vec<u8> {
    let named = encode_nbt(&NbtRoot {
        name: String::new(),
        value: compound.clone(),
    });
    let mut anon = Vec::with_capacity(named.len().saturating_sub(2));
    anon.push(named[0]);
    anon.extend_from_slice(&named[3..]);
    anon
}

fn block_entity_type_id(id: &str) -> i32 {
    match id {
        "minecraft:furnace" => 0,
        "minecraft:chest" => 1,
        "minecraft:trapped_chest" => 2,
        "minecraft:ender_chest" => 3,
        "minecraft:jukebox" => 4,
        "minecraft:dispenser" => 5,
        "minecraft:dropper" => 6,
        "minecraft:sign" => 7,
        "minecraft:hanging_sign" => 8,
        "minecraft:mob_spawner" => 9,
        "minecraft:piston" => 10,
        "minecraft:brewing_stand" => 11,
        "minecraft:enchanting_table" => 12,
        "minecraft:end_portal" => 13,
        "minecraft:beacon" => 14,
        "minecraft:skull" => 15,
        "minecraft:daylight_detector" => 16,
        "minecraft:hopper" => 17,
        "minecraft:comparator" => 18,
        "minecraft:banner" => 19,
        "minecraft:structure_block" => 20,
        "minecraft:end_gateway" => 21,
        "minecraft:command_block" => 22,
        "minecraft:shulker_box" => 23,
        "minecraft:bed" => 24,
        "minecraft:conduit" => 25,
        "minecraft:barrel" => 26,
        "minecraft:smoker" => 27,
        "minecraft:blast_furnace" => 28,
        "minecraft:lectern" => 29,
        "minecraft:bell" => 30,
        "minecraft:jigsaw" => 31,
        "minecraft:campfire" => 32,
        "minecraft:beehive" => 33,
        "minecraft:sculk_sensor" => 34,
        "minecraft:calibrated_sculk_sensor" => 35,
        "minecraft:sculk_catalyst" => 36,
        "minecraft:sculk_shrieker" => 37,
        "minecraft:chiseled_bookshelf" => 38,
        "minecraft:brushable_block" => 39,
        "minecraft:decorated_pot" => 40,
        "minecraft:crafter" => 41,
        "minecraft:trial_spawner" => 42,
        "minecraft:vault" => 43,
        other => 1000 + i32::try_from(fnv1a_32(other) & 0x3FFF_FFFF).unwrap_or(0),
    }
}

fn resolve_or_register_wire_item_id(state: &mut VanillaState, item_id: &str) -> i32 {
    if let Some(&wire_id) = state.item_id_to_wire.get(item_id) {
        return wire_id;
    }
    if let Some(&(wire_id, _)) = layouts_1_21_1::ITEM_REGISTRY
        .iter()
        .find(|&&(_, name)| name == item_id)
    {
        state.item_id_to_wire.insert(item_id.to_owned(), wire_id);
        state.wire_to_item_id.insert(wire_id, item_id.to_owned());
        return wire_id;
    }
    let mut candidate = 100_000 + i32::try_from(fnv1a_32(item_id) & 0x0FFF_FFFF).unwrap_or(0);
    while state.wire_to_item_id.contains_key(&candidate) {
        candidate = candidate.saturating_add(1);
    }
    state.item_id_to_wire.insert(item_id.to_owned(), candidate);
    state.wire_to_item_id.insert(candidate, item_id.to_owned());
    candidate
}

fn wire_item_id_to_name(state: &VanillaState, wire_id: i32) -> String {
    if let Some(name) = state.wire_to_item_id.get(&wire_id) {
        return name.clone();
    }
    if let Some(&(_, name)) = layouts_1_21_1::ITEM_REGISTRY
        .iter()
        .find(|&&(id, _)| id == wire_id)
    {
        return name.to_owned();
    }
    format!("minecraft:item_{wire_id}")
}

fn sync_window_to_block_entity(
    state: &mut VanillaState,
    window: &ContainerWindow,
    ctx: &ActiveBlockEntityContext,
) {
    let mut updated_items = Vec::new();
    for (idx, slot_opt) in window.slots.iter().enumerate() {
        let Some((wire_id, count)) = *slot_opt else {
            continue;
        };
        if count <= 0 {
            continue;
        }
        let item_name = wire_item_id_to_name(state, wire_id);
        let extra_tags = ctx
            .item_extra_tags
            .get(&item_name)
            .cloned()
            .unwrap_or_default();
        updated_items.push(BlockEntityItem {
            slot: i8::try_from(idx).unwrap_or(0),
            id: item_name,
            count,
            extra_tags,
        });
    }
    updated_items.extend(ctx.preserved_out_of_range.iter().cloned());
    if let Some(store) = state.block_entities_by_dim.get_mut(&ctx.dim)
        && let Some(record) = store.get_mut(ctx.pos)
    {
        record.items = updated_items;
        state
            .dirty_be_by_dim
            .entry(ctx.dim.clone())
            .or_default()
            .insert(pos_key(ctx.pos));
    }
}

fn open_hydrated_block_entity_window(
    state: &Arc<Mutex<VanillaState>>,
    conn: &mut ConnState,
    sequence: i32,
    record: &BlockEntityRecord,
) -> bool {
    let window_id = conn.alloc_window_id();
    let title = if record.id == "minecraft:chest" {
        "MC Hyper Chest".to_owned()
    } else {
        format!("MC Hyper {}", record.id)
    };
    let mut window = ContainerWindow::new(window_id, title);
    let mut item_extra_tags: HashMap<String, Vec<(String, NbtTag)>> = HashMap::new();
    let mut preserved_out_of_range = Vec::new();
    {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        for item in &record.items {
            if !item.extra_tags.is_empty() && !item_extra_tags.contains_key(&item.id) {
                item_extra_tags.insert(item.id.clone(), item.extra_tags.clone());
            }
            if item.count <= 0 {
                continue;
            }
            if let Ok(slot_idx) = usize::try_from(item.slot)
                && slot_idx < CHEST_SLOT_COUNT
            {
                let wire_id = resolve_or_register_wire_item_id(&mut guard, &item.id);
                if window.seed_slot(slot_idx, wire_id, item.count).is_err() {
                    return false;
                }
            } else {
                preserved_out_of_range.push(item.clone());
            }
        }
    }
    let (open_pkt, _) = window.to_open_packets();
    let slots = window
        .slots
        .iter()
        .map(|slot| match *slot {
            Some((item_id, count)) => WireSlot::new(count, item_id),
            None => WireSlot::EMPTY,
        })
        .collect();
    let content_pkt = ContainerSetContentS2C {
        window_id: window.window_id,
        state_id: window.state_id,
        slots,
        carried: WireSlot::EMPTY,
    };
    let be_data_pkt = BlockEntityDataS2C {
        location: WireBlockPos::new(record.pos.x, record.pos.y, record.pos.z),
        block_entity_type: block_entity_type_id(&record.id),
        nbt_data: encode_anonymous_nbt_compound(&record.raw_compound),
    };
    let total = window.total_items();
    conn.active_container = Some(window);
    conn.active_be = Some(ActiveBlockEntityContext {
        dim: conn.current_dimension.clone(),
        pos: record.pos,
        item_extra_tags,
        preserved_out_of_range,
    });
    conn.active_furnace = None;
    conn.active_crafting_window = None;
    if let Ok(mut guard) = state.lock() {
        guard.containers_opened += 1;
        guard.last_container_total_items = Some(total);
    }
    conn.writer.send(&AcknowledgeBlockChangeS2C { sequence })
        && conn.writer.send(&open_pkt)
        && conn.writer.send(&content_pkt)
        && conn.writer.send(&be_data_pkt)
}

fn open_chest_window(state: &Arc<Mutex<VanillaState>>, conn: &mut ConnState) -> bool {
    let window_id = conn.alloc_window_id();
    let mut window = ContainerWindow::new(window_id, "MC Hyper Chest");
    if window.seed_slot(0, 1, 16).is_err() || window.seed_slot(1, 2, 8).is_err() {
        return false;
    }
    let (open_pkt, slot_pkts) = window.to_open_packets();
    let total = window.total_items();
    conn.active_container = Some(window);
    conn.active_be = None;
    conn.active_furnace = None;
    conn.active_crafting_window = None;
    if let Ok(mut guard) = state.lock() {
        guard.containers_opened += 1;
        guard.last_container_total_items = Some(total);
    }
    if !conn.writer.send(&open_pkt) {
        return false;
    }
    slot_pkts.iter().all(|pkt| conn.writer.send(pkt))
}

fn open_crafting_window(state: &Arc<Mutex<VanillaState>>, conn: &mut ConnState, sequence: i32) -> bool {
    let window_id = conn.alloc_window_id();
    let title_nbt = SystemChatMessageS2C::from_plain_text("Crafting", false).content_nbt;
    let open_pkt = OpenScreenS2C {
        window_id: i32::from(window_id),
        window_type: CRAFTING_WINDOW_TYPE,
        title_nbt,
    };
    conn.active_container = None;
    conn.active_be = None;
    conn.active_furnace = None;
    conn.active_crafting_window = Some(window_id);
    if let Ok(mut guard) = state.lock() {
        guard.containers_opened += 1;
        guard.last_container_total_items = Some(0);
    }
    conn.writer.send(&AcknowledgeBlockChangeS2C { sequence }) && conn.writer.send(&open_pkt)
}

fn open_furnace_window(
    state: &Arc<Mutex<VanillaState>>,
    conn: &mut ConnState,
    sequence: i32,
    pos: BlockPos,
) -> bool {
    let window_id = conn.alloc_window_id();
    let title_nbt = SystemChatMessageS2C::from_plain_text("Furnace", false).content_nbt;
    let open_pkt = OpenScreenS2C {
        window_id: i32::from(window_id),
        window_type: FURNACE_WINDOW_TYPE,
        title_nbt,
    };
    let state_id = 1;
    let (slot_pkts, total) = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let snapshot = {
            let furnace = guard.survival.furnace_or_insert(pos);
            furnace.clone()
        };
        let stacks: [Option<&SurvivalItemStack>; 3] = [
            snapshot.input.as_ref(),
            snapshot.fuel.as_ref(),
            snapshot.output.as_ref(),
        ];
        let mut packets = Vec::with_capacity(3);
        for (slot, stack) in stacks.iter().enumerate() {
            let (item_count, item_id) = match stack.filter(|s| !s.is_empty()) {
                Some(stack) => (
                    i32::try_from(stack.count).unwrap_or(i32::MAX),
                    Some(resolve_or_register_wire_item_id(&mut guard, &stack.item_id)),
                ),
                None => (0, None),
            };
            packets.push(ContainerSetSlotS2C {
                window_id: i8::try_from(window_id).unwrap_or(0),
                state_id,
                slot: i16::try_from(slot).unwrap_or(0),
                item_count,
                item_id,
            });
        }
        let total = i64::try_from(snapshot.total_items()).unwrap_or(i64::MAX);
        guard.containers_opened += 1;
        guard.last_container_total_items = Some(total);
        (packets, total)
    };
    let _ = total;
    conn.active_container = None;
    conn.active_be = None;
    conn.active_crafting_window = None;
    conn.active_furnace = Some(ActiveFurnaceWindow {
        window_id,
        pos,
        state_id,
        carried: None,
    });
    if !(conn.writer.send(&AcknowledgeBlockChangeS2C { sequence }) && conn.writer.send(&open_pkt)) {
        return false;
    }
    slot_pkts.iter().all(|pkt| conn.writer.send(pkt))
}

fn furnace_slot_sync(
    state: &mut VanillaState,
    window_id: u8,
    state_id: i32,
    slot: i16,
    stack: Option<&SurvivalItemStack>,
) -> ContainerSetSlotS2C {
    let (item_count, item_id) = match stack.filter(|s| !s.is_empty()) {
        Some(stack) => (
            i32::try_from(stack.count).unwrap_or(i32::MAX),
            Some(resolve_or_register_wire_item_id(state, &stack.item_id)),
        ),
        None => (0, None),
    };
    ContainerSetSlotS2C {
        window_id: i8::try_from(window_id).unwrap_or(0),
        state_id,
        slot,
        item_count,
        item_id,
    }
}

fn apply_stack_click(
    slot: &mut Option<SurvivalItemStack>,
    carried: &mut Option<SurvivalItemStack>,
    button: i8,
) -> bool {
    if button != 0 && button != 1 {
        return false;
    }
    let before_slot = slot.clone();
    let before_carried = carried.clone();
    if button == 0 {
        match (carried.take(), slot.take()) {
            (None, Some(stack)) => {
                *carried = Some(stack);
            }
            (Some(carried_stack), None) => {
                *slot = Some(carried_stack);
            }
            (Some(mut carried_stack), Some(mut slot_stack))
                if carried_stack.item_id == slot_stack.item_id =>
            {
                let max = slot_stack.max_stack.max(1);
                let space = max.saturating_sub(slot_stack.count);
                let transferred = carried_stack.count.min(space);
                slot_stack.count += transferred;
                carried_stack.count -= transferred;
                *slot = Some(slot_stack);
                *carried = (carried_stack.count > 0).then_some(carried_stack);
            }
            (Some(carried_stack), Some(slot_stack)) => {
                *slot = Some(carried_stack);
                *carried = Some(slot_stack);
            }
            (None, None) => {}
        }
    } else {
        match (carried.take(), slot.take()) {
            (None, Some(mut slot_stack)) => {
                let take = slot_stack.count.div_ceil(2);
                let keep = slot_stack.count - take;
                if take > 0 {
                    *carried = Some(SurvivalItemStack {
                        item_id: slot_stack.item_id.clone(),
                        count: take,
                        max_stack: slot_stack.max_stack,
                        damage: slot_stack.damage,
                    });
                }
                if keep > 0 {
                    slot_stack.count = keep;
                    *slot = Some(slot_stack);
                }
            }
            (Some(mut carried_stack), None) => {
                if carried_stack.count > 0 {
                    *slot = Some(SurvivalItemStack {
                        item_id: carried_stack.item_id.clone(),
                        count: 1,
                        max_stack: carried_stack.max_stack,
                        damage: carried_stack.damage,
                    });
                    carried_stack.count -= 1;
                    *carried = (carried_stack.count > 0).then_some(carried_stack);
                }
            }
            (Some(mut carried_stack), Some(mut slot_stack))
                if carried_stack.item_id == slot_stack.item_id =>
            {
                if slot_stack.count < slot_stack.max_stack.max(1) && carried_stack.count > 0 {
                    slot_stack.count += 1;
                    carried_stack.count -= 1;
                }
                *slot = Some(slot_stack);
                *carried = (carried_stack.count > 0).then_some(carried_stack);
            }
            (Some(carried_stack), Some(slot_stack)) => {
                *slot = Some(carried_stack);
                *carried = Some(slot_stack);
            }
            (None, None) => {}
        }
    }
    *slot != before_slot || *carried != before_carried
}

#[test]
#[ignore = "requires stock vectors generated by bun tools/product.ts api"]
fn stock_slot_transfers() {
    let file = std::env::var("MCHYPER_TRANSFERS").unwrap();
    let report = std::path::Path::new(&file).with_file_name("generated").join("reports/items.json");
    let limits = ItemLimits::load(&report).unwrap();
    let original = std::fs::read_to_string(&report).unwrap();
    let wrong = original.replacen("\"minecraft:max_stack_size\": 1,", "\"minecraft:max_stack_size\": 64,", 1);
    assert_ne!(wrong, original);
    assert_eq!(ItemLimits::parse(wrong.as_bytes()).unwrap_err().kind(), io::ErrorKind::InvalidData);
    let table = ItemProtocolTable::vanilla();
    let rows = std::fs::read_to_string(file).unwrap();
    let mut mutations = 0;
    for line in rows.lines() {
        let fields: Vec<u32> = line.split_whitespace().map(|v| v.parse().unwrap()).collect();
        let [id, max_stack, before, held, button, after, left] = fields[..] else {
            panic!("malformed transfer {line}");
        };
        let (actual_id, name) = &table.entries()[usize::try_from(id).unwrap()];
        assert_eq!(u32::try_from(*actual_id).unwrap(), id);
        assert_eq!(limits.get(name), max_stack, "{name}");
        let stack = |count| {
            (count > 0).then(|| SurvivalItemStack {
                item_id: name.clone(),
                count,
                max_stack,
                damage: 0,
            })
        };
        let mut slot = stack(before);
        let mut cursor = stack(held);
        let changed = apply_stack_click(&mut slot, &mut cursor, i8::try_from(button).unwrap());
        assert_eq!((slot, cursor, changed), (stack(after), stack(left), before != after), "{line}");
        mutations += usize::from(changed);
    }
    assert!(mutations > 0);
}

fn player_inventory_slot_for_furnace(slot: i16) -> Option<usize> {
    match slot {
        3..=29 => usize::try_from(slot).ok().map(|s| s + 6),
        36..=44 => usize::try_from(slot - 36).ok(),
        _ => None,
    }
}

fn handle_furnace_click(
    state: &Arc<Mutex<VanillaState>>,
    entity_id: Option<i32>,
    registry: Option<&PackContentRegistry>,
    window: &mut ActiveFurnaceWindow,
    click: &ClickContainerC2S,
) -> Vec<ContainerSetSlotS2C> {
    if click.window_id != window.window_id {
        return Vec::new();
    }
    let Ok(mut guard) = state.lock() else {
        return Vec::new();
    };
    if window.carried.is_none() && click.carried_count > 0
        && let Some(wire_id) = click.carried_item_id
        && let Ok(count) = u32::try_from(click.carried_count)
        && count > 0
    {
        let item_id = wire_item_id_to_name(&guard, wire_id);
        window.carried = Some(SurvivalItemStack::new(item_id, count));
    }
    let mut furnace = guard
        .survival
        .furnaces
        .get(&window.pos)
        .cloned()
        .unwrap_or_default();
    let next_state_id = if window.state_id == i32::MAX {
        1
    } else {
        window.state_id + 1
    };
    let mut pending: Vec<(i16, Option<SurvivalItemStack>)> = Vec::new();
    let mut inv_diffs: Vec<(usize, Option<(String, u32)>)> = Vec::new();
    let mut mutated = false;

    if click.slot == 2 {
        if let Some(output) = furnace.output.take().filter(|s| !s.is_empty()) {
            let mut took = false;
            if let Some(eid) = entity_id
                && let Some(player) = guard.survival.players.get_mut(&eid)
            {
                let before = player.inventory.clone();
                furnace.output = player
                    .add_item(output.clone())
                    .filter(|s| !s.is_empty());
                let after = player.inventory.clone();
                inv_diffs = inventory_changes(&before, &after);
                took = true;
            }
            if took {
                pending.push((2, furnace.output.clone()));
                mutated = true;
            } else {
                furnace.output = Some(output);
            }
        }
    } else if click.slot == 0 || click.slot == 1 {
        if click.mode == 1 {
            let stack = if click.slot == 0 {
                furnace.input.clone()
            } else {
                furnace.fuel.clone()
            };
            if let Some(stack) = stack.filter(|s| !s.is_empty())
                && let Some(eid) = entity_id
                && let Some(player) = guard.survival.players.get_mut(&eid)
            {
                let before = player.inventory.clone();
                let leftover = player.add_item(stack).filter(|s| !s.is_empty());
                if click.slot == 0 {
                    furnace.input = leftover.clone();
                } else {
                    furnace.fuel = leftover.clone();
                }
                let after = player.inventory.clone();
                inv_diffs = inventory_changes(&before, &after);
                pending.push((click.slot, leftover));
                mutated = true;
            }
        } else if click.mode == 0 && (click.button == 0 || click.button == 1) {
            let mut slot_stack = if click.slot == 0 {
                furnace.input.clone()
            } else {
                furnace.fuel.clone()
            };
            let before = slot_stack.clone();
            let mut carried = window.carried.take();
            let changed = apply_stack_click(&mut slot_stack, &mut carried, click.button);
            window.carried = carried;
            if changed && slot_stack != before {
                if click.slot == 0 {
                    furnace.input = slot_stack.clone();
                } else {
                    furnace.fuel = slot_stack.clone();
                }
                pending.push((click.slot, slot_stack));
                mutated = true;
            }
        }
    } else if let Some(inv_idx) = player_inventory_slot_for_furnace(click.slot)
        && let Some(eid) = entity_id
    {
        if click.mode == 1 {
            if let Some(player) = guard.survival.players.get_mut(&eid) {
                let before = player.inventory.clone();
                if let Some(mut stack) = player
                    .inventory
                    .get(inv_idx)
                    .and_then(Clone::clone)
                    .filter(|s| !s.is_empty())
                {
                    let target_slot: i16 =
                        if furnace_smelt_output(registry, &stack.item_id).is_some() {
                            0
                        } else if fuel_burn_ticks(&stack.item_id) > 0 {
                        1
                    } else {
                        0
                    };
                    let existing = if target_slot == 0 {
                        furnace.input.clone()
                    } else {
                        furnace.fuel.clone()
                    };
                    if let Some(mut existing_stack) = existing {
                        if existing_stack.item_id == stack.item_id {
                            let space = existing_stack
                                .max_stack
                                .max(1)
                                .saturating_sub(existing_stack.count);
                            let moved = stack.count.min(space);
                            if moved > 0 {
                                existing_stack.count += moved;
                                stack.count -= moved;
                                if target_slot == 0 {
                                    furnace.input = Some(existing_stack.clone());
                                } else {
                                    furnace.fuel = Some(existing_stack.clone());
                                }
                                player.inventory[inv_idx] =
                                    (stack.count > 0).then_some(stack);
                                pending.push((target_slot, Some(existing_stack)));
                                mutated = true;
                            }
                        }
                    } else {
                        player.inventory[inv_idx] = None;
                        if target_slot == 0 {
                            furnace.input = Some(stack.clone());
                        } else {
                            furnace.fuel = Some(stack.clone());
                        }
                        pending.push((target_slot, Some(stack)));
                        mutated = true;
                    }
                }
                let after = player.inventory.clone();
                inv_diffs = inventory_changes(&before, &after);
            }
        } else if click.mode == 0
            && (click.button == 0 || click.button == 1)
            && let Some(player) = guard.survival.players.get_mut(&eid)
        {
            let before = player.inventory.clone();
            let mut slot_opt = player.inventory[inv_idx].take();
            let mut carried = window.carried.take();
            let changed = apply_stack_click(&mut slot_opt, &mut carried, click.button);
            window.carried = carried;
            player.inventory[inv_idx] = slot_opt;
            if changed {
                let after = player.inventory.clone();
                inv_diffs = inventory_changes(&before, &after);
                mutated = !inv_diffs.is_empty();
            }
        }
    }

    if mutated {
        window.state_id = next_state_id;
        let furnace_for_total = furnace.clone();
        guard.survival.furnaces.insert(window.pos, furnace);
        let mut updates = Vec::new();
        for (slot, stack) in &pending {
            updates.push(furnace_slot_sync(
                &mut guard,
                window.window_id,
                next_state_id,
                *slot,
                stack.as_ref(),
            ));
        }
        for (idx, stack) in inv_diffs {
            updates.push(slot_sync_for_stack(&mut guard, idx, stack));
        }
        let total = i64::try_from(furnace_for_total.total_items()).unwrap_or(i64::MAX)
            + i64::from(window.carried.as_ref().map_or(0, |s| s.count));
        guard.last_container_total_items = Some(total);
        return updates;
    }
    guard.survival.furnaces.insert(window.pos, furnace);
    Vec::new()
}

/// Block name at a world position from the live chunk column (or the
/// break/place override map), if known.
fn block_name_at(state: &VanillaState, dim: &DimensionId, pos: BlockPos) -> Option<String> {
    if *dim == DimensionId::overworld()
        && let Some(entry) = state
            .loaded_chunks
            .get(&pos.chunk())
            .and_then(|col| {
                col.get_block_at(
                    u8::try_from(pos.x.rem_euclid(16)).unwrap_or(0),
                    pos.y,
                    u8::try_from(pos.z.rem_euclid(16)).unwrap_or(0),
                )
            })
    {
        return Some(entry.name.clone());
    }
    match state.blocks_by_dim.get(dim).and_then(|m| {
        m.get(&WireBlockPos::new(pos.x, pos.y, pos.z)).copied()
    }) {
        Some(0) => Some("minecraft:air".to_owned()),
        Some(1) => Some("minecraft:stone".to_owned()),
        Some(CHEST_BLOCK_STATE) => Some("minecraft:chest".to_owned()),
        _ => None,
    }
}

/// Whether the block at `(x, y, z)` is solid for dropped-item gravity.
fn block_is_solid(state: &VanillaState, x: i32, y: i32, z: i32) -> bool {
    match block_name_at(state, &DimensionId::overworld(), BlockPos::new(x, y, z)) {
        Some(name) => {
            !matches!(name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:water")
        }
        None => false,
    }
}

#[allow(clippy::cast_possible_truncation)]
fn floor_i32(v: f64) -> i32 {
    if v.is_finite() { v.floor() as i32 } else { 0 }
}

/// Player-inventory container slot for a survival inventory index:
/// hotbar `0..9` -> `36..45`, storage `9..36` -> `9..36`.
fn container_slot_for_inventory(idx: usize) -> i16 {
    let wire = if idx < 9 { idx + 36 } else { idx };
    i16::try_from(wire).unwrap_or(i16::MAX)
}

#[allow(clippy::cast_possible_truncation)]
fn chunk_pos_for_world(x: f64, z: f64) -> ChunkPos {
    let fx = if x.is_finite() { x.floor() } else { 0.0 };
    let fz = if z.is_finite() { z.floor() } else { 0.0 };
    ChunkPos::new((fx as i32).div_euclid(16), (fz as i32).div_euclid(16))
}

/// Walk-driven chunk streaming: crossing into a new chunk sends the
/// newly entered slice of the configured window around the player
/// (center chunk, batch start/finish, baked-light chunk packets),
/// then evicts chunks beyond `radius + 2` with `ForgetLevelChunk`.
/// Moves inside the current chunk emit nothing. A disjoint jump
/// (windows no longer overlap) is a teleport, not a walk: tracking
/// resets so the next walk streams around the new center, while the
/// join/respawn/dim paths keep streaming their own windows.
fn stream_walk_chunks(
    state: &Arc<Mutex<VanillaState>>,
    conn: &mut ConnState,
    new_chunk: ChunkPos,
    radius: i32,
) -> bool {
    let Some(prev_chunk) = conn.current_chunk else {
        conn.current_chunk = Some(new_chunk);
        conn.sent_chunks.clear();
        return true;
    };
    if prev_chunk == new_chunk {
        return true;
    }
    conn.current_chunk = Some(new_chunk);
    let chebyshev = (new_chunk.x - prev_chunk.x)
        .abs()
        .max((new_chunk.z - prev_chunk.z).abs());
    if chebyshev > radius * 2 {
        conn.sent_chunks.clear();
        return true;
    }
    let mut target: Vec<ChunkPos> = Vec::new();
    for cz in (new_chunk.z - radius)..=(new_chunk.z + radius) {
        for cx in (new_chunk.x - radius)..=(new_chunk.x + radius) {
            target.push(ChunkPos::new(cx, cz));
        }
    }
    target.sort();
    let newly_entered: Vec<ChunkPos> = target
        .into_iter()
        .filter(|pos| !conn.sent_chunks.contains(pos))
        .collect();
    let evicted: Vec<ChunkPos> = conn
        .sent_chunks
        .iter()
        .copied()
        .filter(|pos| {
            (pos.x - new_chunk.x).abs() > radius + 2
                || (pos.z - new_chunk.z).abs() > radius + 2
        })
        .collect();
    if !newly_entered.is_empty() {
        let dim = conn.current_dimension.clone();
        let has_skylight = dim.path != "the_nether";
        let mut columns: Vec<Option<ChunkColumn>> = vec![None; newly_entered.len()];
        {
            let Ok(mut guard) = state.lock() else {
                return false;
            };
            if let Some(md) = ensure_multi_dim(&mut guard)
                && md.dimension(&dim).is_some()
                && let Err(err) = md.ensure_chunk_window(&dim, new_chunk, radius)
            {
                eprintln!("vanilla session walk chunk window hydration for {dim} failed: {err}");
            }
            for (slot, pos) in newly_entered.iter().enumerate() {
                if dim == DimensionId::overworld()
                    && let Some(column) = guard.loaded_chunks.get(pos)
                {
                    columns[slot] = Some(column.clone());
                    continue;
                }
                if let Some(column) = guard
                    .multi_dim
                    .as_ref()
                    .and_then(|md| md.dimension(&dim))
                    .and_then(|dim_state| dim_state.chunks.get(pos))
                {
                    columns[slot] = Some(column.clone());
                }
            }
        }
        let generator = TerrainGenerator::new(DROPIN_SPAWN_SEED);
        let packets: Vec<ChunkDataPacket> = newly_entered
            .iter()
            .zip(columns)
            .map(|(pos, column)| {
                let column = column.unwrap_or_else(|| generator.generate_chunk(*pos));
                chunk_packet_from_column_with_table(&column, has_skylight, conn.plains_id, &conn.block_state_table)
            })
            .collect();
        if !conn.writer.send(&SetCenterChunk {
            chunk_x: new_chunk.x,
            chunk_z: new_chunk.z,
        }) {
            return false;
        }
        if !conn.writer.send(&ChunkBatchStartS2C) {
            return false;
        }
        for packet in &packets {
            if !conn.writer.send(packet) {
                return false;
            }
        }
        if !conn.writer.send(&ChunkBatchFinishedS2C {
            batch_size: i32::try_from(packets.len()).unwrap_or(i32::MAX),
        }) {
            return false;
        }
        for pos in &newly_entered {
            conn.sent_chunks.insert(*pos);
        }
        if let Ok(mut guard) = state.lock() {
            guard.dynamic_chunks_streamed = guard
                .dynamic_chunks_streamed
                .saturating_add(u64::try_from(newly_entered.len()).unwrap_or(u64::MAX));
        }
    }
    for pos in evicted {
        conn.sent_chunks.remove(&pos);
        #[allow(clippy::cast_sign_loss)]
        let packed: i64 = (i64::from(pos.z) << 32) | i64::from(pos.x as u32);
        if !conn
            .writer
            .send_raw(FORGET_LEVEL_CHUNK_PACKET_ID, &packed.to_be_bytes())
        {
            return false;
        }
    }
    true
}

fn update_pose_and_broadcast(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    conn: &ConnState,
    new_pos: Option<[f64; 3]>,
    new_rot: Option<[f32; 2]>,
    on_ground: bool,
) -> bool {
    let Some(entity_id) = conn.entity_id else {
        return true;
    };
    let (pos, rot, others) = {
        let Ok(mut guard) = state.lock() else {
            return false;
        };
        let Some(peer) = guard.peers.get_mut(&entity_id) else {
            return true;
        };
        if let Some(p) = new_pos {
            peer.pos = p;
        }
        if let Some(r) = new_rot {
            peer.rotation = r;
        }
        peer.on_ground = on_ground;
        let pos = peer.pos;
        let rot = peer.rotation;
        if let Some(p) = new_pos
            && let Some(sp) = guard.survival.players.get_mut(&entity_id)
        {
            sp.pos = p;
        }
        let others: Vec<PeerWriter> = if settings.multiplayer_visibility {
            guard
                .peers
                .values()
                .filter(|other| other.entity_id != entity_id)
                .map(|other| other.writer.clone())
                .collect()
        } else {
            Vec::new()
        };
        (pos, rot, others)
    };
    if settings.multiplayer_visibility && !others.is_empty() {
        let teleport = TeleportEntityS2C {
            entity_id,
            x: pos[0],
            y: pos[1],
            z: pos[2],
            yaw: quantize_angle(rot[0]),
            pitch: quantize_angle(rot[1]),
            on_ground,
        };
        for writer in &others {
            if !writer.send(&teleport) {
                eprintln!("multiplayer teleport broadcast to peer failed");
            }
        }
    }
    true
}

fn handle_play_frame(
    state: &Arc<Mutex<VanillaState>>,
    settings: &SessionSettings,
    frame: &RawFrame,
    conn: &mut ConnState,
) -> bool {
    match frame.packet_id {
        x if x == ConfirmTeleportationC2S::ID => {
            trace_wire(format!(
                "ConfirmTeleportation user={} len={}",
                conn.username,
                frame.payload.len()
            ));
            if ConfirmTeleportationC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.teleports_confirmed += 1;
            }
            true
        }
        x if x == ChunkBatchReceivedC2S::ID => {
            trace_wire(format!(
                "ChunkBatchReceived user={} len={}",
                conn.username,
                frame.payload.len()
            ));
            if ChunkBatchReceivedC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.chunk_batches_acked += 1;
            }
            true
        }
        x if x == PlayKeepAliveC2S::ID => {
            trace_wire(format!(
                "KeepAlive user={} len={}",
                conn.username,
                frame.payload.len()
            ));
            if PlayKeepAliveC2S::decode(&frame.payload).is_err() {
                return false;
            }
            if let Ok(mut guard) = state.lock() {
                guard.keep_alives_acked += 1;
            }
            true
        }
        x if x == SetPlayerPositionC2S::ID => {
            let Ok(pkt) = SetPlayerPositionC2S::decode(&frame.payload) else {
                return false;
            };
            trace_player_pos(conn, pkt.x, pkt.y, pkt.z, pkt.on_ground);
            if !update_pose_and_broadcast(
                state,
                settings,
                conn,
                Some([pkt.x, pkt.y, pkt.z]),
                None,
                pkt.on_ground,
            ) {
                return false;
            }
            stream_walk_chunks(state, conn, chunk_pos_for_world(pkt.x, pkt.z), settings.view_distance)
        }
        x if x == SetPlayerPositionAndRotationC2S::ID => {
            let Ok(pkt) = SetPlayerPositionAndRotationC2S::decode(&frame.payload) else {
                return false;
            };
            trace_player_pos(conn, pkt.x, pkt.y, pkt.z, pkt.on_ground);
            if !update_pose_and_broadcast(
                state,
                settings,
                conn,
                Some([pkt.x, pkt.y, pkt.z]),
                Some([pkt.yaw, pkt.pitch]),
                pkt.on_ground,
            ) {
                return false;
            }
            stream_walk_chunks(state, conn, chunk_pos_for_world(pkt.x, pkt.z), settings.view_distance)
        }
        x if x == SetPlayerRotationC2S::ID => {
            let Ok(pkt) = SetPlayerRotationC2S::decode(&frame.payload) else {
                return false;
            };
            update_pose_and_broadcast(
                state,
                settings,
                conn,
                None,
                Some([pkt.yaw, pkt.pitch]),
                pkt.on_ground,
            )
        }
        x if x == SetHeldItemC2S::ID => {
            let Ok(pkt) = SetHeldItemC2S::decode(&frame.payload) else {
                return false;
            };
            if let Some(entity_id) = conn.entity_id
                && let Ok(mut guard) = state.lock()
            {
                if let Some(peer) = guard.peers.get_mut(&entity_id) {
                    peer.selected_item_slot = i32::from(pkt.slot);
                }
                if let Ok(slot) = usize::try_from(pkt.slot)
                    && slot < 9
                    && let Some(sp) = guard.survival.players.get_mut(&entity_id)
                {
                    sp.held_slot = slot;
                }
            }
            true
        }
        x if x == ChatMessageC2S::ID => {
            let Ok(chat) = ChatMessageC2S::decode(&frame.payload) else {
                return false;
            };
            let msg = SystemChatMessageS2C::from_plain_text(
                &format!("<{}> {}", conn.username, chat.message),
                false,
            );
            if settings.multiplayer_visibility {
                let writers: Vec<PeerWriter> = {
                    let Ok(guard) = state.lock() else {
                        return false;
                    };
                    guard.peers.values().map(|p| p.writer.clone()).collect()
                };
                for writer in &writers {
                    if !writer.send(&msg) {
                        eprintln!("multiplayer chat broadcast to peer failed");
                    }
                }
                true
            } else {
                conn.writer.send(&msg)
            }
        }
        x if x == PlayerActionC2S::ID => {
            let op_start = Instant::now();
            let Ok(action) = PlayerActionC2S::decode(&frame.payload) else {
                return false;
            };
            let block_pos = BlockPos::new(action.location.x, action.location.y, action.location.z);
            let chunk = block_pos.chunk();
            // Previous block name BEFORE replacing with air, for the
            // live Survival drop (stone -> cobblestone, etc.).
            let old_block_name = if action.status == 2 {
                state
                    .lock()
                    .ok()
                    .and_then(|g| block_name_at(&g, &conn.current_dimension, block_pos))
            } else {
                None
            };
            let mut survival_spawn: Option<SpawnEntityS2C> = None;
            let mut survival_spawn_writers: Vec<PeerWriter> = Vec::new();
            let mut tool_slot_sync: Option<ContainerSetSlotS2C> = None;
            if action.status == 2 {
                apply_block_change(
                    state,
                    &conn.current_dimension,
                    action.location,
                    BREAK_BLOCK_STATE,
                );
                if settings.save_world {
                    record_block_mutation(
                        state,
                        &conn.current_dimension,
                        BlockMutation::plain(block_pos, "minecraft:air"),
                    );
                }
            }
            if let Ok(mut guard) = state.lock() {
                if action.status == 2 && conn.current_dimension == DimensionId::overworld() {
                    guard.entity_sim.set_obstacle(
                        action.location.x,
                        action.location.y,
                        action.location.z,
                        false,
                    );
                }
                let lighting_us = if action.status == 2 {
                    apply_incremental_lighting_edit(
                        &mut guard,
                        &conn.current_dimension,
                        block_pos,
                        "minecraft:air",
                    )
                } else {
                    0
                };
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                let world_islands_us = cost_us.saturating_sub(lighting_us);
                guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                guard.record_internal_tick(world_islands_us, 0, 0, lighting_us, 0);
                if action.status == 2
                    && conn.current_dimension == DimensionId::overworld()
                    && let Some(old_name) = old_block_name.as_deref()
                {
                    let held_tool = conn.entity_id.and_then(|eid| {
                        guard.survival.players.get(&eid).and_then(|player| {
                            player
                                .held_stack()
                                .filter(|stack| stack.max_durability().is_some())
                                .map(|stack| stack.item_id.clone())
                        })
                    });
                    // Bare-hand breaks keep their existing survival drop
                    // behavior; a real held tool must meet the harvest tier.
                    let harvest_allowed = held_tool
                        .as_deref()
                        .is_none_or(|tool| can_harvest(Some(tool), old_name));
                    let jar_drop = settings
                        .content_registry
                        .as_deref()
                        .and_then(|reg| reg.block_drops.get(old_name))
                        .and_then(|rules| rules.first())
                        .map(|rule| {
                            mchyper_world::survival::ItemStack::new(
                                rule.item_id.clone(),
                                rule.min_count.max(1),
                            )
                        });
                    let drop_id_opt = if harvest_allowed {
                        if let Some(stack) = jar_drop {
                            Some(guard.survival.break_block_with_drop(block_pos, stack))
                        } else {
                            guard.survival.break_block(block_pos, old_name)
                        }
                    } else {
                        None
                    };
                    if let Some(drop_id) = drop_id_opt
                        && let Some(drop) =
                            guard.survival.drops.iter().find(|d| d.entity_id == drop_id)
                    {
                        let mut uuid = [0u8; 16];
                        uuid[12..].copy_from_slice(&drop_id.to_be_bytes());
                        survival_spawn = Some(SpawnEntityS2C {
                            entity_id: drop_id,
                            entity_uuid: uuid,
                            // 1.21.1 entity_type registry: item = 58, goat = 49.
                            entity_type: 58,
                            x: drop.pos[0],
                            y: drop.pos[1],
                            z: drop.pos[2],
                            pitch: 0,
                            yaw: 0,
                            head_yaw: 0,
                            data: 0,
                            vel_x: 0,
                            vel_y: 0,
                            vel_z: 0,
                        });
                        if settings.survival_broadcasts || conn.saw_real_client_config {
                            survival_spawn_writers =
                                guard.peers.values().map(|p| p.writer.clone()).collect();
                        }
                    }
                }
                if action.status == 2 {
                    guard.mod_be_ticker.remove_live_instance(BlockPos::new(
                        action.location.x,
                        action.location.y,
                        action.location.z,
                    ));
                }
                if action.status == 2
                    && let Some(entity_id) = conn.entity_id
                    && let Some(held_slot) = guard.survival.players.get(&entity_id).and_then(
                        |player| {
                            player
                                .held_stack()
                                .filter(|stack| stack.max_durability().is_some())
                                .map(|_| player.held_slot)
                        },
                    )
                    && guard.survival.damage_held_tool(entity_id).is_some()
                {
                    let remaining = guard.survival.players.get(&entity_id).and_then(|player| {
                        player
                            .inventory
                            .get(held_slot)
                            .and_then(Option::as_ref)
                            .filter(|stack| !stack.is_empty())
                            .map(|stack| (stack.item_id.clone(), stack.count))
                    });
                    tool_slot_sync =
                        Some(slot_sync_for_stack(&mut guard, held_slot, remaining));
                }
            }
            // Status 2 = finish destroy (block break -> air, state 0).
            // Other statuses are acknowledged without a block change.
            let ack_ok = if action.status == 2 {
                conn.writer.send_pair(
                    &AcknowledgeBlockChangeS2C {
                        sequence: action.sequence,
                    },
                    &BlockUpdate {
                        pos: action.location,
                        block_state_id: BREAK_BLOCK_STATE,
                    },
                )
            } else {
                conn.writer.send(&AcknowledgeBlockChangeS2C {
                    sequence: action.sequence,
                })
            };
            if ack_ok
                && let Some(spawn) = survival_spawn.as_ref()
            {
                for writer in &survival_spawn_writers {
                    if !writer.send(spawn) {
                        eprintln!("survival drop spawn broadcast to peer failed");
                    }
                }
            }
            if ack_ok
                && let Some(slot_packet) = tool_slot_sync.as_ref()
            {
                return conn.writer.send(slot_packet);
            }
            ack_ok
        }
        x if x == UseItemOnC2S::ID => {
            let op_start = Instant::now();
            let Ok(place) = UseItemOnC2S::decode(&frame.payload) else {
                return false;
            };
            let be_pos = BlockPos::new(place.location.x, place.location.y, place.location.z);
            let chunk = be_pos.chunk();
            let (existing, hydrated_be) = state
                .lock()
                .ok()
                .map(|guard| {
                    (
                        guard
                            .blocks_by_dim
                            .get(&conn.current_dimension)
                            .and_then(|blocks| blocks.get(&place.location).copied()),
                        guard
                            .block_entities_by_dim
                            .get(&conn.current_dimension)
                            .and_then(|store| store.get(be_pos).cloned()),
                    )
                })
                .unwrap_or((None, None));
            let crafting_table_block_state = lookup_default_state_id("minecraft:crafting_table");
            let furnace_block_state = lookup_default_state_id("minecraft:furnace");
            if let Some(record) = hydrated_be {
                let ok = open_hydrated_block_entity_window(state, conn, place.sequence, &record);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                ok
            } else if existing == Some(CHEST_BLOCK_STATE) {
                let ok = conn.writer.send(&AcknowledgeBlockChangeS2C {
                    sequence: place.sequence,
                }) && open_chest_window(state, conn);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                ok
            } else if crafting_table_block_state > 0 && existing == Some(crafting_table_block_state)
            {
                let ok = open_crafting_window(state, conn, place.sequence);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                ok
            } else if furnace_block_state > 0 && existing == Some(furnace_block_state) {
                let ok = open_furnace_window(state, conn, place.sequence, be_pos);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                ok
            } else {
                // Place the player's held placeable block item (when present),
                // otherwise fall back to stone (state 1) for headless probes.
                let target_wire_pos = if conn.saw_real_client_config {
                    let (dx, dy, dz) = match place.face {
                        0 => (0, -1, 0),
                        1 => (0, 1, 0),
                        2 => (0, 0, -1),
                        3 => (0, 0, 1),
                        4 => (-1, 0, 0),
                        5 => (1, 0, 0),
                        _ => (0, 0, 0),
                    };
                    WireBlockPos {
                        x: place.location.x + dx,
                        y: place.location.y + dy,
                        z: place.location.z + dz,
                    }
                } else {
                    place.location
                };
                let target_be_pos = BlockPos::new(
                    target_wire_pos.x,
                    target_wire_pos.y,
                    target_wire_pos.z,
                );
                let target_chunk = target_be_pos.chunk();
                let mut placed_block_name = "minecraft:stone".to_owned();
                let mut placed_state_id = PLACE_BLOCK_STATE;
                let mut hotbar_slot_sync: Option<ContainerSetSlotS2C> = None;
                let mut peer_writers: Vec<PeerWriter> = Vec::new();
                if let Ok(mut guard) = state.lock() {
                    let mut new_entity = None;
                    if let Some(eid) = conn.entity_id
                        && let Some(player) = guard.survival.players.get(&eid)
                    {
                        let held_idx = player.held_slot.min(8);
                        let candidate = player.inventory[held_idx].as_ref().and_then(|stack| {
                            if let Some(target) = settings.direct_placements.get(&stack.item_id) {
                                let block = target.as_ref()?;
                                conn.item_protocol_table.lookup(&stack.item_id)?;
                                let state = conn.block_state_table.lookup_modded_default(block)?;
                                return Some((block.clone(), state, stack.count));
                            }
                            let vanilla_state = lookup_default_state_id(&stack.item_id);
                            if vanilla_state > 0 {
                                Some((stack.item_id.clone(), vanilla_state, stack.count))
                            } else if !stack.item_id.starts_with("minecraft:")
                                && conn.item_protocol_table.lookup(&stack.item_id).is_some()
                            {
                                conn.block_state_table
                                    .lookup_modded_default(&stack.item_id)
                                    .map(|id| (stack.item_id.clone(), id, stack.count))
                            } else {
                                None
                            }
                        });
                        if candidate.is_none() && (conn.saw_real_client_config
                            || player.inventory[held_idx].as_ref()
                                .is_some_and(|stack| settings.direct_placements.contains_key(&stack.item_id)))
                        {
                            drop(guard);
                            return conn.writer.send(&AcknowledgeBlockChangeS2C {
                                sequence: place.sequence,
                            });
                        }
                        if let Some((block_name, state_id, count)) = candidate {
                            let yaw = guard.peers.get(&eid).map_or(0.0, |peer| peer.rotation[0]);
                            let placement = (|| -> Result<_, String> {
                                if conn.block_state_table.lookup_modded_range(&block_name).is_none() {
                                    return Ok((state_id, None));
                                }
                                let selected = guard.mod_be_ticker.placement_state(&block_name, yaw)?;
                                let placed = match &selected {
                                    None => state_id,
                                    Some(state) => conn.block_state_table.mod_state_id(&block_name, &state.properties)
                                        .ok_or_else(|| "placement state is outside the registered domain".to_owned())?,
                                };
                                let entity = guard.mod_be_ticker.new_block_entity_record(
                                    &block_name, selected.map(|state| state.object), target_be_pos,
                                )?;
                                Ok((placed, entity))
                            })();
                            let (placed, entity) = match placement {
                                Ok(placement) => placement,
                                Err(error) => {
                                    eprintln!("placement of {block_name} at {target_be_pos:?} failed: {error}");
                                    drop(guard);
                                    return conn.writer.send(&AcknowledgeBlockChangeS2C {
                                        sequence: place.sequence,
                                    });
                                }
                            };
                            placed_block_name = block_name;
                            placed_state_id = placed;
                            new_entity = entity;
                            let player = guard.survival.players.get_mut(&eid).expect("held candidate has a player");
                            let remaining = count.saturating_sub(1);
                            let wire_slot = i16::try_from(36 + held_idx).unwrap_or(36);
                            if remaining == 0 {
                                player.inventory[held_idx] = None;
                                hotbar_slot_sync = Some(ContainerSetSlotS2C {
                                    window_id: 0,
                                    state_id: 0,
                                    slot: wire_slot,
                                    item_count: 0,
                                    item_id: None,
                                });
                            } else {
                                let stack = player.inventory[held_idx].as_mut().expect("held candidate");
                                stack.count = remaining;
                                let item_id = conn
                                    .item_protocol_table
                                    .lookup(&stack.item_id)
                                    .or_else(|| vanilla_item_protocol_id(&stack.item_id));
                                hotbar_slot_sync = Some(ContainerSetSlotS2C {
                                    window_id: 0,
                                    state_id: 0,
                                    slot: wire_slot,
                                    item_count: i32::try_from(remaining).unwrap_or(1),
                                    item_id,
                                });
                            }
                        }
                    }
                    if settings.multiplayer_visibility || conn.saw_real_client_config {
                        peer_writers = guard
                            .peers
                            .values()
                            .filter(|p| Some(p.entity_id) != conn.entity_id)
                            .map(|p| p.writer.clone())
                            .collect();
                    }
                    let dim = &conn.current_dimension;
                    guard.blocks_by_dim.entry(dim.clone()).or_default().insert(target_wire_pos, placed_state_id);
                    guard.block_changes += 1;
                    if settings.save_world {
                        queue_block_mutation(&mut guard, dim,
                            block_mutation(&conn.block_state_table, target_be_pos, &placed_block_name, placed_state_id),
                        );
                    }
                    if let Some(record) = new_entity {
                        guard.block_entities_by_dim.entry(dim.clone()).or_default().insert(record);
                        if settings.save_world {
                            guard.dirty_be_by_dim.entry(dim.clone()).or_default().insert(pos_key(target_be_pos));
                        }
                    } else if !placed_block_name.starts_with("minecraft:") {
                        let _ = guard
                            .mod_be_ticker
                            .attach_matching_target_for_block(target_be_pos, &placed_block_name);
                    }
                    if conn.current_dimension == DimensionId::overworld() {
                        guard.entity_sim.set_obstacle(
                            target_wire_pos.x,
                            target_wire_pos.y,
                            target_wire_pos.z,
                            true,
                        );
                    }
                    let lighting_us = apply_incremental_lighting_edit(
                        &mut guard,
                        &conn.current_dimension,
                        target_be_pos,
                        &placed_block_name,
                    );
                    let cost_us = u64::try_from(op_start.elapsed().as_micros())
                        .unwrap_or(u64::MAX)
                        .max(1);
                    let world_islands_us = cost_us.saturating_sub(lighting_us);
                    guard.record_chunk_activity(&conn.current_dimension, target_chunk, cost_us);
                    guard.record_internal_tick(world_islands_us, 0, 0, lighting_us, 0);
                }
                let block_update = BlockUpdate {
                    pos: target_wire_pos,
                    block_state_id: placed_state_id,
                };
                for peer in &peer_writers {
                    let _ = peer.send(&block_update);
                }
                let mut ok = conn.writer.send_pair(
                    &AcknowledgeBlockChangeS2C {
                        sequence: place.sequence,
                    },
                    &block_update,
                );
                if ok && let Some(slot_pkt) = hotbar_slot_sync {
                    ok = conn.writer.send(&slot_pkt);
                }
                ok
            }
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
                return open_chest_window(state, conn);
            }
            if token == "dim" {
                return handle_dim_command(state, settings, conn, &command.command);
            }
            if token == "save-all" {
                let text = if settings.save_world {
                    match flush_pending_world_saves(
                        state,
                        &settings.world_dir,
                        &settings.region_dir,
                        settings.own_world,
                        &settings.flush_lock,
                    ) {
                        Ok(report) => format!(
                            "[MC Hyper] /save-all: saved chunks={} blocks={} (regions={}, preserved={}, block_entities={}, players={}, elapsed_ms={})",
                            report.chunks_modified,
                            report.blocks_mutated,
                            report.region_files_written,
                            0,
                            report.block_entities_updated,
                            report.players_saved,
                            report.elapsed_ms,
                        ),
                        Err(err) => format!("[MC Hyper] /save-all failed: {err}"),
                    }
                } else {
                    "[MC Hyper] /save-all: read-only mode (pass --save-world to persist mutations)"
                        .to_owned()
                };
                let reply = SystemChatMessageS2C::from_plain_text(&text, false);
                return conn.writer.send(&reply);
            }
            if command
                .command
                .split_whitespace()
                .next()
                .is_some_and(|tok| tok.trim_start_matches('/').eq_ignore_ascii_case("setblock"))
            {
                let mut parts = command.command.split_whitespace();
                let _ = parts.next();
                let (x_arg, y_arg, z_arg, block_arg) = (
                    parts.next().unwrap_or(""),
                    parts.next().unwrap_or(""),
                    parts.next().unwrap_or(""),
                    parts.next().unwrap_or(""),
                );
                let reply_text = match (
                    x_arg.parse::<i32>(),
                    y_arg.parse::<i32>(),
                    z_arg.parse::<i32>(),
                ) {
                    (Ok(bx), Ok(by), Ok(bz)) if !block_arg.is_empty() => {
                        let normalized = if block_arg.contains(':') {
                            block_arg.to_ascii_lowercase()
                        } else {
                            format!("minecraft:{}", block_arg.to_ascii_lowercase())
                        };
                        let resolved = if normalized == "minecraft:air" {
                            Some(0)
                        } else {
                            let vanilla_id = lookup_default_state_id(&normalized);
                            if vanilla_id > 0 {
                                Some(vanilla_id)
                            } else {
                                conn.block_state_table.lookup_modded_default(&normalized)
                            }
                        };
                        if let Some(state_id) = resolved {
                            let wire_pos = WireBlockPos::new(bx, by, bz);
                            let be_pos = BlockPos::new(bx, by, bz);
                            apply_block_change(state, &conn.current_dimension, wire_pos, state_id);
                            if settings.save_world {
                                record_block_mutation(
                                    state,
                                    &conn.current_dimension,
                                    block_mutation(&conn.block_state_table, be_pos, &normalized, state_id),
                                );
                            }
                            let mut peer_writers: Vec<PeerWriter> = Vec::new();
                            if let Ok(mut guard) = state.lock() {
                                if !normalized.starts_with("minecraft:") {
                                    let _ = guard
                                        .mod_be_ticker
                                        .attach_matching_target_for_block(be_pos, &normalized);
                                }
                                if settings.multiplayer_visibility || conn.saw_real_client_config {
                                    peer_writers = guard
                                        .peers
                                        .values()
                                        .filter(|p| Some(p.entity_id) != conn.entity_id)
                                        .map(|p| p.writer.clone())
                                        .collect();
                                }
                            }
                            let update = BlockUpdate {
                                pos: wire_pos,
                                block_state_id: state_id,
                            };
                            if !conn.writer.send(&update) {
                                return false;
                            }
                            for peer in &peer_writers {
                                let _ = peer.send(&update);
                            }
                            format!(
                                "[MC Hyper] /setblock: placed {normalized} (state={state_id}) at {bx},{by},{bz}"
                            )
                        } else {
                            format!("[MC Hyper] /setblock failed: unknown block '{normalized}'")
                        }
                    }
                    _ => "[MC Hyper] /setblock usage: /setblock <x> <y> <z> <block_id>".to_owned(),
                };
                let reply = SystemChatMessageS2C::from_plain_text(&reply_text, false);
                return conn.writer.send(&reply);
            }
            let (reply_text, effects) = command_reply_with_effects(
                &command.command,
                state,
                settings,
                conn.entity_id,
                &conn.item_protocol_table,
            );
            if let Some(packet) = effects.health
                && !conn.writer.send(&packet)
            {
                return false;
            }
            for packet in &effects.slots {
                if !conn.writer.send(packet) {
                    return false;
                }
            }
            let reply = SystemChatMessageS2C::from_plain_text(&reply_text, false);
            conn.writer.send(&reply)
        }
        x if x == ClickContainerC2S::ID => {
            let op_start = Instant::now();
            let Ok(click) = ClickContainerC2S::decode(&frame.payload) else {
                return false;
            };
            if conn.active_container.is_none() && conn.active_furnace.is_none()
                && click.window_id == conn.active_crafting_window.unwrap_or(0)
            {
                let Some(id) = conn.entity_id else { return false };
                let (content, updates) = {
                    let Ok(mut guard) = state.lock() else { return false };
                    let guard = &mut *guard;
                    let Some(peer) = guard.peers.get_mut(&id) else { return false };
                    let Some(player) = guard.survival.players.get_mut(&id) else { return false };
                    let stale = peer.menu.stale(&click);
                    let changes = peer.menu.click(player, settings.content_registry.as_deref(), &settings.limits, &click);
                    let content = if stale {
                        peer.menu.content(player, settings.content_registry.as_deref(), &conn.item_protocol_table, click.window_id)
                    } else { None };
                    let pos = player.pos;
                    for stack in std::mem::take(&mut peer.menu.drops) {
                        guard.survival.spawn_drop(pos, stack);
                    }
                    guard.container_clicks += 1;
                    let updates = changes.into_iter().map(|(slot, stack, state_id)| {
                        let mut packet = slot_sync_for_stack_with_table(
                            guard, Some(&conn.item_protocol_table), 0, stack.map(|s| (s.item_id, s.count)),
                        );
                        packet.slot = slot;
                        packet.window_id = if slot == -1 { -1 } else { click.window_id.cast_signed() };
                        packet.state_id = state_id;
                        packet
                    }).collect::<Vec<_>>();
                    (content, updates)
                };
                if let Some(packet) = content { return conn.writer.send(&packet); }
                return updates.iter().all(|packet| conn.writer.send(packet));
            }
            if conn
                .active_furnace
                .as_ref()
                .is_some_and(|f| f.window_id == click.window_id)
            {
                let updates = {
                    let Some(furnace) = conn.active_furnace.as_mut() else {
                        return true;
                    };
                    handle_furnace_click(
                        state,
                        conn.entity_id,
                        settings.content_registry.as_deref(),
                        furnace,
                        &click,
                    )
                };
                let ok = updates.iter().all(|pkt| conn.writer.send(pkt));
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.container_clicks += 1;
                    if let Some(pos) = conn.active_furnace.as_ref().map(|f| f.pos) {
                        guard.record_chunk_activity(&conn.current_dimension, pos.chunk(), cost_us);
                    }
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                return ok;
            }
            let Some(window) = conn.active_container.as_mut() else {
                return true;
            };
            let Ok(updates) = window.handle_click(&click) else {
                return true;
            };
            let total = window.total_items();
            let ok = updates.iter().all(|pkt| conn.writer.send(pkt));
            let cost_us = u64::try_from(op_start.elapsed().as_micros())
                .unwrap_or(u64::MAX)
                .max(1);
            if let Ok(mut guard) = state.lock() {
                guard.container_clicks += 1;
                guard.last_container_total_items = Some(total);
                if let Some(ctx) = conn.active_be.as_ref() {
                    sync_window_to_block_entity(&mut guard, window, ctx);
                    guard.record_chunk_activity(&ctx.dim, ctx.pos.chunk(), cost_us);
                }
                guard.record_internal_tick(cost_us, 0, 0, 0, 0);
            }
            ok
        }
        x if x == CloseContainerC2S::ID => {
            let op_start = Instant::now();
            let Ok(close) = CloseContainerC2S::decode(&frame.payload) else {
                return false;
            };
            if conn
                .active_furnace
                .as_ref()
                .is_some_and(|f| f.window_id == close.window_id)
            {
                let closed_pos = conn.active_furnace.take().map(|f| f.pos);
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.containers_closed += 1;
                    if let Some(pos) = closed_pos {
                        guard.record_chunk_activity(&conn.current_dimension, pos.chunk(), cost_us);
                    }
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
                return true;
            }
            if conn.active_container.is_none() && conn.active_furnace.is_none()
                && close.window_id == conn.active_crafting_window.unwrap_or(0)
            {
                conn.active_crafting_window = None;
                let Some(id) = conn.entity_id else { return false };
                let packets = {
                    let Ok(mut guard) = state.lock() else { return false };
                    let Some(peer) = guard.peers.get_mut(&id) else { return false };
                    let menu = std::mem::take(&mut peer.menu);
                    let Some(player) = guard.survival.players.get_mut(&id) else { return false };
                    let (returned, overflow) = menu.returned(player);
                    let changes = inventory_changes(&player.inventory, &returned.inventory);
                    let pos = player.pos;
                    *player = returned;
                    for stack in overflow {
                        guard.survival.spawn_drop(pos, stack);
                    }
                    guard.containers_closed += 1;
                    changes.into_iter().map(|(idx, stack)| slot_sync_for_stack_with_table(
                        &mut guard, Some(&conn.item_protocol_table), idx, stack,
                    )).collect::<Vec<_>>()
                };
                return packets.iter().all(|packet| conn.writer.send(packet));
            }
            if conn
                .active_container
                .as_ref()
                .is_some_and(|w| w.window_id == close.window_id)
            {
                let mut closed_be_chunk = None;
                if let (Some(mut window), Some(ctx)) =
                    (conn.active_container.take(), conn.active_be.take())
                {
                    closed_be_chunk = Some(ctx.pos.chunk());
                    if let Some(carried) = window.carried.take()
                        && let Some(empty_slot) = window.slots.iter_mut().find(|slot| slot.is_none())
                    {
                        *empty_slot = Some(carried);
                        if let Ok(mut guard) = state.lock() {
                            sync_window_to_block_entity(&mut guard, &window, &ctx);
                        }
                    }
                }
                let cost_us = u64::try_from(op_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                if let Ok(mut guard) = state.lock() {
                    guard.containers_closed += 1;
                    if let Some(chunk) = closed_be_chunk {
                        guard.record_chunk_activity(&conn.current_dimension, chunk, cost_us);
                    }
                    guard.record_internal_tick(cost_us, 0, 0, 0, 0);
                }
            }
            true
        }
        x if x == SwingArmC2S::ID => {
            if SwingArmC2S::decode(&frame.payload).is_ok()
                && let Ok(mut guard) = state.lock()
            {
                guard.arm_swings += 1;
            }
            true
        }
        x if x == PlayerCommandC2S::ID => {
            if let Ok(cmd) = PlayerCommandC2S::decode(&frame.payload)
                && let Ok(mut guard) = state.lock()
            {
                guard.player_commands += 1;
                if let Some(entity_id) = conn.entity_id
                    && let Some(peer) = guard.peers.get_mut(&entity_id)
                {
                    match cmd.action_id {
                        0 => peer.sneaking = true,
                        1 => peer.sneaking = false,
                        3 => peer.sprinting = true,
                        4 => peer.sprinting = false,
                        _ => {}
                    }
                }
            }
            true
        }
        x if x == InteractEntityC2S::ID => {
            if let Ok(pkt) = InteractEntityC2S::decode(&frame.payload) {
                let mut health_update: Option<(PeerWriter, SetHealthS2C)> = None;
                if let Ok(mut guard) = state.lock() {
                    guard.entity_interactions += 1;
                    // Attack (action kind 1) on a live peer: real
                    // survival damage + SetHealthS2C for the victim.
                    if matches!(pkt.action, InteractAction::Attack)
                        && conn.entity_id.is_some_and(|self_id| self_id != pkt.entity_id)
                    {
                        let packet = guard.survival.players.get_mut(&pkt.entity_id).and_then(
                            |target| {
                                let outcome = target.apply_damage(4.0);
                                (outcome.applied > 0.0).then_some(SetHealthS2C {
                                    health: target.health,
                                    food: target.food,
                                    saturation: target.saturation,
                                })
                            },
                        );
                        if let Some(packet) = packet
                            && let Some(peer) = guard.peers.get_mut(&pkt.entity_id)
                        {
                            peer.health = packet.health;
                            health_update = Some((peer.writer.clone(), packet));
                        }
                    }
                }
                if let Some((writer, packet)) = health_update {
                    let _ = writer.send(&packet);
                }
            }
            true
        }
        x if x == SetCreativeModeSlotC2S::ID => {
            if let Ok(pkt) = SetCreativeModeSlotC2S::decode(&frame.payload)
                && let Ok(mut guard) = state.lock()
            {
                guard.creative_slot_updates += 1;
                if let Some(entity_id) = conn.entity_id
                    && let Some(peer) = guard.peers.get_mut(&entity_id)
                    && pkt.slot >= 0
                {
                    if pkt.item.count > 0 {
                        peer.creative_slots.insert(pkt.slot, pkt.item);
                    } else {
                        peer.creative_slots.remove(&pkt.slot);
                    }
                }
                // Mirror creative giving into the live survival
                // inventory: container slots 36..45 are hotbar 0..9,
                // slots 0..36 map directly.
                if let Some(entity_id) = conn.entity_id {
                    let inv_idx: Option<usize> = if (36..45).contains(&pkt.slot) {
                        usize::try_from(pkt.slot - 36).ok()
                    } else if (0..36).contains(&pkt.slot) {
                        usize::try_from(pkt.slot).ok()
                    } else {
                        None
                    };
                    let creative_name = if pkt.item.count > 0 {
                        pkt.item.item_id.map(|id| wire_item_id_to_name(&guard, id))
                    } else {
                        None
                    };
                    if let (Some(idx), Some(player)) =
                        (inv_idx, guard.survival.players.get_mut(&entity_id))
                        && let Some(slot) = player.inventory.get_mut(idx)
                    {
                        if pkt.item.count > 0
                            && let Some(name) = creative_name
                        {
                            let count = u32::try_from(pkt.item.count).unwrap_or(0);
                            *slot = if count == 0 {
                                None
                            } else {
                                Some(SurvivalItemStack::new(name, count))
                            };
                        } else if pkt.item.count == 0 {
                            *slot = None;
                        }
                    }
                }
            }
            true
        }
        // Benign real-client Play packets on join/idle: ClientTickEnd
        // (0x09), ClientInformation (0x0A), CustomPayload (0x12),
        // PlayerMove-with-vehicle (0x1D), PlayerAbilities (0x22).
        // ConfirmTeleportation (0x00), ChunkBatchReceived (0x08),
        // KeepAlive (0x18), PlayerMove 0x1A/0x1B/0x1C, PlayerCommand
        // (0x25), SetCarriedItem (0x2F) and SwingArm (0x36) are
        // handled by their typed arms above.
        0x09 | 0x0A | 0x12 | 0x1D | 0x22 => true,
        _ => true,
    }
}

fn apply_incremental_lighting_edit(
    state: &mut VanillaState,
    dim: &DimensionId,
    pos: BlockPos,
    new_block_name: &str,
) -> u64 {
    if *dim != DimensionId::overworld() {
        return 0;
    }
    let chunk_pos = pos.chunk();
    let Some(col) = state.loaded_chunks.get_mut(&chunk_pos) else {
        return 0;
    };
    let local_x = usize::try_from(pos.x.rem_euclid(16)).unwrap_or(0);
    let local_z = usize::try_from(pos.z.rem_euclid(16)).unwrap_or(0);
    let local_x_u8 = u8::try_from(local_x).unwrap_or(0);
    let local_z_u8 = u8::try_from(local_z).unwrap_or(0);
    let Some(old_entry) = col.get_block_at(local_x_u8, pos.y, local_z_u8) else {
        return 0;
    };
    let old_props = block_light_props_for_name(&old_entry.name);
    let new_props = block_light_props_for_name(new_block_name);

    let light_start = Instant::now();
    let light = state
        .chunk_lights
        .entry(chunk_pos)
        .or_insert_with(|| compute_chunk_light(col, true));
    col.set_block_at(local_x_u8, pos.y, local_z_u8, new_block_name);
    update_light_on_block_change(
        col,
        light,
        local_x,
        pos.y,
        local_z,
        old_props,
        new_props,
        true,
    );
    state.lighting_updates = state.lighting_updates.saturating_add(1);
    u64::try_from(light_start.elapsed().as_micros())
        .unwrap_or(u64::MAX)
        .max(1)
}

fn apply_block_change(
    state: &Arc<Mutex<VanillaState>>,
    dim: &DimensionId,
    pos: WireBlockPos,
    block_state: i32,
) {
    if let Ok(mut guard) = state.lock() {
        guard
            .blocks_by_dim
            .entry(dim.clone())
            .or_default()
            .insert(pos, block_state);
        guard.block_changes += 1;
    }
}

// Resolve the properties while the placement's state ID still belongs to
// this session. Anvil stores the name and values, never that runtime ID.
fn block_mutation(
    table: &BlockStateProtocolTable,
    pos: BlockPos,
    name: &str,
    state_id: i32,
) -> BlockMutation {
    let properties = table.mod_state_properties(name, state_id).unwrap_or_else(|| {
        layouts_1_21_1::default_state_properties(state_id)
        .iter()
        .map(|&(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
    });
    BlockMutation::with_properties(pos, name, properties)
}

fn record_block_mutation(
    state: &Arc<Mutex<VanillaState>>,
    dim: &DimensionId,
    mutation: BlockMutation,
) {
    if let Ok(mut guard) = state.lock() {
        queue_block_mutation(&mut guard, dim, mutation);
    }
}

fn queue_block_mutation(guard: &mut VanillaState, dim: &DimensionId, mutation: BlockMutation) {
    if let Some(md) = guard.multi_dim.as_mut()
        && let Some(dim_state) = md.dimension_mut(dim)
        && let Some(col) = dim_state.chunks.get_mut(&mutation.pos.chunk())
    {
        apply_mutation_to_loaded_chunk(col, &mutation);
    }
    guard.pending_mutations_by_dim.entry(dim.clone()).or_default().push(mutation);
}

fn has_coordinator_region_layout(world_dir: &Path) -> bool {
    world_dir.join("region").is_dir()
        || world_dir
            .join("dimensions")
            .join("minecraft")
            .join("overworld")
            .join("region")
            .is_dir()
}

fn restore_pending_saves(
    state: &Arc<Mutex<VanillaState>>,
    restored_batches: Vec<DimensionSaveBatch>,
    dirty_keys_by_dim: BTreeMap<DimensionId, BTreeSet<PosKey>>,
) {
    if let Ok(mut guard) = state.lock() {
        for batch in restored_batches {
            if !batch.block_mutations.is_empty() {
                let entry = guard
                    .pending_mutations_by_dim
                    .entry(batch.dimension)
                    .or_default();
                let newer = std::mem::take(entry);
                *entry = batch.block_mutations;
                entry.extend(newer);
            }
        }
        for (dim, keys) in dirty_keys_by_dim {
            if !keys.is_empty() {
                guard
                    .dirty_be_by_dim
                    .entry(dim)
                    .or_default()
                    .extend(keys);
            }
        }
    }
}

fn record_flush_telemetry(
    state: &Arc<Mutex<VanillaState>>,
    report: WorldSaveReport,
    flush_us: u64,
) {
    if let Ok(mut guard) = state.lock() {
        if report.blocks_mutated > 0 || report.chunks_modified > 0 {
            guard.last_flush_receipt = Some(FlushReceipt {
                region_files_written: report.region_files_written,
                chunks_modified: report.chunks_modified,
                chunks_preserved_untouched: 0,
                blocks_mutated: report.blocks_mutated,
                elapsed_ms: report.elapsed_ms,
            });
        }
        guard.total_flushed_chunks += report.chunks_modified;
        guard.total_flushed_blocks += report.blocks_mutated;
        guard.total_flushed_block_entities += report.block_entities_updated;
        guard.record_internal_tick(0, 0, 0, 0, flush_us);
    }
}

fn flush_pending_world_saves(
    state: &Arc<Mutex<VanillaState>>,
    world_dir: &Path,
    region_dir: &Path,
    own_world: bool,
    flush_lock: &Arc<Mutex<()>>,
) -> Result<WorldSaveReport, String> {
    let flush_start = Instant::now();
    let _flush_guard = flush_lock
        .lock()
        .map_err(|_| "world flush lock poisoned".to_owned())?;

    let (dimensions, dirty_keys_by_dim, players) = {
        let mut guard = state
            .lock()
            .map_err(|_| "session state lock poisoned".to_owned())?;
        let mut pending_by_dim = std::mem::take(&mut guard.pending_mutations_by_dim);
        let dirty_keys_by_dim = std::mem::take(&mut guard.dirty_be_by_dim);
        let all_dims: BTreeSet<DimensionId> = pending_by_dim
            .keys()
            .chain(dirty_keys_by_dim.keys())
            .cloned()
            .collect();
        let mut dimensions = Vec::new();
        for dim in all_dims {
            let block_mutations = pending_by_dim.remove(&dim).unwrap_or_default();
            let mut be_updates = Vec::new();
            if let Some(keys) = dirty_keys_by_dim.get(&dim)
                && let Some(store) = guard.block_entities_by_dim.get(&dim)
            {
                for key in keys {
                    if let Some(record) = store.records.get(key) {
                        be_updates.push(record.clone());
                    }
                }
            }
            if !block_mutations.is_empty() || !be_updates.is_empty() {
                dimensions.push(DimensionSaveBatch {
                    dimension: dim,
                    block_mutations,
                    block_entity_updates: be_updates,
                });
            }
        }
        let players = if own_world {
            Vec::new()
        } else {
            guard
                .peers
                .values()
                .filter_map(|peer| {
                    peer.player_save.as_ref().map(|save| {
                        let mut updated = save.clone();
                        if let Some(player) = guard.survival.players.get(&peer.entity_id) {
                            snapshot_inventory(&mut updated, &peer.menu.returned(player).0);
                        }
                        update_player_save_fields(
                            &mut updated,
                            peer.pos,
                            peer.rotation,
                            peer.selected_item_slot,
                            peer.health,
                            peer.xp_level,
                        );
                        PlayerSaveEntry {
                            uuid_dashed: format_uuid_dashed(&peer.uuid),
                            save: updated,
                        }
                    })
                })
                .collect()
        };
        (dimensions, dirty_keys_by_dim, players)
    };

    if dimensions.is_empty() && players.is_empty() {
        return Ok(WorldSaveReport::default());
    }

    let has_non_overworld = dimensions
        .iter()
        .any(|batch| batch.dimension != DimensionId::overworld());
    if has_coordinator_region_layout(world_dir) || dimensions.is_empty() || has_non_overworld {
        let req = WorldSaveRequest {
            world_dir: world_dir.to_path_buf(),
            dimensions,
            players,
        };
        return match flush_world_atomic(&req) {
            Ok(report) => {
                let flush_us = u64::try_from(flush_start.elapsed().as_micros())
                    .unwrap_or(u64::MAX)
                    .max(1);
                record_flush_telemetry(state, report, flush_us);
                Ok(report)
            }
            Err(err) => {
                restore_pending_saves(state, req.dimensions, dirty_keys_by_dim);
                Err(err.to_string())
            }
        };
    }

    let mut report = WorldSaveReport::default();
    let overworld_batch = dimensions.into_iter().next();
    let pending_mutations = overworld_batch
        .as_ref()
        .map_or_else(Vec::new, |batch| batch.block_mutations.clone());
    let be_updates = overworld_batch
        .as_ref()
        .map_or_else(Vec::new, |batch| batch.block_entity_updates.clone());
    if !pending_mutations.is_empty() {
        match flush_mutations_cow(region_dir, &pending_mutations) {
            Ok(receipt) => {
                report.dimensions_flushed = 1;
                report.region_files_written += receipt.region_files_written;
                report.chunks_modified += receipt.chunks_modified;
                report.blocks_mutated += receipt.blocks_mutated;
            }
            Err(err) => {
                restore_pending_saves(
                    state,
                    overworld_batch.into_iter().collect(),
                    dirty_keys_by_dim,
                );
                return Err(err.to_string());
            }
        }
    }
    if !be_updates.is_empty() {
        match flush_block_entities_cow(region_dir, &be_updates) {
            Ok(receipt) => {
                report.dimensions_flushed = 1;
                report.region_files_written += receipt.region_files_written;
                report.chunks_modified += receipt.chunks_modified;
                report.block_entities_updated += receipt.block_entities_updated;
            }
            Err(err) => {
                restore_pending_saves(state, Vec::new(), dirty_keys_by_dim);
                return Err(err.to_string());
            }
        }
    }
    if !players.is_empty() {
        let req = WorldSaveRequest {
            world_dir: world_dir.to_path_buf(),
            dimensions: Vec::new(),
            players,
        };
        let player_report = flush_world_atomic(&req).map_err(|e| e.to_string())?;
        report.players_saved = player_report.players_saved;
    }
    report.elapsed_ms = u64::try_from(flush_start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let flush_us = u64::try_from(flush_start.elapsed().as_micros())
        .unwrap_or(u64::MAX)
        .max(1);
    record_flush_telemetry(state, report, flush_us);
    Ok(report)
}
