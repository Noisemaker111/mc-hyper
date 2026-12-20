//! Non-destructive drop-in support for existing Minecraft server
//! folders (modpack or vanilla Paper/Fabric/NeoForge layouts).
//!
//! [`inspect_pack_dir`] is 100% read-only: it parses `server.properties`,
//! inventories `world/` plus dimension folders, `mods/`, and `plugins/`,
//! and scans jar central directories (tail seeks only — jar bodies are
//! never read) for loader descriptors and Mixin configs. It never
//! creates, modifies, or deletes anything inside the pack directory.
//!
//! [`start_dropin_server`] boots a live server on top of the same
//! folder: it inherits MOTD, max players, view distance, compression
//! threshold, and level name from `server.properties`, hydrates the
//! `.mca` world read-safely (spawn chunks are generated only into a
//! fresh, chunk-less world folder), and never writes `server.properties`,
//! `config/`, `kubejs/`, `playerdata/`, or `level.dat`. Block mutations
//! live in the in-memory world overlay for the session; pack mode does
//! not save back into the existing folder.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mchyper_aot::cached_executor::CachedObjectExecutor;
use mchyper_aot::cranelift_jit::{merge_host_hooks, register_mc_and_extended_hooks};
use mchyper_aot::mod_executor::{NativeModExecutor, TickStepReport};
use mchyper_aot::object_aot::{
    AotDiskCache, AotSymbolManifest, PackAotRequest, compile_pack_with_manifest,
};
use mchyper_aot::object_loader::HookSymbolTable;
use mchyper_jvmrt::host_abi::default_host_hooks;
use mchyper_jvmrt::mc_thunks::{McRuntime, mc_thunk_hooks, register_all_extended_hooks};
use mchyper_jvmrt::opt_hooks::opt_host_hooks;
use mchyper_mmt::access_widener::{PackAccessPlan, scan_pack_access_rules};
use mchyper_mmt::auto_map::{AutoMapSummary, family_code, load_or_generate_pack_auto_map};
use mchyper_mmt::coexist::{ALL_FAMILIES, CoexistenceAction, CoexistencePlan, analyze_coexistence};
use mchyper_mmt::content_registry::{
    PackContentRegistry, discover_vanilla_base_jars,
    load_or_extract_pack_content_registry_with_base_jars,
};
use mchyper_mmt::kubejs_recipes::apply_kubejs_scripts;
use mchyper_mmt::loader::{ModLoader, detect_mod_descriptor};
use mchyper_mmt::pack_config::{PackConfigInventory, inspect_pack_configs};
use mchyper_mmt::pack_import::{ServerPackProfile, inspect_existing_server};
pub use mchyper_mmt::pack_pipeline::{
    PackPipelineRequest, PackRuntimePlan, prepare_pack_runtime_plan,
};
use mchyper_mmt::plugin_bridge::{PluginRegistry, parse_plugin_jar};

pub use crate::pack_data_sync::discover_dynamic_item_server_configs;
use crate::server::{HyperServer, ServerConfig, StreamConfig};
use crate::vanilla_session::{VanillaSessionConfig, VanillaSessionServer};
use crate::world_store::WorldStore;

/// Seed used when a fresh drop-in world needs its spawn neighborhood.
pub const DROPIN_SPAWN_SEED: u64 = 0x5EED_1211;
/// Chunk radius generated/streamed around spawn for a fresh world.
pub const DROPIN_SPAWN_RADIUS: i32 = 2;

/// Parsed subset of a standard `server.properties` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropInProperties {
    /// `server-port` (default 25565).
    pub server_port: u16,
    /// `motd` text shown in the server-list status.
    pub motd: String,
    /// `max-players` (default 20).
    pub max_players: i32,
    /// `view-distance` in chunks (default 10).
    pub view_distance: i32,
    /// `network-compression-threshold` (default 256; negative disables).
    pub network_compression_threshold: i32,
    /// `level-name` world folder under the pack dir (default `"world"`).
    pub level_name: String,
    /// `online-mode` (default `true`).
    pub online_mode: bool,
}

impl Default for DropInProperties {
    fn default() -> Self {
        Self {
            server_port: 25565,
            motd: "MC Hyper pure-Rust zero-JVM Minecraft 1.21.1".to_string(),
            max_players: 20,
            view_distance: 10,
            network_compression_threshold: 256,
            level_name: "world".to_string(),
            online_mode: true,
        }
    }
}

/// Finds the first unescaped `=`/`:` separator in a properties line.
fn find_separator(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'=' | b':' => return Some(index),
            _ => index += 1,
        }
    }
    None
}

/// Unescapes Java-properties escapes (`\:`, `\=`, `\\`, `\n`, `\t`).
fn unescape_properties_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some(other @ (':' | '=' | '\\')) => out.push(other),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

impl DropInProperties {
    /// Parses `server.properties` text: `#`/`!` comment lines and blank
    /// lines are skipped, escaped `\:`/`\=` inside values are unescaped,
    /// and unparseable numeric/boolean values keep their defaults.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut props = Self::default();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                continue;
            }
            let Some(sep) = find_separator(line) else {
                continue;
            };
            let key = line[..sep].trim().replace('_', "-");
            let value = unescape_properties_value(line[sep + 1..].trim());
            match key.as_str() {
                "server-port" => {
                    if let Ok(parsed) = value.parse::<u16>() {
                        props.server_port = parsed;
                    }
                }
                "motd" => props.motd = value,
                "max-players" => {
                    if let Ok(parsed) = value.parse::<i32>() {
                        props.max_players = parsed;
                    }
                }
                "view-distance" => {
                    if let Ok(parsed) = value.parse::<i32>() {
                        props.view_distance = parsed;
                    }
                }
                "network-compression-threshold" => {
                    if let Ok(parsed) = value.parse::<i32>() {
                        props.network_compression_threshold = parsed;
                    }
                }
                "level-name" => {
                    if !value.is_empty() {
                        props.level_name = value;
                    }
                }
                "online-mode" => {
                    if let Some(parsed) = parse_bool(&value) {
                        props.online_mode = parsed;
                    }
                }
                _ => {}
            }
        }
        props
    }

    /// Loads `<dir>/server.properties`, or the defaults when absent.
    #[must_use]
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("server.properties");
        match std::fs::read(&path) {
            Ok(bytes) => Self::parse(&String::from_utf8_lossy(&bytes)),
            Err(_) => Self::default(),
        }
    }
}

/// Read-only inspection report for one existing server folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropInReport {
    /// Pack (server root) directory inspected.
    pub pack_dir: PathBuf,
    /// Parsed `server.properties` (defaults when the file is absent).
    pub properties: DropInProperties,
    /// `<pack_dir>/<level-name>`.
    pub world_dir: PathBuf,
    /// Whether the world directory exists.
    pub world_exists: bool,
    /// Present dimension folders: the level name plus any of
    /// `DIM-1`, `DIM1`, `world_nether`, `world_the_end` found at the
    /// pack root or inside the world folder.
    pub dimension_dirs: Vec<String>,
    /// `.jar` files found recursively under `mods/`.
    pub mod_jars: usize,
    /// `.java` source files found recursively under `mods/`.
    pub mod_java_files: usize,
    /// `.jar` files found recursively under `plugins/`.
    pub plugin_jars: usize,
    /// Whether a `config/` directory exists.
    pub has_config: bool,
    /// Whether a `kubejs/` directory exists.
    pub has_kubejs: bool,
    /// Whether `datapacks/` exists at the pack root or in the world.
    pub has_datapacks: bool,
    /// Loader mix such as `"neoforge=468"` or `"forge=170 source=2
    /// plugins=1"`, from jar descriptor entry names (via
    /// `mchyper_mmt::loader::detect_mod_descriptor`) plus plugin
    /// descriptor detection; `"none"` when no mods/plugins were found.
    pub loader_summary: String,
    /// Mixin config entries (`*mixin*.json`) across all scanned jars.
    pub mixin_configs_found: usize,
    /// Non-empty lines counted in the optional Server Map `.jsonl`.
    pub server_map_rows: usize,
    /// Structural profile from `mchyper_mmt::pack_import` (jar/mod
    /// descriptors, mixin configs, plugin entries) — same read-only
    /// scan, richer per-jar detail.
    pub profile: ServerPackProfile,
    /// Structural coexistence plan from `mchyper_mmt::coexist`:
    /// verdict, active/yielded fix families, mixin overlaps, plugin
    /// bridges, and coremod count derived from the profile.
    pub coexistence: CoexistencePlan,
    /// Pack-wide merged AT/AW widening plan from `mchyper_mmt::access_widener`.
    pub access_plan: PackAccessPlan,
    /// Read-only config, KubeJS script, and datapack inventory from `mchyper_mmt::pack_config`.
    pub config_inventory: PackConfigInventory,
    /// Wall-clock milliseconds the inspection took.
    pub elapsed_ms: u64,
}

/// Collects files under `dir` (recursively) whose lowercase name ends
/// with `suffix`, in sorted order. Missing directories yield nothing.
fn collect_files_with_suffix(dir: &Path, suffix: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_files_with_suffix(&path, suffix, out);
        } else if path.file_name().is_some_and(|name| {
            name.to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(suffix)
        }) {
            out.push(path);
        }
    }
}

fn is_dir(path: &Path) -> bool {
    path.is_dir()
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Entry names of a zip/jar via its central directory: only the file
/// tail (EOCD search window) and the central directory itself are read,
/// never the (potentially gigabyte-scale) jar bodies. Returns an empty
/// vec for non-zip, zip64, or malformed archives.
fn zip_entry_names(path: &Path) -> Vec<String> {
    const EOCD_SIGNATURE: u32 = 0x0605_4b50;
    const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
    const MAX_CENTRAL_BYTES: u64 = 64 * 1024 * 1024;
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(len) = file.metadata().map(|meta| meta.len()) else {
        return Vec::new();
    };
    if len < 22 {
        return Vec::new();
    }
    let tail_len = len.min(22 + 65_535);
    let tail_start = len - tail_len;
    if file.seek(SeekFrom::Start(tail_start)).is_err() {
        return Vec::new();
    }
    let mut tail = vec![0u8; usize::try_from(tail_len).unwrap_or(0)];
    if file.read_exact(&mut tail).is_err() {
        return Vec::new();
    }
    // End-of-central-directory record, validated against its comment.
    let mut eocd = None;
    let mut pos = tail.len() - 22;
    loop {
        if read_u32_le(&tail, pos) == Some(EOCD_SIGNATURE) {
            let comment_len = usize::from(read_u16_le(&tail, pos + 20).unwrap_or(0));
            if pos + 22 + comment_len == tail.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == 0 {
            break;
        }
        pos -= 1;
    }
    let Some(eocd) = eocd else {
        return Vec::new();
    };
    let count = usize::from(read_u16_le(&tail, eocd + 10).unwrap_or(0));
    let cd_size = u64::from(read_u32_le(&tail, eocd + 12).unwrap_or(0));
    let cd_offset = u64::from(read_u32_le(&tail, eocd + 16).unwrap_or(0));
    if count == 0 || cd_size == 0 || cd_size > MAX_CENTRAL_BYTES || cd_offset >= len {
        return Vec::new();
    }
    let cd_len = usize::try_from(cd_size.min(len - cd_offset)).unwrap_or(0);
    if file.seek(SeekFrom::Start(cd_offset)).is_err() {
        return Vec::new();
    }
    let mut central = vec![0u8; cd_len];
    if file.read_exact(&mut central).is_err() {
        return Vec::new();
    }
    let mut names = Vec::with_capacity(count.min(4096));
    let mut cursor = 0usize;
    while let Some(entry) = central.get(cursor..) {
        if read_u32_le(entry, 0) != Some(CENTRAL_SIGNATURE) || entry.len() < 46 {
            break;
        }
        let name_len = usize::from(read_u16_le(entry, 28).unwrap_or(0));
        let extra_len = usize::from(read_u16_le(entry, 30).unwrap_or(0));
        let comment_len = usize::from(read_u16_le(entry, 32).unwrap_or(0));
        let Some(name_bytes) = entry.get(46..46 + name_len) else {
            break;
        };
        names.push(String::from_utf8_lossy(name_bytes).into_owned());
        let advance = 46 + name_len + extra_len + comment_len;
        if advance == 0 {
            break;
        }
        cursor += advance;
    }
    names
}

fn is_descriptor_entry(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    [
        "neoforge.mods.toml",
        "mods.toml",
        "fabric.mod.json",
        "quilt.mod.json",
        "mcmod.info",
    ]
    .iter()
    .any(|known| base.eq_ignore_ascii_case(known))
}

fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

fn is_mixin_config_entry(name: &str) -> bool {
    // Byte-based suffix check: entry names come from lossy UTF-8, so
    // slicing the last 5 *chars* by byte index could split a codepoint.
    let bytes = name.as_bytes();
    bytes.len() >= 5
        && bytes[bytes.len() - 5..].eq_ignore_ascii_case(b".json")
        && contains_ascii_case_insensitive(name, "mixin")
}

/// Outcome of scanning one jar's central directory.
#[derive(Default)]
struct JarScan {
    loader: Option<ModLoader>,
    mixins: usize,
    plugin_descriptor: bool,
}

fn scan_mod_jar(path: &Path) -> JarScan {
    let names = zip_entry_names(path);
    let mixins = names
        .iter()
        .filter(|name| is_mixin_config_entry(name))
        .count();
    let descriptors: Vec<(&str, &str)> = names
        .iter()
        .filter(|name| is_descriptor_entry(name))
        .map(|name| (name.as_str(), ""))
        .collect();
    JarScan {
        loader: if descriptors.is_empty() {
            None
        } else {
            Some(detect_mod_descriptor(&descriptors).loader)
        },
        mixins,
        plugin_descriptor: false,
    }
}

fn scan_plugin_jar(path: &Path) -> JarScan {
    let names = zip_entry_names(path);
    JarScan {
        loader: None,
        mixins: names
            .iter()
            .filter(|name| is_mixin_config_entry(name))
            .count(),
        plugin_descriptor: names.iter().any(|name| {
            matches!(
                name.rsplit('/').next(),
                Some("plugin.yml" | "paper-plugin.yml")
            )
        }),
    }
}

/// Scans jars in parallel batches (independent tail/CD reads), keeping
/// results in path order so aggregation stays deterministic.
fn scan_jars_parallel(paths: &[PathBuf], scan: fn(&Path) -> JarScan) -> Vec<JarScan> {
    let batch_size = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 8));
    let mut out = Vec::with_capacity(paths.len());
    for batch in paths.chunks(batch_size) {
        let results: Vec<JarScan> = std::thread::scope(|scope| {
            let handles: Vec<_> = batch
                .iter()
                .map(|path| scope.spawn(|| scan(path)))
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap_or_default())
                .collect()
        });
        out.extend(results);
    }
    out
}

#[derive(Default)]
struct LoaderCounts {
    neoforge: usize,
    forge: usize,
    fabric: usize,
    quilt: usize,
    source_only: usize,
    unknown: usize,
    plugins: usize,
    mixin_configs: usize,
}

impl LoaderCounts {
    fn record(&mut self, loader: ModLoader) {
        match loader {
            ModLoader::NeoForge => self.neoforge += 1,
            ModLoader::Forge => self.forge += 1,
            ModLoader::Fabric => self.fabric += 1,
            ModLoader::Quilt => self.quilt += 1,
            ModLoader::SourceOnly => self.source_only += 1,
            ModLoader::Vanilla => self.unknown += 1,
        }
    }

    fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (label, count) in [
            ("neoforge", self.neoforge),
            ("forge", self.forge),
            ("fabric", self.fabric),
            ("quilt", self.quilt),
            ("source", self.source_only),
            ("unknown", self.unknown),
            ("plugins", self.plugins),
        ] {
            if count > 0 {
                parts.push(format!("{label}={count}"));
            }
        }
        if parts.is_empty() {
            "none".to_string()
        } else {
            parts.join(" ")
        }
    }
}

/// Counts non-empty lines of a Server Map `.jsonl` by streaming it.
fn count_map_rows(map_path: &Path) -> Result<usize, String> {
    let file = std::fs::File::open(map_path)
        .map_err(|error| format!("cannot open server map {}: {error}", map_path.display()))?;
    let mut rows = 0usize;
    for line in BufReader::new(file).lines() {
        let line = line
            .map_err(|error| format!("cannot read server map {}: {error}", map_path.display()))?;
        if !line.trim().is_empty() {
            rows += 1;
        }
    }
    Ok(rows)
}

/// Inspects an existing server folder without modifying anything in it.
/// Errors only when `dir` is not a directory or when an explicitly
/// given Server Map file cannot be read.
pub fn inspect_pack_dir(dir: &Path, map_path: Option<&Path>) -> Result<DropInReport, String> {
    let started = Instant::now();
    if !dir.is_dir() {
        return Err(format!(
            "pack dir does not exist or is not a directory: {}",
            dir.display()
        ));
    }
    let properties = DropInProperties::load(dir);
    let world_dir = dir.join(&properties.level_name);
    let world_exists = world_dir.is_dir();

    let mut dimension_dirs: Vec<String> = Vec::new();
    if world_exists {
        dimension_dirs.push(properties.level_name.clone());
    }
    for name in ["DIM-1", "DIM1", "world_nether", "world_the_end"] {
        if (dir.join(name).is_dir() || world_dir.join(name).is_dir())
            && !dimension_dirs.iter().any(|seen| seen == name)
        {
            dimension_dirs.push(name.to_string());
        }
    }

    let mods_dir = dir.join("mods");
    let mut mod_jars_paths = Vec::new();
    collect_files_with_suffix(&mods_dir, ".jar", &mut mod_jars_paths);
    let mut mod_java_paths = Vec::new();
    collect_files_with_suffix(&mods_dir, ".java", &mut mod_java_paths);
    let mut plugin_jar_paths = Vec::new();
    collect_files_with_suffix(&dir.join("plugins"), ".jar", &mut plugin_jar_paths);

    let mut counts = LoaderCounts::default();
    for scan in scan_jars_parallel(&mod_jars_paths, scan_mod_jar) {
        counts.mixin_configs += scan.mixins;
        match scan.loader {
            Some(loader) => counts.record(loader),
            None => counts.unknown += 1,
        }
    }
    for java_path in &mod_java_paths {
        let name = java_path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let text = std::fs::read(java_path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        let descriptor = detect_mod_descriptor(&[(name.as_str(), text.as_str())]);
        counts.record(descriptor.loader);
    }
    for scan in scan_jars_parallel(&plugin_jar_paths, scan_plugin_jar) {
        counts.mixin_configs += scan.mixins;
        if scan.plugin_descriptor {
            counts.plugins += 1;
        }
    }

    let server_map_rows = match map_path {
        Some(path) => count_map_rows(path)?,
        None => 0,
    };

    // Real structural profile + coexistence plan + AT/AW + config/KubeJS
    // scans (strictly read-only; per-jar bodies beyond wanted
    // descriptor/mixin/AT/AW entries are never retained). Zero mod/game
    // names are inspected.
    let (profile_res, access_res, config_res) = std::thread::scope(|scope| {
        let server_task = scope.spawn(|| inspect_existing_server(dir));
        let access_task = scope.spawn(|| scan_pack_access_rules(dir));
        let config_task = scope.spawn(|| inspect_pack_configs(dir));
        (
            server_task
                .join()
                .map_err(|_| "pack inspection worker panicked".to_string()),
            access_task
                .join()
                .map_err(|_| "access widener worker panicked".to_string()),
            config_task
                .join()
                .map_err(|_| "pack config worker panicked".to_string()),
        )
    });
    let profile = profile_res?.map_err(|error| error.to_string())?;
    let access_plan = access_res?.map_err(|error| error.to_string())?;
    let config_inventory = config_res?.map_err(|error| error.to_string())?;
    let coexistence = analyze_coexistence(&profile);

    Ok(DropInReport {
        pack_dir: dir.to_path_buf(),
        properties,
        world_dir: world_dir.clone(),
        world_exists,
        dimension_dirs,
        mod_jars: mod_jars_paths.len(),
        mod_java_files: mod_java_paths.len(),
        plugin_jars: plugin_jar_paths.len(),
        has_config: is_dir(&dir.join("config")),
        has_kubejs: is_dir(&dir.join("kubejs")),
        has_datapacks: is_dir(&dir.join("datapacks")) || is_dir(&world_dir.join("datapacks")),
        loader_summary: counts.summary(),
        mixin_configs_found: counts.mixin_configs,
        server_map_rows,
        profile,
        coexistence,
        access_plan,
        config_inventory,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

/// Compact coexistence summary shared by the doctor report and the
/// startup banner: verdict, active/superseded/yielded counts,
/// suppressed perf mixins, mixin overlaps, plugin bridges, and coremods.
fn coexistence_summary(plan: &CoexistencePlan) -> String {
    let mut detail = String::new();
    if !plan.superseded.is_empty() {
        let parts: Vec<String> = plan
            .superseded
            .iter()
            .take(8)
            .map(|sup| {
                format!(
                    "{}({}, suppressed={})",
                    sup.mod_id,
                    sup.subsystem.label(),
                    sup.suppressed_mixins.len()
                )
            })
            .collect();
        let suffix = if plan.superseded.len() > 8 {
            format!(" (+{} more)", plan.superseded.len() - 8)
        } else {
            String::new()
        };
        detail.push_str(&format!(
            "\n          superseded_detail: {}{suffix}",
            parts.join("; ")
        ));
    }
    if !plan.yielded.is_empty() {
        let parts: Vec<String> = plan
            .yielded
            .iter()
            .map(|action| match action {
                CoexistenceAction::YieldToExisting {
                    family,
                    owner_mod,
                    subsystem,
                    ..
                } => format!("{family:?}<-{owner_mod}({})", subsystem.label()),
                CoexistenceAction::SupersedeExisting {
                    family,
                    superseded_mod,
                    subsystem,
                    suppressed_mixin_count,
                    ..
                } => format!(
                    "{family:?}>>{superseded_mod}({}, suppressed={suppressed_mixin_count})",
                    subsystem.label()
                ),
                CoexistenceAction::KeepActive(family) => format!("{family:?} active"),
            })
            .collect();
        detail.push_str(&format!("\n          yielded_detail: {}", parts.join("; ")));
    }
    format!(
        "coexistence: verdict={} active_families={}/{} superseded={} suppressed_mixins={} yielded={} mixin_overlaps={} plugin_bridges={} coremods={}{detail}",
        plan.verdict.label(),
        plan.active_families.len(),
        ALL_FAMILIES.len(),
        plan.superseded.len(),
        plan.suppressed_mixin_entries.len(),
        plan.yielded.len(),
        plan.mixin_target_overlaps.len(),
        plan.plugin_bridges_needed,
        plan.coremod_count,
    )
}

/// Startup banner for the unified drop-in runtime: the structural
/// coexistence plan plus readiness for the in-memory world overlay.
#[must_use]
pub fn format_coexistence_banner(report: &DropInReport) -> String {
    format!(
        "drop-in coexistence: verdict={} active_families={}/{} superseded={} suppressed_mixins={} yielded={} mixin_overlaps={} plugin_bridges={} coremods={}\n\
         readiness: ready (read-only pack; MC Hyper trumps overlapping perf mixins while keeping mod identities intact)",
        report.coexistence.verdict.label(),
        report.coexistence.active_families.len(),
        ALL_FAMILIES.len(),
        report.coexistence.superseded.len(),
        report.coexistence.suppressed_mixin_entries.len(),
        report.coexistence.yielded.len(),
        report.coexistence.mixin_target_overlaps.len(),
        report.coexistence.plugin_bridges_needed,
        report.coexistence.coremod_count,
    )
}

/// Formats a report as a compact `<=1.5 KB` doctor summary.
#[must_use]
pub fn format_dropin_report(report: &DropInReport) -> String {
    let props = &report.properties;
    let motd_display: String = props.motd.chars().take(64).collect();
    let coexistence_line = coexistence_summary(&report.coexistence);
    let mut out = format!(
        "drop-in pack: {}\n\
         properties: port={} motd=\"{}\" max_players={} view_distance={} compression={} level=\"{}\" online_mode={}\n\
         {coexistence_line}\n\
         world: {} exists={} dims=[{}]\n\
         mods: jars={} java={} plugins={} mixins={} loader=\"{}\"\n\
         config={} kubejs={} datapacks={}\n\
         details: at_rules={} aw_files={} configs={} kubejs_scripts={} recipe_hooks={}\n\
         server_map_rows={} elapsed_ms={}\n\
         readiness: ready (read-only inspection; no files modified)",
        report.pack_dir.display(),
        props.server_port,
        motd_display,
        props.max_players,
        props.view_distance,
        props.network_compression_threshold,
        props.level_name,
        props.online_mode,
        report.world_dir.display(),
        report.world_exists,
        report.dimension_dirs.join(","),
        report.mod_jars,
        report.mod_java_files,
        report.plugin_jars,
        report.mixin_configs_found,
        report.loader_summary,
        report.has_config,
        report.has_kubejs,
        report.has_datapacks,
        report.access_plan.merged_rules.len(),
        report.access_plan.aw_files_found,
        report.config_inventory.config_files,
        report.config_inventory.total_kubejs_scripts(),
        report.config_inventory.kubejs_recipe_hooks,
        report.server_map_rows,
        report.elapsed_ms,
    );
    if out.len() > 1536 {
        out.truncate(1533);
        out.push_str("...");
    }
    out
}

/// Builds the live-server configuration inherited from pack properties.
fn server_config_from_properties(
    properties: &DropInProperties,
    world_dir: &Path,
    bind_override: Option<&str>,
) -> ServerConfig {
    ServerConfig {
        bind_addr: bind_override.map_or_else(
            || format!("0.0.0.0:{}", properties.server_port),
            str::to_string,
        ),
        world_dir: Some(world_dir.to_path_buf()),
        motd: properties.motd.clone(),
        max_players: properties.max_players,
        view_distance: properties.view_distance,
        mods_dir: None,
        server_map: None,
    }
}

/// Boots a live server directly on an existing server folder.
///
/// With `vanilla_mode`, joining clients get the vanilla 1.21.1 session
/// shape: threshold compression at the pack's configured threshold plus
/// real `.mca` chunk streaming after PlayLogin. Without it, the plain
/// (uncompressed) session server runs. Either way the inherited MOTD,
/// max-players, and view-distance are honored in status and PlayLogin.
///
/// `VanillaSessionServer` hardcodes its status MOTD/player cap, so the
/// drop-in launcher uses [`HyperServer`] with an inherited
/// [`ServerConfig`] instead; existing pack files are never saved over.
pub fn start_dropin_server(
    dir: &Path,
    bind_override: Option<&str>,
    vanilla_mode: bool,
) -> Result<(DropInReport, HyperServer), String> {
    start_dropin_server_with_world_override(dir, bind_override, vanilla_mode, None)
}

/// [`start_dropin_server`] with an optional external `--world`
/// override: the given `.mca` directory is hydrated read-safely and
/// streamed instead of the pack's own level folder.
pub fn start_dropin_server_with_world_override(
    dir: &Path,
    bind_override: Option<&str>,
    vanilla_mode: bool,
    world_override: Option<&Path>,
) -> Result<(DropInReport, HyperServer), String> {
    let report = inspect_pack_dir(dir, None)?;
    let properties = report.properties.clone();
    let world_dir = world_override.map_or_else(|| report.world_dir.clone(), Path::to_path_buf);

    // Hydrate the real .mca world read-safely; spawn chunks are
    // generated only when the world folder holds no chunks yet.
    let mut store = WorldStore::open(&world_dir).map_err(|error| error.to_string())?;
    store
        .ensure_spawn_chunks(DROPIN_SPAWN_SEED, DROPIN_SPAWN_RADIUS)
        .map_err(|error| error.to_string())?;
    drop(store);

    let config = server_config_from_properties(&properties, &world_dir, bind_override);
    let server = if vanilla_mode && properties.network_compression_threshold >= 0 {
        HyperServer::start_with_streaming(
            config,
            StreamConfig {
                compression_threshold: properties.network_compression_threshold,
                chunk_radius: DROPIN_SPAWN_RADIUS,
            },
        )
        .map_err(|error| error.to_string())?
    } else {
        HyperServer::start(config).map_err(|error| error.to_string())?
    };
    Ok((report, server))
}

/// Lexically absolutizes `path` (against the cwd when relative) and
/// resolves `.`/`..` components without touching the filesystem.
fn absolutize_lexical(path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whether `child` lies inside `parent` (lexical, absolute paths).
fn path_is_inside(child: &Path, parent: &Path) -> bool {
    let child = absolutize_lexical(child);
    let parent = absolutize_lexical(parent);
    child != parent && child.starts_with(&parent)
}

/// Prepares a unified 7-stage read-only [`PackRuntimePlan`] for an existing
/// modpack directory, storing all disk caches strictly inside `cache_dir`
/// (refusing `cache_dir` inside or equal to `pack_dir`).
pub fn prepare_dropin_runtime_plan(
    pack_dir: &Path,
    cache_dir: &Path,
    auto_map_max_jars: usize,
) -> Result<PackRuntimePlan, String> {
    if absolutize_lexical(cache_dir) == absolutize_lexical(pack_dir)
        || path_is_inside(cache_dir, pack_dir)
    {
        return Err(format!(
            "pack runtime cache dir must be outside the pack folder: {}",
            cache_dir.display()
        ));
    }
    prepare_pack_runtime_plan(&PackPipelineRequest {
        pack_dir: pack_dir.to_path_buf(),
        cache_dir: cache_dir.to_path_buf(),
        auto_map_max_jars,
        apply_kubejs: true,
    })
    .map_err(|error| error.to_string())
}

/// Small stable FNV-1a hash used only for cache marker file names.
fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Records AOT disk-cache readiness for this pack in an *external*
/// cache directory (never inside the pack folder): creates the
/// directory, resolves the [`AotDiskCache`] path layout, and writes a
/// small readiness marker naming the coexistence verdict. Native
/// objects are content-addressed by artifact/Map SHA-256 at compile
/// time; the marker only records that the cache is usable.
fn record_aot_cache_readiness(
    pack_dir: &Path,
    report: &DropInReport,
    cache_dir: &Path,
) -> Result<PathBuf, String> {
    if absolutize_lexical(cache_dir) == absolutize_lexical(pack_dir)
        || path_is_inside(cache_dir, pack_dir)
    {
        return Err(format!(
            "aot cache dir must be outside the pack folder: {}",
            cache_dir.display()
        ));
    }
    std::fs::create_dir_all(cache_dir).map_err(|error| {
        format!(
            "cannot create aot cache dir {}: {error}",
            cache_dir.display()
        )
    })?;
    let zero = [0u8; 32];
    let _cache_layout = AotDiskCache::cache_path(cache_dir, &zero, &zero);
    let marker = cache_dir.join(format!(
        "pack-{}.ready",
        fnv1a_hex(&pack_dir.to_string_lossy())
    ));
    let body = format!(
        "aot_cache=ready\npack={}\nverdict={}\nactive_families={}/{}\nyielded={}\n",
        pack_dir.display(),
        report.coexistence.verdict.label(),
        report.coexistence.active_families.len(),
        ALL_FAMILIES.len(),
        report.coexistence.yielded.len(),
    );
    std::fs::write(&marker, body).map_err(|error| {
        format!(
            "cannot write aot cache marker {}: {error}",
            marker.display()
        )
    })?;
    Ok(marker)
}

/// Default number of mod jars lifted to native `.o` files at drop-in
/// boot: small enough for a fast `<2s` smoke, configurable via
/// `--aot-limit <n>` (`0` = marker-only, no compilation).
pub const DEFAULT_AOT_COMPILE_LIMIT: usize = 4;

/// Exact live AOT compilation outcome of one drop-in boot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AotCompileStats {
    /// Jars whose methods were compiled into a native `.o` on this
    /// boot (a warm-cache hit counts too: the jar was served from
    /// disk without recompilation).
    pub jars_compiled: usize,
    /// Methods emitted across those `.o` files.
    pub methods_compiled: usize,
    /// Jars served from the warm disk cache (`== jars_compiled` on a
    /// pure warm reboot).
    pub cache_hits: usize,
    /// Total emitted `.o` bytes across compiled jars.
    pub total_o_bytes: usize,
    /// Classes skipped by the MC Hyper Trumps suppression filter.
    pub classes_suppressed: usize,
    /// Native symbols indexed in the O(1) `MCHAOT01` `AotSymbolManifest`.
    pub manifest_symbols: usize,
}

/// Pure-Rust FIPS 180-4 SHA-256 (content addressing for the AOT disk
/// cache; `mchyper-ir` is not a direct dependency of this crate).
fn sha256_digest(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    let mut w = [0u32; 64];
    for chunk in msg.as_chunks::<64>().0 {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Merges all canonical MC Hyper C-ABI host hooks (`default_host_hooks`,
/// `mc_thunk_hooks`, `opt_host_hooks`, and full extended stdlib,
/// capability, energy, fluid, redstone, and BlockEntity hooks `1..=563`).
fn all_mc_host_hooks() -> Vec<(u32, *const u8)> {
    register_mc_and_extended_hooks(
        merge_host_hooks(&[default_host_hooks(), mc_thunk_hooks()]),
        opt_host_hooks(),
        register_all_extended_hooks(),
    )
}

/// Builds a [`HookSymbolTable`] registering every C-ABI host hook pointer
/// (`default_host_hooks`, `mc_thunk_hooks`, `opt_host_hooks`, and extended
/// stdlib/capability/energy/fluid/redstone hooks `1..=563`) for zero-Cranelift
/// [`CachedObjectExecutor`] loading.
#[must_use]
pub fn build_mc_hook_symbol_table() -> HookSymbolTable {
    let merged = all_mc_host_hooks();
    let mut table = HookSymbolTable::new();
    table.insert_ptr_hooks(&merged);
    table
}

/// Lifts up to `aot_compile_limit` real mod jars from
/// `<pack_dir>/mods/` (read-only) to native `.o` files and the O(1)
/// `MCHAOT01` [`AotSymbolManifest`] in the *external* `cache_dir` via
/// [`mchyper_aot::object_aot::compile_pack_with_manifest`], which
/// compiles jars in parallel across CPU cores, content-addressed by
/// artifact hash + Server Map hash + the MC Hyper Trumps suppression
/// set (`CoexistencePlan.suppressed_mixin_entries`). Warm jars and the
/// `manifest.mchaot` index are served from disk with no
/// recompilation, so a reboot is instant hits. `limit == 0` is
/// marker-only; a pack-level AOT failure fails soft to zero stats so
/// boot never dies on one bad jar.
fn compile_pack_aot(
    pack_dir: &Path,
    report: &DropInReport,
    cache_dir: &Path,
    aot_compile_limit: usize,
) -> (AotCompileStats, AotSymbolManifest) {
    if aot_compile_limit == 0 {
        return (AotCompileStats::default(), AotSymbolManifest::new());
    }
    let mut jar_paths = Vec::new();
    collect_files_with_suffix(&pack_dir.join("mods"), ".jar", &mut jar_paths);
    jar_paths.truncate(aot_compile_limit);
    if jar_paths.is_empty() {
        return (AotCompileStats::default(), AotSymbolManifest::new());
    }
    let suppressed = &report.coexistence.suppressed_mixin_entries;
    let mut map_seed = String::from("mchyper-dropin-aot-v1\n");
    for entry in suppressed {
        map_seed.push_str(entry);
        map_seed.push('\n');
    }
    let map_hash = sha256_digest(map_seed.as_bytes());
    let request = PackAotRequest {
        jar_paths,
        cache_dir: cache_dir.to_path_buf(),
        map_hash,
        suppressed_classes: suppressed.clone(),
        threads: 0,
    };
    match compile_pack_with_manifest(&request) {
        Ok((summary, manifest)) => {
            let stats = AotCompileStats {
                jars_compiled: summary.jars_compiled_cold + summary.jars_cache_hit,
                methods_compiled: summary.methods_compiled,
                cache_hits: summary.jars_cache_hit,
                total_o_bytes: summary.total_object_bytes,
                classes_suppressed: summary.classes_suppressed,
                manifest_symbols: manifest.len(),
            };
            (stats, manifest)
        }
        Err(error) => {
            eprintln!("pack AOT failed soft (continuing boot): {error}");
            (AotCompileStats::default(), AotSymbolManifest::new())
        }
    }
}

/// Loads every parseable `plugins/*.jar` descriptor under `pack_dir`
/// (bytes read strictly read-only — nothing inside the pack is ever
/// written), resolves topological load order via
/// [`PluginRegistry::register_all`], and builds the live
/// `plugin_commands` map (command name and every alias -> response
/// text naming the owning plugin). Jars without a parseable
/// descriptor are skipped; a batch that fails load-order resolution
/// (missing hard dependency / cycle / duplicate) loads nothing
/// (fail-closed, matching the bridge contract). Returns
/// `(loaded_plugins, plugin_commands)`.
fn load_pack_plugin_commands(pack_dir: &Path) -> (usize, BTreeMap<String, String>) {
    let mut jar_paths = Vec::new();
    collect_files_with_suffix(&pack_dir.join("plugins"), ".jar", &mut jar_paths);
    let mut descriptors = Vec::new();
    for jar_path in &jar_paths {
        let Ok(bytes) = std::fs::read(jar_path) else {
            continue;
        };
        if let Ok(descriptor) = parse_plugin_jar(&bytes) {
            descriptors.push(descriptor);
        }
    }
    if descriptors.is_empty() {
        return (0, BTreeMap::new());
    }
    let mut registry = PluginRegistry::new();
    if registry.register_all(descriptors).is_err() {
        return (0, BTreeMap::new());
    }
    let loaded_plugins = registry.descriptors().len();
    let mut commands: BTreeMap<String, String> = BTreeMap::new();
    for descriptor in registry.descriptors() {
        for command in &descriptor.commands {
            let response = if command.description.is_empty() {
                format!("plugin {} handled /{}", descriptor.name, command.name)
            } else {
                format!("{}: {}", descriptor.name, command.description)
            };
            for name in std::iter::once(&command.name).chain(command.aliases.iter()) {
                let key = name.trim_start_matches('/').to_ascii_lowercase();
                if !key.is_empty() {
                    commands.entry(key).or_insert_with(|| response.clone());
                }
            }
        }
    }
    (loaded_plugins, commands)
}

/// Options for booting a drop-in Vanilla 1.21.1 session via
/// [`start_dropin_vanilla_with_options`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropInVanillaOptions {
    /// Optional bind address override (defaults to `0.0.0.0:<server-port>`).
    pub bind_override: Option<String>,
    /// External cache directory for AOT `.o` files and `MCHREG01` content
    /// registry caches (must lie outside the pack folder; defaults to
    /// `.runs/aot-cache`).
    pub aot_cache_dir: Option<PathBuf>,
    /// Optional external `--world` `.mca` directory to stream instead of
    /// the pack's own `<level-name>` directory.
    pub world_override: Option<PathBuf>,
    /// Maximum number of mod jars to AOT-compile (`0` = marker-only).
    pub aot_compile_limit: usize,
    /// Enable `MCHREG01` cached content-registry extraction and live
    /// NeoForge/Fabric sync + `/recipes` lookups (`--sync-content`).
    /// Enabled by default.
    pub sync_content: bool,
    /// Opt-in atomic Copy-On-Write `.mca` persistence for player block
    /// breaks and places (`--save-world`). Default `false` (strictly
    /// read-only).
    pub save_world: bool,
    /// Explicit application jars replace automatic Fabric discovery in mods/.
    pub mod_jars: Vec<PathBuf>,
    /// Directories of jars indexed lazily by `PlatformClassIndex` so
    /// unshimmed sibling mod and platform library classes lift on demand.
    /// Explicit jar mode also indexes siblings in `<pack_dir>/mods`.
    pub platform_lib_dirs: Vec<PathBuf>,
}

impl Default for DropInVanillaOptions {
    fn default() -> Self {
        Self {
            bind_override: None,
            aot_cache_dir: None,
            world_override: None,
            aot_compile_limit: DEFAULT_AOT_COMPILE_LIMIT,
            sync_content: true,
            save_world: false,
            mod_jars: Vec::new(),
            platform_lib_dirs: Vec::new(),
        }
    }
}

/// Extended options for booting a drop-in server via [`start_dropin_with_options`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropInOptions {
    /// Optional bind address override (defaults to `0.0.0.0:<server-port>`).
    pub bind_override: Option<String>,
    /// External cache directory for AOT `.o` files, `MCHREG01` content
    /// registry caches, and external auto-map JSONL output (must lie outside
    /// the pack folder; defaults to `.runs/aot-cache`).
    pub aot_cache_dir: Option<PathBuf>,
    /// Optional external `--world` `.mca` directory to stream instead of
    /// the pack's own `<level-name>` directory.
    pub world_override: Option<PathBuf>,
    /// Maximum number of mod jars to AOT-compile (`0` = marker-only).
    pub aot_compile_limit: usize,
    /// Enable `MCHREG01` cached content-registry extraction and live
    /// NeoForge/Fabric sync + `/recipes` lookups (`--sync-content`).
    /// Enabled by default.
    pub sync_content: bool,
    /// Opt-in atomic Copy-On-Write `.mca` persistence for player block
    /// breaks and places (`--save-world`). Default `false` (strictly
    /// read-only).
    pub save_world: bool,
    /// Enable live multiplayer visibility, survival status, and chat broadcast.
    pub multiplayer_visibility: bool,
    /// Maximum number of pack jars to scan for external F1–F12 Server Map
    /// auto-generation (`0` = disabled, default).
    pub auto_map_limit: usize,
    /// Opt-in background live tick interval in milliseconds (`None` = disabled).
    pub live_tick_interval_ms: Option<u64>,
    /// Explicit application jars replace automatic Fabric discovery in mods/.
    pub mod_jars: Vec<PathBuf>,
    /// Directories of jars indexed lazily by `PlatformClassIndex` so
    /// unshimmed sibling mod and platform library classes lift on demand.
    /// Explicit jar mode also indexes siblings in `<pack_dir>/mods`.
    pub platform_lib_dirs: Vec<PathBuf>,
}

impl Default for DropInOptions {
    fn default() -> Self {
        Self {
            bind_override: None,
            aot_cache_dir: None,
            world_override: None,
            aot_compile_limit: DEFAULT_AOT_COMPILE_LIMIT,
            sync_content: true,
            save_world: false,
            multiplayer_visibility: false,
            auto_map_limit: 0,
            live_tick_interval_ms: None,
            mod_jars: Vec::new(),
            platform_lib_dirs: Vec::new(),
        }
    }
}

impl From<DropInVanillaOptions> for DropInOptions {
    fn from(opts: DropInVanillaOptions) -> Self {
        Self {
            bind_override: opts.bind_override,
            aot_cache_dir: opts.aot_cache_dir,
            world_override: opts.world_override,
            aot_compile_limit: opts.aot_compile_limit,
            sync_content: opts.sync_content,
            save_world: opts.save_world,
            mod_jars: opts.mod_jars,
            platform_lib_dirs: opts.platform_lib_dirs,
            ..Self::default()
        }
    }
}

/// Alias for [`DropInVanillaSession`] on the unified drop-in path.
pub type DropInServer = DropInVanillaSession;

/// A live exact-Vanilla 1.21.1 session booted drop-in on an existing
/// pack folder: read-only against the pack, configured from its
/// `server.properties`, with the structural coexistence plan, extracted
/// [`PackContentRegistry`], [`NativeModExecutor`] + [`McRuntime`], and
/// an external AOT-cache readiness record attached.
pub struct DropInVanillaSession {
    report: DropInReport,
    server: VanillaSessionServer,
    aot_cache_dir: PathBuf,
    aot_cache_marker: PathBuf,
    aot_stats: AotCompileStats,
    aot_manifest: AotSymbolManifest,
    aot_compile_limit: usize,
    world_override: Option<PathBuf>,
    loaded_plugins: usize,
    plugin_commands: BTreeMap<String, String>,
    content_registry: Arc<PackContentRegistry>,
    /// Whether the `MCHREG01` content registry was served from warm cache.
    pub content_cache_hit: bool,
    /// Total blocks registered in the loaded pack content registry.
    pub content_blocks: usize,
    /// Total items registered in the loaded pack content registry.
    pub content_items: usize,
    /// Total recipes indexed in the loaded pack content registry.
    pub content_recipes: usize,
    /// Number of recipes removed by KubeJS server scripts at boot.
    pub kubejs_recipes_removed: usize,
    /// Number of recipes added by KubeJS server scripts at boot.
    pub kubejs_recipes_added: usize,
    /// Whether `--save-world` atomic CoW `.mca` persistence is enabled.
    pub save_world: bool,
    /// Whether live multiplayer visibility (`--multiplayer`) is enabled.
    pub multiplayer_visibility: bool,
    native_executor: NativeModExecutor,
    cached_executor: Option<Arc<Mutex<CachedObjectExecutor>>>,
    mc_runtime: McRuntime,
    auto_map_summary: Option<AutoMapSummary>,
    auto_map_jsonl_path: Option<PathBuf>,
    auto_map_cache_hit: bool,
    mod_jars: Vec<PathBuf>,
}

impl DropInVanillaSession {
    /// The read-only inspection report (properties + coexistence).
    pub fn report(&self) -> &DropInReport {
        &self.report
    }

    /// The underlying exact-Vanilla session server.
    pub fn server(&self) -> &VanillaSessionServer {
        &self.server
    }

    /// The bound listen address.
    pub fn addr(&self) -> SocketAddr {
        self.server.addr()
    }

    /// External directory holding the AOT disk-cache readiness record.
    pub fn aot_cache_dir(&self) -> &Path {
        &self.aot_cache_dir
    }

    /// Readiness marker written into [`Self::aot_cache_dir`].
    pub fn aot_cache_marker(&self) -> &Path {
        &self.aot_cache_marker
    }

    /// Number of `plugins/*.jar` descriptors loaded via the plugin
    /// bridge at boot (topological load order).
    pub fn loaded_plugins(&self) -> usize {
        self.loaded_plugins
    }

    /// Plugin command/alias handlers registered into the live
    /// session (command name -> response text naming its plugin).
    pub fn plugin_commands(&self) -> &BTreeMap<String, String> {
        &self.plugin_commands
    }

    /// Live AOT compilation outcome for this boot.
    pub fn aot_stats(&self) -> AotCompileStats {
        self.aot_stats
    }

    /// Jars compiled (or served warm from disk) into native `.o`
    /// files at this boot.
    pub fn aot_jars_compiled(&self) -> usize {
        self.aot_stats.jars_compiled
    }

    /// Methods emitted into native `.o` files at this boot.
    pub fn aot_methods_compiled(&self) -> usize {
        self.aot_stats.methods_compiled
    }

    /// Jars loaded straight from the warm AOT disk cache.
    pub fn aot_cache_hits(&self) -> usize {
        self.aot_stats.cache_hits
    }

    /// Total native `.o` bytes produced/served at this boot.
    pub fn aot_total_o_bytes(&self) -> usize {
        self.aot_stats.total_o_bytes
    }

    /// Classes skipped by the MC Hyper Trumps suppression filter.
    pub fn aot_classes_suppressed(&self) -> usize {
        self.aot_stats.classes_suppressed
    }

    /// Number of native symbols indexed in the O(1) `MCHAOT01` manifest.
    pub fn aot_manifest_symbols(&self) -> usize {
        self.aot_manifest.len()
    }

    /// O(1) `MCHAOT01` [`AotSymbolManifest`] produced or reused at boot.
    pub fn aot_manifest(&self) -> &AotSymbolManifest {
        &self.aot_manifest
    }

    /// Jar compile limit in effect (`0` = marker-only).
    pub fn aot_compile_limit(&self) -> usize {
        self.aot_compile_limit
    }

    /// External `--world` override paired with this pack, if any.
    pub fn world_override(&self) -> Option<&Path> {
        self.world_override.as_deref()
    }

    /// Custom channels negotiated with connecting clients during
    /// Configuration (see [`VanillaSessionServer::negotiated_channels`]).
    pub fn negotiated_channels(&self) -> Vec<String> {
        self.server.negotiated_channels()
    }

    /// Extracted pack content registry (blocks, items, recipes, tags).
    pub fn content_registry(&self) -> &PackContentRegistry {
        &self.content_registry
    }

    /// Whether the `MCHREG01` content registry loaded from warm cache.
    pub fn content_cache_hit(&self) -> bool {
        self.content_cache_hit
    }

    /// Number of blocks in the loaded content registry.
    pub fn content_blocks(&self) -> usize {
        self.content_blocks
    }

    /// Number of items in the loaded content registry.
    pub fn content_items(&self) -> usize {
        self.content_items
    }

    /// Number of recipes in the loaded content registry.
    pub fn content_recipes(&self) -> usize {
        self.content_recipes
    }

    /// Number of recipes removed by KubeJS server scripts at boot.
    pub fn kubejs_recipes_removed(&self) -> usize {
        self.kubejs_recipes_removed
    }

    /// Number of recipes added by KubeJS server scripts at boot.
    pub fn kubejs_recipes_added(&self) -> usize {
        self.kubejs_recipes_added
    }

    /// Whether `--save-world` atomic CoW `.mca` persistence is enabled.
    pub fn save_world(&self) -> bool {
        self.save_world
    }

    /// Whether live multiplayer visibility (`--multiplayer`) is enabled.
    pub fn multiplayer_visibility(&self) -> bool {
        self.multiplayer_visibility
    }

    /// Live Cranelift-backed native mod executor bound to this pack's
    /// MC Hyper Trumps suppression list and full host hook table.
    pub fn native_executor(&self) -> &NativeModExecutor {
        &self.native_executor
    }

    /// Mutable access to [`Self::native_executor`].
    pub fn native_executor_mut(&mut self) -> &mut NativeModExecutor {
        &mut self.native_executor
    }

    /// Number of native symbols indexed by the lazy zero-Cranelift
    /// [`CachedObjectExecutor`], or `0` when no manifest was opened.
    pub fn cached_executor_symbols(&self) -> usize {
        self.cached_executor
            .as_ref()
            .and_then(|exec| exec.lock().ok())
            .map_or(0, |exec| exec.symbol_count())
    }

    /// Number of `.o` files lazily loaded into W^X executable memory
    /// by [`Self::cached_executor`] so far.
    pub fn cached_executor_loaded_objects(&self) -> usize {
        self.cached_executor
            .as_ref()
            .and_then(|exec| exec.lock().ok())
            .map_or(0, |exec| exec.loaded_object_count())
    }

    /// Lazy zero-Cranelift [`CachedObjectExecutor`] opened over the
    /// pack's `manifest.mchaot` when available.
    pub fn cached_executor(&self) -> Option<&Arc<Mutex<CachedObjectExecutor>>> {
        self.cached_executor.as_ref()
    }

    /// Live pure-Rust [`McRuntime`] backing native mod execution.
    pub fn mc_runtime(&self) -> &McRuntime {
        &self.mc_runtime
    }

    /// Summary of external F1–F12 Server Map auto-generation when
    /// `DropInOptions::auto_map_limit > 0`, or `None` when disabled.
    pub fn auto_map_summary(&self) -> Option<&AutoMapSummary> {
        self.auto_map_summary.as_ref()
    }

    /// External JSONL file path produced by F1–F12 auto-map generation
    /// inside `aot_cache_dir`, or `None` when disabled.
    pub fn auto_map_jsonl_path(&self) -> Option<&Path> {
        self.auto_map_jsonl_path.as_deref()
    }

    /// Whether the fingerprinted F1–F12 Server Map auto-map was served
    /// from the warm external disk cache on this boot.
    #[must_use]
    pub fn auto_map_cache_hit(&self) -> bool {
        self.auto_map_cache_hit
    }

    /// Mutable access to [`Self::mc_runtime`].
    pub fn mc_runtime_mut(&mut self) -> &mut McRuntime {
        &mut self.mc_runtime
    }

    /// Steps every loaded native mod handler for `ticks` server ticks
    /// against [`Self::mc_runtime`] with zero JVM.
    pub fn step_native_mod_ticks(&mut self, ticks: u64) -> Vec<TickStepReport> {
        let mut reports = Vec::with_capacity(usize::try_from(ticks).unwrap_or(0).min(1024));
        for _ in 0..ticks {
            reports.push(self.native_executor.step_tick(&mut self.mc_runtime));
        }
        reports
    }

    /// Startup banner: coexistence plan plus listen readiness.
    #[must_use]
    pub fn banner(&self) -> String {
        let mod_be_suffix = if self.mod_jars.is_empty() {
            String::new()
        } else {
            let stats = self.server.mod_be_stats();
            format!(
                " mod_be_jars={} mod_be_classes={} mod_be_targets={}",
                stats.loaded_jars, stats.loaded_classes, stats.discovered_tick_targets
            )
        };
        format!(
            "{}\nmchyper-server listening on {} (pure Rust, zero JVM, drop-in pack, vanilla session) loaded_plugins={} plugin_commands={} aot_cache={} aot_jars={} aot_methods={} aot_cache_hits={} aot_o_bytes={} aot_classes_suppressed={} aot_manifest_symbols={} content_cache_hit={} content_blocks={} content_items={} content_recipes={} kubejs_removed={} kubejs_added={} save_world={} multiplayer={} auto_map_cache_hit={}{mod_be_suffix}",
            format_coexistence_banner(&self.report),
            self.server.addr(),
            self.loaded_plugins,
            self.plugin_commands.len(),
            self.aot_cache_dir.display(),
            self.aot_stats.jars_compiled,
            self.aot_stats.methods_compiled,
            self.aot_stats.cache_hits,
            self.aot_stats.total_o_bytes,
            self.aot_stats.classes_suppressed,
            self.aot_manifest.len(),
            self.content_cache_hit,
            self.content_blocks,
            self.content_items,
            self.content_recipes,
            self.kubejs_recipes_removed,
            self.kubejs_recipes_added,
            self.save_world,
            self.multiplayer_visibility,
            self.auto_map_cache_hit,
        )
    }

    /// Stops the session server and joins its accept thread.
    pub fn shutdown(self) {
        self.server.shutdown();
    }
}

/// Boots the unified drop-in vanilla runtime on an existing pack
/// folder (`--serve --pack <dir> --vanilla`): MOTD, max-players,
/// compression threshold, and level name are inherited from
/// `server.properties`, the coexistence plan is computed during
/// inspection, and AOT-cache readiness is recorded in `.runs/aot-cache`
/// relative to the current directory — never inside the pack. The
/// pack folder is never written: a chunk-less pack world streams from
/// a procedural temp world.
pub fn start_dropin_vanilla_server(
    dir: &Path,
    bind_override: Option<&str>,
) -> Result<DropInVanillaSession, String> {
    start_dropin_vanilla_server_with_cache(dir, bind_override, None)
}

/// [`start_dropin_vanilla_server`] with an explicit external AOT
/// cache directory (must lie outside the pack folder). Live AOT
/// compilation runs with the default limit
/// ([`DEFAULT_AOT_COMPILE_LIMIT`]).
pub fn start_dropin_vanilla_server_with_cache(
    dir: &Path,
    bind_override: Option<&str>,
    aot_cache_dir: Option<&Path>,
) -> Result<DropInVanillaSession, String> {
    start_dropin_vanilla_server_with_options(
        dir,
        bind_override,
        aot_cache_dir,
        None,
        DEFAULT_AOT_COMPILE_LIMIT,
    )
}

/// Full drop-in vanilla boot: [`start_dropin_vanilla_server_with_cache`]
/// plus an optional external `--world` override (an existing `.mca`
/// directory opened strictly read-safely and streamed to joining
/// clients, instead of the pack's own level folder) and an explicit
/// `aot_compile_limit` (jars lifted to native `.o` files, `0` =
/// marker-only). Real mod jars compile into the external cache dir —
/// never inside the pack — with exact stats on the session.
pub fn start_dropin_vanilla_server_with_options(
    dir: &Path,
    bind_override: Option<&str>,
    aot_cache_dir: Option<&Path>,
    world_override: Option<&Path>,
    aot_compile_limit: usize,
) -> Result<DropInVanillaSession, String> {
    start_dropin_vanilla_with_options(
        dir,
        DropInVanillaOptions {
            bind_override: bind_override.map(str::to_string),
            aot_cache_dir: aot_cache_dir.map(Path::to_path_buf),
            world_override: world_override.map(Path::to_path_buf),
            aot_compile_limit,
            sync_content: true,
            save_world: false,
            mod_jars: Vec::new(),
            platform_lib_dirs: Vec::new(),
        },
    )
}

/// Full drop-in vanilla boot configured by [`DropInVanillaOptions`]:
/// warm `MCHREG01` content-registry cache (stored externally under
/// `cache_dir`), parallel AOT compilation, optional external `--world`,
/// and opt-in `--save-world` atomic CoW `.mca` flushing.
pub fn start_dropin_vanilla_with_options(
    dir: &Path,
    options: DropInVanillaOptions,
) -> Result<DropInVanillaSession, String> {
    let mut opts = DropInOptions::from(options);
    opts.multiplayer_visibility = false;
    start_dropin_core(dir, opts)
}

/// [`start_dropin_vanilla_with_options`] with live multiplayer visibility,
/// survival status packets, and broadcast chat enabled (`multiplayer_visibility: true`).
pub fn start_dropin_vanilla_multiplayer(
    dir: &Path,
    options: DropInVanillaOptions,
) -> Result<DropInVanillaSession, String> {
    let mut opts = DropInOptions::from(options);
    opts.multiplayer_visibility = true;
    start_dropin_core(dir, opts)
}

/// Full drop-in boot configured by [`DropInOptions`], supporting external
/// Server Map auto-generation (`auto_map_limit`) and background ticking
/// (`live_tick_interval_ms`).
pub fn start_dropin_with_options(
    dir: &Path,
    options: DropInOptions,
) -> Result<DropInServer, String> {
    start_dropin_core(dir, options)
}

fn start_dropin_core(
    dir: &Path,
    options: DropInOptions,
) -> Result<DropInVanillaSession, String> {
    let selection = if options.mod_jars.is_empty() {
        Some(discover_server_jars(dir, &pack_cache_dir(dir, options.aot_cache_dir.clone()))?)
    } else {
        None
    };
    start_selected_pack(dir, options, selection)
}

/// Jars the installed loader would select, and whether they are Fabric's.
struct ServerSelection {
    jars: Vec<PathBuf>,
    fabric: bool,
    /// Stock construction order for a NeoForge selection.
    order: Option<Vec<mchyper_mmt::neoforge_discovery::OrderedMod>>,
}

/// Fabric jars when any are installed, otherwise the stock NeoForge
/// selection for a NeoForge server install (nested jars are written to the
/// cache, never into the server folder). Stock loading errors stop the launch.
fn discover_server_jars(dir: &Path, cache_dir: &Path) -> Result<ServerSelection, String> {
    let mods = dir.join("mods");
    let fabric = mchyper_mmt::dep_graph::discover_fabric_server_jars(&mods)
        .map_err(|error| format!("Fabric discovery in {}: {error}", mods.display()))?;
    if !fabric.is_empty() {
        return Ok(ServerSelection { jars: fabric, fabric: true, order: None });
    }
    use mchyper_mmt::neoforge_discovery::{construction_order, discover_neoforge_mods, neoforge_server_install};
    let Some((version, universal)) = neoforge_server_install(dir) else {
        return Ok(ServerSelection { jars: Vec::new(), fabric: true, order: None });
    };
    let mut clock = PhaseClock::start();
    let report = discover_neoforge_mods(&mods, &[universal], &["minecraft"])
        .map_err(|error| format!("NeoForge {version} discovery in {}: {error}", mods.display()))?;
    for path in &report.service_jars {
        eprintln!("neoforge discovery: launcher service not executed: {}", path.display());
    }
    for warning in &report.warnings {
        eprintln!("neoforge discovery: {warning}");
    }
    if !report.errors.is_empty() {
        return Err(format!("NeoForge {version} discovery: {}", report.errors.join("; ")));
    }
    let order = construction_order(&report, dir).map_err(|error| format!("NeoForge {version} mod sorting: {error}"))?;
    let jars = report
        .materialize(&cache_dir.join("jarjar"))
        .map_err(|error| format!("NeoForge {version} nested jars: {error}"))?;
    clock.lap("NeoForge discovery");
    println!(
        "neoforge discovery: {version} selected {} files ({} nested)",
        jars.len(),
        report.files.iter().filter(|f| f.path.is_none()).count()
    );
    Ok(ServerSelection { jars, fabric: false, order: Some(order) })
}

/// Startup stage timings on stderr, so every launch shows where time went.
struct PhaseClock(std::time::Instant);

impl PhaseClock {
    fn start() -> Self {
        Self(std::time::Instant::now())
    }
    fn lap(&mut self, label: &str) {
        eprintln!("session phase: {label} in {} ms", self.0.elapsed().as_millis());
        self.0 = std::time::Instant::now();
    }
}

fn pack_cache_dir(dir: &Path, requested: Option<PathBuf>) -> PathBuf {
    requested.unwrap_or_else(|| {
        let default = PathBuf::from(".runs/aot-cache");
        if path_is_inside(&default, dir) || absolutize_lexical(&default) == absolutize_lexical(dir) {
            // Operators normally launch from inside the server folder.
            std::env::home_dir().unwrap_or_default().join(".mmt/mc-hyper/aot-cache")
        } else {
            default
        }
    })
}

/// A bare pack launch otherwise serves the legacy protocol. Select the
/// Minecraft session when the installed loader selects server-side jars.
pub fn start_if_modded_pack(
    dir: &Path,
    options: DropInOptions,
) -> Result<Option<DropInVanillaSession>, String> {
    if !options.mod_jars.is_empty() {
        return start_dropin_core(dir, options).map(Some);
    }
    let selection = discover_server_jars(dir, &pack_cache_dir(dir, options.aot_cache_dir.clone()))?;
    if selection.jars.is_empty() {
        return Ok(None);
    }
    start_selected_pack(dir, options, Some(selection)).map(Some)
}

fn start_selected_pack(
    dir: &Path,
    options: DropInOptions,
    mut discovered: Option<ServerSelection>,
) -> Result<DropInVanillaSession, String> {
    let multiplayer_visibility = options.multiplayer_visibility;
    let mut clock = PhaseClock::start();
    let cache_dir = pack_cache_dir(dir, options.aot_cache_dir);
    let report = inspect_pack_dir(dir, None)?;
    clock.lap("inspected pack");
    let properties = report.properties.clone();
    let marker = record_aot_cache_readiness(dir, &report, &cache_dir)?;
    let (auto_map_summary, auto_map_jsonl_path, auto_map_cache_hit) = if options.auto_map_limit > 0
    {
        let cached =
            load_or_generate_pack_auto_map(dir, &cache_dir, options.auto_map_limit, true)
                .map_err(|error| format!("auto-map generation failed: {error}"))?;
        let summary = cached.summary.unwrap_or_else(|| {
            let mut family_counts = BTreeMap::new();
            for row in cached.corpus.rows() {
                *family_counts
                    .entry(family_code(row.family).to_string())
                    .or_insert(0) += 1;
            }
            AutoMapSummary {
                jars_scanned: 0,
                methods_scanned: 0,
                rows_generated: cached.corpus.len(),
                classes_suppressed: report.coexistence.suppressed_mixin_entries.len(),
                family_counts,
                elapsed_ms: cached.elapsed_ms,
            }
        });
        (Some(summary), Some(cached.jsonl_path), cached.cache_hit)
    } else {
        (None, None, false)
    };
    // Live native AOT: lift + compile up to `aot_compile_limit` real
    // mod jars from mods/ into ELF/COFF .o files + `manifest.mchaot`
    // in the external cache (suppressed perf-mixin classes skipped). A
    // warm cache makes a reboot of the same pack ~0 ms hits.
    let (aot_stats, aot_manifest) =
        compile_pack_aot(dir, &report, &cache_dir, options.aot_compile_limit);
    let cached_executor = if options.aot_compile_limit > 0 && aot_stats.manifest_symbols > 0 {
        match CachedObjectExecutor::open(&cache_dir, build_mc_hook_symbol_table()) {
            // `CachedObjectExecutor` holds `region::Allocation` handles; keep
            // the `Arc<Mutex<_>>` API shape required by callers.
            #[allow(clippy::arc_with_non_send_sync)]
            Ok(executor) => Some(Arc::new(Mutex::new(executor))),
            Err(error) => {
                eprintln!("cached object executor failed soft (continuing boot): {error}");
                None
            }
        }
    } else {
        None
    };
    // Live native mod executor + pure-Rust McRuntime: loads up to
    // `aot_compile_limit` mod jars safely, enforcing MC Hyper Trumps
    // suppression before Cranelift compilation.
    let hooks = all_mc_host_hooks();
    let mut native_executor =
        NativeModExecutor::with_host_hooks(report.coexistence.suppressed_mixin_entries.clone(), hooks);
    if options.aot_compile_limit > 0 {
        let mut jar_paths = Vec::new();
        collect_files_with_suffix(&dir.join("mods"), ".jar", &mut jar_paths);
        jar_paths.truncate(options.aot_compile_limit);
        for jar_path in &jar_paths {
            if let Err(error) = native_executor.load_jar_safe(jar_path, 32) {
                eprintln!(
                    "native mod executor skipped jar {} (continuing boot): {error}",
                    jar_path.display()
                );
            }
        }
    }
    clock.lap("native AOT and executor");
    let mc_runtime = McRuntime::new();
    let registry_cache_dir = cache_dir.join("content-registry");
    let (
        content_registry,
        content_cache_hit,
        kubejs_recipes_removed,
        kubejs_recipes_added,
        sync_registry,
    ) = if options.sync_content {
        let base_jars = discover_vanilla_base_jars(Some(dir), &options.platform_lib_dirs);
        let (mut registry, hit) = match load_or_extract_pack_content_registry_with_base_jars(
            dir,
            &base_jars,
            &registry_cache_dir,
        ) {
            Ok(cached) => (cached.registry, cached.cache_hit),
            Err(error) => {
                eprintln!("pack content registry cache failed soft (continuing boot): {error}");
                (PackContentRegistry::default(), false)
            }
        };
        let (removed, added) = if dir.join("kubejs").join("server_scripts").is_dir() {
            match apply_kubejs_scripts(dir, &mut registry) {
                Ok(kubejs_report) => (kubejs_report.recipes_removed, kubejs_report.recipes_added),
                Err(error) => {
                    eprintln!("kubejs recipe patcher failed soft (continuing boot): {error}");
                    (0, 0)
                }
            }
        } else {
            (0, 0)
        };
        let registry = Arc::new(registry);
        let sync = Some(Arc::clone(&registry));
        (registry, hit, removed, added, sync)
    } else {
        (Arc::new(PackContentRegistry::default()), false, 0, 0, None)
    };
    let content_blocks = content_registry.blocks.len();
    let content_items = content_registry.items.len();
    let content_recipes = content_registry.recipes.len();
    let extra_server_configs = discover_dynamic_item_server_configs(dir, &content_registry);
    clock.lap("content registry");
    // Live plugin bridge: parse plugins/*.jar read-only, resolve
    // load order, register commands into the vanilla session.
    let (loaded_plugins, plugin_commands) = load_pack_plugin_commands(dir);
    let effective_world_dir = options
        .world_override
        .as_deref()
        .map_or_else(|| report.world_dir.clone(), Path::to_path_buf);
    let mut extra_platform_dirs = options.platform_lib_dirs.clone();
    for base_jar in mchyper_mmt::content_registry::discover_vanilla_base_jars(Some(dir), &[]) {
        if let Some(parent) = base_jar.parent() {
            let parent_buf = parent.to_path_buf();
            if !extra_platform_dirs.contains(&parent_buf) {
                extra_platform_dirs.push(parent_buf);
            }
        }
    }
    for lib_dir in mchyper_jvmrt::platform_loader::discover_loader_libraries_dirs() {
        if !extra_platform_dirs.contains(&lib_dir) {
            extra_platform_dirs.push(lib_dir);
        }
    }
    if let Some(jmods) = mchyper_jvmrt::platform_loader::discover_jmods_dir()
        && !extra_platform_dirs.contains(&jmods)
    {
        extra_platform_dirs.push(jmods);
    }
    let mut platform_lib_dirs =
        mchyper_jvmrt::platform_loader::discover_pack_class_dirs(dir, &extra_platform_dirs);
    // Do not let lazy linkage reach excluded client classes or disabled
    // subfolders through a second recursive index of the same mods folder.
    if discovered.is_some() {
        let mods = dir.join("mods");
        platform_lib_dirs.retain(|path| path != &mods);
    }
    let discovered_fabric = discovered.as_ref().is_some_and(|s| s.fabric);
    let neoforge = discovered.as_mut().and_then(|s| s.order.take()).map(|order| {
        crate::vanilla_session::NeoForgeSession {
            order,
            game_dir: dir.to_path_buf(),
            receipts: Some(
                std::env::var_os("MCHYPER_CONSTRUCTION_RECEIPTS")
                    .map_or_else(|| cache_dir.join("construction.tsv"), PathBuf::from),
            ),
        }
    });
    let mod_jars = discovered.map_or(options.mod_jars, |s| s.jars);
    let config = VanillaSessionConfig {
        mod_payloads: Vec::new(),
        bind_addr: options.bind_override.unwrap_or_else(|| {
            format!("0.0.0.0:{}", properties.server_port)
        }),
        motd: properties.motd.clone(),
        max_players: properties.max_players,
        compression_threshold: properties.network_compression_threshold,
        world_dir: Some(effective_world_dir),
        read_only_pack: true,
        plugin_commands: plugin_commands.clone(),
        desktop_join: true,
        spawn_pos: (0, 80, 0),
        content_registry: sync_registry,
        save_world: options.save_world,
        multiplayer_visibility,
        live_tick_interval_ms: options.live_tick_interval_ms,
        survival_broadcasts: false,
        mod_jars: mod_jars.clone(),
        discovered_fabric,
        fabric_game_dir: discovered_fabric.then(|| dir.to_path_buf()),
        neoforge,
        platform_lib_dirs,
        extra_server_configs,
    };
    clock.lap("session setup");
    let server =
        VanillaSessionServer::start_dropin(config, properties.view_distance).map_err(|error| error.to_string())?;
    Ok(DropInVanillaSession {
        report,
        server,
        aot_cache_dir: cache_dir,
        aot_cache_marker: marker,
        aot_stats,
        aot_manifest,
        aot_compile_limit: options.aot_compile_limit,
        world_override: options.world_override,
        loaded_plugins,
        plugin_commands,
        content_registry,
        content_cache_hit,
        content_blocks,
        content_items,
        content_recipes,
        kubejs_recipes_removed,
        kubejs_recipes_added,
        save_world: options.save_world,
        multiplayer_visibility,
        native_executor,
        cached_executor,
        mc_runtime,
        auto_map_summary,
        auto_map_jsonl_path,
        auto_map_cache_hit,
        mod_jars,
    })
}
