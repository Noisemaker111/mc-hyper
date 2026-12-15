//! Version/loader abstraction: detect a mod's loader and metadata from
//! descriptor file contents (no JVM), and map version-specific symbolic
//! calls onto version-agnostic runtime hooks.
//!
//! The bridge table is purely structural over owner/method names: the
//! same hook is returned for every version/loader alias of a call, which
//! is the unified contract the pure-Rust runtime implements once.

/// A Minecraft version, normalized across naming eras.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[allow(non_camel_case_types)]
pub enum McVersion {
    V1_7_10,
    V1_12_2,
    V1_16_5,
    V1_20_1,
    V1_21_1,
    V26_X,
    Other(String),
}

impl McVersion {
    /// Parses a version string such as `"1.21.1"`, `"1.20.1"`, `"26.x"`.
    pub fn parse(s: &str) -> Self {
        let t = s.trim().trim_start_matches('v').trim();
        // Strip common range prefixes/quotes found in descriptor files.
        let t = t
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '[' | ']' | '(' | ')'))
            .trim_start_matches(['~', '^', '=', '>', '<', ' ']);
        match t {
            "1.7.10" => Self::V1_7_10,
            "1.12.2" => Self::V1_12_2,
            "1.16.5" => Self::V1_16_5,
            "1.20.1" => Self::V1_20_1,
            "1.21.1" => Self::V1_21_1,
            _ if t.starts_with("26.") || t == "26" || t.starts_with("26x") => Self::V26_X,
            _ if t.starts_with("1.21.1") => Self::V1_21_1,
            _ if t.starts_with("1.20.1") => Self::V1_20_1,
            _ if t.starts_with("1.16.5") => Self::V1_16_5,
            _ if t.starts_with("1.12.2") => Self::V1_12_2,
            _ if t.starts_with("1.7.10") => Self::V1_7_10,
            _ => Self::Other(t.to_string()),
        }
    }

    /// Known network protocol number for the version, if any.
    pub fn protocol_hint(&self) -> Option<i32> {
        match self {
            Self::V1_7_10 => Some(5),
            Self::V1_12_2 => Some(340),
            Self::V1_16_5 => Some(754),
            Self::V1_20_1 => Some(763),
            Self::V1_21_1 => Some(767),
            Self::V26_X | Self::Other(_) => None,
        }
    }
}

/// A mod loader family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ModLoader {
    #[default]
    Vanilla,
    Forge,
    NeoForge,
    Fabric,
    Quilt,
    /// Detected from `.java` source only (e.g. an `@Mod` annotation).
    SourceOnly,
}

/// Metadata detected from a mod's descriptor files / source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModDescriptor {
    pub id: String,
    pub version: String,
    pub loader: ModLoader,
    pub target_mc: McVersion,
    pub mixin_configs: Vec<String>,
}

impl Default for ModDescriptor {
    fn default() -> Self {
        Self {
            id: String::new(),
            version: String::new(),
            loader: ModLoader::Vanilla,
            target_mc: McVersion::Other(String::new()),
            mixin_configs: Vec::new(),
        }
    }
}

const KNOWN_MC: &[(&str, McVersion)] = &[
    ("1.21.1", McVersion::V1_21_1),
    ("1.20.1", McVersion::V1_20_1),
    ("1.16.5", McVersion::V1_16_5),
    ("1.12.2", McVersion::V1_12_2),
    ("1.7.10", McVersion::V1_7_10),
];

fn find_mc_version(text: &str) -> McVersion {
    for (needle, version) in KNOWN_MC {
        if text.contains(needle) {
            return version.clone();
        }
    }
    if text.contains("26.x") || text.contains("\"26.") || text.contains("26.1") {
        return McVersion::V26_X;
    }
    McVersion::Other(String::new())
}

/// Extracts the first `"key" = "value"` (toml-ish) or `"key":"value"`
/// (json-ish) or `key = "value"` assignment from `text`.
fn extract_value(text: &str, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(pos) = text.find(key) {
            let rest = &text[pos + key.len()..];
            // Skip separators/quotes/spaces up to the opening quote.
            let rest = rest.trim_start_matches(|c: char| {
                matches!(c, ' ' | '\t' | ':' | '=' | '"' | '\'')
            });
            let end = rest.find(['"', '\'', '\n', ',', '}', ']']).unwrap_or(rest.len());
            let value = rest[..end].trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn extract_mixin_configs(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find(".json") {
        let end = search_from + rel + ".json".len();
        let mut start = search_from + rel;
        while start > search_from
            && !matches!(text.as_bytes()[start - 1], b'"' | b'\'' | b' ' | b'=' | b':')
        {
            start -= 1;
        }
        let candidate = text[start..end].trim().to_string();
        if candidate.contains("mixin") && !out.contains(&candidate) {
            out.push(candidate);
        }
        search_from = end;
    }
    out
}

fn detect_java_mod(text: &str) -> Option<ModDescriptor> {
    let at = text.find("@Mod")?;
    let rest = &text[at..];
    // @Mod("id") or @Mod(modid = "id", version = "1.0")
    let id = extract_value(rest, &["modid", "modId", "\"", "("])
        .filter(|v| !v.is_empty() && !v.contains('('))?;
    let version = extract_value(rest, &["version"]).unwrap_or_default();
    Some(ModDescriptor {
        id,
        version,
        loader: ModLoader::SourceOnly,
        target_mc: find_mc_version(text),
        mixin_configs: extract_mixin_configs(text),
    })
}

/// Detects loader & metadata from `(path, content)` descriptor entries,
/// covering `neoforge.mods.toml`, `mods.toml`, `fabric.mod.json`,
/// `quilt.mod.json`, `mcmod.info`, and `.java` `@Mod` source. No JVM.
pub fn detect_mod_descriptor(entries: &[(&str, &str)]) -> ModDescriptor {
    // Priority: quilt/fabric json, neoforge/forge toml, mcmod.info, java.
    for (path, content) in entries {
        let p = path.to_ascii_lowercase();
        let base = p.rsplit('/').next().unwrap_or(&p);
        if base == "quilt.mod.json" {
            return ModDescriptor {
                id: extract_value(content, &["\"id\""]).unwrap_or_default(),
                version: extract_value(content, &["\"version\""]).unwrap_or_default(),
                loader: ModLoader::Quilt,
                target_mc: find_mc_version(content),
                mixin_configs: extract_mixin_configs(content),
            };
        }
        if base == "fabric.mod.json" {
            return ModDescriptor {
                id: extract_value(content, &["\"id\""]).unwrap_or_default(),
                version: extract_value(content, &["\"version\""]).unwrap_or_default(),
                loader: ModLoader::Fabric,
                target_mc: find_mc_version(content),
                mixin_configs: extract_mixin_configs(content),
            };
        }
        if base == "neoforge.mods.toml" || base == "mods.toml" {
            let lower = content.to_ascii_lowercase();
            let loader = if base == "neoforge.mods.toml" || lower.contains("neoforge") {
                ModLoader::NeoForge
            } else {
                ModLoader::Forge
            };
            return ModDescriptor {
                id: extract_value(content, &["modId", "modid"]).unwrap_or_default(),
                version: extract_value(content, &["version"]).unwrap_or_default(),
                loader,
                target_mc: find_mc_version(content),
                mixin_configs: extract_mixin_configs(content),
            };
        }
        if base == "mcmod.info" {
            return ModDescriptor {
                id: extract_value(content, &["\"modid\"", "\"modId\"", "\"id\""])
                    .unwrap_or_default(),
                version: extract_value(content, &["\"version\""]).unwrap_or_default(),
                loader: ModLoader::Forge,
                target_mc: find_mc_version(content),
                mixin_configs: extract_mixin_configs(content),
            };
        }
    }
    // `.java` source with an `@Mod` annotation.
    for (path, content) in entries {
        if (path.ends_with(".java") || content.contains("@Mod"))
            && let Some(desc) = detect_java_mod(content)
        {
            return desc;
        }
    }
    // Fall back to the first entry's metadata, Vanilla if nothing matched.
    if let Some((path, content)) = entries.first() {
        return ModDescriptor {
            id: extract_value(content, &["\"id\"", "modId", "\"modid\""]).unwrap_or_default(),
            version: extract_value(content, &["\"version\"", "version"]).unwrap_or_default(),
            loader: ModLoader::Vanilla,
            target_mc: {
                let mc = find_mc_version(path);
                if matches!(mc, McVersion::Other(ref s) if s.is_empty()) {
                    find_mc_version(content)
                } else {
                    mc
                }
            },
            mixin_configs: extract_mixin_configs(content),
        };
    }
    ModDescriptor::default()
}

/// Version-agnostic runtime hook contracts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MmtHookId {
    WorldGetBlockState,
    WorldSetBlockState,
    EntityGetPos,
    EntitySetPos,
    InventoryInsert,
    ListIndexedContains,
    ListIndexedIndexOf,
    ListIndexedPush,
    TickSchedule,
}

/// Maps `(McVersion, ModLoader, symbolic_owner, method_name)` — across
/// legacy SRG/MCP signatures, Mojang/Intermediary/Yarn signatures, and
/// JDK collection contracts — onto [`MmtHookId`].
#[derive(Debug, Clone, Default)]
pub struct MmtBridgeTable;

impl MmtBridgeTable {
    pub fn new() -> Self {
        Self
    }

    /// Resolves one symbolic call to its unified hook, if known.
    pub fn resolve(
        &self,
        _mc: &McVersion,
        _loader: ModLoader,
        owner: &str,
        method: &str,
    ) -> Option<MmtHookId> {
        let owner_norm = owner.trim_start_matches('L').trim_end_matches(';');
        let method_name = method.split('(').next().unwrap_or(method).trim();
        let owner_has = |needle: &str| owner_norm.contains(needle);

        // JDK collection contracts.
        let list_like = owner_has("java/util/List")
            || owner_has("java/util/ArrayList")
            || owner_has("java/util/LinkedList")
            || owner_has("java/util/Deque")
            || owner_norm.ends_with("List")
            || owner_norm.ends_with("Deque");
        if list_like {
            return match method_name {
                "contains" => Some(MmtHookId::ListIndexedContains),
                "indexOf" | "lastIndexOf" => Some(MmtHookId::ListIndexedIndexOf),
                "add" | "push" | "addLast" | "addFirst" => Some(MmtHookId::ListIndexedPush),
                _ => None,
            };
        }

        // Entity position (check before world: entity owners are distinct).
        if owner_has("entity/") || owner_has("Entity") || owner_has("entity.") {
            return match method_name {
                "getPosition" | "getPos" | "position" | "getBlockPos" | "func_174791_d"
                | "getX" | "getY" | "getZ" => Some(MmtHookId::EntityGetPos),
                "setPosition" | "setPos" | "moveTo" | "teleportTo" | "setLocation"
                | "func_174829_d" => Some(MmtHookId::EntitySetPos),
                _ => None,
            };
        }

        // Inventory insertion.
        if owner_has("Inventory") || owner_has("inventory") {
            if method_name.contains("insert")
                || method_name.contains("addItem")
                || method_name.contains("addStack")
                || method_name == "add"
            {
                return Some(MmtHookId::InventoryInsert);
            }
            return None;
        }

        // World / level block access and tick scheduling.
        if owner_has("World")
            || owner_has("Level")
            || owner_has("world/")
            || owner_has("level/")
            || owner_has("BlockGetter")
        {
            if method_name.contains("schedule") || method_name.contains("Schedule") {
                return Some(MmtHookId::TickSchedule);
            }
            return match method_name {
                // Longest names first are inherent in exact matching.
                "getBlockState" | "getBlock" | "func_180495_a" | "func_147439_a"
                | "getBlockStateAt" => Some(MmtHookId::WorldGetBlockState),
                "setBlockState" | "setBlock" | "func_180501_a" | "func_147465_d"
                | "setBlockStateAt" => Some(MmtHookId::WorldSetBlockState),
                "scheduleTick" | "schedule" | "func_175687_a" => Some(MmtHookId::TickSchedule),
                _ => None,
            };
        }

        // Owner-less / generic symbolic forms: match on method name alone.
        match method_name {
            "getBlockState" | "getBlock" => Some(MmtHookId::WorldGetBlockState),
            "setBlockState" | "setBlock" => Some(MmtHookId::WorldSetBlockState),
            "getPosition" | "getPos" => Some(MmtHookId::EntityGetPos),
            "setPosition" | "setPos" => Some(MmtHookId::EntitySetPos),
            "scheduleTick" => Some(MmtHookId::TickSchedule),
            "contains" if owner_has("List") => Some(MmtHookId::ListIndexedContains),
            _ => None,
        }
    }

    /// Alias for [`MmtBridgeTable::resolve`].
    pub fn lookup(
        &self,
        mc: &McVersion,
        loader: ModLoader,
        owner: &str,
        method: &str,
    ) -> Option<MmtHookId> {
        self.resolve(mc, loader, owner, method)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_versions_and_protocol_hints() {
        assert_eq!(McVersion::parse("1.7.10"), McVersion::V1_7_10);
        assert_eq!(McVersion::parse("1.12.2"), McVersion::V1_12_2);
        assert_eq!(McVersion::parse("1.16.5"), McVersion::V1_16_5);
        assert_eq!(McVersion::parse("1.20.1"), McVersion::V1_20_1);
        assert_eq!(McVersion::parse("1.21.1"), McVersion::V1_21_1);
        assert_eq!(McVersion::parse("26.x"), McVersion::V26_X);
        assert_eq!(McVersion::parse("1.21.1").protocol_hint(), Some(767));
        assert_eq!(McVersion::parse("1.7.10").protocol_hint(), Some(5));
        assert_eq!(McVersion::Other("9.9".into()).protocol_hint(), None);
    }

    #[test]
    fn bridge_maps_jdk_list_contracts() {
        let t = MmtBridgeTable::new();
        let mc = McVersion::V1_21_1;
        assert_eq!(
            t.resolve(&mc, ModLoader::Fabric, "java/util/List", "contains"),
            Some(MmtHookId::ListIndexedContains)
        );
        assert_eq!(
            t.resolve(&mc, ModLoader::NeoForge, "java/util/List", "indexOf"),
            Some(MmtHookId::ListIndexedIndexOf)
        );
        assert_eq!(
            t.resolve(&mc, ModLoader::Forge, "java/util/List", "add"),
            Some(MmtHookId::ListIndexedPush)
        );
    }
}
