//! Real pure-Rust shims for the top external JDK + Minecraft API
//! surface found in real mod jars, registered on a
//! [`ModClassLoader`] by [`register_default_mod_shims`]. Stateful
//! objects (`StringBuilder`, `ArrayList`, `Iterator`, `HashMap`,
//! `Optional`, `ResourceLocation`, `BlockPos`, `ItemStack`,
//! `CompoundTag`, boxed numerics) keep their mutable state in one
//! shared [`ShimState`] keyed by heap handle; strings live on the
//! runtime heap as usual.

use block_states::BlockStateData;
use byte_buf::ByteBufState;
use codecs::{CodecData, StreamCodecData};
use collections::MapOrder;
use fluids::EnergyData;
use level::LevelData;
use registries::{DeferredHolderData, DeferredRegisterData, RegistryData};
use resource_location::ResourceKeyData;
use streams::CollectorKind;
pub mod block_entity_level;
pub mod block_entity_save;
mod block_pos;
mod block_properties;
mod block_states;
mod boxed_numbers;
mod byte_buf;
mod class_initialization;
mod class_loading;
mod class_modifiers;
pub mod codec_providers;
mod codecs;
mod collection_utils;
mod collections;
mod commands;
mod component_formatting;
mod components;
mod constant_pool;
mod data_component_type;
mod deferred_helpers;
mod direction;
mod directories;
mod entities;
mod exceptions;
pub(crate) mod field_handles;
mod filesystem;
mod fluids;
mod futures;
mod game_singletons;
mod heap_buffer;
mod id_resolver;
mod item_stack;
mod item_stack_set;
mod java_logging;
mod jdk_internals;
mod level;
mod location_methods;
mod log4j;
mod logger_identity;
mod logging_markers;
mod mod_loading;
mod mod_metadata;
pub mod nbt_bridge;
mod netty_maps;
mod object_equality;
mod object_protocol;
mod objects;
mod optional;
mod path_operations;
mod payload_type;
mod platform_properties;
#[cfg(test)]
mod preview_tests;
mod public_fields;
mod random;
mod reflected_factory;
pub(crate) mod reflected_fields;
mod reflection;
mod registries;
mod registry_codecs;
mod registry_holders;
mod registry_set_builder;
mod resource_location;
mod service_loader;
mod sound_events;
mod stack_walker;
mod state_properties;
mod static_values;
mod streams;
mod string_construction;
mod strings;
mod support;
mod system;
mod system_streams;
#[cfg(test)]
mod tests;
mod thread_groups;
mod uuid;
mod vec3;
mod voxel_shapes;

pub use state_properties::PlacementState;
pub(crate) use object_protocol::class_name_is_assignable;
use object_protocol::*;
use support::*;

use crate::classloader::{
    ClassLoadError, ContextShimFn, ModClassLoader, SHIM_CLASS_BLOCK, SHIM_CLASS_BLOCK_ENTITY,
    SHIM_CLASS_BLOCK_POS, SHIM_CLASS_BLOCK_STATE, SHIM_CLASS_BOOLEAN,
    SHIM_CLASS_CHARACTER, SHIM_CLASS_CHAT_FORMATTING, SHIM_CLASS_COLLECTOR, SHIM_CLASS_COMPONENT,
    SHIM_CLASS_DATA_COMPONENT, SHIM_CLASS_DEFERRED_HOLDER, SHIM_CLASS_DEFERRED_REGISTER,
    SHIM_CLASS_DIRECTION, SHIM_CLASS_HASH_SET, SHIM_CLASS_ILLEGAL_ARGUMENT,
    SHIM_CLASS_ILLEGAL_STATE, SHIM_CLASS_INTEGER,
    SHIM_CLASS_ITERATOR, SHIM_CLASS_LONG, SHIM_CLASS_NONNULL_LIST,
    SHIM_CLASS_NULL_POINTER, SHIM_CLASS_OBJECT_ARRAY, SHIM_CLASS_OPTIONAL,
    SHIM_CLASS_REGISTRY, SHIM_CLASS_RESOURCE_KEY, SHIM_CLASS_RESOURCE_LOCATION,
    SHIM_CLASS_RUNTIME, SHIM_CLASS_STREAM, SHIM_CLASS_TAG_KEY,
    SHIM_CLASS_EVENT_BUS, SHIM_CLASS_MOD_LIST,
    SHIM_CLASS_FLUID_STACK, SHIM_CLASS_CONTAINER,
    SHIM_CLASS_MAP_ENTRY, SHIM_CLASS_UUID,
    SHIM_CLASS_VEC3, SHIM_CLASS_CODEC,
    SHIM_CLASS_STREAM_CODEC, SHIM_CLASS_DATA_RESULT,
    SHIM_CLASS_PATH, SHIM_CLASS_SYNCED_DATA,
    SHIM_CLASS_IMMUTABLE_MAP, SHIM_CLASS_IMMUTABLE_LIST, SHIM_CLASS_IMMUTABLE_SET,
    SHIM_CLASS_FLUID_STATE, SHIM_CLASS_FLUID,
    SHIM_CLASS_RANDOM_SOURCE, SHIM_CLASS_PLAYER, SHIM_CLASS_ITEM,
};
use crate::heap::{ClassId, JValue, ObjHandle};
use crate::host_abi::HostWorld;
use crate::mc_thunks::McRuntime;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

/// Mutable state behind every registered shim closure.
#[derive(Default)]
struct ShimState {
    lists: HashMap<i32, Vec<JValue>>,
    iterators: HashMap<i32, (Vec<JValue>, usize)>,
    maps: HashMap<i32, HashMap<String, JValue>>,
    /// Preserves the exact original JVM `JValue` key object for every entry
    /// inserted into `maps[handle]`, so `keySet()`/`entrySet()`/`forEach()`
    /// maintain exact JVM reference identity (`==`) for enums, `Direction`,
    /// `Block`, `ResourceLocation`, etc.
    map_keys: HashMap<i32, HashMap<String, JValue>>,
    map_order: HashMap<i32, MapOrder>,
    /// Singleton `Thread.currentThread()` handle so re-entrant locks
    /// (`AbstractQueuedSynchronizer` / `ReentrantLock`) recognize the
    /// owning thread via reference identity (`current == exclusiveOwnerThread`).
    main_thread: Option<ObjHandle>,
    next_thread_id: Option<i64>,
    optionals: HashMap<i32, Option<JValue>>,
    locations: HashMap<i32, (String, String)>,
    block_positions: HashMap<i32, (i32, i32, i32)>,
    air_item: Option<ObjHandle>,
    empty_stack: Option<ObjHandle>,
    item_stacks: HashMap<i32, i32>,
    item_ids: HashMap<i32, JValue>,
    item_components: HashMap<i32, HashMap<String, JValue>>,
    boxed: HashMap<i32, JValue>,
    boolean_constants: [Option<JValue>; 2],
    sets: HashMap<i32, Vec<JValue>>,
    stack_sets: std::collections::HashSet<i32>,
    enums: HashMap<i32, (String, i32)>,
    directions: HashMap<i32, (String, i32, i32, i32, i32)>,
    components: HashMap<i32, String>,
    exceptions: HashMap<i32, (String, String)>,
    block_entity_positions: HashMap<i32, JValue>,
    streams: HashMap<i32, Vec<JValue>>,
    int_streams: HashMap<i32, Vec<i32>>,
    collectors: HashMap<i32, CollectorKind>,
    deferred_registers: HashMap<i32, DeferredRegisterData>,
    deferred_holders: HashMap<i32, DeferredHolderData>,
    resource_keys: HashMap<i32, ResourceKeyData>,
    interned_keys: HashMap<ResourceKeyData, ObjHandle>,
    registries: HashMap<i32, RegistryData>,
    builtins: HashMap<&'static str, JValue>,
    item_handlers: HashMap<i32, Vec<JValue>>,
    block_states: HashMap<i32, BlockStateData>,
    blocks_air: HashMap<i32, bool>,
    stock_block_predicates: HashMap<&'static str, JValue>,
    state_builder_properties: HashMap<i32, std::collections::BTreeMap<String, ObjHandle>>,
    levels: HashMap<i32, LevelData>,
    byte_bufs: HashMap<i32, ByteBufState>,
    properties: HashMap<i32, String>,
    stock_properties: state_properties::Properties,
    chat_formattings: HashMap<i32, (String, i32)>,
    data_components: HashMap<i32, String>,
    tag_keys: HashMap<i32, (ObjHandle, ObjHandle)>,
    interned_tags: HashMap<(ObjHandle, String, String), ObjHandle>,
    constructors: HashMap<i32, reflected_factory::Constructor>,
    event_bus_listeners: HashMap<i32, Vec<JValue>>,
    minecraft_singleton: Option<JValue>,
    minecraft_objects: HashMap<String, JValue>,
    mod_list: Option<JValue>,
    // ---- shim pack #4 state ----
    uuids: HashMap<i32, (i64, i64)>,
    uuid_counter: u64,
    object_props: HashMap<i32, HashMap<String, JValue>>,
    map_entries: HashMap<i32, (JValue, JValue)>,
    vec3s: HashMap<i32, (f64, f64, f64)>,
    fluid_stacks: HashMap<i32, (JValue, i32)>,
    fluid_handlers: HashMap<i32, Vec<(JValue, i32, i32)>>,
    energy: HashMap<i32, EnergyData>,
    containers: HashMap<i32, Vec<JValue>>,
    codecs: HashMap<i32, CodecData>,
    stream_codecs: HashMap<i32, StreamCodecData>,
    data_results: HashMap<i32, Option<JValue>>,
    files: HashMap<i32, String>,
    render_state: HashMap<String, JValue>,
    component_patches: HashMap<i32, HashMap<String, JValue>>,
    item_damage: HashMap<i32, i32>,
    entity_data: HashMap<i32, HashMap<String, JValue>>,
    random_seed: HashMap<i32, u64>,
    // ---- wave #2 state ----
    iterator_sources: HashMap<i32, i32>,
    suppressed: HashMap<i32, Vec<JValue>>,
    // ---- wave #3 state ----
    entity_id_counter: i32,
    default_file_system: Option<ObjHandle>,
    directories: directories::Directories,
    system_properties: Option<ObjHandle>,
    boot_properties: Option<ObjHandle>,
    distributions: [Option<ObjHandle>; 2],
    methods: HashMap<i32, reflected_factory::Method>,
    services: service_loader::Services,
    class_loaders: class_loading::Loaders,
    initialization_failures: HashMap<String, ClassLoadError>,
    logging: java_logging::Logging,
    logger_identity: logger_identity::Loggers,
    logging_markers: logging_markers::Markers,
}

// ---------- shim pack #4 helpers: NBT, UUID, collections, math ----------

/// Registers one shim family on the loader with the shared state.
type RegisterFamily = fn(&mut ModClassLoader, &Arc<Mutex<ShimState>>, &mut usize);

/// Every shim family, alphabetical. No key is registered by two families,
/// so the order here does not decide which binding wins.
const FAMILIES: &[RegisterFamily] = &[
    block_entity_level::register,
    block_pos::register,
    block_properties::register,
    block_states::register,
    boxed_numbers::register,
    byte_buf::register,
    class_initialization::register,
    class_loading::register,
    class_modifiers::register,
    codec_providers::register,
    codecs::register,
    collection_utils::register,
    collections::register,
    commands::register,
    component_formatting::register,
    components::register,
    constant_pool::register,
    data_component_type::register,
    deferred_helpers::register,
    direction::register,
    directories::register,
    entities::register,
    exceptions::register,
    field_handles::register,
    filesystem::register,
    fluids::register,
    futures::register,
    game_singletons::register,
    heap_buffer::register,
    id_resolver::register,
    item_stack::register,
    item_stack_set::register,
    java_logging::register,
    jdk_internals::register,
    level::register,
    location_methods::register,
    log4j::register,
    logger_identity::register,
    logging_markers::register,
    mod_loading::register,
    mod_metadata::register,
    netty_maps::register,
    object_equality::register,
    objects::register,
    optional::register,
    path_operations::register,
    payload_type::register,
    public_fields::register,
    random::register,
    reflected_factory::register,
    reflected_fields::register,
    reflection::register,
    registries::register,
    registry_codecs::register,
    registry_holders::register,
    registry_set_builder::register,
    resource_location::register,
    service_loader::register,
    sound_events::register,
    stack_walker::register,
    state_properties::register,
    static_values::register,
    streams::register,
    string_construction::register,
    strings::register,
    system::register,
    system_streams::register,
    thread_groups::register,
    uuid::register,
    vec3::register,
    voxel_shapes::register,
];

fn register_default_mod_shims_with_state(
    loader: &mut ModClassLoader,
) -> (usize, Arc<Mutex<ShimState>>) {
    let state = Arc::new(Mutex::new(ShimState::default()));
    let mut count = 0_usize;
    for register in FAMILIES {
        register(loader, &state, &mut count);
    }
    (count, state)
}

/// Registers the full default JDK + Minecraft API shim surface on
/// `loader`; returns the exact number of shims registered.
pub fn register_default_mod_shims(loader: &mut ModClassLoader) -> usize {
    register_default_mod_shims_with_state(loader).0
}

/// Opaque handle to the mutable host-boundary shim state backing a
/// loader. Used by the stateful host-boundary proof tests to inject
/// inputs (such as creative mode flags) and inspect recorded host
/// events that have no public Minecraft getter.
#[doc(hidden)]
#[derive(Clone)]
pub struct HostBoundaryProbe {
    state: Arc<Mutex<ShimState>>,
}

impl HostBoundaryProbe {
    /// Install Java's process output streams once for this loader and heap.
    pub fn bind_standard_streams(
        &self,
        loader: &mut ModClassLoader,
        rt: &mut McRuntime,
    ) -> Result<(), ClassLoadError> {
        system_streams::install(loader, rt)
    }

    /// Bind the installed Fabric Loader before mod entrypoints run. Knot's
    /// constructor installs the launcher, and the loader builds both Paths.
    pub fn bind_fabric_profile(
        &self,
        loader: &mut ModClassLoader,
        rt: &mut McRuntime,
        game_dir: &std::path::Path,
        side: crate::platform_loader::FabricSide,
    ) -> Result<(), ClassLoadError> {
        const FABRIC: &str = "net/fabricmc/loader/api/FabricLoader";
        const LAUNCHER: &str = "net/fabricmc/loader/impl/launch/FabricLauncherBase";
        const KNOT: &str = "net/fabricmc/loader/impl/launch/knot/Knot";
        const ENV: &str = "Lnet/fabricmc/api/EnvType;";
        const GET_LAUNCHER: &str = "()Lnet/fabricmc/loader/impl/launch/FabricLauncher;";
        if !loader.ensure_class_loaded("net/fabricmc/loader/impl/FabricLoaderImpl") {
            return Ok(());
        }
        self.bind_standard_streams(loader, rt)?;
        self.mount_game_directory(loader, game_dir)?;
        let env_field = match side {
            crate::platform_loader::FabricSide::Client => "CLIENT",
            crate::platform_loader::FabricSide::Server => "SERVER",
        };
        let env = loader.read_platform_static("net/fabricmc/api/EnvType", env_field, ENV, rt)?;
        if is_null_value(env) {
            return Err(format!("Fabric environment {env_field} did not initialize").into());
        }
        let launcher = loader.invoke_static(LAUNCHER, "getLauncher", GET_LAUNCHER, &[], rt)?;
        if let Some(existing) = launcher.and_then(JValue::as_ref).filter(|h| !h.is_null()) {
            let actual = loader.invoke_virtual(
                existing, "getEnvironmentType", "()Lnet/fabricmc/api/EnvType;", &[], rt,
            )?;
            if actual != Some(env) {
                return Err(format!("Fabric launcher is already bound to a different environment than {env_field}").into());
            }
        } else {
            let knot = loader.new_instance(KNOT, rt)?;
            loader.invoke_constructor(knot, KNOT, "(Lnet/fabricmc/api/EnvType;)V", &[env], rt)?;
        }
        let root = loader.isolated_root.as_deref().and_then(std::path::Path::to_str).map(str::to_owned)
            .ok_or_else(|| "non-Unicode Fabric game directory".to_owned())?;
        let instance = loader
            .invoke_static(FABRIC, "getInstance", "()Lnet/fabricmc/loader/api/FabricLoader;", &[], rt)?
            .and_then(JValue::as_ref)
            .filter(|instance| !instance.is_null())
            .ok_or_else(|| "Fabric Loader has no installed instance".to_owned())?;
        let path = path_operations::alloc_path(&mut lock(&self.state), rt, root);
        loader.invoke_virtual(instance, "setGameDir", "(Ljava/nio/file/Path;)V", &[path], rt)?;
        Ok(())
    }

    /// Unfiltered insertions for checking addFreshEntity independently of
    /// the game provider's spatial and type query.
    pub fn inserted_entities(&self, level: ObjHandle) -> Vec<JValue> {
        lock(&self.state).levels.get(&level.0)
            .map(|data| data.entities.clone()).unwrap_or_default()
    }

    /// Reads a stored host-object property.
    pub fn object_prop(&self, handle: ObjHandle, key: &str) -> JValue {
        object_prop_get(&lock(&self.state), handle, key)
    }

    /// Sets a stored host-object property for proof input injection.
    pub fn set_object_prop(&self, handle: ObjHandle, key: &str, value: JValue) {
        set_object_prop(&mut lock(&self.state), handle, key, value);
    }

    /// Sets the client-side flag of a host Level for proof input injection.
    pub fn set_level_client_side(&self, handle: ObjHandle, client_side: bool) {
        lock(&self.state).levels.entry(handle.0).or_default().client_side = client_side;
    }

    /// Sets the game time of a host Level for proof input injection.
    pub fn set_level_game_time(&self, handle: ObjHandle, game_time: i64) {
        lock(&self.state).levels.entry(handle.0).or_default().game_time = game_time;
    }
}

/// Registers the default mod shims and returns the bridge count plus
/// an opaque [`HostBoundaryProbe`] over the same state.
#[doc(hidden)]
pub fn register_default_mod_shims_with_probe(
    loader: &mut ModClassLoader,
) -> (usize, HostBoundaryProbe) {
    let (count, state) = register_default_mod_shims_with_state(loader);
    (count, HostBoundaryProbe { state })
}

