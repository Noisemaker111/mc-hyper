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
use std::time::Instant;

use mchyper_aot::object_aot::AotDiskCache;
use mchyper_mmt::coexist::{ALL_FAMILIES, CoexistenceAction, CoexistencePlan, analyze_coexistence};
use mchyper_mmt::loader::{ModLoader, detect_mod_descriptor};
use mchyper_mmt::pack_import::{ServerPackProfile, inspect_existing_server};
use mchyper_mmt::plugin_bridge::{PluginRegistry, parse_plugin_jar};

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

    // Real structural profile + coexistence plan (strictly read-only;
    // per-jar bodies beyond wanted descriptor/mixin entries are never
    // retained). Zero mod/game names are inspected.
    let profile = inspect_existing_server(dir).map_err(|error| error.to_string())?;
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
    let report = inspect_pack_dir(dir, None)?;
    let properties = report.properties.clone();
    let world_dir = report.world_dir.clone();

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
    if path_is_inside(cache_dir, pack_dir) {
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

/// A live exact-Vanilla 1.21.1 session booted drop-in on an existing
/// pack folder: read-only against the pack, configured from its
/// `server.properties`, with the structural coexistence plan and an
/// external AOT-cache readiness record attached.
pub struct DropInVanillaSession {
    report: DropInReport,
    server: VanillaSessionServer,
    aot_cache_dir: PathBuf,
    aot_cache_marker: PathBuf,
    loaded_plugins: usize,
    plugin_commands: BTreeMap<String, String>,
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

    /// Startup banner: coexistence plan plus listen readiness.
    #[must_use]
    pub fn banner(&self) -> String {
        format!(
            "{}\nmchyper-server listening on {} (pure Rust, zero JVM, drop-in pack, vanilla session) loaded_plugins={} plugin_commands={} aot_cache={}",
            format_coexistence_banner(&self.report),
            self.server.addr(),
            self.loaded_plugins,
            self.plugin_commands.len(),
            self.aot_cache_dir.display(),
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
/// cache directory (must lie outside the pack folder).
pub fn start_dropin_vanilla_server_with_cache(
    dir: &Path,
    bind_override: Option<&str>,
    aot_cache_dir: Option<&Path>,
) -> Result<DropInVanillaSession, String> {
    let cache_dir =
        aot_cache_dir.map_or_else(|| PathBuf::from(".runs/aot-cache"), Path::to_path_buf);
    let report = inspect_pack_dir(dir, None)?;
    let properties = report.properties.clone();
    let marker = record_aot_cache_readiness(dir, &report, &cache_dir)?;
    // Live plugin bridge: parse plugins/*.jar read-only, resolve
    // load order, register commands into the vanilla session.
    let (loaded_plugins, plugin_commands) = load_pack_plugin_commands(dir);
    let config = VanillaSessionConfig {
        bind_addr: bind_override.map_or_else(
            || format!("0.0.0.0:{}", properties.server_port),
            str::to_string,
        ),
        motd: properties.motd.clone(),
        max_players: properties.max_players,
        compression_threshold: properties.network_compression_threshold,
        world_dir: Some(report.world_dir.clone()),
        read_only_pack: true,
        plugin_commands: plugin_commands.clone(),
        desktop_join: true,
    };
    let server =
        VanillaSessionServer::start_with_config(config).map_err(|error| error.to_string())?;
    Ok(DropInVanillaSession {
        report,
        server,
        aot_cache_dir: cache_dir,
        aot_cache_marker: marker,
        loaded_plugins,
        plugin_commands,
    })
}
