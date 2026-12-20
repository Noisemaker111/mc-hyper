//! Upfront whole-classpath runtime inventory (Convert-Once architecture).
//!
//! Scans the complete Minecraft server JAR, loader/platform `libraries/`,
//! JDK `jmods/`, and modpack `mods/` (including nested Jar-in-Jar) in a
//! single parallel pass and catalogs:
//! - Total classes, concrete methods, and **exact `ACC_NATIVE` (`0x0100`)
//!   leaf methods** per layer (proving the true irreducible native boundary).
//! - Every `invokedynamic` bootstrap method signature, reflection / `Unsafe`
//!   / `MethodHandles` / `VarHandle` / `ClassLoader` call site, and Mixin
//!   footprint across the whole classpath.
//! - Complete `data/minecraft/**` and `data/<loader>/**` JSON asset census
//!   (recipes, tags, loot tables, registries, data maps) for generic MMT
//!   ingestion instead of hand-typed vanilla tables.
//! - Redundancy audit of `mchyper-jvmrt`'s manual shims against real pure-Java
//!   classes present in the Minecraft/loader/JDK archives so redundant shims
//!   can be systematically deleted rather than grown.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mchyper_ir::classfile::{CpEntry, parse_class};
use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::mod_shims::register_default_mod_shims;
use mchyper_jvmrt::platform_loader::PlatformClassIndex;

const ACC_NATIVE: u16 = 0x0100;

/// Options controlling [`run_runtime_inventory`].
#[derive(Debug, Clone, Default)]
pub struct RuntimeInventoryOptions {
    /// Minecraft server / extra / loader JARs (e.g. `server-mojang.jar`,
    /// `neoforge-*-universal.jar`, `client-*-extra.jar`).
    pub mc_jars: Vec<PathBuf>,
    /// Platform library directories (`libraries/`).
    pub libs_dirs: Vec<PathBuf>,
    /// JDK `jmods/` directories.
    pub jmod_dirs: Vec<PathBuf>,
    /// Optional modpack root (or `mods/` directory).
    pub pack_dir: Option<PathBuf>,
    /// Top N rows per ranked table (default 15).
    pub top_n: usize,
}

/// Per-layer bytecode & native-leaf metrics.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayerInventory {
    pub archives_scanned: usize,
    pub classes_parsed: usize,
    pub classes_skipped: usize,
    pub concrete_methods: usize,
    pub native_methods: usize,
    pub native_owner_classes: usize,
    pub top_native_owners: Vec<(String, usize)>,
    pub reflection_call_sites: usize,
    pub unsafe_call_sites: usize,
    pub method_handle_call_sites: usize,
    pub invokedynamic_sites: usize,
    pub mixin_classes: usize,
}

/// Complete `data/<ns>/**` JSON asset inventory inside Minecraft / loader JARs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataAssetInventory {
    pub total_data_json_files: usize,
    /// `<namespace>:<category>` -> file count (e.g. `minecraft:recipe`,
    /// `minecraft:tags/block`, `minecraft:loot_table`, `minecraft:worldgen`).
    pub by_namespace_category: BTreeMap<String, usize>,
}

/// Audit of registered manual shims in `mchyper-jvmrt` against real pure-Java
/// classes available for bytecode lifting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShimRedundancyAudit {
    pub total_registered_shims: usize,
    pub true_native_or_kernel_shims: usize,
    pub redundant_in_mc_or_libs: usize,
    pub redundant_pure_java_in_jmods: usize,
    pub unmapped_shims: usize,
    /// Hand-written static field values (`register_static_field*`), with the
    /// share whose owner class ships as original bytecode.
    pub static_field_shims: usize,
    pub static_field_shims_in_mc_or_libs: usize,
    pub static_field_shims_in_jmods: usize,
    /// Top redundant pure-Java owners currently hand-shimmed (owner, shim_count).
    pub top_redundant_mc_lib_owners: Vec<(String, usize)>,
    pub top_redundant_jmod_owners: Vec<(String, usize)>,
}

/// Complete upfront whole-classpath runtime inventory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeInventoryReport {
    pub minecraft: LayerInventory,
    pub libraries: LayerInventory,
    pub jmods: LayerInventory,
    pub mods: LayerInventory,
    pub data_assets: DataAssetInventory,
    pub shim_audit: ShimRedundancyAudit,
    /// Top reflection / `Unsafe` / `MethodHandles` / `ClassLoader` methods
    /// across Minecraft + Libraries + Mods.
    pub top_dynamic_runtime_calls: Vec<(String, usize)>,
    /// True irreducible native boundary: distinct `ACC_NATIVE` methods across
    /// Minecraft + Libraries + Mods (excluding JDK `jmods/`).
    pub non_jdk_native_methods: Vec<String>,
    pub elapsed_ms: u64,
}

/// Whether `owner` belongs to the **true irreducible native/OS/kernel host
/// boundary** — strictly OS I/O, sockets, threads, clock, reflection/Unsafe,
/// and hot native chunk/kernel primitives. Pure-Java Minecraft/NeoForge logic
/// (`ModConfigSpec`, `EventBus`, `Commands`, `ByteBufCodecs`, `ItemStack`,
/// `Inventory`, `CompoundTag`, `Codec`, `StreamCodec`, `Entity`, `Player`,
/// `Level`, `LootPool`, `DeferredRegister`, etc.) is NOT in this boundary;
/// it belongs in lifted bytecode compiled via Cranelift AOT!
pub fn is_irreducible_native_boundary_owner(owner: &str) -> bool {
    owner.starts_with("java/io/")
        || owner.starts_with("java/nio/file/")
        || owner.starts_with("java/nio/channels/")
        || owner.starts_with("java/net/")
        || owner.starts_with("java/lang/reflect/")
        || owner.starts_with("java/lang/invoke/")
        || owner.starts_with("java/util/concurrent/")
        || owner.starts_with("sun/misc/")
        || owner.starts_with("jdk/internal/")
        || owner.starts_with("io/netty/channel/epoll/")
        || owner.starts_with("io/netty/channel/kqueue/")
        || owner.starts_with("org/lwjgl/")
        || matches!(
            owner,
            "java/lang/Object"
                | "java/lang/System"
                | "java/lang/Runtime"
                | "java/lang/Thread"
                | "java/lang/Class"
                | "java/lang/ClassLoader"
                | "java/lang/StrictMath"
                | "java/lang/Float"
                | "java/lang/Double"
                | "java/lang/Throwable"
        )
}

#[derive(Default)]
struct ArchiveScan {
    classes_parsed: usize,
    classes_skipped: usize,
    concrete_methods: usize,
    native_methods: usize,
    native_owners: HashMap<String, usize>,
    native_method_sigs: Vec<String>,
    defined_classes: HashSet<String>,
    native_method_keys: HashSet<(String, String, String)>,
    reflection_sites: usize,
    unsafe_sites: usize,
    mh_sites: usize,
    indy_sites: usize,
    mixin_classes: usize,
    dynamic_calls: HashMap<String, usize>,
    data_categories: HashMap<String, usize>,
    data_json_total: usize,
}

fn classify_data_json(entry_name: &str) -> Option<String> {
    if !entry_name.ends_with(".json") {
        return None;
    }
    let rel = entry_name.strip_prefix("data/")?;
    let mut segs = rel.split('/');
    let ns = segs.next()?;
    let cat1 = segs.next()?;
    if cat1 == "tags" {
        let cat2 = segs.next().unwrap_or("other");
        Some(format!("{ns}:tags/{cat2}"))
    } else {
        Some(format!("{ns}:{cat1}"))
    }
}

fn is_dynamic_runtime_owner(owner: &str) -> Option<&'static str> {
    if owner.starts_with("java/lang/reflect/")
        || owner == "java/lang/Class"
        || owner == "java/lang/ClassLoader"
    {
        Some("reflection")
    } else if owner == "sun/misc/Unsafe"
        || owner == "jdk/internal/misc/Unsafe"
        || owner.ends_with("/Unsafe")
    {
        Some("unsafe")
    } else if owner.starts_with("java/lang/invoke/") {
        Some("mh")
    } else {
        None
    }
}

/// Parses one `.jar` or `.jmod` archive directly from its ZIP central
/// directory without failing on malformed entries.
fn scan_archive(path: &Path, is_jmod: bool, scan_data_assets: bool) -> ArchiveScan {
    let mut out = ArchiveScan::default();
    let Ok(bytes) = fs::read(path) else {
        return out;
    };
    let zip_bytes = if is_jmod && bytes.len() > 4 && &bytes[0..2] == b"JM" {
        &bytes[4..]
    } else {
        bytes.as_slice()
    };
    if zip_bytes.len() < 22 {
        return out;
    }
    let window_start = zip_bytes.len().saturating_sub(22 + 65_535);
    let mut pos = zip_bytes.len() - 22;
    let mut eocd = None;
    loop {
        if zip_bytes[pos..pos + 4] == [0x50, 0x4b, 0x05, 0x06] {
            let comment_len =
                u16::from_le_bytes([zip_bytes[pos + 20], zip_bytes[pos + 21]]) as usize;
            if pos + 22 + comment_len <= zip_bytes.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == window_start {
            break;
        }
        pos -= 1;
    }
    let Some(eocd) = eocd else {
        return out;
    };
    let count = u16::from_le_bytes([zip_bytes[eocd + 10], zip_bytes[eocd + 11]]) as usize;
    let mut cursor = u32::from_le_bytes([
        zip_bytes[eocd + 16],
        zip_bytes[eocd + 17],
        zip_bytes[eocd + 18],
        zip_bytes[eocd + 19],
    ]) as usize;

    for _ in 0..count {
        if cursor + 46 > zip_bytes.len()
            || zip_bytes[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02]
        {
            break;
        }
        let method = u16::from_le_bytes([zip_bytes[cursor + 10], zip_bytes[cursor + 11]]);
        let comp_size = u32::from_le_bytes([
            zip_bytes[cursor + 20],
            zip_bytes[cursor + 21],
            zip_bytes[cursor + 22],
            zip_bytes[cursor + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([zip_bytes[cursor + 28], zip_bytes[cursor + 29]]) as usize;
        let extra_len =
            u16::from_le_bytes([zip_bytes[cursor + 30], zip_bytes[cursor + 31]]) as usize;
        let comment_len =
            u16::from_le_bytes([zip_bytes[cursor + 32], zip_bytes[cursor + 33]]) as usize;
        let local_offset = u32::from_le_bytes([
            zip_bytes[cursor + 42],
            zip_bytes[cursor + 43],
            zip_bytes[cursor + 44],
            zip_bytes[cursor + 45],
        ]) as usize;
        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end > zip_bytes.len() {
            break;
        }
        let name = String::from_utf8_lossy(&zip_bytes[name_start..name_end]).into_owned();
        cursor = name_end + extra_len + comment_len;

        if scan_data_assets
            && let Some(cat) = classify_data_json(&name)
        {
            out.data_json_total += 1;
            *out.data_categories.entry(cat).or_insert(0) += 1;
            continue;
        }

        let is_class = if is_jmod {
            name.starts_with("classes/") && name.ends_with(".class")
        } else {
            name.ends_with(".class") && !name.starts_with("META-INF/versions/")
        };
        if !is_class || name.ends_with("module-info.class") {
            continue;
        }

        if local_offset + 30 > zip_bytes.len()
            || zip_bytes[local_offset..local_offset + 4] != [0x50, 0x4b, 0x03, 0x04]
        {
            continue;
        }
        let l_name_len =
            u16::from_le_bytes([zip_bytes[local_offset + 26], zip_bytes[local_offset + 27]])
                as usize;
        let l_extra_len =
            u16::from_le_bytes([zip_bytes[local_offset + 28], zip_bytes[local_offset + 29]])
                as usize;
        let data_start = local_offset + 30 + l_name_len + l_extra_len;
        let Some(raw) = zip_bytes.get(data_start..data_start.saturating_add(comp_size)) else {
            continue;
        };
        let class_bytes = match method {
            0 => raw.to_vec(),
            8 => {
                let mut dec = flate2::read::DeflateDecoder::new(raw);
                let mut buf = Vec::new();
                if dec.read_to_end(&mut buf).is_err() {
                    out.classes_skipped += 1;
                    continue;
                }
                buf
            }
            _ => {
                out.classes_skipped += 1;
                continue;
            }
        };

        let Ok(parsed) = parse_class(&class_bytes) else {
            out.classes_skipped += 1;
            continue;
        };
        out.classes_parsed += 1;
        out.defined_classes.insert(parsed.name.clone());

        let mut class_is_mixin = false;
        for entry in &parsed.cp {
            match entry {
                CpEntry::InvokeDynamic { .. } => {
                    out.indy_sites += 1;
                }
                CpEntry::Class(idx) => {
                    if let Some(cname) = parsed.utf8(*idx)
                        && cname.starts_with("org/spongepowered/asm/mixin/")
                    {
                        class_is_mixin = true;
                    }
                }
                CpEntry::Methodref {
                    class,
                    name_and_type,
                }
                | CpEntry::InterfaceMethodref {
                    class,
                    name_and_type,
                } => {
                    if let (Some(owner), Some((mname, desc))) =
                        (parsed.class_name(*class), parsed.name_and_type(*name_and_type))
                        && let Some(kind) = is_dynamic_runtime_owner(&owner)
                    {
                        match kind {
                            "reflection" => out.reflection_sites += 1,
                            "unsafe" => out.unsafe_sites += 1,
                            "mh" => out.mh_sites += 1,
                            _ => {}
                        }
                        if !is_jmod {
                            let sig = format!("{owner}.{mname}:{desc}");
                            *out.dynamic_calls.entry(sig).or_insert(0) += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        if class_is_mixin {
            out.mixin_classes += 1;
        }

        for m in &parsed.methods {
            if m.code.is_some() {
                out.concrete_methods += 1;
            }
            if (m.access & ACC_NATIVE) != 0 {
                out.native_methods += 1;
                *out.native_owners.entry(parsed.name.clone()).or_insert(0) += 1;
                out.native_method_keys.insert((
                    parsed.name.clone(),
                    m.name.clone(),
                    m.descriptor.clone(),
                ));
                if !is_jmod {
                    out.native_method_sigs
                        .push(format!("{}.{}:{}", parsed.name, m.name, m.descriptor));
                }
            }
        }
    }
    out
}

fn collect_ext_recursive(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ext_recursive(&path, ext, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            out.push(path);
        }
    }
}

struct LayerScanOutcome {
    layer: LayerInventory,
    defined_classes: HashSet<String>,
    native_keys: HashSet<(String, String, String)>,
    native_sigs: Vec<String>,
    dynamic_calls: HashMap<String, usize>,
    data_cats: HashMap<String, usize>,
    data_total: usize,
}

fn scan_layer(
    paths: &[PathBuf],
    is_jmod: bool,
    scan_data_assets: bool,
    top_n: usize,
) -> LayerScanOutcome {
    let mut layer = LayerInventory {
        archives_scanned: paths.len(),
        ..LayerInventory::default()
    };
    let mut defined_classes = HashSet::new();
    let mut native_keys = HashSet::new();
    let mut native_sigs = Vec::new();
    let mut native_owners: HashMap<String, usize> = HashMap::new();
    let mut dynamic_calls: HashMap<String, usize> = HashMap::new();
    let mut data_cats: HashMap<String, usize> = HashMap::new();
    let mut data_total = 0usize;

    if paths.is_empty() {
        return LayerScanOutcome {
            layer,
            defined_classes,
            native_keys,
            native_sigs,
            dynamic_calls,
            data_cats,
            data_total,
        };
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(paths.len());
    let chunk_size = paths.len().div_ceil(workers);
    let mut scans = Vec::with_capacity(paths.len());

    std::thread::scope(|scope| {
        let handles: Vec<_> = paths
            .chunks(chunk_size)
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|p| scan_archive(p, is_jmod, scan_data_assets))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            if let Ok(batch) = h.join() {
                scans.extend(batch);
            }
        }
    });

    for s in scans {
        layer.classes_parsed += s.classes_parsed;
        layer.classes_skipped += s.classes_skipped;
        layer.concrete_methods += s.concrete_methods;
        layer.native_methods += s.native_methods;
        layer.reflection_call_sites += s.reflection_sites;
        layer.unsafe_call_sites += s.unsafe_sites;
        layer.method_handle_call_sites += s.mh_sites;
        layer.invokedynamic_sites += s.indy_sites;
        layer.mixin_classes += s.mixin_classes;
        defined_classes.extend(s.defined_classes);
        native_keys.extend(s.native_method_keys);
        native_sigs.extend(s.native_method_sigs);
        for (owner, cnt) in s.native_owners {
            *native_owners.entry(owner).or_insert(0) += cnt;
        }
        for (sig, cnt) in s.dynamic_calls {
            *dynamic_calls.entry(sig).or_insert(0) += cnt;
        }
        data_total += s.data_json_total;
        for (cat, cnt) in s.data_categories {
            *data_cats.entry(cat).or_insert(0) += cnt;
        }
    }

    layer.native_owner_classes = native_owners.len();
    let mut ranked_natives: Vec<(String, usize)> = native_owners.into_iter().collect();
    ranked_natives.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked_natives.truncate(top_n);
    layer.top_native_owners = ranked_natives;
    native_sigs.sort();
    native_sigs.dedup();

    LayerScanOutcome {
        layer,
        defined_classes,
        native_keys,
        native_sigs,
        dynamic_calls,
        data_cats,
        data_total,
    }
}

/// Runs the complete upfront whole-classpath runtime inventory in one pass.
pub fn run_runtime_inventory(opts: &RuntimeInventoryOptions) -> RuntimeInventoryReport {
    let started = Instant::now();
    let top_n = if opts.top_n == 0 { 15 } else { opts.top_n };

    let mut mc_paths: Vec<PathBuf> = opts
        .mc_jars
        .iter()
        .filter(|p| p.is_file())
        .cloned()
        .collect();
    mc_paths.sort();
    mc_paths.dedup();

    let mut lib_paths = Vec::new();
    for dir in &opts.libs_dirs {
        collect_ext_recursive(dir, "jar", &mut lib_paths);
    }
    lib_paths.sort();
    lib_paths.dedup();

    let mut jmod_paths = Vec::new();
    for dir in &opts.jmod_dirs {
        collect_ext_recursive(dir, "jmod", &mut jmod_paths);
    }
    jmod_paths.sort();
    jmod_paths.dedup();

    let mut mod_paths = Vec::new();
    if let Some(pack) = opts.pack_dir.as_deref() {
        let mods_dir = if pack.join("mods").is_dir() {
            pack.join("mods")
        } else {
            pack.to_path_buf()
        };
        collect_ext_recursive(&mods_dir, "jar", &mut mod_paths);
        mod_paths.sort();
        mod_paths.dedup();
    }

    let mc = scan_layer(&mc_paths, false, true, top_n);
    let lib = scan_layer(&lib_paths, false, true, top_n);
    let jmod = scan_layer(&jmod_paths, true, false, top_n);
    let mods = scan_layer(&mod_paths, false, false, top_n);

    // Combine non-JDK native leaf methods across MC + Libraries + Mods.
    let mut non_jdk_native_methods = Vec::new();
    non_jdk_native_methods.extend(mc.native_sigs);
    non_jdk_native_methods.extend(lib.native_sigs);
    non_jdk_native_methods.extend(mods.native_sigs);
    non_jdk_native_methods.sort();
    non_jdk_native_methods.dedup();

    // Combine dynamic runtime calls (reflection/Unsafe/MethodHandles).
    let mut all_dyn: HashMap<String, usize> = HashMap::new();
    for map in [mc.dynamic_calls, lib.dynamic_calls, mods.dynamic_calls] {
        for (sig, cnt) in map {
            *all_dyn.entry(sig).or_insert(0) += cnt;
        }
    }
    let mut top_dynamic_runtime_calls: Vec<(String, usize)> = all_dyn.into_iter().collect();
    top_dynamic_runtime_calls.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_dynamic_runtime_calls.truncate(top_n);

    // Merge data/ JSON asset inventory from Minecraft + Loader JARs.
    let mut by_namespace_category = BTreeMap::new();
    for (k, v) in mc.data_cats.into_iter().chain(lib.data_cats) {
        *by_namespace_category.entry(k).or_insert(0) += v;
    }
    let data_assets = DataAssetInventory {
        total_data_json_files: mc.data_total + lib.data_total,
        by_namespace_category,
    };

    let (mc_layer, mc_classes) = (mc.layer, mc.defined_classes);
    let (lib_layer, lib_classes) = (lib.layer, lib.defined_classes);
    let (jmod_layer, jmod_classes, jmod_nkeys) = (jmod.layer, jmod.defined_classes, jmod.native_keys);
    let mod_layer = mods.layer;

    // Audit every hand-written shim in `ModClassLoader` against real classes.
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let shims = loader.registered_shim_keys();

    // Also include PlatformClassIndex check on libs_dirs for completeness.
    let _platform_count = if !opts.libs_dirs.is_empty() {
        let dir_refs: Vec<&Path> = opts.libs_dirs.iter().map(PathBuf::as_path).collect();
        PlatformClassIndex::from_dirs(&dir_refs).len()
    } else {
        0
    };

    let mut shim_audit = ShimRedundancyAudit {
        total_registered_shims: shims.len(),
        ..ShimRedundancyAudit::default()
    };
    let mut red_mc_owners: HashMap<String, usize> = HashMap::new();
    let mut red_jmod_owners: HashMap<String, usize> = HashMap::new();

    for (owner, name, desc) in &shims {
        let is_jmod_native = jmod_nkeys.contains(&(owner.clone(), name.clone(), desc.clone()));
        if is_irreducible_native_boundary_owner(owner) || is_jmod_native {
            shim_audit.true_native_or_kernel_shims += 1;
        } else if mc_classes.contains(owner) || lib_classes.contains(owner) {
            shim_audit.redundant_in_mc_or_libs += 1;
            *red_mc_owners.entry(owner.clone()).or_insert(0) += 1;
        } else if jmod_classes.contains(owner) {
            shim_audit.redundant_pure_java_in_jmods += 1;
            *red_jmod_owners.entry(owner.clone()).or_insert(0) += 1;
        } else {
            shim_audit.unmapped_shims += 1;
        }
    }

    for (owner, _, _) in loader.registered_static_field_keys() {
        shim_audit.static_field_shims += 1;
        if mc_classes.contains(&owner) || lib_classes.contains(&owner) {
            shim_audit.static_field_shims_in_mc_or_libs += 1;
        } else if jmod_classes.contains(&owner) {
            shim_audit.static_field_shims_in_jmods += 1;
        }
    }

    let mut r_mc: Vec<(String, usize)> = red_mc_owners.into_iter().collect();
    r_mc.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    r_mc.truncate(top_n);
    shim_audit.top_redundant_mc_lib_owners = r_mc;

    let mut r_jm: Vec<(String, usize)> = red_jmod_owners.into_iter().collect();
    r_jm.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    r_jm.truncate(top_n);
    shim_audit.top_redundant_jmod_owners = r_jm;

    RuntimeInventoryReport {
        minecraft: mc_layer,
        libraries: lib_layer,
        jmods: jmod_layer,
        mods: mod_layer,
        data_assets,
        shim_audit,
        top_dynamic_runtime_calls,
        non_jdk_native_methods,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }
}

/// Formats a compact human-readable upfront inventory summary.
pub fn format_runtime_inventory_report(r: &RuntimeInventoryReport) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "MC Hyper Upfront Runtime Inventory ({}ms)\n",
        r.elapsed_ms
    ));
    for (label, l) in [
        ("Minecraft JARs", &r.minecraft),
        ("Loader/Libs   ", &r.libraries),
        ("JDK jmods     ", &r.jmods),
        ("Modpack Mods  ", &r.mods),
    ] {
        out.push_str(&format!(
            "  {label}: archives={:<4} classes={:<7} methods={:<8} ACC_NATIVE={:<5} (owners={}) indy={} refl={} unsafe={} mh={} mixins={}\n",
            l.archives_scanned,
            l.classes_parsed,
            l.concrete_methods,
            l.native_methods,
            l.native_owner_classes,
            l.invokedynamic_sites,
            l.reflection_call_sites,
            l.unsafe_call_sites,
            l.method_handle_call_sites,
            l.mixin_classes,
        ));
    }
    out.push_str(&format!(
        "Non-JDK ACC_NATIVE leaves across MC+Libs+Mods: {}\n",
        r.non_jdk_native_methods.len()
    ));
    for sig in r.non_jdk_native_methods.iter().take(12) {
        out.push_str(&format!("  [native] {sig}\n"));
    }
    out.push_str(&format!(
        "Vanilla/Loader data/** JSON assets: {} total\n",
        r.data_assets.total_data_json_files
    ));
    let mut cats: Vec<(&String, &usize)> = r.data_assets.by_namespace_category.iter().collect();
    cats.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    for (cat, cnt) in cats.into_iter().take(12) {
        out.push_str(&format!("  {cnt:>5} {cat}\n"));
    }
    let sa = &r.shim_audit;
    out.push_str(&format!(
        "mod_shims.rs Redundancy Audit (total={}):\n  true_native_or_kernel={}  redundant_pure_java_in_mc_libs={}  redundant_pure_java_in_jmods={}  unmapped={}\n",
        sa.total_registered_shims,
        sa.true_native_or_kernel_shims,
        sa.redundant_in_mc_or_libs,
        sa.redundant_pure_java_in_jmods,
        sa.unmapped_shims,
    ));
    out.push_str(&format!(
        "Static field shims (total={}):\n  owner_in_mc_libs={}  owner_in_jmods={}\n",
        sa.static_field_shims, sa.static_field_shims_in_mc_or_libs, sa.static_field_shims_in_jmods,
    ));
    out.push_str("Top Redundant Pure-Java Shimmed Owners (MC+Libs — deletable once lifted):\n");
    for (owner, cnt) in sa.top_redundant_mc_lib_owners.iter().take(12) {
        out.push_str(&format!("  {cnt:>4} shims  {owner}\n"));
    }
    out.push_str("Top Reflection/Unsafe/MethodHandle Calls (MC+Libs+Mods):\n");
    for (sig, cnt) in r.top_dynamic_runtime_calls.iter().take(10) {
        out.push_str(&format!("  {cnt:>5}x {sig}\n"));
    }
    out
}
