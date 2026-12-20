//! Live loaded-mod block-entity ticker.
//!
//! [`ModBeTicker`] loads real `.jar` bytecode into a [`ModClassLoader`]
//! with the default Minecraft/JDK shim surface installed, structurally
//! discovers block-entity tick methods from the loaded class metadata
//! (never from mod names), allocates live heap instances for active
//! block-entity positions, and executes one tick per active target
//! against the live [`McRuntime`]. A failing mod method fails closed for
//! that single target: the remaining targets still tick and the server
//! tick loop never aborts.

#[cfg(test)]
mod constructor_probe;
#[cfg(test)]
mod enum_probe;
mod fabric;
mod names;
mod neoforge;
mod placement;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use mchyper_aot::real_mod_aot::CraneliftClassloaderExecutor;
use mchyper_core::BlockPos;
use mchyper_ir::classfile::extract_jar_classes;
use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::heap::{CLASS_LEVEL, CLASS_OBJECT, ClassId, JValue, ObjHandle};
use mchyper_jvmrt::mc_thunks::{McRuntime, ModdedBlockStateLayout};
use mchyper_jvmrt::mod_shims::block_entity_level;
use mchyper_jvmrt::mod_shims::{HostBoundaryProbe, register_default_mod_shims_with_probe};
use mchyper_jvmrt::platform_loader::PlatformClassIndex;

/// One structurally discovered block-entity/tickable method target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedTickTarget {
    /// Internal JVM class name (`mod/FastMachine`).
    pub class_name: String,
    /// Tick method name (`tick`, `serverTick`, or `tickServer`).
    pub method_name: String,
    /// JVM method descriptor.
    pub descriptor: String,
    /// Whether the discovered method is `static`.
    pub is_static: bool,
}

/// Receipt for running `<clinit>` over every class loaded into a
/// [`ModBeTicker`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModInitReceipt {
    /// Loaded classes whose `<clinit>` was attempted.
    pub clinits_attempted: usize,
    /// Classes whose `<clinit>` completed without error.
    pub clinits_succeeded: usize,
    /// `SERVER` config file names registered through
    /// `ModContainer.registerConfig`.
    pub registered_server_configs: Vec<String>,
    /// Deferred mod registry entries recorded at runtime.
    pub registered_mod_entries: usize,
    /// Classes lazily lifted from the attached platform index.
    pub lazy_loaded_classes: usize,
}

/// Outcome of loading one mod `.jar` into a [`ModBeTicker`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModBeJarLoadReceipt {
    /// `.class` entries extracted from the jar.
    pub jar_classes: usize,
    /// Classes successfully defined in the class loader.
    pub loaded_classes: usize,
    /// Malformed entries skipped without failing the whole jar.
    pub skipped_classes: usize,
    /// Newly discovered tick targets from this jar.
    pub discovered_targets: Vec<LoadedTickTarget>,
}

/// Aggregate outcome of one [`ModBeTicker::tick_all`] pass.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModBeTickSummary {
    /// Active tick targets invoked this tick.
    pub invocations: u64,
    /// Targets that completed without error.
    pub succeeded: u64,
    /// Targets that failed closed.
    pub failed: u64,
    /// Wall-clock duration of the tick pass in microseconds.
    pub elapsed_us: u64,
    /// Last failure message observed during this tick, if any.
    pub last_failure: Option<String>,
}

/// Cumulative live ticker counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModBeStats {
    /// Mod jars loaded successfully.
    pub loaded_jars: usize,
    /// Unique classes defined in the class loader.
    pub loaded_classes: usize,
    /// Tick methods discovered in loaded bytecode.
    pub discovered_tick_targets: usize,
    /// Active block-entity tick instances registered by position.
    pub active_instances: usize,
    /// `tick_all` passes executed.
    pub total_ticks_executed: u64,
    /// Successful target invocations across all ticks.
    pub total_succeeded: u64,
    /// Failed target invocations across all ticks.
    pub total_failed: u64,
}

#[derive(Clone)]
struct ActiveModBe {
    class_name: String,
    method_name: String,
    descriptor: String,
    is_static: bool,
    handle: Option<ObjHandle>,
}

/// Live loaded-mod block-entity ticker over a [`ModClassLoader`] and
/// its [`McRuntime`].
pub struct ModBeTicker {
    loader: ModClassLoader,
    runtime: McRuntime,
    shim_probe: HostBoundaryProbe,
    tick_level: Option<ObjHandle>,
    loaded_jars: usize,
    loaded_class_names: BTreeSet<String>,
    jar_class_groups: Vec<Vec<String>>,
    targets: Vec<LoadedTickTarget>,
    active: HashMap<BlockPos, ActiveModBe>,
    total_ticks_executed: u64,
    total_succeeded: u64,
    total_failed: u64,
}

impl Default for ModBeTicker {
    fn default() -> Self {
        Self::new()
    }
}

impl ModBeTicker {
    /// Creates an empty ticker with the default JDK + Minecraft shim
    /// surface installed on its class loader.
    pub fn new() -> Self {
        let mut loader = ModClassLoader::new();
        let (_shim_count, shim_probe) = register_default_mod_shims_with_probe(&mut loader);
        // Native-first: every live method frame (static and instance)
        // attempts real Cranelift x86-64 machine code before the
        // bytecode interpreter.
        loader.set_native_executor(Box::new(CraneliftClassloaderExecutor::new()));
        Self {
            loader,
            runtime: McRuntime::new(),
            shim_probe,
            tick_level: None,
            loaded_jars: 0,
            loaded_class_names: BTreeSet::new(),
            jar_class_groups: Vec::new(),
            targets: Vec::new(),
            active: HashMap::new(),
            total_ticks_executed: 0,
            total_succeeded: 0,
            total_failed: 0,
        }
    }

    /// A game session has a built-in game container even before any
    /// external provider runs. A standalone bytecode loader does not.
    pub(crate) fn for_game(protocol: mchyper_proto::version_adapter::SupportedProtocol) -> Self {
        let mut ticker = Self::new();
        ticker.loader.install_mod_versions([("minecraft".into(), protocol.version_name().into())]);
        ticker
    }

    /// The ticker's single world-level handle, allocated lazily and
    /// reused for every bound receiver and `Level` tick argument so a
    /// block entity's `getLevel()` is identical to the level its tick
    /// receives.
    fn tick_level_handle(&mut self) -> ObjHandle {
        *self
            .tick_level
            .get_or_insert_with(|| self.runtime.heap.alloc_instance(CLASS_LEVEL, 0))
    }

    /// The ticker's world-level handle if allocated, without forcing
    /// allocation.
    pub fn peek_tick_level_handle(&self) -> Option<ObjHandle> {
        self.tick_level
    }

    fn bind_handle_level(&mut self, handle: ObjHandle) {
        let level = self.tick_level_handle();
        block_entity_level::bind_live(&self.loader, &self.shim_probe, &mut self.runtime, handle, Some(level));
    }

    fn detach_handle_level(&mut self, handle: ObjHandle) {
        block_entity_level::bind_live(&self.loader, &self.shim_probe, &mut self.runtime, handle, None);
    }

    /// Attaches a lazy multi-jar platform class index so unshimmed
    /// sibling mod and pure-Java library classes lift on demand.
    pub fn set_platform_index(&mut self, index: Arc<PlatformClassIndex>) -> Result<(), String> {
        self.loader.set_platform_index(index);
        self.shim_probe
            .bind_standard_streams(&mut self.loader, &mut self.runtime)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn bind_fabric_game_directory(&mut self, path: &Path) -> Result<(), String> {
        self.shim_probe
            .bind_fabric_profile(
                &mut self.loader,
                &mut self.runtime,
                path,
                mchyper_jvmrt::platform_loader::FabricSide::Server,
            )
            .map_err(|error| error.to_string())
    }

    /// Number of classes lazily lifted from the attached platform index.
    pub fn lazy_loaded_class_count(&self) -> usize {
        self.loader.lazy_loaded_class_count()
    }

    /// Server config file names captured from live mod
    /// `ModContainer.registerConfig` calls for the `SERVER` config type.
    pub fn registered_server_configs(&self) -> &[String] {
        &self.runtime.registered_server_configs
    }

    /// Number of deferred mod registry entries recorded at runtime.
    pub fn registered_mod_entries_count(&self) -> usize {
        self.runtime.registered_mod_entries.len()
    }

    /// Direct and deferred entries captured at runtime, grouped
    /// by canonical registry id (`"minecraft:item"`, `"minecraft:block"`,
    /// `"minecraft:block_entity_type"`, or `"minecraft:<kind>"` /
    /// `"<kind>"` as-is for other registries) with sorted, deduped
    /// canonical `<ns>:<path>` entry names. Registry-kind spellings
    /// `"item"` / `"items"` / `"minecraft:item"` (and the block /
    /// block-entity equivalents) are normalized structurally; entries
    /// with invalid namespaces or paths are filtered out. Only entries
    /// recorded by executed registration calls appear here.
    pub fn registered_mod_entries_by_registry(&self) -> BTreeMap<String, Vec<String>> {
        let mut grouped: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (registry, entry) in &self.runtime.registry_writes {
            if crate::pack_data_sync::is_valid_namespaced(entry) {
                grouped.entry(registry.clone()).or_default().insert(entry.clone());
            }
        }
        for (registry_kind, namespace, path) in &self.runtime.registered_mod_entries {
            let registry_kind = registry_kind.trim().to_ascii_lowercase();
            if registry_kind.is_empty() {
                continue;
            }
            let canonical_registry = canonical_registry_id(&registry_kind);
            let entry = format!("{namespace}:{path}");
            if !crate::pack_data_sync::is_valid_namespaced(&entry) {
                continue;
            }
            grouped
                .entry(canonical_registry)
                .or_default()
                .insert(entry);
        }
        grouped
            .into_iter()
            .map(|(registry, entries)| {
                (registry, entries.into_iter().collect::<Vec<String>>())
            })
            .collect()
    }

    /// Keep the diagnostic capture intact, but never send a failed supplier
    /// through the single-state fallback used for direct registrations.
    /// This matters even when every deferred layout failed.
    pub(crate) fn session_registry_entries(&self) -> BTreeMap<String, Vec<String>> {
        let mut entries = self.registered_mod_entries_by_registry();
        if let Some(blocks) = entries.get_mut("minecraft:block") {
            let unverified: BTreeSet<&str> = self
                .runtime
                .registered_block_suppliers
                .iter()
                .map(|(id, _)| id.as_str())
                .filter(|id| !self.runtime.registered_block_states.contains_key(*id))
                .collect();
            blocks.retain(|id| !unverified.contains(id.as_str()));
        }
        entries
    }

    /// Materialized `StateDefinition` layouts for registered modded blocks
    /// (`ns:path -> ModdedBlockStateLayout`), computed by executing each
    /// block supplier and its `createBlockStateDefinition` + `registerDefaultState`.
    pub fn registered_block_states(&self) -> &BTreeMap<String, ModdedBlockStateLayout> {
        &self.runtime.registered_block_states
    }

    /// Instantiates `@Mod` entrypoints first (matching real NeoForge JVM
    /// lazy `<clinit>` semantics so unreferenced/feature-flagged classes in
    /// mods whose `@Mod` constructors succeed are never speculatively
    /// initialized), falls back to deterministic sorted `<clinit>` sweeps
    /// only for jars without a clean `@Mod` init, and materializes exact
    /// `StateDefinition` layouts for every registered `minecraft:block`
    /// supplier. Failures are counted and skipped fail-closed.
    pub fn run_loaded_mod_initializers(&mut self) -> ModInitReceipt {
        let trace = std::env::var_os("MCHYPER_TRACE_BLOCK_STATES").is_some();
        let phase = std::time::Instant::now();
        let (succeeded_entrypoints, failed_entrypoints) =
            self.run_mod_entrypoint_constructors(trace);
        if !succeeded_entrypoints.is_empty() || !failed_entrypoints.is_empty() {
            eprintln!(
                "session phase: constructors {} clean, {} failed in {} ms",
                succeeded_entrypoints.len(),
                failed_entrypoints.len(),
                phase.elapsed().as_millis()
            );
        }
        let phase = std::time::Instant::now();
        let mut clinits_attempted = 0_usize;
        let mut clinits_succeeded = 0_usize;
        let groups: Vec<Vec<String>> = self.jar_class_groups.clone();
        for group in groups {
            let has_clean_mod_init = group
                .iter()
                .any(|c| succeeded_entrypoints.contains(c))
                && !group.iter().any(|c| failed_entrypoints.contains(c));
            if has_clean_mod_init {
                continue;
            }
            let mut sorted = group;
            sorted.sort();
            for class_name in sorted {
                clinits_attempted = clinits_attempted.saturating_add(1);
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    self.loader.ensure_clinit(&class_name, &mut self.runtime)
                }));
                if matches!(outcome, Ok(Ok(()))) {
                    clinits_succeeded = clinits_succeeded.saturating_add(1);
                } else if trace {
                    eprintln!("clinit failed {class_name}: {outcome:?}");
                }
            }
        }
        if clinits_attempted > 0 {
            eprintln!(
                "session phase: speculative class initializers {clinits_succeeded}/{clinits_attempted} in {} ms",
                phase.elapsed().as_millis()
            );
        }
        self.materialize_registered_block_states();
        ModInitReceipt {
            clinits_attempted,
            clinits_succeeded,
            registered_server_configs: self.runtime.registered_server_configs.clone(),
            registered_mod_entries: self.runtime.registered_mod_entries.len(),
            lazy_loaded_classes: self.loader.lazy_loaded_class_count(),
        }
    }

    /// Structurally instantiates every loaded `@Mod("...")` entrypoint class
    /// whose constructor injects any subset of NeoForge FML's standard
    /// `(Dist, IEventBus, ModContainer, FMLModContainer)` parameters, capturing blocks, items,
    /// block entities, and server configs registered during mod construction.
    /// Returns `(succeeded_classes, failed_classes)`. Purely structural;
    /// fail-closed per entrypoint.
    fn run_mod_entrypoint_constructors(
        &mut self,
        trace: bool,
    ) -> (BTreeSet<String>, BTreeSet<String>) {
        let entrypoints = self.loader.mod_entrypoints();
        self.run_constructors(entrypoints, trace, |_, _| {})
    }

    fn run_constructors(
        &mut self,
        entrypoints: Vec<(String, String, Vec<String>)>,
        trace: bool,
        mut observe: impl FnMut(&str, Result<(), String>),
    ) -> (BTreeSet<String>, BTreeSet<String>) {
        let mut succeeded = BTreeSet::new();
        let mut failed = BTreeSet::new();
        for (class_name, mod_id, inits) in entrypoints {
            let Some((descriptor, param_types)) = pick_mod_constructor(&inits) else {
                continue;
            };
            self.runtime.active_mod_id = Some(mod_id.clone());
            let event_bus = self.runtime.heap.alloc_instance(
                mchyper_jvmrt::classloader::SHIM_CLASS_EVENT_BUS,
                0,
            );
            let container = self.loader.mod_container_for(&mod_id, &mut self.runtime);
            let dist = self
                .loader
                .resolve_static_field_shim(
                    "net/neoforged/api/distmarker/Dist",
                    "DEDICATED_SERVER",
                    "Lnet/neoforged/api/distmarker/Dist;",
                    &mut self.runtime,
                )
                .unwrap_or_else(|| {
                    JValue::Ref(self.runtime.heap.alloc_instance(CLASS_OBJECT, 0))
                });
            let mut args = Vec::with_capacity(param_types.len());
            for param in &param_types {
                match param.as_str() {
                    "Lnet/neoforged/bus/api/IEventBus;" => args.push(JValue::Ref(event_bus)),
                    // FMLModContainer.constructMod exposes the same instance
                    // under its abstract and concrete constructor types.
                    "Lnet/neoforged/fml/ModContainer;"
                    | "Lnet/neoforged/fml/javafmlmod/FMLModContainer;" => args.push(JValue::Ref(container)),
                    "Lnet/neoforged/api/distmarker/Dist;" => args.push(dist),
                    _ => args.push(JValue::Null),
                }
            }
            let started = std::time::Instant::now();
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let instance = self.loader.new_instance(&class_name, &mut self.runtime)?;
                self.loader.invoke_constructor(
                    instance,
                    &class_name,
                    &descriptor,
                    &args,
                    &mut self.runtime,
                )
            }));
            self.runtime.active_mod_id = None;
            observe(
                &descriptor,
                match &outcome {
                    Ok(Ok(_)) => Ok(()),
                    Ok(Err(err)) => Err(err.to_string()),
                    Err(_) => Err("panic".into()),
                },
            );
            if matches!(outcome, Ok(Ok(()))) {
                succeeded.insert(class_name.clone());
            } else {
                failed.insert(class_name.clone());
            }
            if trace {
                eprintln!(
                    "mod_entrypoint @Mod(\"{mod_id}\") {class_name}.<init>{descriptor} {} ms -> {outcome:?}",
                    started.elapsed().as_millis()
                );
            }
        }
        (succeeded, failed)
    }

    /// Invokes each captured `DeferredRegister` block supplier and its
    /// `createBlockStateDefinition(StateDefinition$Builder)` method to
    /// compute exact Minecraft `StateDefinition` state counts and default
    /// state offsets. Purely structural; fail-closed per block.
    pub fn materialize_registered_block_states(&mut self) {
        self.materialize_block_states_sample(usize::MAX);
    }

    /// Materializes the first `limit` registered suppliers and returns
    /// the wall time of each, so a slow pass can be sampled in seconds.
    pub(crate) fn materialize_block_states_sample(&mut self, limit: usize) -> Vec<(String, u128)> {
        let trace = std::env::var_os("MCHYPER_TRACE_BLOCK_STATES").is_some();
        let suppliers: Vec<_> = self.runtime.registered_block_suppliers.iter().take(limit).cloned().collect();
        let mut timings = Vec::with_capacity(suppliers.len());
        if trace {
            eprintln!(
                "materialize_registered_block_states: suppliers={}",
                suppliers.len()
            );
        }
        // The body has many early `continue`s: time each supplier from its
        // start to the next one's start.
        let mut current: Option<(String, Instant)> = None;
        for (block_id, supplier_val) in suppliers {
            if let Some((id, started)) = current.take() {
                timings.push((id, started.elapsed().as_millis()));
            }
            current = Some((block_id.clone(), Instant::now()));
            // A previous successful definition cannot certify a later failure.
            self.runtime.registered_block_states.remove(&block_id);
            let Some(supplier_handle) = supplier_val.as_ref() else {
                continue;
            };
            let block_handle = {
                let loader = &mut self.loader;
                let runtime = &mut self.runtime;
                let res = catch_unwind(AssertUnwindSafe(|| {
                    loader.invoke_virtual(
                        supplier_handle,
                        "get",
                        "()Ljava/lang/Object;",
                        &[],
                        runtime,
                    )
                }));
                match res {
                    Ok(Ok(Some(JValue::Ref(h)))) => h,
                    other => {
                        if trace {
                            eprintln!("materialize {block_id}: supplier.get() -> {other:?}");
                        }
                        continue;
                    }
                }
            };
            if let Some(builder) = self.runtime.block_state_builders.get(&block_handle.0)
                && let Some(properties) = self.runtime.state_def_builders.get(builder)
            {
                let defaults = self.runtime.block_default_props.get(&block_handle.0).cloned().unwrap_or_default();
                let layout = ModdedBlockStateLayout::from_properties(properties, &defaults);
                self.runtime.registered_block_states.insert(block_id, layout);
                continue;
            }
            let builder = self
                .loader
                .new_instance(
                    "net/minecraft/world/level/block/state/StateDefinition$Builder",
                    &mut self.runtime,
                )
                .unwrap_or_else(|_| self.runtime.heap.alloc_instance(CLASS_OBJECT, 0));
            let cbsd = {
                let loader = &mut self.loader;
                let runtime = &mut self.runtime;
                catch_unwind(AssertUnwindSafe(|| {
                    loader.invoke_virtual(
                        block_handle,
                        "createBlockStateDefinition",
                        "(Lnet/minecraft/world/level/block/state/StateDefinition$Builder;)V",
                        &[JValue::Ref(builder)],
                        runtime,
                    )
                }))
            };
            if trace {
                eprintln!("materialize {block_id}: createBlockStateDefinition -> {cbsd:?}");
            }
            // Adding a property mutates the builder before the callback
            // returns. A failed callback leaves a partial layout behind.
            if !matches!(cbsd, Ok(Ok(None))) {
                continue;
            }
            let props = self
                .runtime
                .state_def_builders
                .get(&builder.0)
                .cloned()
                .unwrap_or_default();
            let defaults = self
                .runtime
                .block_default_props
                .get(&block_handle.0)
                .cloned()
                .unwrap_or_default();
            let layout = ModdedBlockStateLayout::from_properties(&props, &defaults);
            self.runtime.registered_block_states.insert(block_id, layout);
        }
        if let Some((id, started)) = current {
            timings.push((id, started.elapsed().as_millis()));
        }
        timings
    }

    /// Loads a mod `.jar` from disk bytes.
    pub fn load_mod_jar_path(&mut self, path: &Path) -> Result<ModBeJarLoadReceipt, String> {
        let bytes = std::fs::read(path)
            .map_err(|err| format!("read mod jar {}: {err}", path.display()))?;
        self.load_mod_jar_bytes(&bytes)
    }

    /// Extracts `.class` entries from a mod `.jar`, defines them in the
    /// class loader, and structurally discovers tick method targets.
    pub fn load_mod_jar_bytes(
        &mut self,
        jar_bytes: &[u8],
    ) -> Result<ModBeJarLoadReceipt, String> {
        let entries = extract_jar_classes(jar_bytes)
            .map_err(|err| format!("extract jar classes: {err}"))?;
        self.loader.install_mod_versions(mchyper_mmt::dep_graph::fml_versions(jar_bytes));
        let jar_classes = entries.len();
        self.loaded_jars = self.loaded_jars.saturating_add(1);
        let mut loaded_classes = 0_usize;
        let mut skipped_classes = 0_usize;
        let mut newly_loaded: Vec<String> = Vec::new();
        for (_entry_name, bytes) in entries {
            match self.loader.define_class_bytes(&bytes) {
                Ok(name) => {
                    loaded_classes += 1;
                    if self.loaded_class_names.insert(name.clone()) {
                        newly_loaded.push(name);
                    }
                }
                Err(_) => skipped_classes += 1,
            }
        }
        let discovered_targets = self.discover_targets(&newly_loaded);
        self.jar_class_groups.push(newly_loaded);
        Ok(ModBeJarLoadReceipt {
            jar_classes,
            loaded_classes,
            skipped_classes,
            discovered_targets,
        })
    }

    fn discover_targets(&mut self, class_names: &[String]) -> Vec<LoadedTickTarget> {
        let mut newly_discovered = Vec::new();
        for class_name in class_names {
            let Some(class) = self.loader.loaded_class(class_name) else {
                continue;
            };
            let candidates: Vec<LoadedTickTarget> = class
                .methods
                .iter()
                .filter(|method| {
                    is_tick_method_name(&method.name)
                        && is_tick_descriptor(&method.descriptor)
                        && !method.code.is_empty()
                })
                .map(|method| LoadedTickTarget {
                    class_name: class_name.clone(),
                    method_name: method.name.clone(),
                    descriptor: method.descriptor.clone(),
                    is_static: method.is_static,
                })
                .collect();
            for target in candidates {
                let duplicate = self.targets.iter().any(|seen| {
                    seen.class_name == target.class_name
                        && seen.method_name == target.method_name
                        && seen.descriptor == target.descriptor
                });
                if !duplicate {
                    self.targets.push(target.clone());
                    newly_discovered.push(target);
                }
            }
        }
        newly_discovered
    }

    /// Structurally discovered tick targets across all loaded jars.
    pub fn discovered_targets(&self) -> &[LoadedTickTarget] {
        &self.targets
    }

    /// Whether no active mod block-entity targets are registered.
    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    /// Registers one live loaded-mod block-entity target at `pos`.
    ///
    /// Instance methods allocate a real heap object (and run a `()V`
    /// constructor when present); static methods bind directly. Returns
    /// the active-instance count after registration.
    pub fn register_live_instance(
        &mut self,
        pos: BlockPos,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
    ) -> Result<usize, String> {
        let class_name = class_name.replace('.', "/");
        if self.loader.loaded_class(&class_name).is_none() {
            return Err(format!("mod class {class_name} is not loaded"));
        }
        let Some(is_static) =
            find_method_staticness(&self.loader, &class_name, method_name, descriptor)
        else {
            return Err(format!(
                "mod method {class_name}.{method_name}{descriptor} was not found"
            ));
        };
        let handle = if is_static {
            // For static 1.21.1 block-entity tickers such as
            // `tick(Level, BlockPos, BlockState, SomeBlockEntity)`,
            // pre-allocate a persistent instance of the loaded BE class
            // so ticks mutate real per-position state instead of null.
            static_block_entity_param_class(descriptor)
                .filter(|ty| self.loader.loaded_class(ty).is_some())
                .and_then(|ty| {
                    let h = self.loader.new_instance(ty, &mut self.runtime).ok()?;
                    if has_default_constructor(&self.loader, ty) {
                        let _ = self.loader.invoke_virtual(
                            h,
                            "<init>",
                            "()V",
                            &[],
                            &mut self.runtime,
                        );
                    }
                    Some(h)
                })
        } else {
            let handle = self
                .loader
                .new_instance(&class_name, &mut self.runtime)
                .map_err(|err| {
                    format!("allocate instance {class_name}: {err}")
                })?;
            if has_default_constructor(&self.loader, &class_name) {
                self.loader
                    .invoke_virtual(handle, "<init>", "()V", &[], &mut self.runtime)
                    .map_err(|err| {
                        format!("construct instance {class_name}: {err}")
                    })?;
            }
            Some(handle)
        };
        // Attach the receiver to this ticker's level after construction:
        // named-jar `BlockEntity.level` starts null and real tickers
        // guard on `hasLevel()`, so an unbound receiver would tick as a
        // silent no-op. Static tickers bind their block-entity parameter
        // instance the same way.
        if let Some(handle) = handle {
            self.bind_handle_level(handle);
        }
        self.remove_live_instance(pos);
        self.active.insert(
            pos,
            ActiveModBe {
                class_name,
                method_name: method_name.to_owned(),
                descriptor: descriptor.to_owned(),
                is_static,
                handle,
            },
        );
        Ok(self.active.len())
    }

    /// Removes any active mod block-entity instance registered at `pos`,
    /// detaching its level first so the receiver returns to detached
    /// (`hasLevel() == false`) semantics.
    pub fn remove_live_instance(&mut self, pos: BlockPos) -> bool {
        let removed = self.active.remove(&pos);
        if let Some(handle) = removed.as_ref().and_then(|entry| entry.handle) {
            self.detach_handle_level(handle);
        }
        removed.is_some()
    }

    /// Whether the active receiver at `pos` currently has a bound level.
    pub fn active_has_level(&self, pos: BlockPos) -> Option<bool> {
        let handle = self.active.get(&pos)?.handle?;
        Some(block_entity_level::block_entity_has_level(
            &self.loader,
            &self.shim_probe,
            &self.runtime,
            handle,
        ))
    }

    /// Re-attaches the active receiver at `pos` to this ticker's level
    /// (the same binding registration performs). Returns the level handle.
    pub fn bind_active_level(&mut self, pos: BlockPos) -> Result<ObjHandle, String> {
        let handle = self
            .active
            .get(&pos)
            .and_then(|entry| entry.handle)
            .ok_or_else(|| format!("no active block-entity instance handle at {pos:?}"))?;
        self.bind_handle_level(handle);
        Ok(self.tick_level_handle())
    }

    /// Detaches the active receiver at `pos` from its level without
    /// unregistering it: subsequent ticks observe `hasLevel() == false`.
    pub fn detach_active_level(&mut self, pos: BlockPos) -> bool {
        let Some(handle) = self.active.get(&pos).and_then(|entry| entry.handle) else {
            return false;
        };
        self.detach_handle_level(handle);
        true
    }

    /// Structurally matches a placed modded block id (`ns:path`) to a
    /// discovered tick target from the loaded jars and attaches a live
    /// ticking instance at `pos`. Purely structural: compares only the
    /// resource namespace against JVM package segments and the normalized
    /// block path against the simple class name, with zero hardcoded mod
    /// names. Returns the attached JVM class name when matched.
    pub fn attach_matching_target_for_block(
        &mut self,
        pos: BlockPos,
        block_id: &str,
    ) -> Option<String> {
        let (namespace, path) = block_id.split_once(':')?;
        if namespace.is_empty() || namespace == "minecraft" || path.is_empty() {
            return None;
        }
        let ns_lower = namespace.to_ascii_lowercase();
        let path_norm: String = path
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .map(|ch| ch.to_ascii_lowercase())
            .collect();
        if path_norm.is_empty() {
            return None;
        }
        let mut best: Option<(u8, LoadedTickTarget)> = None;
        for target in &self.targets {
            let lower_class = target.class_name.to_ascii_lowercase();
            let segments: Vec<&str> = lower_class.split('/').collect();
            let pkg_matches = segments
                .iter()
                .take(segments.len().saturating_sub(1))
                .any(|seg| *seg == ns_lower);
            if !pkg_matches {
                continue;
            }
            let simple_norm: String = segments
                .last()
                .copied()
                .unwrap_or("")
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric())
                .collect();
            let score = if simple_norm == path_norm {
                3
            } else if simple_norm.contains(&path_norm) || path_norm.contains(&simple_norm) {
                2
            } else {
                1
            };
            if best.as_ref().is_none_or(|(best_score, _)| score > *best_score) {
                best = Some((score, target.clone()));
            }
        }
        let (_, chosen) = best?;
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            self.register_live_instance(
                pos,
                &chosen.class_name,
                &chosen.method_name,
                &chosen.descriptor,
            )
        }));
        matches!(outcome, Ok(Ok(_))).then_some(chosen.class_name)
    }

    /// Registers up to `max_targets` structurally discovered tick targets at
    /// distinct `BlockPos` coordinates starting at the origin, failing closed
    /// per target when its instance cannot be allocated or constructed against
    /// the current shim surface. Returns the number of targets newly registered.
    pub fn register_discovered_targets_at_origin(&mut self, max_targets: usize) -> usize {
        if max_targets == 0 {
            return 0;
        }
        let targets = self.targets.clone();
        let mut registered = 0_usize;
        for target in targets {
            if registered >= max_targets {
                break;
            }
            let already_active = self.active.values().any(|active| {
                active.class_name == target.class_name
                    && active.method_name == target.method_name
                    && active.descriptor == target.descriptor
            });
            if already_active {
                continue;
            }
            let Some(pos) = self.next_free_origin_pos() else {
                break;
            };
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                self.register_live_instance(
                    pos,
                    &target.class_name,
                    &target.method_name,
                    &target.descriptor,
                )
            }));
            if matches!(outcome, Ok(Ok(_))) {
                registered += 1;
            }
        }
        registered
    }

    fn next_free_origin_pos(&self) -> Option<BlockPos> {
        let mut x = 0_i32;
        loop {
            let pos = BlockPos::new(x, 64, 0);
            if !self.active.contains_key(&pos) {
                return Some(pos);
            }
            x = x.checked_add(1)?;
        }
    }

    /// Executes every registered active mod block-entity tick target
    /// against the live runtime. Failures are counted per target and
    /// never abort the rest of the tick or panic the caller.
    pub fn tick_all(&mut self, world_tick: u64) -> ModBeTickSummary {
        self.runtime.world.set_tick(world_tick);
        let started = Instant::now();
        let targets: Vec<(BlockPos, ActiveModBe)> = self
            .active
            .iter()
            .map(|(pos, target)| (*pos, target.clone()))
            .collect();
        let mut summary = ModBeTickSummary::default();
        for (pos, target) in targets {
            summary.invocations = summary.invocations.saturating_add(1);
            let args = match self.build_tick_args(
                &target.descriptor,
                pos,
                world_tick,
                if target.is_static { target.handle } else { None },
            ) {
                Ok(args) => args,
                Err(err) => {
                    let message = format!(
                        "{}.{}{} at {:?}: {err}",
                        target.class_name, target.method_name, target.descriptor, pos
                    );
                    summary.failed = summary.failed.saturating_add(1);
                    summary.last_failure = Some(message);
                    continue;
                }
            };
            let outcome: Result<Option<JValue>, String> = {
                let loader = &mut self.loader;
                let runtime = &mut self.runtime;
                catch_unwind(AssertUnwindSafe(|| {
                    let result = if target.is_static {
                        loader.invoke_static(
                            &target.class_name,
                            &target.method_name,
                            &target.descriptor,
                            &args,
                            runtime,
                        )
                    } else {
                        let Some(handle) = target.handle else {
                            return Err("instance target has no heap handle".to_owned());
                        };
                        loader.invoke_virtual(
                            handle,
                            &target.method_name,
                            &target.descriptor,
                            &args,
                            runtime,
                        )
                    };
                    result.map_err(|err| err.to_string())
                }))
                .unwrap_or_else(|_| Err("mod tick panicked".to_owned()))
            };
            match outcome {
                Ok(_) => summary.succeeded = summary.succeeded.saturating_add(1),
                Err(err) => {
                    let message = format!(
                        "{}.{}{} at {:?}: {err}",
                        target.class_name, target.method_name, target.descriptor, pos
                    );
                    summary.failed = summary.failed.saturating_add(1);
                    summary.last_failure = Some(message);
                }
            }
        }
        summary.elapsed_us =
            u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.total_ticks_executed = self.total_ticks_executed.saturating_add(1);
        self.total_succeeded = self.total_succeeded.saturating_add(summary.succeeded);
        self.total_failed = self.total_failed.saturating_add(summary.failed);
        summary
    }

    fn build_tick_args(
        &mut self,
        descriptor: &str,
        pos: BlockPos,
        world_tick: u64,
        static_be_handle: Option<ObjHandle>,
    ) -> Result<Vec<JValue>, String> {
        let Some((params, _ret)) = descriptor.split_once(')') else {
            return Err(format!("bad method descriptor {descriptor}"));
        };
        let Some(params) = params.strip_prefix('(') else {
            return Err(format!("bad method descriptor {descriptor}"));
        };
        let bytes = params.as_bytes();
        let mut args = Vec::new();
        let mut level_handle: Option<ObjHandle> = None;
        let mut pos_handle: Option<ObjHandle> = None;
        let mut index = 0_usize;
        while index < bytes.len() {
            match bytes[index] {
                b'I' | b'Z' | b'B' | b'C' | b'S' => {
                    args.push(JValue::I32(
                        i32::try_from(world_tick).unwrap_or(i32::MAX),
                    ));
                    index += 1;
                }
                b'J' => {
                    args.push(JValue::I64(
                        i64::try_from(world_tick).unwrap_or(i64::MAX),
                    ));
                    index += 1;
                }
                b'F' | b'D' => {
                    args.push(JValue::F64(world_tick as f64));
                    index += 1;
                }
                b'L' => {
                    let Some(rel_end) = params[index..].find(';') else {
                        return Err(format!("bad descriptor {descriptor}"));
                    };
                    let end = index + rel_end;
                    let ty = &params[index + 1..end];
                    if ty == "net/minecraft/core/BlockPos" {
                        let handle = self
                            .runtime
                            .heap
                            .alloc_instance(ClassId::BLOCK_POS, 3);
                        let fields = [
                            JValue::I32(pos.x),
                            JValue::I32(pos.y),
                            JValue::I32(pos.z),
                        ];
                        for (slot, value) in fields.iter().enumerate() {
                            self.runtime
                                .heap
                                .set_field(handle, slot, *value)
                                .map_err(|err| {
                                    format!("allocate BlockPos argument: {err:?}")
                                })?;
                        }
                        pos_handle = Some(handle);
                        args.push(JValue::Ref(handle));
                    } else if ty == "net/minecraft/world/level/Level"
                        || ty == "net/minecraft/server/level/ServerLevel"
                    {
                        let handle = self.tick_level_handle();
                        level_handle = Some(handle);
                        args.push(JValue::Ref(handle));
                    } else if ty == "net/minecraft/world/level/block/state/BlockState" {
                        let state_val = match (level_handle, pos_handle) {
                            (Some(lvl), Some(p)) => self
                                .loader
                                .invoke_virtual(
                                    lvl,
                                    "getBlockState",
                                    "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;",
                                    &[JValue::Ref(p)],
                                    &mut self.runtime,
                                )
                                .ok()
                                .flatten()
                                .unwrap_or_else(|| {
                                    JValue::Ref(self.runtime.heap.alloc_instance(CLASS_OBJECT, 0))
                                }),
                            _ => JValue::Ref(self.runtime.heap.alloc_instance(CLASS_OBJECT, 0)),
                        };
                        args.push(state_val);
                    } else if let Some(be_handle) = static_be_handle {
                        args.push(JValue::Ref(be_handle));
                    } else {
                        args.push(JValue::Null);
                    }
                    index = end + 1;
                }
                b'[' => {
                    while index < bytes.len() && bytes[index] == b'[' {
                        index += 1;
                    }
                    if index < bytes.len() && bytes[index] == b'L' {
                        let Some(rel_end) = params[index..].find(';') else {
                            return Err(format!("bad descriptor {descriptor}"));
                        };
                        index += rel_end + 1;
                    } else if index < bytes.len() {
                        index += 1;
                    }
                    args.push(JValue::Null);
                }
                other => {
                    return Err(format!(
                        "unsupported descriptor parameter byte {} in {descriptor}",
                        other as char
                    ));
                }
            }
        }
        Ok(args)
    }

    /// Live runtime state after the latest tick.
    pub fn read_runtime_state(&self) -> &McRuntime {
        &self.runtime
    }

    /// `(compiled, native_hits, fallback_misses)` from the attached
    /// Cranelift native-first executor.
    pub fn native_exec_stats(&self) -> (u64, u64, u64) {
        self.loader.native_exec_stats()
    }

    /// One-line `/mods`-style summary including native execution
    /// counters (`native_compiled=<c> native_hits=<h>`).
    pub fn summary(&self) -> String {
        let stats = self.stats();
        let (compiled, native_hits, _misses) = self.native_exec_stats();
        format!(
            "[MC Hyper] /mods: jars={} classes={} targets={} active={} ticks={} ok={} fail={} lazy_classes={} entries={} configs={} native_compiled={} native_hits={}",
            stats.loaded_jars,
            stats.loaded_classes,
            stats.discovered_tick_targets,
            stats.active_instances,
            stats.total_ticks_executed,
            stats.total_succeeded,
            stats.total_failed,
            self.lazy_loaded_class_count(),
            self.registered_mod_entries_count(),
            self.runtime.registered_server_configs.len(),
            compiled,
            native_hits,
        )
    }

    /// Cumulative ticker statistics.
    pub fn stats(&self) -> ModBeStats {
        ModBeStats {
            loaded_jars: self.loaded_jars,
            loaded_classes: self.loaded_class_names.len(),
            discovered_tick_targets: self.targets.len(),
            active_instances: self.active.len(),
            total_ticks_executed: self.total_ticks_executed,
            total_succeeded: self.total_succeeded,
            total_failed: self.total_failed,
        }
    }

    /// The live heap handle for the active block-entity at `pos`.
    pub fn active_handle(&self, pos: BlockPos) -> Option<ObjHandle> {
        self.active.get(&pos).and_then(|entry| entry.handle)
    }

    /// Reads a named instance field from the active block-entity at
    /// `pos` (direct heap read).
    pub fn active_field_value(&self, pos: BlockPos, field_name: &str) -> Option<JValue> {
        let entry = self.active.get(&pos)?;
        let handle = entry.handle?;
        let class = self.loader.loaded_class(&entry.class_name)?;
        let slot = *class.instance_field_slots.get(field_name)?;
        self.runtime.heap.get_field(handle, slot).ok()
    }

    /// Reads an `i32` instance field from the active block-entity at `pos`.
    pub fn active_instance_field_i32(
        &self,
        pos: BlockPos,
        field_name: &str,
    ) -> Option<i32> {
        self.active_field_value(pos, field_name).and_then(JValue::as_i32)
    }
}

trait EnsureClinitExt {
    fn ensure_clinit(
        &mut self,
        class_name: &str,
        runtime: &mut McRuntime,
    ) -> Result<(), String>;
}

impl EnsureClinitExt for ModClassLoader {
    fn ensure_clinit(
        &mut self,
        class_name: &str,
        runtime: &mut McRuntime,
    ) -> Result<(), String> {
        self.ensure_initialized(class_name, runtime)
            .map_err(|err| err.to_string())
    }
}

/// Normalizes a recorded registry-kind string structurally to its
/// canonical registry id.
fn canonical_registry_id(kind: &str) -> String {
    match kind {
        "item" | "items" | "minecraft:item" => "minecraft:item".to_owned(),
        "block" | "blocks" | "minecraft:block" => "minecraft:block".to_owned(),
        "block_entity_type" | "minecraft:block_entity_type" => {
            "minecraft:block_entity_type".to_owned()
        }
        other if other.contains(':') => other.to_owned(),
        other => format!("minecraft:{other}"),
    }
}

fn is_tick_method_name(name: &str) -> bool {
    matches!(name, "tick" | "serverTick" | "tickServer")
}

fn is_tick_descriptor(descriptor: &str) -> bool {
    let Some((params, ret)) = descriptor.split_once(')') else {
        return false;
    };
    let Some(params) = params.strip_prefix('(') else {
        return false;
    };
    if ret != "V" && ret != "I" {
        return false;
    }
    if params.is_empty() {
        return true;
    }
    if params == "I" {
        return true;
    }
    params.starts_with(
        "Lnet/minecraft/world/level/Level;Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;",
    )
}

fn find_method_staticness(
    loader: &ModClassLoader,
    class_name: &str,
    method_name: &str,
    descriptor: &str,
) -> Option<bool> {
    let mut visited = BTreeSet::new();
    let mut current = Some(class_name.to_owned());
    while let Some(name) = current {
        if !visited.insert(name.clone()) {
            return None;
        }
        let class = loader.loaded_class(&name)?;
        if let Some(method) = class
            .methods
            .iter()
            .find(|method| method.name == method_name && method.descriptor == descriptor)
        {
            return Some(method.is_static);
        }
        current = class.super_name.clone();
    }
    None
}

fn has_default_constructor(loader: &ModClassLoader, class_name: &str) -> bool {
    let mut visited = BTreeSet::new();
    let mut current = Some(class_name.to_owned());
    while let Some(name) = current {
        if !visited.insert(name.clone()) {
            return false;
        }
        let Some(class) = loader.loaded_class(&name) else {
            return false;
        };
        if class.methods.iter().any(|method| {
            method.name == "<init>" && method.descriptor == "()V" && !method.is_static
        }) {
            return true;
        }
        current = class.super_name.clone();
    }
    false
}

/// Extracts the 4th object parameter class name from a 1.21.1 static
/// block-entity ticker descriptor `(Level, BlockPos, BlockState, T)V`
/// (or any trailing non-Level/BlockPos/BlockState object parameter).
fn static_block_entity_param_class(descriptor: &str) -> Option<&str> {
    let params = descriptor.strip_prefix('(')?.split_once(')')?.0;
    let bytes = params.as_bytes();
    let mut index = 0_usize;
    let mut last_custom: Option<&str> = None;
    while index < bytes.len() {
        match bytes[index] {
            b'L' => {
                let rel_end = params[index..].find(';')?;
                let end = index + rel_end;
                let ty = &params[index + 1..end];
                if !matches!(
                    ty,
                    "net/minecraft/core/BlockPos"
                        | "net/minecraft/world/level/Level"
                        | "net/minecraft/server/level/ServerLevel"
                        | "net/minecraft/world/level/block/state/BlockState"
                ) {
                    last_custom = Some(ty);
                }
                index = end + 1;
            }
            b'[' => {
                while index < bytes.len() && bytes[index] == b'[' {
                    index += 1;
                }
                if index < bytes.len() && bytes[index] == b'L' {
                    let rel_end = params[index..].find(';')?;
                    index += rel_end + 1;
                } else {
                    index += 1;
                }
            }
            _ => index += 1,
        }
    }
    last_custom
}

fn pick_mod_constructor(inits: &[String]) -> Option<(String, Vec<String>)> {
    let mut best: Option<(String, Vec<String>)> = None;
    for desc in inits {
        let Some(params_raw) = desc.strip_prefix('(').and_then(|s| s.strip_suffix(")V")) else {
            continue;
        };
        let bytes = params_raw.as_bytes();
        let mut idx = 0_usize;
        let mut params = Vec::new();
        let mut valid = true;
        while idx < bytes.len() {
            if bytes[idx] != b'L' {
                valid = false;
                break;
            }
            let Some(rel_end) = params_raw[idx..].find(';') else {
                valid = false;
                break;
            };
            let end = idx + rel_end + 1;
            let ty = &params_raw[idx..end];
            if !matches!(
                ty,
                "Lnet/neoforged/bus/api/IEventBus;"
                    | "Lnet/neoforged/fml/ModContainer;"
                    | "Lnet/neoforged/fml/javafmlmod/FMLModContainer;"
                    | "Lnet/neoforged/api/distmarker/Dist;"
            ) || params.iter().any(|seen| seen == ty) {
                valid = false;
                break;
            }
            params.push(ty.to_owned());
            idx = end;
        }
        if valid
            && best
                .as_ref()
                .is_none_or(|(_, prev)| params.len() > prev.len())
        {
            best = Some((desc.clone(), params));
        }
    }
    best
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn inject_concrete_container_without_accepting_duplicate_types_or_legacy_context() {
        let concrete = "Lnet/neoforged/fml/javafmlmod/FMLModContainer;";
        for other in ["Lnet/neoforged/api/distmarker/Dist;", "Lnet/neoforged/bus/api/IEventBus;"] {
            let signature = format!("({concrete}{other})V");
            let (_, params) = pick_mod_constructor(&[signature]).unwrap();
            assert_eq!(params, [concrete, other]);
        }
        assert!(pick_mod_constructor(&[format!("({concrete}{concrete})V")]).is_none());
        assert!(pick_mod_constructor(&["(Lnet/minecraftforge/fml/javafmlmod/FMLJavaModLoadingContext;)V".into()]).is_none());
    }
    use crate::pack_data_sync::{
        BlockStateProtocolTable, build_frozen_registry_payloads_with_layouts,
    };
    use mchyper_jvmrt::classloader::{SHIM_CLASS_BLOCK, SHIM_CLASS_DEFERRED_HOLDER};

    #[test]
    fn failed_definition_preserves_writes_but_never_publishes_partial_or_stale_states() {
        let mut ticker = ModBeTicker::new();
        let id = "probe:gate";
        let supplier = ticker
            .runtime
            .heap
            .alloc_instance(SHIM_CLASS_DEFERRED_HOLDER, 0);
        ticker
            .runtime
            .registered_block_suppliers
            .push((id.into(), JValue::Ref(supplier)));
        ticker.runtime.record_mod_entry("block".into(), "probe".into(), "gate".into());
        ticker
            .runtime
            .registry_writes
            .push(("minecraft:block".into(), "probe:direct".into()));
        ticker.loader.register_context_shim(
            "net/neoforged/neoforge/registries/DeferredHolder",
            "get",
            "()Ljava/lang/Object;",
            Arc::new(|_, rt, _| Ok(Some(JValue::Ref(rt.heap.alloc_instance(SHIM_CLASS_BLOCK, 0))))),
        );
        let namespaces = BTreeSet::from(["probe".to_owned()]);
        for fail in [false, true] {
            ticker.loader.register_context_shim(
                "net/minecraft/world/level/block/Block",
                "createBlockStateDefinition",
                "(Lnet/minecraft/world/level/block/state/StateDefinition$Builder;)V",
                Arc::new(move |_, rt, args| {
                    let builder = args[1].as_ref().unwrap();
                    rt.state_def_builders
                        .entry(builder.0)
                        .or_default()
                        .insert("open".into(), vec!["true".into(), "false".into()]);
                    if fail {
                        return Err("failure after property write".to_owned().into());
                    }
                    Ok(None)
                }),
            );
            ticker.materialize_registered_block_states();
            let captures = ticker.registered_mod_entries_by_registry();
            assert_eq!(captures["minecraft:block"], ["probe:direct", id]);
            let entries = ticker.session_registry_entries();
            let layouts = ticker.registered_block_states();
            let table = BlockStateProtocolTable::for_materialized(&entries, &namespaces, layouts);
            let payloads = build_frozen_registry_payloads_with_layouts(&entries, &namespaces, layouts);
            let blocks = payloads
                .iter()
                .find(|p| p.registry_name == "minecraft:block")
                .unwrap();
            assert_eq!(blocks.ids.iter().any(|(_, name)| name == id), !fail);
            if fail {
                assert!(blocks.ids.iter().any(|(_, name)| name == "probe:direct"));
                assert_eq!(ticker.runtime.state_def_builders.len(), 2);
                assert!(!layouts.contains_key(id));
                assert_eq!(entries["minecraft:block"], ["probe:direct"]);
                assert_eq!(table.lookup_modded_range(id), None);
                assert_eq!(table.lookup_modded_range("probe:direct").unwrap().1, 1);
            } else {
                assert_eq!(table.lookup_modded_range(id).unwrap().1, 2);
            }
        }
    }
}
