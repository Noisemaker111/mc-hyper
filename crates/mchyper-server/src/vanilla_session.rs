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

mod commands;
mod fabric_sync;
#[cfg(test)]
mod fabric_wire;
mod legacy;
mod menu;
mod play_frame;
mod server;
use commands::{
    command_reply, command_reply_with_effects, ensure_multi_dim, handle_dim_command,
    inventory_changes, slot_sync_for_stack, slot_sync_for_stack_with_table,
};
use legacy::{
    collect_mod_namespaces, handle_1_7_10_login, handle_1_7_10_play, handle_1_7_10_status,
    handle_1_20_1_login, handle_1_20_1_play, handle_1_20_1_status, handle_26_x_status,
    handle_legacy_1_12_2_login, handle_legacy_1_12_2_play, handle_legacy_1_12_2_status,
};
use play_frame::handle_play_frame;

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
    /// A discovered NeoForge selection: stock construction order replaces
    /// the unordered constructor pass and the speculative initializer sweep.
    pub neoforge: Option<NeoForgeSession>,
    /// Directories of jars indexed lazily by `PlatformClassIndex` so
    /// unshimmed sibling mod and platform library classes lift on demand.
    /// Empty by default.
    pub platform_lib_dirs: Vec<PathBuf>,
    /// Additional structurally discovered server config names (e.g.
    /// `"<ns>/<item>.toml"`) seeded with minimal `b"\n"` defaults during
    /// NeoForge config sync. Real on-disk files always take precedence.
    pub extra_server_configs: Vec<String>,
}

/// NeoForge launch inputs for [`VanillaSessionConfig::neoforge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeoForgeSession {
    pub order: Vec<mchyper_mmt::neoforge_discovery::OrderedMod>,
    /// Server folder mounted read-only as FML's game directory.
    pub game_dir: PathBuf,
    /// Where to stream the per-constructor receipt.
    pub receipts: Option<PathBuf>,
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
            neoforge: None,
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
