//! Existing-server drop-in inspector: strictly read-only structural
//! scan of a real server/modpack folder across eras (1.7.10-26.x,
//! Forge/NeoForge/Fabric/Quilt, Bukkit-family plugins). It parses
//! `server.properties`, scans `mods/` (`.jar` + `.java`) and
//! `plugins/` jars in parallel, and detects worlds/config/kubejs/
//! datapacks. Corrupt or legacy jars never panic: they are reported
//! with filename-derived fallback metadata.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use crate::loader::{detect_mod_descriptor, McVersion, ModLoader};
use crate::mixin::{parse_mixin_config_json, MixinConfig};

/// Parsed `server.properties`: known typed fields plus every raw key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerProperties {
    pub server_port: Option<u16>,
    pub level_name: Option<String>,
    pub motd: Option<String>,
    pub max_players: Option<u32>,
    pub view_distance: Option<u32>,
    pub simulation_distance: Option<u32>,
    pub network_compression_threshold: Option<i32>,
    pub online_mode: Option<bool>,
    pub level_seed: Option<String>,
    pub raw: BTreeMap<String, String>,
}

impl ServerProperties {
    /// Raw value for any key (custom keys are preserved verbatim).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.raw.get(key).map(String::as_str)
    }
}

/// Parses real `server.properties` text: `#`/`!` comments and blank
/// lines are skipped, `key=value` (also `:`) pairs fill the typed
/// fields when parseable and always land in `raw`.
pub fn parse_server_properties(text: &str) -> ServerProperties {
    let mut props = ServerProperties::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        let Some(eq) = line.find(['=', ':']) else {
            continue;
        };
        let key = line[..eq].trim().to_string();
        let value = line[eq + 1..].trim().to_string();
        match key.as_str() {
            "server-port" => props.server_port = value.parse().ok(),
            "level-name" => props.level_name = Some(value.clone()),
            "motd" => props.motd = Some(value.clone()),
            "max-players" => props.max_players = value.parse().ok(),
            "view-distance" => props.view_distance = value.parse().ok(),
            "simulation-distance" => props.simulation_distance = value.parse().ok(),
            "network-compression-threshold" => {
                props.network_compression_threshold = value.parse().ok();
            }
            "online-mode" => {
                props.online_mode = match value.to_ascii_lowercase().as_str() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            }
            "level-seed" => props.level_seed = Some(value.clone()),
            _ => {}
        }
        props.raw.insert(key, value);
    }
    props
}

/// Plugin platform family, by descriptor file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginKind {
    BukkitSpigot,
    Paper,
    BungeeCord,
    Velocity,
    Sponge,
}

impl PluginKind {
    /// Stable short label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::BukkitSpigot => "bukkit",
            Self::Paper => "paper",
            Self::BungeeCord => "bungee",
            Self::Velocity => "velocity",
            Self::Sponge => "sponge",
        }
    }
}

/// One plugin found in a jar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginEntry {
    pub name: String,
    pub version: String,
    pub main_class: String,
    pub kind: PluginKind,
    pub jar_file: String,
}

/// Structural summary of one installed jar (or `.java` source mod).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledJarInfo {
    pub file_name: String,
    pub loader: ModLoader,
    pub mod_id: String,
    pub version: String,
    pub mc_version: McVersion,
    pub mixin_configs: Vec<MixinConfig>,
    pub plugin: Option<PluginEntry>,
    /// Legacy 1.7.10/1.12.2 Forge coremod (manifest `FMLCorePlugin`
    /// or `TweakClass`).
    pub is_coremod: bool,
}

/// Profile of an existing server/modpack folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerPackProfile {
    pub root: PathBuf,
    pub properties: Option<ServerProperties>,
    pub detected_loader: ModLoader,
    pub detected_mc_version: McVersion,
    pub mods: Vec<InstalledJarInfo>,
    pub plugins: Vec<PluginEntry>,
    pub world_dirs: Vec<PathBuf>,
    pub has_config: bool,
    pub has_kubejs: bool,
    pub has_datapacks: bool,
}

/// Drop-in inspection failure (missing/non-directory root only;
/// individual corrupt jars never fail the inspection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    NotDirectory(PathBuf),
    Io(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotDirectory(p) => write!(f, "not a directory: {}", p.display()),
            Self::Io(msg) => write!(f, "io error: {msg}"),
        }
    }
}

impl std::error::Error for ImportError {}

// ------------------------------------------------------------ zip bits

fn u16le(bytes: &[u8], off: usize) -> Option<u16> {
    bytes
        .get(off..off + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32le(bytes: &[u8], off: usize) -> Option<u32> {
    bytes
        .get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

const MAX_ENTRY_BYTES: usize = 4 * 1024 * 1024;

fn is_wanted_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("meta-inf/versions/") {
        return false;
    }
    let base = lower.rsplit('/').next().unwrap_or(lower.as_str());
    matches!(
        base,
        "neoforge.mods.toml"
            | "mods.toml"
            | "fabric.mod.json"
            | "quilt.mod.json"
            | "mcmod.info"
            | "plugin.yml"
            | "paper-plugin.yml"
            | "bungee.yml"
            | "velocity-plugin.json"
            | "sponge_plugins.json"
            | "manifest.mf"
    ) || (lower.ends_with(".json") && lower.contains("mixin"))
}

/// Lenient central-directory reader extracting only wanted entries.
/// Returns `None` only when the zip structure itself is unreadable;
/// odd entries are skipped, never panicked on.
fn extract_wanted_entries(jar: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    if jar.len() < 22 {
        return None;
    }
    let window_start = jar.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    let mut pos = jar.len() - 22;
    loop {
        if u32le(jar, pos) == Some(0x0605_4b50) {
            let comment_len = usize::from(u16le(jar, pos + 20)?);
            if pos + 22 + comment_len <= jar.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == window_start {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd?;
    let count = usize::from(u16le(jar, eocd + 10)?);
    let mut cursor = u32le(jar, eocd + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        if u32le(jar, cursor)? != 0x0201_4b50 {
            return None;
        }
        let method = u16le(jar, cursor + 10)?;
        let compressed_size = u32le(jar, cursor + 20)? as usize;
        let uncompressed_size = u32le(jar, cursor + 24)? as usize;
        let name_len = usize::from(u16le(jar, cursor + 28)?);
        let extra_len = usize::from(u16le(jar, cursor + 30)?);
        let comment_len = usize::from(u16le(jar, cursor + 32)?);
        let local_offset = u32le(jar, cursor + 42)? as usize;
        let name_start = cursor + 46;
        let name_bytes = jar.get(name_start..name_start + name_len)?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        cursor = name_start + name_len + extra_len + comment_len;
        if !is_wanted_entry(&name)
            || uncompressed_size > MAX_ENTRY_BYTES
            || u32le(jar, local_offset) != Some(0x0403_4b50)
        {
            continue;
        }
        let local_name_len = usize::from(u16le(jar, local_offset + 26)?);
        let local_extra_len = usize::from(u16le(jar, local_offset + 28)?);
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let Some(data) = jar.get(data_start..data_start + compressed_size) else {
            continue;
        };
        let entry_bytes = match method {
            0 => data.to_vec(),
            8 => {
                let mut decoder = flate2::read::DeflateDecoder::new(data);
                let mut buf = Vec::with_capacity(uncompressed_size);
                if decoder.read_to_end(&mut buf).is_err() || buf.len() != uncompressed_size {
                    continue;
                }
                buf
            }
            _ => continue,
        };
        out.push((name, entry_bytes));
    }
    Some(out)
}

// -------------------------------------------------------- plugin parsing

/// Top-level `key: value` from YAML-ish plugin descriptors.
fn yaml_value(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#']) {
            continue;
        }
        if let Some(rest) = line.strip_prefix(key)
            && let Some(value) = rest.trim_start().strip_prefix(':')
        {
            let value = value.trim().trim_matches(['"', '\'']);
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn json_value(text: &str, key: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    fn find<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        match v {
            serde_json::Value::Object(map) => {
                if let Some(hit) = map.get(key) {
                    return Some(hit);
                }
                map.values().find_map(|child| find(child, key))
            }
            serde_json::Value::Array(items) => items.iter().find_map(|child| find(child, key)),
            _ => None,
        }
    }
    find(&value, key)?.as_str().map(str::to_string)
}

fn plugin_from_entries(entries: &[(String, Vec<u8>)], jar_file: &str) -> Option<PluginEntry> {
    let text_of = |want_base: &str| -> Option<String> {
        entries.iter().find_map(|(name, data)| {
            let base = name.rsplit('/').next().unwrap_or(name);
            (base.eq_ignore_ascii_case(want_base))
                .then(|| String::from_utf8_lossy(data).into_owned())
        })
    };
    let yaml_plugin = |file: &str, kind: PluginKind| -> Option<PluginEntry> {
        let text = text_of(file)?;
        Some(PluginEntry {
            name: yaml_value(&text, "name").unwrap_or_else(|| jar_file.to_string()),
            version: yaml_value(&text, "version").unwrap_or_default(),
            main_class: yaml_value(&text, "main").unwrap_or_default(),
            kind,
            jar_file: jar_file.to_string(),
        })
    };
    // Priority: paper, bungee, velocity, sponge, classic bukkit.
    yaml_plugin("paper-plugin.yml", PluginKind::Paper)
        .or_else(|| yaml_plugin("bungee.yml", PluginKind::BungeeCord))
        .or_else(|| {
            let text = text_of("velocity-plugin.json")?;
            Some(PluginEntry {
                name: json_value(&text, "id").unwrap_or_else(|| jar_file.to_string()),
                version: json_value(&text, "version").unwrap_or_default(),
                main_class: json_value(&text, "main").unwrap_or_default(),
                kind: PluginKind::Velocity,
                jar_file: jar_file.to_string(),
            })
        })
        .or_else(|| {
            let text = text_of("sponge_plugins.json")?;
            Some(PluginEntry {
                name: json_value(&text, "id").unwrap_or_else(|| jar_file.to_string()),
                version: json_value(&text, "version").unwrap_or_default(),
                main_class: json_value(&text, "main").unwrap_or_default(),
                kind: PluginKind::Sponge,
                jar_file: jar_file.to_string(),
            })
        })
        .or_else(|| yaml_plugin("plugin.yml", PluginKind::BukkitSpigot))
}

// ------------------------------------------------------------ jar summary

const KNOWN_VERSIONS: &[&str] = &[
    "1.7.10", "1.12.2", "1.14.4", "1.15.2", "1.16.5", "1.17.1", "1.18.2", "1.19.2", "1.19.4",
    "1.20.1", "1.20.4", "1.20.6", "1.21.1", "1.21.11", "1.21.8", "1.21.5", "26.2", "26.1",
];

fn version_from_filename(file_name: &str) -> McVersion {
    for needle in KNOWN_VERSIONS {
        if file_name.contains(needle) {
            return McVersion::parse(needle);
        }
    }
    McVersion::Other(String::new())
}

fn known_version(version: &McVersion) -> bool {
    !matches!(version, McVersion::Other(s) if s.is_empty())
}

fn fallback_id(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name)
        .to_string()
}

fn summarize_jar(path: &Path) -> InstalledJarInfo {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown.jar")
        .to_string();
    let fallback = InstalledJarInfo {
        file_name: file_name.clone(),
        loader: ModLoader::Vanilla,
        mod_id: fallback_id(&file_name),
        version: String::new(),
        mc_version: version_from_filename(&file_name),
        mixin_configs: Vec::new(),
        plugin: None,
        is_coremod: false,
    };
    let Ok(bytes) = std::fs::read(path) else {
        return fallback;
    };
    let extracted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        extract_wanted_entries(&bytes)
    }));
    let Some(entries) = extracted.ok().flatten() else {
        return fallback;
    };

    let descriptor_texts: Vec<(String, String)> = entries
        .iter()
        .filter(|(name, _)| {
            matches!(
                name.rsplit('/').next().unwrap_or(name.as_str()),
                "neoforge.mods.toml"
                    | "mods.toml"
                    | "fabric.mod.json"
                    | "quilt.mod.json"
                    | "mcmod.info"
            )
        })
        .map(|(name, data)| (name.clone(), String::from_utf8_lossy(data).into_owned()))
        .collect();
    let descriptor_refs: Vec<(&str, &str)> = descriptor_texts
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let descriptor = detect_mod_descriptor(&descriptor_refs);

    let mut mixin_configs = Vec::new();
    for (name, data) in &entries {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".json")
            && lower.contains("mixin")
            && let Ok(cfg) = parse_mixin_config_json(&String::from_utf8_lossy(data))
        {
            mixin_configs.push(cfg);
        }
    }

    let manifest = entries
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("META-INF/MANIFEST.MF"))
        .map(|(_, data)| String::from_utf8_lossy(data).into_owned())
        .unwrap_or_default();
    let is_coremod = manifest.contains("FMLCorePlugin") || manifest.contains("TweakClass");

    let mc_version = if known_version(&descriptor.target_mc) {
        descriptor.target_mc.clone()
    } else {
        version_from_filename(&file_name)
    };

    InstalledJarInfo {
        file_name: file_name.clone(),
        loader: descriptor.loader,
        mod_id: if descriptor.id.is_empty() {
            fallback_id(&file_name)
        } else {
            descriptor.id
        },
        version: descriptor.version,
        mc_version,
        mixin_configs,
        plugin: plugin_from_entries(&entries, &file_name),
        is_coremod,
    }
}

fn summarize_java(path: &Path) -> InstalledJarInfo {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("source.java")
        .to_string();
    let text = std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let descriptor = detect_mod_descriptor(&[(&file_name, &text)]);
    InstalledJarInfo {
        file_name: file_name.clone(),
        loader: descriptor.loader,
        mod_id: if descriptor.id.is_empty() {
            fallback_id(&file_name)
        } else {
            descriptor.id
        },
        version: descriptor.version,
        mc_version: if known_version(&descriptor.target_mc) {
            descriptor.target_mc
        } else {
            version_from_filename(&file_name)
        },
        mixin_configs: Vec::new(),
        plugin: None,
        is_coremod: false,
    }
}

fn summarize(path: &Path) -> InstalledJarInfo {
    let is_java = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("java"));
    let guarded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if is_java {
            summarize_java(path)
        } else {
            summarize_jar(path)
        }
    }));
    match guarded {
        Ok(info) => info,
        Err(_) => {
            let file_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            InstalledJarInfo {
                mod_id: fallback_id(&file_name),
                mc_version: version_from_filename(&file_name),
                file_name,
                loader: ModLoader::Vanilla,
                version: String::new(),
                mixin_configs: Vec::new(),
                plugin: None,
                is_coremod: false,
            }
        }
    }
}

fn collect_artifacts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_artifacts(&path, out);
        } else if path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("jar") || ext.eq_ignore_ascii_case("java")
        }) {
            out.push(path);
        }
    }
}

fn majority_loader(mods: &[InstalledJarInfo], installer_loader: Option<ModLoader>) -> ModLoader {
    let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
    for m in mods {
        *counts.entry(loader_rank(m.loader)).or_insert(0) += 1;
    }
    let candidates = [
        ModLoader::NeoForge,
        ModLoader::Forge,
        ModLoader::Fabric,
        ModLoader::Quilt,
        ModLoader::Vanilla,
    ];
    let mut best = ModLoader::Vanilla;
    let mut best_count = 0usize;
    for loader in candidates {
        let count = counts.get(&loader_rank(loader)).copied().unwrap_or(0);
        if count > best_count {
            best = loader;
            best_count = count;
        }
    }
    if best_count == 0 {
        installer_loader.unwrap_or(ModLoader::Vanilla)
    } else {
        best
    }
}

const fn loader_rank(loader: ModLoader) -> i32 {
    match loader {
        ModLoader::NeoForge => 0,
        ModLoader::Forge => 1,
        ModLoader::Fabric => 2,
        ModLoader::Quilt => 3,
        ModLoader::Vanilla => 4,
        ModLoader::SourceOnly => 5,
    }
}

fn installer_in_root(root: &Path) -> Option<(ModLoader, McVersion)> {
    let read = std::fs::read_dir(root).ok()?;
    let mut names: Vec<String> = read
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    for name in &names {
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".jar") {
            continue;
        }
        let loader = if lower.starts_with("neoforge") {
            Some(ModLoader::NeoForge)
        } else if lower.starts_with("forge") {
            Some(ModLoader::Forge)
        } else if lower.contains("fabric") {
            Some(ModLoader::Fabric)
        } else {
            None
        };
        if let Some(loader) = loader {
            return Some((loader, version_from_filename(name)));
        }
    }
    None
}

fn majority_version(versions: impl Iterator<Item = McVersion>) -> McVersion {
    let mut counts: BTreeMap<String, (usize, McVersion)> = BTreeMap::new();
    for v in versions {
        if known_version(&v) {
            let key = format!("{v:?}");
            let entry = counts.entry(key).or_insert_with(|| (0, v.clone()));
            entry.0 += 1;
        }
    }
    counts
        .into_values()
        .max_by_key(|(count, _)| *count)
        .map(|(_, v)| v)
        .unwrap_or_else(|| McVersion::Other(String::new()))
}

/// `DataVersion` -> known version, for the handful of mapped eras.
fn data_version_to_mc(data_version: i32) -> Option<McVersion> {
    Some(match data_version {
        1343 => McVersion::V1_12_2,
        2584 => McVersion::V1_16_5,
        3465 => McVersion::V1_20_1,
        3953 => McVersion::V1_21_1,
        _ => return None,
    })
}

fn world_data_version(world: &Path) -> Option<McVersion> {
    let bytes = std::fs::read(world.join("level.dat")).ok()?;
    let mut raw = Vec::new();
    let decoded = flate2::read::GzDecoder::new(&bytes[..])
        .take(1 << 20)
        .read_to_end(&mut raw)
        .is_ok();
    let haystack: &[u8] = if decoded { &raw } else { &bytes };
    let needle = b"DataVersion";
    let pos = haystack
        .windows(needle.len())
        .position(|w| w == needle)?;
    let after = haystack.get(pos + needle.len()..pos + needle.len() + 8)?;
    // NBT int tag: type byte 0x03 precedes the name in the file, value
    // follows the name as a big-endian i32.
    let data_version = i32::from_be_bytes([after[0], after[1], after[2], after[3]]);
    data_version_to_mc(data_version)
}

struct RootScan {
    properties: Option<ServerProperties>,
    world_dirs: Vec<PathBuf>,
    has_config: bool,
    has_kubejs: bool,
    has_datapacks: bool,
}

fn scan_root(root: &Path) -> RootScan {
    let properties = std::fs::read_to_string(root.join("server.properties"))
        .ok()
        .map(|text| parse_server_properties(&text));

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(level) = properties
        .as_ref()
        .and_then(|p| p.level_name.clone())
        .filter(|s| !s.is_empty())
    {
        candidates.push(root.join(&level));
    }
    for name in ["world", "world_nether", "world_the_end", "DIM-1", "DIM1"] {
        candidates.push(root.join(name));
    }
    if root.join("world").is_dir() {
        for name in ["DIM-1", "DIM1"] {
            candidates.push(root.join("world").join(name));
        }
    }
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    let mut world_dirs: Vec<PathBuf> = candidates
        .into_iter()
        .filter(|p| p.is_dir() && seen.insert(p.clone()))
        .collect();
    world_dirs.sort();

    let has_datapacks = root.join("datapacks").is_dir()
        || world_dirs.iter().any(|w| w.join("datapacks").is_dir());

    RootScan {
        properties,
        world_dirs,
        has_config: root.join("config").is_dir(),
        has_kubejs: root.join("kubejs").is_dir(),
        has_datapacks,
    }
}

/// Inspects an existing server (or bare mods) folder, strictly
/// read-only and in parallel. Never panics on corrupt/legacy jars.
pub fn inspect_existing_server(dir: &Path) -> Result<ServerPackProfile, ImportError> {
    if !dir.is_dir() {
        return Err(ImportError::NotDirectory(dir.to_path_buf()));
    }
    let root = dir.to_path_buf();
    let mods_dir = if root.join("mods").is_dir() {
        root.join("mods")
    } else {
        root.clone()
    };
    let plugins_dir = root.join("plugins");

    let (root_scan, mut mods, mut plugins) = std::thread::scope(|scope| {
        let root_ref = &root;
        let root_task = scope.spawn(|| scan_root(root_ref));
        let mods_task = scope.spawn(|| {
            let mut files = Vec::new();
            collect_artifacts(&mods_dir, &mut files);
            files.sort();
            files.iter().map(|p| summarize(p)).collect::<Vec<_>>()
        });
        let plugins_task = scope.spawn(|| {
            let mut out = Vec::new();
            if plugins_dir.is_dir() {
                let mut files = Vec::new();
                collect_artifacts(&plugins_dir, &mut files);
                files.sort();
                for path in &files {
                    let is_java = path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("java"));
                    if is_java {
                        continue;
                    }
                    let info = summarize(path);
                    if let Some(plugin) = info.plugin {
                        out.push(plugin);
                    }
                }
            }
            out
        });
        (
            root_task.join().unwrap_or(RootScan {
                properties: None,
                world_dirs: Vec::new(),
                has_config: false,
                has_kubejs: false,
                has_datapacks: false,
            }),
            mods_task.join().unwrap_or_default(),
            plugins_task.join().unwrap_or_default(),
        )
    });

    mods.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    // Plugins found inside mods jars also bridge; keep the plugins/
    // scan authoritative and append any not already listed.
    let mut plugin_keys: BTreeSet<String> = plugins
        .iter()
        .map(|p| format!("{}|{}", p.jar_file, p.name))
        .collect();
    for m in &mods {
        if let Some(plugin) = &m.plugin
            && plugin_keys.insert(format!("{}|{}", plugin.jar_file, plugin.name))
        {
            plugins.push(plugin.clone());
        }
    }
    plugins.sort_by(|a, b| a.jar_file.cmp(&b.jar_file).then(a.name.cmp(&b.name)));

    let installer_loader = installer_in_root(&root).map(|(loader, _)| loader);
    let detected_loader = majority_loader(&mods, installer_loader);

    let mut detected_mc_version = majority_version(mods.iter().map(|m| m.mc_version.clone()));
    if !known_version(&detected_mc_version)
        && let Some((_, version)) = installer_in_root(&root)
        && known_version(&version)
    {
        detected_mc_version = version;
    }
    if !known_version(&detected_mc_version) {
        for world in &root_scan.world_dirs {
            if let Some(version) = world_data_version(world) {
                detected_mc_version = version;
                break;
            }
        }
    }

    Ok(ServerPackProfile {
        root,
        properties: root_scan.properties,
        detected_loader,
        detected_mc_version,
        mods,
        plugins,
        world_dirs: root_scan.world_dirs,
        has_config: root_scan.has_config,
        has_kubejs: root_scan.has_kubejs,
        has_datapacks: root_scan.has_datapacks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_keep_custom_keys_and_parse_typed_fields() {
        let props = parse_server_properties(
            "# comment\nserver-port=25599\nlevel-name=myworld\nmotd=Hello There\nmax-players=42\nview-distance=8\nsimulation-distance=6\nnetwork-compression-threshold=128\nonline-mode=false\nlevel-seed=-987654321\ncustom-owner=someone\nweird:key:with:colons\nno-equals-line\n",
        );
        assert_eq!(props.server_port, Some(25599));
        assert_eq!(props.level_name.as_deref(), Some("myworld"));
        assert_eq!(props.motd.as_deref(), Some("Hello There"));
        assert_eq!(props.max_players, Some(42));
        assert_eq!(props.view_distance, Some(8));
        assert_eq!(props.simulation_distance, Some(6));
        assert_eq!(props.network_compression_threshold, Some(128));
        assert_eq!(props.online_mode, Some(false));
        assert_eq!(props.level_seed.as_deref(), Some("-987654321"));
        assert_eq!(props.get("custom-owner"), Some("someone"));
        assert_eq!(props.get("weird"), Some("key:with:colons"));
        assert_eq!(props.raw.len(), 11);
    }

    #[test]
    fn filename_versions_cover_modded_eras() {
        assert_eq!(version_from_filename("Foo-1.12.2-1.0.jar"), McVersion::V1_12_2);
        assert_eq!(version_from_filename("mod-mc1.14.4.jar"), McVersion::Other("1.14.4".into()));
        assert_eq!(version_from_filename("mod-mc26.2.jar"), McVersion::V26_X);
        assert_eq!(version_from_filename("plain.jar"), McVersion::Other(String::new()));
    }

    #[test]
    fn missing_dir_is_an_error_not_a_panic() {
        assert!(matches!(
            inspect_existing_server(Path::new("/definitely/not/here/mchyper-x")),
            Err(ImportError::NotDirectory(_))
        ));
    }
}
