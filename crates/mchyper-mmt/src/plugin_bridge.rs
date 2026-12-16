//! Pure-Rust Bukkit/Spigot/Paper/Bungee/Velocity plugin bridge:
//! descriptor parsing straight from plugin jar bytes, deterministic
//! dependency-ordered loading (fail-closed on missing hard deps and
//! cycles), a unified command table, and lifecycle/gameplay events
//! bridged onto the loader-agnostic [`crate::events::EventBus`] so
//! server plugins and Forge/NeoForge/Fabric mods share one
//! priority-ordered, cancellable bus.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::io::Read as _;

use crate::events::{detect_loader_event_kind, EventBus, EventKind, EventPayload};

/// Plugin platform family, by descriptor file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PluginPlatform {
    /// `plugin.yml` (Bukkit / Spigot legacy).
    #[default]
    Bukkit,
    /// `paper-plugin.yml` (Paper modern).
    Paper,
    /// `bungee.yml` (BungeeCord / Waterfall).
    Bungee,
    /// `velocity-plugin.json` (Velocity).
    Velocity,
}

impl PluginPlatform {
    /// Stable short label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Bukkit => "bukkit",
            Self::Paper => "paper",
            Self::Bungee => "bungee",
            Self::Velocity => "velocity",
        }
    }

    /// Descriptor file name for this platform.
    pub fn descriptor_file(&self) -> &'static str {
        match self {
            Self::Bukkit => "plugin.yml",
            Self::Paper => "paper-plugin.yml",
            Self::Bungee => "bungee.yml",
            Self::Velocity => "velocity-plugin.json",
        }
    }
}

/// One command a plugin declares (name plus aliases).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommand {
    /// Canonical command name.
    pub name: String,
    /// Alternate names that dispatch to the same command.
    pub aliases: Vec<String>,
    /// Permission node required to run it, if any.
    pub permission: Option<String>,
    /// Human-readable description.
    pub description: String,
}

impl PluginCommand {
    /// Creates a command with no aliases, permission or description.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
            permission: None,
            description: String::new(),
        }
    }
}

/// One parsed plugin descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PluginDescriptor {
    /// Platform family the descriptor came from.
    pub platform: PluginPlatform,
    /// Plugin name (dependency keys match this).
    pub name: String,
    /// Declared version.
    pub version: String,
    /// Main class.
    pub main_class: String,
    /// Declared API version, when present.
    pub api_version: Option<String>,
    /// Hard dependencies: must be present and load first.
    pub depend: Vec<String>,
    /// Soft dependencies: load first only when present.
    pub softdepend: Vec<String>,
    /// Commands the plugin declares.
    pub commands: Vec<PluginCommand>,
    /// Permission nodes the plugin declares.
    pub permissions: Vec<String>,
}

impl PluginDescriptor {
    /// Creates an empty descriptor for a platform and name.
    pub fn new(platform: PluginPlatform, name: impl Into<String>) -> Self {
        Self {
            platform,
            name: name.into(),
            ..Self::default()
        }
    }
}

/// Fail-closed plugin loading errors: a missing hard dependency or a
/// dependency cycle never yields a partial load order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginLoadError {
    /// A hard dependency is not among the loaded plugins.
    MissingDependency {
        /// Plugin that declares the dependency.
        plugin: String,
        /// The missing dependency name.
        dependency: String,
    },
    /// Remaining plugins form (or hang off) a dependency cycle,
    /// names sorted alphabetically.
    DependencyCycle(Vec<String>),
    /// Two descriptors share one plugin name.
    DuplicatePlugin(String),
    /// Two plugins (or one plugin twice) claim one command name.
    DuplicateCommand(String),
    /// Descriptor text lacks a required field.
    InvalidDescriptor(String),
    /// No known descriptor file was found in the jar.
    MissingDescriptor,
    /// The jar bytes are not a readable ZIP.
    InvalidJar(String),
}

impl fmt::Display for PluginLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingDependency { plugin, dependency } => {
                write!(f, "plugin {plugin} depends on missing plugin {dependency}")
            }
            Self::DependencyCycle(names) => {
                write!(f, "plugin dependency cycle among: {}", names.join(", "))
            }
            Self::DuplicatePlugin(name) => write!(f, "duplicate plugin descriptor: {name}"),
            Self::DuplicateCommand(name) => write!(f, "duplicate plugin command: {name}"),
            Self::InvalidDescriptor(what) => write!(f, "invalid plugin descriptor: {what}"),
            Self::MissingDescriptor => write!(f, "no plugin descriptor file found in jar"),
            Self::InvalidJar(what) => write!(f, "invalid plugin jar: {what}"),
        }
    }
}

impl std::error::Error for PluginLoadError {}

// ------------------------------------------------------------- ZIP reader

fn u16le(bytes: &[u8], off: usize) -> Result<u16, PluginLoadError> {
    let slice = bytes
        .get(off..off + 2)
        .ok_or_else(|| PluginLoadError::InvalidJar("truncated zip field".into()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32le(bytes: &[u8], off: usize) -> Result<u32, PluginLoadError> {
    let slice = bytes
        .get(off..off + 4)
        .ok_or_else(|| PluginLoadError::InvalidJar("truncated zip field".into()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Minimal central-directory ZIP reader (Stored + Deflated), mirroring
/// the proven reader in `mchyper-ir`. Returns `(entry name, bytes)`.
fn zip_entries(jar_bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, PluginLoadError> {
    if jar_bytes.len() < 22 {
        return Err(PluginLoadError::InvalidJar(
            "truncated zip end-of-central-directory".into(),
        ));
    }
    let window_start = jar_bytes.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    let mut pos = jar_bytes.len() - 22;
    loop {
        if u32le(jar_bytes, pos)? == 0x0605_4b50 {
            let comment_len = u16le(jar_bytes, pos + 20)? as usize;
            if pos + 22 + comment_len <= jar_bytes.len() {
                eocd = Some(pos);
                break;
            }
        }
        if pos == window_start {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd.ok_or_else(|| PluginLoadError::InvalidJar("zip EOCD record not found".into()))?;
    let count = u16le(jar_bytes, eocd + 10)? as usize;
    let mut cursor = u32le(jar_bytes, eocd + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        if u32le(jar_bytes, cursor)? != 0x0201_4b50 {
            return Err(PluginLoadError::InvalidJar("bad central directory entry".into()));
        }
        let method = u16le(jar_bytes, cursor + 10)?;
        let compressed_size = u32le(jar_bytes, cursor + 20)? as usize;
        let uncompressed_size = u32le(jar_bytes, cursor + 24)? as usize;
        let name_len = u16le(jar_bytes, cursor + 28)? as usize;
        let extra_len = u16le(jar_bytes, cursor + 30)? as usize;
        let comment_len = u16le(jar_bytes, cursor + 32)? as usize;
        let local_offset = u32le(jar_bytes, cursor + 42)? as usize;
        let name_start = cursor + 46;
        let name_bytes = jar_bytes
            .get(name_start..name_start + name_len)
            .ok_or_else(|| PluginLoadError::InvalidJar("truncated zip entry name".into()))?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        cursor = name_start + name_len + extra_len + comment_len;
        if u32le(jar_bytes, local_offset)? != 0x0403_4b50 {
            return Err(PluginLoadError::InvalidJar("bad local file header".into()));
        }
        let local_name_len = u16le(jar_bytes, local_offset + 26)? as usize;
        let local_extra_len = u16le(jar_bytes, local_offset + 28)? as usize;
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let data = jar_bytes
            .get(data_start..data_start + compressed_size)
            .ok_or_else(|| PluginLoadError::InvalidJar("truncated zip entry data".into()))?;
        let bytes = match method {
            0 => data.to_vec(),
            8 => {
                let mut decoder = flate2::read::DeflateDecoder::new(data);
                let mut buf = Vec::with_capacity(uncompressed_size);
                decoder
                    .read_to_end(&mut buf)
                    .map_err(|e| PluginLoadError::InvalidJar(format!("deflate entry {name}: {e}")))?;
                buf
            }
            other => {
                return Err(PluginLoadError::InvalidJar(format!(
                    "unsupported zip compression method {other} for {name}"
                )));
            }
        };
        if bytes.len() != uncompressed_size {
            return Err(PluginLoadError::InvalidJar(format!(
                "zip entry {name} size mismatch: {} != {uncompressed_size}",
                bytes.len()
            )));
        }
        out.push((name, bytes));
    }
    Ok(out)
}

// ------------------------------------------------------------- YAML subset

fn unquote(value: &str) -> String {
    value.trim().trim_matches(['"', '\'']).trim().to_string()
}

fn flow_list(value: &str) -> Vec<String> {
    let inner = value.trim().trim_start_matches('[').trim_end_matches(']');
    inner
        .split(',')
        .map(unquote)
        .filter(|s| !s.is_empty())
        .collect()
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Depend,
    SoftDepend,
}

/// Parses the YAML subset used by `plugin.yml`, `paper-plugin.yml`
/// and `bungee.yml`: top-level scalars, flow/block dependency lists,
/// the `commands:` mapping (with block/flow `aliases:`), the
/// `permissions:` mapping keys, and Paper's nested
/// `dependencies.server.<name>.required` entries.
fn finish_descriptor(mut desc: PluginDescriptor) -> Result<PluginDescriptor, PluginLoadError> {
    if desc.name.is_empty() {
        return Err(PluginLoadError::InvalidDescriptor(
            "missing name".into(),
        ));
    }
    if desc.main_class.is_empty() {
        return Err(PluginLoadError::InvalidDescriptor(format!(
            "plugin {} missing main class",
            desc.name
        )));
    }
    for list in [&mut desc.depend, &mut desc.softdepend] {
        list.retain(|s| !s.is_empty());
        list.sort();
        list.dedup();
    }
    desc.permissions.retain(|s| !s.is_empty());
    desc.permissions.sort();
    desc.permissions.dedup();
    Ok(desc)
}

/// Parses one YAML plugin descriptor for the given platform.
pub fn parse_yaml_descriptor(
    platform: PluginPlatform,
    text: &str,
) -> Result<PluginDescriptor, PluginLoadError> {
    let mut desc = PluginDescriptor::new(platform, "");
    let mut list_kind: Option<ListKind> = None;
    let mut in_commands = false;
    let mut in_permissions = false;
    let mut in_dependencies = false;
    let mut in_alias_block = false;
    let mut current_dependency: Option<String> = None;

    for raw in text.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = indent_of(line);

        if indent == 0 {
            list_kind = None;
            in_commands = false;
            in_permissions = false;
            in_dependencies = false;
            in_alias_block = false;
            current_dependency = None;
            let Some((key, value)) = trimmed.split_once(':') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "name" => desc.name = unquote(value),
                "version" => desc.version = unquote(value),
                "main" => desc.main_class = unquote(value),
                "api-version" | "api_version" => {
                    if !value.is_empty() {
                        desc.api_version = Some(unquote(value));
                    }
                }
                "depend" | "depends" | "dependencies" if value.starts_with('[') => {
                    desc.depend.extend(flow_list(value));
                }
                "softdepend" if value.starts_with('[') => {
                    desc.softdepend.extend(flow_list(value));
                }
                "depend" | "depends" => list_kind = Some(ListKind::Depend),
                "dependencies" => in_dependencies = true,
                "softdepend" => list_kind = Some(ListKind::SoftDepend),
                "commands" => in_commands = true,
                "permissions" => in_permissions = true,
                _ => {}
            }
            continue;
        }

        if let Some(kind) = list_kind {
            if let Some(item) = trimmed.strip_prefix("- ") {
                let item = unquote(item);
                match kind {
                    ListKind::Depend => desc.depend.push(item),
                    ListKind::SoftDepend => desc.softdepend.push(item),
                }
            }
            continue;
        }

        if in_commands {
            if indent <= 3 && trimmed.ends_with(':') {
                let name = unquote(trimmed.trim_end_matches(':'));
                if !name.is_empty() {
                    desc.commands.push(PluginCommand::new(name));
                }
                in_alias_block = false;
                continue;
            }
            let Some(current) = desc.commands.last_mut() else {
                continue;
            };
            if in_alias_block {
                if let Some(item) = trimmed.strip_prefix("- ") {
                    current.aliases.push(unquote(item));
                    continue;
                }
                in_alias_block = false;
            }
            if let Some((key, value)) = trimmed.split_once(':') {
                let value = value.trim();
                match key.trim() {
                    "aliases" if value.starts_with('[') => {
                        current.aliases.extend(flow_list(value));
                    }
                    "aliases" => in_alias_block = true,
                    "permission" => {
                        if !value.is_empty() {
                            current.permission = Some(unquote(value));
                        }
                    }
                    "description" => current.description = unquote(value),
                    _ => {}
                }
            }
            continue;
        }

        if in_permissions {
            if indent <= 3
                && trimmed.ends_with(':')
                && !matches!(trimmed.trim_end_matches(':'), "children")
            {
                let name = unquote(trimmed.trim_end_matches(':'));
                if !name.is_empty() {
                    desc.permissions.push(name);
                }
            }
            continue;
        }

        if in_dependencies {
            // Paper shape: dependencies -> server -> <plugin> -> required: bool
            if indent <= 3 {
                continue;
            }
            if indent == 4 && trimmed.ends_with(':') {
                let name = unquote(trimmed.trim_end_matches(':'));
                if !name.is_empty() && name != "server" && name != "bootstrap" {
                    current_dependency = Some(name.clone());
                    if !desc.depend.contains(&name) && !desc.softdepend.contains(&name) {
                        desc.depend.push(name);
                    }
                }
                continue;
            }
            if indent >= 6
                && let Some((key, value)) = trimmed.split_once(':')
                && key.trim() == "required"
                && value.trim().eq_ignore_ascii_case("false")
                && let Some(dep) = current_dependency.clone()
            {
                desc.depend.retain(|d| d != &dep);
                if !desc.softdepend.contains(&dep) {
                    desc.softdepend.push(dep);
                }
            }
        }
    }
    finish_descriptor(desc)
}

// ------------------------------------------------------------- Velocity JSON

fn json_string(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .unwrap_or_default()
}

fn json_string_list(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Parses a `velocity-plugin.json` descriptor.
pub fn parse_velocity_descriptor(text: &str) -> Result<PluginDescriptor, PluginLoadError> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| PluginLoadError::InvalidDescriptor(format!("velocity json: {e}")))?;
    let mut desc = PluginDescriptor::new(PluginPlatform::Velocity, "");
    desc.name = {
        let name = json_string(&value, "name");
        if name.is_empty() {
            json_string(&value, "id")
        } else {
            name
        }
    };
    desc.version = json_string(&value, "version");
    desc.main_class = json_string(&value, "main");
    let api = json_string(&value, "api-version");
    desc.api_version = if api.is_empty() {
        None
    } else {
        Some(api)
    };
    if let Some(deps) = value.get("dependencies") && let Some(items) = deps.as_array() {
        for item in items {
            match item {
                serde_json::Value::String(id) => desc.depend.push(id.clone()),
                serde_json::Value::Object(_) => {
                    let id = json_string(item, "id");
                    if id.is_empty() {
                        continue;
                    }
                    let optional = item
                        .get("optional")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    if optional {
                        desc.softdepend.push(id);
                    } else {
                        desc.depend.push(id);
                    }
                }
                _ => {}
            }
        }
    }
    desc.depend.extend(json_string_list(
        value.get("depend").unwrap_or(&serde_json::Value::Null),
    ));
    desc.softdepend.extend(json_string_list(
        value.get("softdepend").unwrap_or(&serde_json::Value::Null),
    ));
    if let Some(commands) = value.get("commands").and_then(serde_json::Value::as_array) {
        for item in commands {
            match item {
                serde_json::Value::String(name) => desc.commands.push(PluginCommand::new(name.clone())),
                serde_json::Value::Object(_) => {
                    let mut cmd = PluginCommand::new(json_string(item, "name"));
                    if cmd.name.is_empty() {
                        cmd.name = json_string(item, "id");
                    }
                    cmd.aliases = json_string_list(
                        item.get("aliases").unwrap_or(&serde_json::Value::Null),
                    );
                    let perm = json_string(item, "permission");
                    cmd.permission = if perm.is_empty() { None } else { Some(perm) };
                    cmd.description = json_string(item, "description");
                    if !cmd.name.is_empty() {
                        desc.commands.push(cmd);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(perms) = value.get("permissions") {
        match perms {
            serde_json::Value::Array(_) => desc.permissions = json_string_list(perms),
            serde_json::Value::Object(map) => {
                desc.permissions = map.keys().cloned().collect();
            }
            _ => {}
        }
    }
    finish_descriptor(desc)
}

/// Parses descriptor text for a platform (YAML or Velocity JSON).
pub fn parse_descriptor(
    platform: PluginPlatform,
    text: &str,
) -> Result<PluginDescriptor, PluginLoadError> {
    match platform {
        PluginPlatform::Velocity => parse_velocity_descriptor(text),
        yaml_platform => parse_yaml_descriptor(yaml_platform, text),
    }
}

/// Parses a `plugin.yml` descriptor.
pub fn parse_plugin_yml(text: &str) -> Result<PluginDescriptor, PluginLoadError> {
    parse_yaml_descriptor(PluginPlatform::Bukkit, text)
}

/// Parses a `paper-plugin.yml` descriptor.
pub fn parse_paper_plugin_yml(text: &str) -> Result<PluginDescriptor, PluginLoadError> {
    parse_yaml_descriptor(PluginPlatform::Paper, text)
}

/// Parses a `bungee.yml` descriptor.
pub fn parse_bungee_yml(text: &str) -> Result<PluginDescriptor, PluginLoadError> {
    parse_yaml_descriptor(PluginPlatform::Bungee, text)
}

/// Parses a `velocity-plugin.json` descriptor.
pub fn parse_velocity_plugin_json(text: &str) -> Result<PluginDescriptor, PluginLoadError> {
    parse_velocity_descriptor(text)
}

/// Parses a plugin descriptor directly from plugin jar bytes. Root
/// descriptor files win; priority is paper, bungee, velocity, bukkit.
pub fn parse_plugin_jar(jar_bytes: &[u8]) -> Result<PluginDescriptor, PluginLoadError> {
    let entries = zip_entries(jar_bytes)?;
    let candidates: [(PluginPlatform, &str); 4] = [
        (PluginPlatform::Paper, "paper-plugin.yml"),
        (PluginPlatform::Bungee, "bungee.yml"),
        (PluginPlatform::Velocity, "velocity-plugin.json"),
        (PluginPlatform::Bukkit, "plugin.yml"),
    ];
    for (platform, file) in candidates {
        let mut exact: Option<&Vec<u8>> = None;
        let mut nested: Option<&Vec<u8>> = None;
        for (name, data) in &entries {
            if name.eq_ignore_ascii_case(file) {
                exact = Some(data);
            } else if name.to_ascii_lowercase().ends_with(&format!("/{file}")) {
                nested = nested.or(Some(data));
            }
        }
        if let Some(data) = exact.or(nested) {
            let text = String::from_utf8_lossy(data).into_owned();
            return parse_descriptor(platform, &text);
        }
    }
    Err(PluginLoadError::MissingDescriptor)
}

// ------------------------------------------------------------- load order

fn name_key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// Deterministic topological load order: hard `depend` edges always,
/// `softdepend` edges when the target is present, alphabetical
/// tie-breaking (case-insensitive). Fails closed with
/// [`PluginLoadError::MissingDependency`] or
/// [`PluginLoadError::DependencyCycle`] instead of a partial order.
pub fn resolve_load_order(
    descriptors: &[PluginDescriptor],
) -> Result<Vec<String>, PluginLoadError> {
    let mut by_key: BTreeMap<String, &PluginDescriptor> = BTreeMap::new();
    for desc in descriptors {
        let key = name_key(&desc.name);
        if by_key.insert(key.clone(), desc).is_some() {
            return Err(PluginLoadError::DuplicatePlugin(key));
        }
    }

    let mut sorted: Vec<&PluginDescriptor> = descriptors.iter().collect();
    sorted.sort_by_key(|a| name_key(&a.name));
    for desc in &sorted {
        for dep in &desc.depend {
            if !by_key.contains_key(&name_key(dep)) {
                return Err(PluginLoadError::MissingDependency {
                    plugin: desc.name.clone(),
                    dependency: dep.clone(),
                });
            }
        }
    }

    let mut indegree: BTreeMap<String, usize> = BTreeMap::new();
    let mut outgoing: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for desc in descriptors {
        indegree.entry(name_key(&desc.name)).or_insert(0);
    }
    for desc in descriptors {
        let dependent = name_key(&desc.name);
        let mut edges: Vec<String> = desc
            .depend
            .iter()
            .chain(desc.softdepend.iter())
            .map(|d| name_key(d))
            .filter(|key| by_key.contains_key(key))
            .collect();
        edges.sort();
        edges.dedup();
        for dep_key in edges {
            if let Some(count) = indegree.get_mut(&dependent) {
                *count += 1;
            }
            outgoing.entry(dep_key).or_default().push(dependent.clone());
        }
    }

    let mut ready: BTreeSet<String> = indegree
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(key, _)| key.clone())
        .collect();
    let mut order: Vec<String> = Vec::with_capacity(descriptors.len());
    while let Some(key) = ready.iter().next().cloned() {
        ready.remove(&key);
        if let Some(desc) = by_key.get(&key) {
            order.push(desc.name.clone());
        }
        if let Some(next) = outgoing.get(&key) {
            for dependent in next {
                if let Some(count) = indegree.get_mut(dependent) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        ready.insert(dependent.clone());
                    }
                }
            }
        }
    }
    if order.len() != descriptors.len() {
        let remaining: Vec<String> = indegree
            .iter()
            .filter(|(_, count)| **count > 0)
            .filter_map(|(key, _)| by_key.get(key).map(|d| d.name.clone()))
            .collect();
        return Err(PluginLoadError::DependencyCycle(remaining));
    }
    Ok(order)
}

// ------------------------------------------------------------- events bridge

/// Plugin lifecycle/gameplay events bridged onto the unified bus.
/// Gameplay kinds map onto [`EventKind`]; lifecycle kinds are recorded
/// by the registry (the bus has no lifecycle kind).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginEvent {
    /// A plugin was enabled.
    PluginEnable,
    /// A plugin was disabled.
    PluginDisable,
    /// A player joined.
    PlayerJoin,
    /// A block break was attempted.
    BlockBreak,
    /// A block place was attempted.
    BlockPlace,
}

impl PluginEvent {
    /// Unified bus kind for gameplay events; `None` for lifecycle.
    pub fn kind(&self) -> Option<EventKind> {
        match self {
            Self::PluginEnable | Self::PluginDisable => None,
            Self::PlayerJoin => Some(EventKind::PlayerJoin),
            Self::BlockBreak => Some(EventKind::BlockBreak),
            Self::BlockPlace => Some(EventKind::BlockPlace),
        }
    }

    /// Maps a Bukkit/Paper/Velocity event name (`BlockBreakEvent`,
    /// `PlayerJoinEvent`, `PluginEnableEvent`, ...) onto a plugin
    /// event, falling back to the loader event-name mapping.
    pub fn from_bridge_name(name: &str) -> Option<Self> {
        if name.contains("PluginDisable") {
            return Some(Self::PluginDisable);
        }
        if name.contains("PluginEnable") {
            return Some(Self::PluginEnable);
        }
        match detect_loader_event_kind(name) {
            Some(EventKind::BlockBreak) => Some(Self::BlockBreak),
            Some(EventKind::BlockPlace) => Some(Self::BlockPlace),
            Some(EventKind::PlayerJoin) => Some(Self::PlayerJoin),
            _ => None,
        }
    }
}

/// Maps any loader/plugin event contract name onto the unified
/// [`EventKind`] (Bukkit/Paper names included).
pub fn bridge_event_kind(name: &str) -> Option<EventKind> {
    PluginEvent::from_bridge_name(name).and_then(|event| event.kind())
}

/// Plugin lifecycle transition recorded by the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginLifecycle {
    /// Enabled.
    Enable,
    /// Disabled.
    Disable,
}

/// Outcome of a dispatched plugin command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutcome {
    /// Owning plugin name.
    pub plugin: String,
    /// Canonical command name that matched.
    pub command: String,
    /// Sender name passed to dispatch.
    pub sender: String,
    /// Arguments passed to dispatch.
    pub args: Vec<String>,
}

/// Unified registry: dependency-ordered plugins, one canonical
/// command/alias table, and direct bridging onto the shared
/// [`EventBus`] used by Forge/NeoForge/Fabric mods.
#[derive(Default)]
pub struct PluginRegistry {
    descriptors: Vec<PluginDescriptor>,
    commands: HashMap<String, (String, PluginCommand)>,
    bus: EventBus,
    lifecycle: Vec<(String, PluginLifecycle, PluginEvent)>,
    enabled: BTreeSet<String>,
}

impl PluginRegistry {
    /// Creates an empty registry with an empty event bus.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registered descriptors, in load order.
    pub fn descriptors(&self) -> &[PluginDescriptor] {
        &self.descriptors
    }

    /// Descriptor for one plugin name (case-insensitive).
    pub fn plugin(&self, name: &str) -> Option<&PluginDescriptor> {
        self.descriptors
            .iter()
            .find(|d| name_key(&d.name) == name_key(name))
    }

    /// Command lookup by canonical name or alias (case-insensitive):
    /// returns `(owning plugin, command)`.
    pub fn lookup_command(&self, name: &str) -> Option<(&str, &PluginCommand)> {
        self.commands
            .get(&name_key(name))
            .map(|(plugin, cmd)| (plugin.as_str(), cmd))
    }

    fn check_new_commands(
        &self,
        desc: &PluginDescriptor,
        batch_seen: &BTreeSet<String>,
    ) -> Result<(), PluginLoadError> {
        let mut seen: BTreeSet<String> = batch_seen.clone();
        for cmd in &desc.commands {
            for name in std::iter::once(&cmd.name).chain(cmd.aliases.iter()) {
                let key = name_key(name);
                if self.commands.contains_key(&key) || !seen.insert(key.clone()) {
                    return Err(PluginLoadError::DuplicateCommand(name.clone()));
                }
            }
        }
        Ok(())
    }

    /// Registers one plugin's commands into the canonical table.
    /// Fails closed (registering nothing) on duplicate plugin or
    /// command names.
    pub fn register_plugin(&mut self, desc: PluginDescriptor) -> Result<(), PluginLoadError> {
        if self.plugin(&desc.name).is_some() {
            return Err(PluginLoadError::DuplicatePlugin(desc.name.clone()));
        }
        self.check_new_commands(&desc, &BTreeSet::new())?;
        for cmd in &desc.commands {
            for name in std::iter::once(&cmd.name).chain(cmd.aliases.iter()) {
                self.commands
                    .insert(name_key(name), (desc.name.clone(), cmd.clone()));
            }
        }
        self.descriptors.push(desc);
        Ok(())
    }

    /// Resolves load order for a batch and registers it in that order.
    /// On error the registry is unchanged.
    pub fn register_all(
        &mut self,
        descriptors: Vec<PluginDescriptor>,
    ) -> Result<Vec<String>, PluginLoadError> {
        let order = resolve_load_order(&descriptors)?;
        let mut seen_plugins: BTreeSet<String> = self
            .descriptors
            .iter()
            .map(|d| name_key(&d.name))
            .collect();
        let mut seen_commands: BTreeSet<String> = BTreeSet::new();
        for desc in &descriptors {
            if !seen_plugins.insert(name_key(&desc.name)) {
                return Err(PluginLoadError::DuplicatePlugin(desc.name.clone()));
            }
            self.check_new_commands(desc, &seen_commands)?;
            for cmd in &desc.commands {
                for name in std::iter::once(&cmd.name).chain(cmd.aliases.iter()) {
                    seen_commands.insert(name_key(name));
                }
            }
        }
        let mut by_key: HashMap<String, PluginDescriptor> = descriptors
            .into_iter()
            .map(|d| (name_key(&d.name), d))
            .collect();
        for name in &order {
            if let Some(desc) = by_key.remove(&name_key(name)) {
                self.register_plugin(desc)?;
            }
        }
        Ok(order)
    }

    /// Dispatches a command by name or alias. Returns `None` when no
    /// registered plugin claims the name.
    pub fn dispatch_command(
        &self,
        name: &str,
        sender: &str,
        args: &[String],
    ) -> Option<CommandOutcome> {
        self.lookup_command(name).map(|(plugin, cmd)| CommandOutcome {
            plugin: plugin.to_string(),
            command: cmd.name.clone(),
            sender: sender.to_string(),
            args: args.to_vec(),
        })
    }

    /// The shared unified event bus.
    pub fn event_bus(&self) -> &EventBus {
        &self.bus
    }

    /// The shared unified event bus (mutable).
    pub fn event_bus_mut(&mut self) -> &mut EventBus {
        &mut self.bus
    }

    /// Registers a plugin gameplay listener on the shared bus
    /// (skipped once cancelled). Lower priority values run first.
    pub fn register_listener<F>(
        &mut self,
        kind: EventKind,
        priority: i32,
        plugin: impl Into<String>,
        handler: F,
    ) where
        F: FnMut(&mut EventPayload) + 'static,
    {
        self.bus.register(kind, priority, plugin, handler);
    }

    /// Registers a listener for a bridged plugin event. Gameplay
    /// events land on the shared bus; lifecycle events
    /// (`PluginEnable`/`PluginDisable`) have no bus kind and return
    /// `false` (they are observed via [`Self::lifecycle_log`]).
    pub fn register_plugin_listener<F>(
        &mut self,
        event: PluginEvent,
        priority: i32,
        plugin: impl Into<String>,
        handler: F,
    ) -> bool
    where
        F: FnMut(&mut EventPayload) + 'static,
    {
        match event.kind() {
            Some(kind) => {
                self.bus.register(kind, priority, plugin, handler);
                true
            }
            None => false,
        }
    }

    /// Dispatches a bridged plugin event. Gameplay events dispatch on
    /// the shared bus (the payload kind is set from the event);
    /// lifecycle events are recorded and invoke no bus listeners.
    /// Returns how many bus handlers ran.
    pub fn dispatch_plugin_event(
        &mut self,
        event: PluginEvent,
        plugin: &str,
        payload: &mut EventPayload,
    ) -> usize {
        match event {
            PluginEvent::PluginEnable => {
                self.enabled.insert(name_key(plugin));
                self.lifecycle
                    .push((plugin.to_string(), PluginLifecycle::Enable, event));
                0
            }
            PluginEvent::PluginDisable => {
                self.enabled.remove(&name_key(plugin));
                self.lifecycle
                    .push((plugin.to_string(), PluginLifecycle::Disable, event));
                0
            }
            PluginEvent::PlayerJoin | PluginEvent::BlockBreak | PluginEvent::BlockPlace => {
                if let Some(kind) = event.kind() {
                    payload.kind = kind;
                }
                self.bus.dispatch(payload)
            }
        }
    }

    /// Whether a plugin is currently enabled.
    pub fn is_enabled(&self, name: &str) -> bool {
        self.enabled.contains(&name_key(name))
    }

    /// Lifecycle transitions in dispatch order.
    pub fn lifecycle_log(&self) -> &[(String, PluginLifecycle, PluginEvent)] {
        &self.lifecycle
    }
}
