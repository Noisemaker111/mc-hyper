//! Universal Modded Content Registry Extractor: purely structural
//! scan of every `.jar` / `.zip` datapack in a modpack folder across
//! eras (1.7.10-26.x). No JVM execution and no mod-specific names:
//! blocks, items, recipes, tags, loot tables, and custom dimensions
//! are recognised only by their standard Minecraft resource paths.
//! Malformed recipes are counted, never panicked on. Read-only.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, UNIX_EPOCH};

use mchyper_ir::sha256::sha256;
use serde_json::Value;

/// One extracted recipe, normalised across eras and loaders.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RecipeEntry {
    /// Canonical `<namespace>:<path>` id from the entry path.
    pub id: String,
    /// JSON `type` field, empty when the recipe carries none.
    pub recipe_type: String,
    /// Result item id, empty when the recipe has no plain result
    /// (custom machine recipes keep their id and type regardless).
    pub result_item: String,
    /// Result stack count (defaults to 1 when absent).
    pub result_count: u32,
    /// Deduped ingredient item/tag keys, in first-seen order.
    pub ingredient_keys: Vec<String>,
}

/// Structural shaped crafting grid extracted from a
/// `minecraft:crafting_shaped` recipe JSON (`pattern` + `key`).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShapedRecipePattern {
    /// Grid width (max pattern row length, 1..=3).
    pub width: u8,
    /// Grid height (number of pattern rows, 1..=3).
    pub height: u8,
    /// Row-major cells (`width * height` entries); blank cells are
    /// empty vectors, keyed cells hold their deduped ingredient keys
    /// in first-seen order.
    pub cells: Vec<Vec<String>>,
}

/// One extracted data tag: `<kind>/<ns>:<path>` values.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TagEntry {
    /// Normalised singular kind (`block`, `item`, or as-found).
    pub kind: String,
    /// Canonical `<namespace>:<path>` tag id.
    pub id: String,
    /// Sorted, deduped tag values as written in the file.
    pub values: Vec<String>,
}

/// One normal-mining block drop extracted structurally from a Minecraft
/// `data/<ns>/loot_table/blocks/<path>.json` file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlockDropRule {
    /// Namespaced item id dropped (e.g. `minecraft:cobblestone`).
    pub item_id: String,
    /// Minimum count dropped (clamped to `>= 1`).
    pub min_count: u32,
    /// Maximum count dropped (`>= min_count`).
    pub max_count: u32,
}

/// Deterministic, sorted content registry for a whole pack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackContentRegistry {
    /// Deduped, sorted canonical block ids.
    pub blocks: Vec<String>,
    /// Deduped, sorted canonical item ids.
    pub items: Vec<String>,
    /// Recipes sorted by id (then type/result for determinism).
    pub recipes: Vec<RecipeEntry>,
    /// Recipe id -> crafting cells. Shapeless recipes use one unordered
    /// row so repeated inputs and alternatives survive indexing and caching.
    pub shaped_patterns: BTreeMap<String, ShapedRecipePattern>,
    /// `<kind>/<ns>:<path>` -> sorted values.
    pub tags: BTreeMap<String, Vec<String>>,
    /// Deduped, sorted canonical dimension ids.
    pub dimensions: Vec<String>,
    /// Block id (`<ns>:<path>`) -> normal-mining item drops parsed from
    /// `data/<ns>/loot_table/blocks/<path>.json` (last-writer-wins).
    pub block_drops: BTreeMap<String, Vec<BlockDropRule>>,
    /// Canonical 1.21.1 synced registry id -> sorted, deduped canonical
    /// entry ids (`<ns>:<path>`) discovered purely from paths under
    /// `data/<ns>/{damage_type,worldgen/biome,...}/*.json`.
    pub synced_registries: BTreeMap<String, Vec<String>>,
    /// Non-vanilla entries of all eleven synced 1.21.1 registries
    /// ([`ALL_SYNCED_REGISTRIES`]): registry id -> entry id
    /// (`<ns>:<path>`) -> raw JSON bytes, last-writer-wins. Vanilla
    /// `minecraft:*` entries are never stored here (zero
    /// decompression, as before).
    pub modded_registry_json: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    /// Unique canonical loot-table ids seen.
    pub loot_table_count: usize,
    /// `.jar` / `.zip` archives scanned.
    pub jars_scanned: usize,
    /// Recipe JSON files skipped as unparseable.
    pub unparseable_recipes: usize,
    /// Wall time of the extraction itself.
    pub elapsed_ms: u64,
}

impl PackContentRegistry {
    /// Recursively resolves a tag reference (`#minecraft:planks` or
    /// `minecraft:planks`) of `kind` (`block`, `item`, `fluid`, ...)
    /// through `self.tags` under `<kind>/<ns>:<path>`, with a cycle
    /// guard. Returns sorted, deduped concrete ids (never `#...`
    /// references).
    pub fn resolve_tag(&self, kind: &str, tag_ref: &str) -> Vec<String> {
        let mut visited: BTreeSet<String> = BTreeSet::new();
        let mut out: BTreeSet<String> = BTreeSet::new();
        self.resolve_tag_inner(kind, tag_ref, &mut visited, &mut out);
        out.into_iter().collect()
    }

    fn resolve_tag_inner(
        &self,
        kind: &str,
        tag_ref: &str,
        visited: &mut BTreeSet<String>,
        out: &mut BTreeSet<String>,
    ) {
        let bare = tag_ref.strip_prefix('#').unwrap_or(tag_ref);
        if bare.is_empty() || !visited.insert(bare.to_owned()) {
            return;
        }
        let key = format!("{kind}/{bare}");
        let Some(values) = self.tags.get(&key) else {
            return;
        };
        for value in values {
            if let Some(nested) = value.strip_prefix('#') {
                self.resolve_tag_inner(kind, nested, visited, out);
            } else if !value.is_empty() {
                out.insert(value.clone());
            }
        }
    }

    /// Recursively resolves an item tag reference through `item/*`
    /// tags. Returns sorted, deduped concrete item ids.
    pub fn resolve_item_tag(&self, tag_ref: &str) -> Vec<String> {
        self.resolve_tag("item", tag_ref)
    }

    /// Recursively resolves a block tag reference through `block/*`
    /// tags. Returns sorted, deduped concrete block ids.
    pub fn resolve_block_tag(&self, tag_ref: &str) -> Vec<String> {
        self.resolve_tag("block", tag_ref)
    }

    /// Recursively resolves a fluid tag reference through `fluid/*`
    /// tags. Returns sorted, deduped concrete fluid ids.
    pub fn resolve_fluid_tag(&self, tag_ref: &str) -> Vec<String> {
        self.resolve_tag("fluid", tag_ref)
    }

    /// Resolves one recipe ingredient key: `#tag` expands recursively
    /// through [`Self::resolve_item_tag`], a plain item id stays a
    /// single-element vector.
    pub fn resolve_ingredient_items(&self, key: &str) -> Vec<String> {
        if key.starts_with('#') {
            self.resolve_item_tag(key)
        } else {
            vec![key.to_owned()]
        }
    }

    /// Tag entries derived from the `<kind>/<ns>:<path>` map.
    pub fn tag_entries(&self) -> Vec<TagEntry> {
        self.tags
            .iter()
            .filter_map(|(key, values)| {
                let (kind, id) = key.split_once('/')?;
                Some(TagEntry {
                    kind: kind.to_string(),
                    id: id.to_string(),
                    values: values.clone(),
                })
            })
            .collect()
    }
}

/// F11 fast recipe index: hash lookup by result item and by any
/// ingredient, mapping to positions in `PackContentRegistry.recipes`.
#[derive(Debug, Clone, Default)]
pub struct RecipeIndex {
    by_result: HashMap<String, Vec<usize>>,
    by_ingredient: HashMap<String, Vec<usize>>,
}

impl RecipeIndex {
    /// Builds the index directly from a recipe slice.
    pub fn new(recipes: &[RecipeEntry]) -> Self {
        let mut index = Self::default();
        for (pos, recipe) in recipes.iter().enumerate() {
            if !recipe.result_item.is_empty() {
                index
                    .by_result
                    .entry(recipe.result_item.clone())
                    .or_default()
                    .push(pos);
            }
            for key in &recipe.ingredient_keys {
                index.by_ingredient.entry(key.clone()).or_default().push(pos);
            }
        }
        index
    }

    /// Builds the index from a whole registry.
    pub fn from_registry(registry: &PackContentRegistry) -> Self {
        Self::new(&registry.recipes)
    }

    /// Positions of recipes whose result is `item_id` (empty if none).
    pub fn lookup_by_result(&self, item_id: &str) -> &[usize] {
        self.by_result.get(item_id).map_or(&[], Vec::as_slice)
    }

    /// Positions of recipes using `item_id` as an ingredient.
    pub fn lookup_by_ingredient(&self, item_id: &str) -> &[usize] {
        self.by_ingredient.get(item_id).map_or(&[], Vec::as_slice)
    }
}

// ------------------------------------------------------------ partial

#[derive(Debug, Clone)]
struct ScannedRecipe {
    recipe: RecipeEntry,
    pattern: Option<ShapedRecipePattern>,
}

#[derive(Debug, Default)]
struct Partial {
    blocks: BTreeSet<String>,
    items: BTreeSet<String>,
    recipes: Vec<ScannedRecipe>,
    tags: BTreeMap<String, BTreeSet<String>>,
    dimensions: BTreeSet<String>,
    loot_tables: BTreeSet<String>,
    block_drops: BTreeMap<String, Vec<BlockDropRule>>,
    synced_registries: BTreeMap<String, BTreeSet<String>>,
    modded_registry_json: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    unparseable_recipes: usize,
}

impl Partial {
    fn merge(&mut self, other: Partial) {
        self.blocks.extend(other.blocks);
        self.items.extend(other.items);
        self.recipes.extend(other.recipes);
        for (key, values) in other.tags {
            self.tags.entry(key).or_default().extend(values);
        }
        self.dimensions.extend(other.dimensions);
        self.loot_tables.extend(other.loot_tables);
        for (block_id, drops) in other.block_drops {
            self.block_drops.insert(block_id, drops);
        }
        for (registry_id, entries) in other.synced_registries {
            self.synced_registries
                .entry(registry_id)
                .or_default()
                .extend(entries);
        }
        for (registry_id, entries) in other.modded_registry_json {
            let slot = self.modded_registry_json.entry(registry_id).or_default();
            for (entry_id, bytes) in entries {
                slot.insert(entry_id, bytes);
            }
        }
        self.unparseable_recipes += other.unparseable_recipes;
    }
}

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

fn u64le(bytes: &[u8], off: usize) -> Option<u64> {
    bytes.get(off..off + 8).map(|s| {
        u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
    })
}

/// Entry classes recognised purely by standard resource paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryKind {
    Block,
    Item,
    Recipe,
    Tag,
    Dimension,
    LootTable,
    SyncedRegistry(&'static str),
}

fn classify(name: &str) -> Option<(EntryKind, String)> {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("meta-inf/versions/") || !lower.ends_with(".json") {
        return None;
    }
    let segs: Vec<&str> = lower.split('/').collect();
    let path = |from: usize| segs[from..].join("/");
    let strip = |p: &str| p.strip_suffix(".json").unwrap_or(p).to_string();
    let prefixed = |ns: &str, from: usize| format!("{ns}:{}", strip(&path(from)));
    match segs.first().copied() {
        Some("assets") if segs.len() >= 4 => {
            let ns = segs[1];
            match segs[2] {
                "blockstates" => Some((EntryKind::Block, prefixed(ns, 3))),
                "models" if segs.get(3) == Some(&"item") && segs.len() >= 5 => {
                    Some((EntryKind::Item, prefixed(ns, 4)))
                }
                // Legacy 1.12-era Forge recipe JSONs live under assets/.
                "recipes" if !segs[3].starts_with('_') => {
                    Some((EntryKind::Recipe, prefixed(ns, 3)))
                }
                _ => None,
            }
        }
        Some("data") if segs.len() >= 4 => {
            let ns = segs[1];
            match segs[2] {
                "recipe" | "recipes" => Some((EntryKind::Recipe, prefixed(ns, 3))),
                "tags" if segs.len() >= 5 => {
                    let kind = match segs[3] {
                        "blocks" => "block",
                        "items" => "item",
                        other => other,
                    };
                    Some((EntryKind::Tag, format!("{kind}/{}", prefixed(ns, 4))))
                }
                "dimension" | "dimensions" => {
                    Some((EntryKind::Dimension, prefixed(ns, 3)))
                }
                "loot_table" | "loot_tables" => {
                    Some((EntryKind::LootTable, prefixed(ns, 3)))
                }
                "worldgen" if segs.get(3) == Some(&"biome") && segs.len() >= 5 => Some((
                    EntryKind::SyncedRegistry("minecraft:worldgen/biome"),
                    prefixed(ns, 4),
                )),
                "damage_type" => Some((
                    EntryKind::SyncedRegistry("minecraft:damage_type"),
                    prefixed(ns, 3),
                )),
                "dimension_type" => Some((
                    EntryKind::SyncedRegistry("minecraft:dimension_type"),
                    prefixed(ns, 3),
                )),
                "painting_variant" => Some((
                    EntryKind::SyncedRegistry("minecraft:painting_variant"),
                    prefixed(ns, 3),
                )),
                "banner_pattern" => Some((
                    EntryKind::SyncedRegistry("minecraft:banner_pattern"),
                    prefixed(ns, 3),
                )),
                "wolf_variant" => Some((
                    EntryKind::SyncedRegistry("minecraft:wolf_variant"),
                    prefixed(ns, 3),
                )),
                "trim_material" => Some((
                    EntryKind::SyncedRegistry("minecraft:trim_material"),
                    prefixed(ns, 3),
                )),
                "trim_pattern" => Some((
                    EntryKind::SyncedRegistry("minecraft:trim_pattern"),
                    prefixed(ns, 3),
                )),
                "enchantment" => Some((
                    EntryKind::SyncedRegistry("minecraft:enchantment"),
                    prefixed(ns, 3),
                )),
                "jukebox_song" => Some((
                    EntryKind::SyncedRegistry("minecraft:jukebox_song"),
                    prefixed(ns, 3),
                )),
                "chat_type" => Some((
                    EntryKind::SyncedRegistry("minecraft:chat_type"),
                    prefixed(ns, 3),
                )),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether an entry needs decompression (recipes and tags only).
const fn needs_content(kind: EntryKind) -> bool {
    matches!(kind, EntryKind::Recipe | EntryKind::Tag)
}

/// All eleven synced 1.21.1 datapack registries whose non-vanilla
/// entries carry their full datapack JSON payload on the wire.
pub const ALL_SYNCED_REGISTRIES: [&str; 11] = [
    "minecraft:damage_type",
    "minecraft:painting_variant",
    "minecraft:banner_pattern",
    "minecraft:jukebox_song",
    "minecraft:chat_type",
    "minecraft:dimension_type",
    "minecraft:worldgen/biome",
    "minecraft:enchantment",
    "minecraft:wolf_variant",
    "minecraft:trim_material",
    "minecraft:trim_pattern",
];

/// Backward-compatible alias for [`ALL_SYNCED_REGISTRIES`] (now
/// covering all eleven synced registries, not only the original six).
pub const SELF_CONTAINED_SYNCED_REGISTRIES: [&str; 11] = ALL_SYNCED_REGISTRIES;

/// Whether `(registry_id, entry_id)` is a non-vanilla entry of one of
/// the eleven synced registries, so its raw JSON bytes must be kept
/// for later Network NBT conversion. Vanilla `minecraft:*` entries
/// are excluded so base-JAR extraction stays zero-decompression.
fn is_modded_json_entry(registry_id: &str, entry_id: &str) -> bool {
    ALL_SYNCED_REGISTRIES.contains(&registry_id)
        && entry_id
            .split_once(':')
            .is_some_and(|(ns, path)| ns != "minecraft" && !path.is_empty())
}

const MAX_CONTENT_BYTES: usize = 4 * 1024 * 1024;

/// Central-directory scan of one archive's bytes. Returns `None`
/// only when the zip structure itself is unreadable; odd entries
/// are skipped, never panicked on.
fn scan_archive_bytes(jar: &[u8], out: &mut Partial) {
    if jar.len() < 22 {
        return;
    }
    let window_start = jar.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    let mut pos = jar.len() - 22;
    loop {
        if u32le(jar, pos) == Some(0x0605_4b50) {
            let comment_len = usize::from(u16le(jar, pos + 20).unwrap_or(0));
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
    let Some(eocd) = eocd else { return };
    let mut count = usize::from(u16le(jar, eocd + 10).unwrap_or(0));
    let mut cursor64 = u32le(jar, eocd + 16).unwrap_or(0) as usize;
    // Zip64 end-of-central-directory, when the classic fields saturate.
    let eocd64 = u32le(jar, eocd + 16) == Some(u32::MAX);
    if eocd64
        && eocd >= 20
        && u32le(jar, eocd - 20) == Some(0x0706_4b50)
        && let Some(z64) = u64le(jar, eocd - 20 + 8).map(|v| v as usize)
        && u32le(jar, z64) == Some(0x0606_4b50)
    {
        count = u64le(jar, z64 + 32).unwrap_or(0) as usize;
        cursor64 = u64le(jar, z64 + 48).unwrap_or(0) as usize;
    }
    let mut cursor = cursor64;
    for _ in 0..count {
        if u32le(jar, cursor) != Some(0x0201_4b50) {
            return;
        }
        let method = u16le(jar, cursor + 10).unwrap_or(u16::MAX);
        let compressed_size = u32le(jar, cursor + 20).unwrap_or(0) as usize;
        let uncompressed_size = u32le(jar, cursor + 24).unwrap_or(0) as usize;
        let name_len = usize::from(u16le(jar, cursor + 28).unwrap_or(0));
        let extra_len = usize::from(u16le(jar, cursor + 30).unwrap_or(0));
        let comment_len = usize::from(u16le(jar, cursor + 32).unwrap_or(0));
        let local_offset = u32le(jar, cursor + 42).unwrap_or(0) as usize;
        let name_start = cursor + 46;
        let Some(name_bytes) = jar.get(name_start..name_start + name_len) else {
            return;
        };
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        cursor = name_start + name_len + extra_len + comment_len;
        let Some((kind, id)) = classify(&name) else {
            continue;
        };
        let block_loot_id = if kind == EntryKind::LootTable {
            out.loot_tables.insert(id.clone());
            block_id_from_loot_table_id(&id)
        } else {
            None
        };
        let modded_json_target = match kind {
            EntryKind::SyncedRegistry(registry_id) if is_modded_json_entry(registry_id, &id) => {
                // Record the synced entry even if its JSON bytes cannot
                // be read below; only the JSON payload is best-effort.
                out.synced_registries
                    .entry(registry_id.to_owned())
                    .or_default()
                    .insert(id.clone());
                Some((registry_id.to_owned(), id.clone()))
            }
            _ => None,
        };
        if !needs_content(kind) && block_loot_id.is_none() && modded_json_target.is_none() {
            match kind {
                EntryKind::Block => {
                    out.blocks.insert(id);
                }
                EntryKind::Item => {
                    out.items.insert(id);
                }
                EntryKind::Dimension => {
                    out.dimensions.insert(id);
                }
                EntryKind::SyncedRegistry(registry_id) => {
                    out.synced_registries
                        .entry(registry_id.to_owned())
                        .or_default()
                        .insert(id);
                }
                EntryKind::LootTable | EntryKind::Recipe | EntryKind::Tag => {}
            }
            continue;
        }
        if uncompressed_size > MAX_CONTENT_BYTES
            || u32le(jar, local_offset) != Some(0x0403_4b50)
        {
            if kind == EntryKind::Recipe {
                out.unparseable_recipes += 1;
            }
            continue;
        }
        let local_name_len = usize::from(u16le(jar, local_offset + 26).unwrap_or(0));
        let local_extra_len = usize::from(u16le(jar, local_offset + 28).unwrap_or(0));
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let Some(data) = jar.get(data_start..data_start + compressed_size) else {
            if kind == EntryKind::Recipe {
                out.unparseable_recipes += 1;
            }
            continue;
        };
        let entry_bytes = match method {
            0 => data.to_vec(),
            8 => {
                let mut decoder = flate2::read::DeflateDecoder::new(data);
                let mut buf = Vec::with_capacity(uncompressed_size);
                if decoder.read_to_end(&mut buf).is_err() || buf.len() != uncompressed_size {
                    if kind == EntryKind::Recipe {
                        out.unparseable_recipes += 1;
                    }
                    continue;
                }
                buf
            }
            _ => {
                if kind == EntryKind::Recipe {
                    out.unparseable_recipes += 1;
                }
                continue;
            }
        };
        match kind {
            EntryKind::Recipe => match parse_recipe_with_pattern(&id, &entry_bytes) {
                Some((recipe, pattern)) => {
                    out.recipes.push(ScannedRecipe { recipe, pattern });
                }
                None => out.unparseable_recipes += 1,
            },
            EntryKind::Tag => {
                if let Some(values) = parse_tag_values(&entry_bytes) {
                    out.tags.entry(id).or_default().extend(values);
                }
            }
            EntryKind::LootTable => {
                if let Some(block_id) = block_loot_id
                    && let Some(drops) = parse_block_loot_table(&entry_bytes)
                {
                    out.block_drops.insert(block_id, drops);
                }
            }
            EntryKind::SyncedRegistry(_) => {
                if let Some((registry_id, entry_id)) = modded_json_target {
                    out.modded_registry_json
                        .entry(registry_id)
                        .or_default()
                        .insert(entry_id, entry_bytes);
                }
            }
            _ => {}
        }
    }
}

fn scan_archive(path: &Path, out: &mut Partial) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    scan_archive_bytes(&bytes, out);
}

// ------------------------------------------------------------ JSON bits

fn parse_result(value: &Value) -> (String, u32) {
    match value {
        Value::String(s) => (s.clone(), 1),
        Value::Array(items) => items
            .first()
            .map_or_else(|| (String::new(), 1), parse_result),
        Value::Object(map) => {
            let item = map
                .get("item")
                .or_else(|| map.get("id"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let count = map
                .get("count")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .min(u64::from(u32::MAX)) as u32;
            (item, count.max(1))
        }
        _ => (String::new(), 1),
    }
}

fn collect_ingredients(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => {
            if !s.is_empty() {
                out.push(s.clone());
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_ingredients(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(item) = map
                .get("item")
                .or_else(|| map.get("id"))
                .and_then(Value::as_str)
            {
                out.push(item.to_string());
                return;
            }
            if let Some(tag) = map.get("tag").and_then(Value::as_str) {
                out.push(format!("#{tag}"));
                return;
            }
            if let Some(ore) = map.get("ore").and_then(Value::as_str) {
                out.push(ore.to_string());
                return;
            }
            for (key, child) in map {
                if key != "type" {
                    collect_ingredients(child, out);
                }
            }
        }
        _ => {}
    }
}

/// Parses a shaped crafting grid (`pattern` + `key`) structurally.
/// Returns `None` when the shape is missing, outside 1..=3 rows of
/// 1..=3 chars, or `key` is not an object.
fn parse_shaped_pattern(map: &serde_json::Map<String, Value>) -> Option<ShapedRecipePattern> {
    let rows = map.get("pattern")?.as_array()?;
    let key_map = map.get("key")?.as_object()?;
    if rows.is_empty() || rows.len() > 3 {
        return None;
    }
    let mut row_chars: Vec<Vec<char>> = Vec::with_capacity(rows.len());
    let mut width = 0usize;
    for row in rows {
        let chars: Vec<char> = row.as_str()?.chars().collect();
        if chars.is_empty() || chars.len() > 3 {
            return None;
        }
        width = width.max(chars.len());
        row_chars.push(chars);
    }
    if width == 0 || width > 3 {
        return None;
    }
    let height = row_chars.len();
    let mut cells: Vec<Vec<String>> = Vec::with_capacity(width * height);
    for chars in &row_chars {
        for col in 0..width {
            let Some(&ch) = chars.get(col) else {
                cells.push(Vec::new());
                continue;
            };
            if ch == ' ' {
                cells.push(Vec::new());
                continue;
            }
            let slot = key_map.get(&ch.to_string())?;
            let mut keys: Vec<String> = Vec::new();
            collect_ingredients(slot, &mut keys);
            let mut seen: BTreeSet<String> = BTreeSet::new();
            keys.retain(|k| seen.insert(k.clone()));
            cells.push(keys);
        }
    }
    Some(ShapedRecipePattern {
        width: u8::try_from(width).ok()?,
        height: u8::try_from(height).ok()?,
        cells,
    })
}

#[cfg(test)]
fn parse_recipe(id: &str, bytes: &[u8]) -> Option<RecipeEntry> {
    parse_recipe_with_pattern(id, bytes).map(|(recipe, _)| recipe)
}

fn parse_recipe_with_pattern(
    id: &str,
    bytes: &[u8],
) -> Option<(RecipeEntry, Option<ShapedRecipePattern>)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let value: Value = serde_json::from_str(text).ok()?;
    let map = value.as_object()?;
    let recipe_type = map
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (result_item, result_count) = ["result", "output", "main_output"]
        .iter()
        .find_map(|key| map.get(*key))
        .map_or_else(|| (String::new(), 1), parse_result);
    let mut ingredient_keys: Vec<String> = Vec::new();
    for key in ["ingredients", "ingredient", "key", "input", "inputs"] {
        if let Some(v) = map.get(key) {
            collect_ingredients(v, &mut ingredient_keys);
        }
    }
    // Dedup, first-seen order.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    ingredient_keys.retain(|k| seen.insert(k.clone()));
    let pattern = if recipe_type == "minecraft:crafting_shapeless" {
        let inputs = map.get("ingredients")?.as_array()?;
        if !(1..=9).contains(&inputs.len()) {
            return None;
        }
        let mut cells = Vec::new();
        for input in inputs {
            let mut choices = Vec::new();
            collect_ingredients(input, &mut choices);
            if choices.is_empty() {
                return None;
            }
            cells.push(choices);
        }
        Some(ShapedRecipePattern {
            width: u8::try_from(cells.len()).ok()?,
            height: 1,
            cells,
        })
    } else {
        parse_shaped_pattern(map)
    };
    Some((
        RecipeEntry {
            id: id.to_string(),
            recipe_type,
            result_item,
            result_count,
            ingredient_keys,
        },
        pattern,
    ))
}

fn parse_tag_values(bytes: &[u8]) -> Option<Vec<String>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let value: Value = serde_json::from_str(text).ok()?;
    let values = value.get("values")?.as_array()?;
    let mut out: Vec<String> = Vec::new();
    for entry in values {
        match entry {
            Value::String(s) => out.push(s.clone()),
            Value::Object(map) => {
                if let Some(id) = map.get("id").and_then(Value::as_str) {
                    out.push(id.to_string());
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// Converts a canonical loot-table id (`<ns>:blocks/<path>`) into its
/// block id (`<ns>:<path>`). Non-block loot tables return `None`.
fn block_id_from_loot_table_id(loot_id: &str) -> Option<String> {
    let (ns, rest) = loot_id.split_once(':')?;
    let block_path = rest.strip_prefix("blocks/")?;
    if ns.is_empty() || block_path.is_empty() {
        return None;
    }
    Some(format!("{ns}:{block_path}"))
}

fn value_mentions_silk_touch(value: &Value) -> bool {
    match value {
        Value::String(s) => s.contains("silk_touch"),
        Value::Array(arr) => arr.iter().any(value_mentions_silk_touch),
        Value::Object(map) => map.values().any(value_mentions_silk_touch),
        _ => false,
    }
}

fn extract_set_count_bounds(functions: Option<&Vec<Value>>) -> (u32, u32) {
    let mut min_c = 1u32;
    let mut max_c = 1u32;
    let Some(funcs) = functions else {
        return (min_c, max_c);
    };
    for func in funcs {
        let Some(map) = func.as_object() else {
            continue;
        };
        let fn_name = map.get("function").and_then(Value::as_str).unwrap_or("");
        if fn_name != "minecraft:set_count" && fn_name != "set_count" {
            continue;
        }
        let Some(count) = map.get("count") else {
            continue;
        };
        if let Some(n) = count.as_f64() {
            let v = (n.round().max(1.0) as u32).min(64);
            min_c = v;
            max_c = v;
        } else if let Some(cmap) = count.as_object() {
            let lo = cmap
                .get("min")
                .and_then(Value::as_f64)
                .map_or(1, |n| (n.round().max(1.0) as u32).min(64));
            let hi = cmap
                .get("max")
                .and_then(Value::as_f64)
                .map_or(lo, |n| (n.round().max(1.0) as u32).min(64));
            min_c = lo.min(hi);
            max_c = lo.max(hi);
        }
    }
    (min_c, max_c)
}

fn collect_normal_loot_entry(entry: &Value, out: &mut Vec<BlockDropRule>) {
    let Some(map) = entry.as_object() else {
        return;
    };
    let kind = map.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "minecraft:item" | "item" => {
            if let Some(item_id) = map.get("name").and_then(Value::as_str)
                && !item_id.is_empty()
            {
                let (min_count, max_count) =
                    extract_set_count_bounds(map.get("functions").and_then(Value::as_array));
                out.push(BlockDropRule {
                    item_id: item_id.to_owned(),
                    min_count,
                    max_count,
                });
            }
        }
        "minecraft:alternatives" | "alternatives" => {
            let Some(children) = map.get("children").and_then(Value::as_array) else {
                return;
            };
            // Prefer the first normal-mining (non-Silk-Touch) alternative.
            if let Some(normal) = children.iter().find(|child| {
                !child
                    .get("conditions")
                    .is_some_and(value_mentions_silk_touch)
            }) {
                collect_normal_loot_entry(normal, out);
            } else if let Some(first) = children.first() {
                collect_normal_loot_entry(first, out);
            }
        }
        "minecraft:group" | "group" | "minecraft:sequence" | "sequence" => {
            if let Some(children) = map.get("children").and_then(Value::as_array) {
                for child in children {
                    collect_normal_loot_entry(child, out);
                }
            }
        }
        _ => {}
    }
}

/// Structurally parses a Minecraft block loot-table JSON into its
/// normal-mining (non-Silk-Touch) drop rules.
fn parse_block_loot_table(bytes: &[u8]) -> Option<Vec<BlockDropRule>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let value: Value = serde_json::from_str(text).ok()?;
    let pools = value.get("pools")?.as_array()?;
    let mut drops = Vec::new();
    for pool in pools {
        if pool
            .get("conditions")
            .is_some_and(value_mentions_silk_touch)
        {
            continue;
        }
        if let Some(entries) = pool.get("entries").and_then(Value::as_array) {
            for entry in entries {
                collect_normal_loot_entry(entry, &mut drops);
            }
        }
    }
    if drops.is_empty() { None } else { Some(drops) }
}

// ------------------------------------------------------------ file walk

fn is_archive(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("jar") || ext.eq_ignore_ascii_case("zip")
    })
}

fn collect_archives(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_archives(&path, out);
        } else if is_archive(&path) {
            out.push(path);
        }
    }
}

/// Directories named `datapacks` anywhere under `root` (bounded walk).
fn collect_datapack_dirs(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(root) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if !path.is_dir() {
            continue;
        }
        if path.file_name().is_some_and(|n| n == "datapacks") {
            out.push(path.clone());
        }
        // Never descend into the mods tree looking for datapacks.
        if path.file_name().is_some_and(|n| n == "mods") {
            continue;
        }
        collect_datapack_dirs(&path, out);
    }
}

/// Loose datapack JSONs: reconstruct the virtual entry path from the
/// `data/` or `assets/` segment onward and feed the same classifier.
fn scan_loose_dir(dir: &Path, out: &mut Partial) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            scan_loose_dir(&path, out);
            continue;
        }
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            continue;
        }
        let rel = path.to_string_lossy().replace('\\', "/");
        let Some(start) = ["/data/", "/assets/"]
            .iter()
            .filter_map(|marker| rel.find(marker).map(|i| i + 1))
            .min()
            .or_else(|| {
                (rel.starts_with("data/") || rel.starts_with("assets/")).then_some(0)
            })
        else {
            continue;
        };
        let virtual_name = &rel[start..];
        let Some((kind, id)) = classify(virtual_name) else {
            continue;
        };
        match kind {
            EntryKind::Block => {
                out.blocks.insert(id);
            }
            EntryKind::Item => {
                out.items.insert(id);
            }
            EntryKind::Dimension => {
                out.dimensions.insert(id);
            }
            EntryKind::SyncedRegistry(registry_id) => {
                let keep_json = is_modded_json_entry(registry_id, &id);
                out.synced_registries
                    .entry(registry_id.to_owned())
                    .or_default()
                    .insert(id.clone());
                if keep_json
                    && let Ok(meta) = std::fs::metadata(&path)
                    && meta.len() <= MAX_CONTENT_BYTES as u64
                    && let Ok(bytes) = std::fs::read(&path)
                {
                    out.modded_registry_json
                        .entry(registry_id.to_owned())
                        .or_default()
                        .insert(id, bytes);
                }
            }
            EntryKind::LootTable => {
                out.loot_tables.insert(id.clone());
                if let Some(block_id) = block_id_from_loot_table_id(&id)
                    && let Ok(bytes) = std::fs::read(&path)
                    && let Some(drops) = parse_block_loot_table(&bytes)
                {
                    out.block_drops.insert(block_id, drops);
                }
            }
            EntryKind::Recipe | EntryKind::Tag => {
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                match kind {
                    EntryKind::Recipe => match parse_recipe_with_pattern(&id, &bytes) {
                        Some((recipe, pattern)) => {
                            out.recipes.push(ScannedRecipe { recipe, pattern });
                        }
                        None => out.unparseable_recipes += 1,
                    },
                    EntryKind::Tag => {
                        if let Some(values) = parse_tag_values(&bytes) {
                            out.tags.entry(id).or_default().extend(values);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

// ------------------------------------------------------------ public API

/// Result of loading a pack content registry from disk cache or
/// extracting it fresh on cache miss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedPackContentRegistry {
    /// Extracted or cached pack content registry.
    pub registry: PackContentRegistry,
    /// `true` when served from a valid on-disk cache file.
    pub cache_hit: bool,
    /// Size in bytes of the on-disk cache file.
    pub cache_bytes: usize,
    /// Wall time of the load-or-extract call in milliseconds.
    pub elapsed_ms: u64,
}

/// Backward-compatible alias for the cached registry result.
pub type CachedContentResult = CachedPackContentRegistry;

/// Discovers `.jar` / `.zip` archives and `datapacks` directories under
/// `pack_or_mods_dir`, matching the exact traversal of
/// [`extract_pack_content_registry`].
fn discover_pack_inputs(
    pack_or_mods_dir: &Path,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), io::Error> {
    if !pack_or_mods_dir.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no such path: {}", pack_or_mods_dir.display()),
        ));
    }

    let mut archives: Vec<PathBuf> = Vec::new();
    let mut datapack_dirs: Vec<PathBuf> = Vec::new();
    if pack_or_mods_dir.is_file() {
        if is_archive(pack_or_mods_dir) {
            archives.push(pack_or_mods_dir.to_path_buf());
        }
    } else {
        let mods_dir = pack_or_mods_dir.join("mods");
        if mods_dir.is_dir() {
            collect_archives(&mods_dir, &mut archives);
        } else {
            collect_archives(pack_or_mods_dir, &mut archives);
        }
        collect_datapack_dirs(pack_or_mods_dir, &mut datapack_dirs);
        let mut seen: BTreeSet<PathBuf> = archives.iter().cloned().collect();
        for dir in &datapack_dirs {
            let mut extra = Vec::new();
            collect_archives(dir, &mut extra);
            for path in extra {
                if seen.insert(path.clone()) {
                    archives.push(path);
                }
            }
        }
        archives.sort();
        archives.dedup();
    }
    archives.sort();
    archives.dedup();
    Ok((archives, datapack_dirs))
}

fn collect_loose_json_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_loose_json_files(&path, out);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            out.push(path);
        }
    }
}

fn relative_fingerprint_key(root: &Path, path: &Path) -> String {
    if root.is_file() {
        return path.file_name().map_or_else(
            || path.to_string_lossy().replace('\\', "/"),
            |n| n.to_string_lossy().replace('\\', "/"),
        );
    }
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn modified_timestamp(meta: &std::fs::Metadata) -> (u8, u64, u32) {
    let Ok(mtime) = meta.modified() else {
        return (0, 0, 0);
    };
    match mtime.duration_since(UNIX_EPOCH) {
        Ok(d) => (0, d.as_secs(), d.subsec_nanos()),
        Err(e) => {
            let d = e.duration();
            (1, d.as_secs(), d.subsec_nanos())
        }
    }
}

/// Computes a fast, deterministic SHA-256 metadata fingerprint over all
/// discovered `.jar` / datapack `.zip` / loose datapack `.json` files
/// under `pack_or_mods_dir` using `(relative_path, size, mtime)`.
pub fn compute_pack_content_fingerprint(pack_or_mods_dir: &Path) -> Result<[u8; 32], io::Error> {
    compute_pack_content_fingerprint_with_base_jars(pack_or_mods_dir, &[])
}

/// Computes the pack fingerprint plus `(path, size, mtime)` for every
/// existing base data JAR, so adding/changing a base JAR invalidates the
/// content-registry cache key automatically. Missing base JARs are
/// silently skipped (they are skipped during extraction too).
fn compute_pack_content_fingerprint_with_base_jars(
    pack_or_mods_dir: &Path,
    base_jars: &[PathBuf],
) -> Result<[u8; 32], io::Error> {
    let (archives, datapack_dirs) = discover_pack_inputs(pack_or_mods_dir)?;
    let mut paths = archives;
    if pack_or_mods_dir.is_dir() {
        for dir in &datapack_dirs {
            collect_loose_json_files(dir, &mut paths);
        }
        for sub in ["data", "assets"] {
            let root_sub = pack_or_mods_dir.join(sub);
            if root_sub.is_dir() {
                collect_loose_json_files(&root_sub, &mut paths);
            }
        }
    }

    let mut keyed: Vec<(String, PathBuf)> = paths
        .into_iter()
        .map(|p| (relative_fingerprint_key(pack_or_mods_dir, &p), p))
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    keyed.dedup_by(|a, b| a.0 == b.0);

    let mut buf = Vec::with_capacity(keyed.len() * 64 + base_jars.len() * 96);
    // Salt: v5 caches written before all-eleven-registry JSON capture
    // lack `worldgen/biome`/`enchantment`/etc. payloads, so orphan them
    // (cache file names derive from this fingerprint; format stays v5).
    buf.extend_from_slice(b"all11-v1\0");
    for (rel, full_path) in keyed {
        let meta = std::fs::metadata(&full_path)?;
        let (sign, secs, nanos) = modified_timestamp(&meta);
        let rel_len = u32::try_from(rel.len()).unwrap_or(u32::MAX);
        buf.extend_from_slice(&rel_len.to_le_bytes());
        buf.extend_from_slice(rel.as_bytes());
        buf.extend_from_slice(&meta.len().to_le_bytes());
        buf.push(sign);
        buf.extend_from_slice(&secs.to_le_bytes());
        buf.extend_from_slice(&nanos.to_le_bytes());
    }
    for base_jar in base_jars {
        let Ok(meta) = std::fs::metadata(base_jar) else {
            continue;
        };
        let key = base_jar.to_string_lossy().replace('\\', "/");
        let (sign, secs, nanos) = modified_timestamp(&meta);
        let key_len = u32::try_from(key.len()).unwrap_or(u32::MAX);
        buf.extend_from_slice(&key_len.to_le_bytes());
        buf.extend_from_slice(key.as_bytes());
        buf.extend_from_slice(&meta.len().to_le_bytes());
        buf.push(sign);
        buf.extend_from_slice(&secs.to_le_bytes());
        buf.extend_from_slice(&nanos.to_le_bytes());
    }
    Ok(sha256(&buf))
}

fn hex16(digest: &[u8; 32]) -> String {
    let mut out = String::with_capacity(16);
    for byte in &digest[..8] {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                out.push(comp);
            }
        }
    }
    out
}

fn to_abs_lexical(path: &Path) -> Result<PathBuf, io::Error> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    Ok(lexical_normalize(&joined))
}

fn resolve_existing_prefix_canonical(path: &Path) -> Result<PathBuf, io::Error> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut existing = abs.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }
    let mut resolved = if existing.exists() {
        std::fs::canonicalize(existing)?
    } else {
        lexical_normalize(existing)
    };
    for comp in tail.into_iter().rev() {
        if comp == ".." {
            resolved.pop();
        } else if comp != "." {
            resolved.push(comp);
        }
    }
    Ok(resolved)
}

fn ensure_cache_outside_pack(pack_or_mods_dir: &Path, cache_dir: &Path) -> Result<(), io::Error> {
    let lex_pack = to_abs_lexical(pack_or_mods_dir)?;
    let lex_cache = to_abs_lexical(cache_dir)?;
    if lex_cache.starts_with(&lex_pack) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "refusing to place cache_dir ({}) inside pack_or_mods_dir ({})",
                cache_dir.display(),
                pack_or_mods_dir.display()
            ),
        ));
    }
    if pack_or_mods_dir.exists() {
        let canon_pack = std::fs::canonicalize(pack_or_mods_dir)?;
        let canon_cache = resolve_existing_prefix_canonical(cache_dir)?;
        if canon_cache.starts_with(&canon_pack) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "refusing to place cache_dir ({}) inside pack_or_mods_dir ({})",
                    cache_dir.display(),
                    pack_or_mods_dir.display()
                ),
            ));
        }
    }
    Ok(())
}

// ------------------------------------------------------------ binary codec

const CACHE_MAGIC: &[u8; 8] = b"MCHREG01";
const CACHE_VERSION: u8 = 6;
const CACHE_HEADER_LEN: usize = 8 + 1 + 32 + 13 * 8;
const CACHE_TRAILER_LEN: usize = 8;

fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    x
}

fn payload_checksum(bytes: &[u8]) -> u64 {
    let len = bytes.len() as u64;
    let mut h1 = 0x9e37_79b9_7f4a_7c15u64 ^ len;
    let mut h2 = 0xc2b2_ae3d_27d4_eb4fu64 ^ len.rotate_left(32);
    let (chunks, tail) = bytes.as_chunks::<8>();
    for word in chunks {
        let v = u64::from_le_bytes(*word);
        h1 = mix64(h1 ^ v).rotate_left(27) ^ v.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h2 = mix64(h2.wrapping_add(v.rotate_left(31))).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    }
    let mut tail_word = 0u64;
    for (i, &b) in tail.iter().enumerate() {
        tail_word |= u64::from(b) << (8 * i);
    }
    h1 = mix64(h1 ^ tail_word);
    h2 = mix64(h2.wrapping_add(tail_word.rotate_left(17)));
    mix64(h1 ^ h2.rotate_left(32))
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

fn write_str(out: &mut Vec<u8>, text: &str) {
    write_varint(out, text.len() as u64);
    out.extend_from_slice(text.as_bytes());
}

fn encode_registry(
    registry: &PackContentRegistry,
    fingerprint: &[u8; 32],
) -> Vec<u8> {
    let estimated = CACHE_HEADER_LEN
        + CACHE_TRAILER_LEN
        + registry.blocks.len() * 28
        + registry.items.len() * 28
        + registry.recipes.len() * 128
        + registry.shaped_patterns.len() * 160
        + registry.tags.len() * 64
        + registry.dimensions.len() * 28
        + registry.synced_registries.len() * 64;
    let mut out = Vec::with_capacity(estimated);
    out.extend_from_slice(CACHE_MAGIC);
    out.push(CACHE_VERSION);
    out.extend_from_slice(fingerprint);
    out.extend_from_slice(&(registry.jars_scanned as u64).to_le_bytes());
    out.extend_from_slice(&(registry.unparseable_recipes as u64).to_le_bytes());
    out.extend_from_slice(&(registry.loot_table_count as u64).to_le_bytes());
    out.extend_from_slice(&registry.elapsed_ms.to_le_bytes());
    out.extend_from_slice(&(registry.blocks.len() as u64).to_le_bytes());
    out.extend_from_slice(&(registry.items.len() as u64).to_le_bytes());
    out.extend_from_slice(&(registry.recipes.len() as u64).to_le_bytes());
    out.extend_from_slice(&(registry.tags.len() as u64).to_le_bytes());
    out.extend_from_slice(&(registry.dimensions.len() as u64).to_le_bytes());
    out.extend_from_slice(&(registry.shaped_patterns.len() as u64).to_le_bytes());
    out.extend_from_slice(&(registry.block_drops.len() as u64).to_le_bytes());
    out.extend_from_slice(&(registry.synced_registries.len() as u64).to_le_bytes());
    out.extend_from_slice(&(registry.modded_registry_json.len() as u64).to_le_bytes());

    for block in &registry.blocks {
        write_str(&mut out, block);
    }
    for item in &registry.items {
        write_str(&mut out, item);
    }
    for recipe in &registry.recipes {
        write_str(&mut out, &recipe.id);
        write_str(&mut out, &recipe.recipe_type);
        write_str(&mut out, &recipe.result_item);
        out.extend_from_slice(&recipe.result_count.to_le_bytes());
        write_varint(&mut out, recipe.ingredient_keys.len() as u64);
        for key in &recipe.ingredient_keys {
            write_str(&mut out, key);
        }
    }
    for (tag_key, values) in &registry.tags {
        write_str(&mut out, tag_key);
        write_varint(&mut out, values.len() as u64);
        for value in values {
            write_str(&mut out, value);
        }
    }
    for dim in &registry.dimensions {
        write_str(&mut out, dim);
    }
    for (recipe_id, pattern) in &registry.shaped_patterns {
        write_str(&mut out, recipe_id);
        out.push(pattern.width);
        out.push(pattern.height);
        write_varint(&mut out, pattern.cells.len() as u64);
        for cell in &pattern.cells {
            write_varint(&mut out, cell.len() as u64);
            for key in cell {
                write_str(&mut out, key);
            }
        }
    }
    for (block_id, drops) in &registry.block_drops {
        write_str(&mut out, block_id);
        write_varint(&mut out, drops.len() as u64);
        for drop in drops {
            write_str(&mut out, &drop.item_id);
            out.extend_from_slice(&drop.min_count.to_le_bytes());
            out.extend_from_slice(&drop.max_count.to_le_bytes());
        }
    }
    for (registry_id, entries) in &registry.synced_registries {
        write_str(&mut out, registry_id);
        write_varint(&mut out, entries.len() as u64);
        for entry in entries {
            write_str(&mut out, entry);
        }
    }
    for (registry_id, entries) in &registry.modded_registry_json {
        write_str(&mut out, registry_id);
        write_varint(&mut out, entries.len() as u64);
        for (entry_id, bytes) in entries {
            write_str(&mut out, entry_id);
            write_varint(&mut out, bytes.len() as u64);
            out.extend_from_slice(bytes);
        }
    }

    let checksum = payload_checksum(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    out
}

struct ByteReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ByteReader<'a> {
    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], io::Error> {
        let end = self.pos.checked_add(len).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "read offset overflow")
        })?;
        let slice = self.bytes.get(self.pos..end).ok_or_else(|| {
            io::Error::new(io::ErrorKind::UnexpectedEof, "truncated cache bytes")
        })?;
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, io::Error> {
        let s = self.take(1)?;
        Ok(s[0])
    }

    fn u32(&mut self) -> Result<u32, io::Error> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn u64(&mut self) -> Result<u64, io::Error> {
        let s = self.take(8)?;
        Ok(u64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }

    fn varint(&mut self) -> Result<usize, io::Error> {
        let mut acc: u64 = 0;
        let mut shift: u32 = 0;
        loop {
            let b = self.u8()?;
            if shift >= 63 && b > 1 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "varint overflow",
                ));
            }
            acc |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return usize::try_from(acc).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "varint exceeds usize")
                });
            }
            shift += 7;
        }
    }

    fn bytes(&mut self) -> Result<Vec<u8>, io::Error> {
        let len = self.varint()?;
        if len > self.remaining() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "byte blob count exceeds remaining bytes",
            ));
        }
        Ok(self.take(len)?.to_vec())
    }

    fn string(&mut self) -> Result<String, io::Error> {
        let len = self.varint()?;
        let raw = self.take(len)?;
        let text = std::str::from_utf8(raw).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData, "invalid utf-8 in cache")
        })?;
        Ok(text.to_owned())
    }
}

fn checked_count(count: u64, min_entry_bytes: usize) -> Result<(usize, usize), io::Error> {
    let n = usize::try_from(count).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidData, "section count exceeds usize")
    })?;
    let min_bytes = n.checked_mul(min_entry_bytes).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "section size overflow")
    })?;
    Ok((n, min_bytes))
}

fn decode_registry(
    bytes: &[u8],
    expected_fingerprint: &[u8; 32],
) -> Result<PackContentRegistry, io::Error> {
    if bytes.len() < CACHE_HEADER_LEN + CACHE_TRAILER_LEN {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "cache file shorter than header+trailer",
        ));
    }
    let payload_end = bytes.len() - CACHE_TRAILER_LEN;
    let payload = &bytes[..payload_end];
    let trailer = &bytes[payload_end..];
    let stored_checksum = u64::from_le_bytes([
        trailer[0], trailer[1], trailer[2], trailer[3], trailer[4], trailer[5], trailer[6],
        trailer[7],
    ]);
    if payload_checksum(payload) != stored_checksum {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "cache checksum mismatch",
        ));
    }

    let mut reader = ByteReader {
        bytes: payload,
        pos: 0,
    };
    if reader.take(8)? != CACHE_MAGIC.as_slice() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid cache magic",
        ));
    }
    if reader.u8()? != CACHE_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported cache version",
        ));
    }
    if reader.take(32)? != expected_fingerprint.as_slice() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "cache fingerprint mismatch",
        ));
    }

    let jars_scanned = usize::try_from(reader.u64()?).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidData, "jars_scanned overflows usize")
    })?;
    let unparseable_recipes = usize::try_from(reader.u64()?).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "unparseable_recipes overflows usize",
        )
    })?;
    let loot_table_count = usize::try_from(reader.u64()?).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "loot_table_count overflows usize",
        )
    })?;
    let elapsed_ms = reader.u64()?;

    let (blocks_len, blocks_min) = checked_count(reader.u64()?, 1)?;
    let (items_len, items_min) = checked_count(reader.u64()?, 1)?;
    let (recipes_len, recipes_min) = checked_count(reader.u64()?, 8)?;
    let (tags_len, tags_min) = checked_count(reader.u64()?, 2)?;
    let (dims_len, dims_min) = checked_count(reader.u64()?, 1)?;
    let (patterns_len, patterns_min) = checked_count(reader.u64()?, 4)?;
    let (drops_len, drops_min) = checked_count(reader.u64()?, 2)?;
    let (synced_len, synced_min) = checked_count(reader.u64()?, 2)?;
    let (modded_json_len, modded_json_min) = checked_count(reader.u64()?, 2)?;

    let total_min = blocks_min
        .checked_add(items_min)
        .and_then(|v| v.checked_add(recipes_min))
        .and_then(|v| v.checked_add(tags_min))
        .and_then(|v| v.checked_add(dims_min))
        .and_then(|v| v.checked_add(patterns_min))
        .and_then(|v| v.checked_add(drops_min))
        .and_then(|v| v.checked_add(synced_min))
        .and_then(|v| v.checked_add(modded_json_min))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "total size overflow"))?;
    if total_min > reader.remaining() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "cache counts exceed payload length",
        ));
    }

    let mut blocks = Vec::with_capacity(blocks_len);
    for _ in 0..blocks_len {
        blocks.push(reader.string()?);
    }

    let mut items = Vec::with_capacity(items_len);
    for _ in 0..items_len {
        items.push(reader.string()?);
    }

    let mut recipes = Vec::with_capacity(recipes_len);
    for _ in 0..recipes_len {
        let id = reader.string()?;
        let recipe_type = reader.string()?;
        let result_item = reader.string()?;
        let result_count = reader.u32()?;
        let ing_len = reader.varint()?;
        if ing_len > reader.remaining() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "recipe ingredient count exceeds remaining bytes",
            ));
        }
        let mut ingredient_keys = Vec::with_capacity(ing_len);
        for _ in 0..ing_len {
            ingredient_keys.push(reader.string()?);
        }
        recipes.push(RecipeEntry {
            id,
            recipe_type,
            result_item,
            result_count,
            ingredient_keys,
        });
    }

    let mut tags = BTreeMap::new();
    for _ in 0..tags_len {
        let key = reader.string()?;
        let val_len = reader.varint()?;
        if val_len > reader.remaining() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "tag value count exceeds remaining bytes",
            ));
        }
        let mut values = Vec::with_capacity(val_len);
        for _ in 0..val_len {
            values.push(reader.string()?);
        }
        tags.insert(key, values);
    }

    let mut dimensions = Vec::with_capacity(dims_len);
    for _ in 0..dims_len {
        dimensions.push(reader.string()?);
    }

    let mut shaped_patterns = BTreeMap::new();
    for _ in 0..patterns_len {
        let recipe_id = reader.string()?;
        let width = reader.u8()?;
        let height = reader.u8()?;
        let cells_len = reader.varint()?;
        if cells_len > reader.remaining() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "shaped pattern cell count exceeds remaining bytes",
            ));
        }
        let mut cells = Vec::with_capacity(cells_len);
        for _ in 0..cells_len {
            let cell_len = reader.varint()?;
            if cell_len > reader.remaining() {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "shaped cell key count exceeds remaining bytes",
                ));
            }
            let mut cell = Vec::with_capacity(cell_len);
            for _ in 0..cell_len {
                cell.push(reader.string()?);
            }
            cells.push(cell);
        }
        if cells.len() != usize::from(width) * usize::from(height) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "shaped pattern cell count does not match width*height",
            ));
        }
        shaped_patterns.insert(
            recipe_id,
            ShapedRecipePattern {
                width,
                height,
                cells,
            },
        );
    }

    let mut block_drops = BTreeMap::new();
    for _ in 0..drops_len {
        let block_id = reader.string()?;
        let rules_len = reader.varint()?;
        if rules_len.saturating_mul(9) > reader.remaining() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "block drop rule count exceeds remaining bytes",
            ));
        }
        let mut rules = Vec::with_capacity(rules_len);
        for _ in 0..rules_len {
            let item_id = reader.string()?;
            let min_count = reader.u32()?;
            let max_count = reader.u32()?;
            rules.push(BlockDropRule {
                item_id,
                min_count,
                max_count,
            });
        }
        block_drops.insert(block_id, rules);
    }

    let mut synced_registries = BTreeMap::new();
    for _ in 0..synced_len {
        let registry_id = reader.string()?;
        let entries_len = reader.varint()?;
        if entries_len > reader.remaining() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "synced registry entry count exceeds remaining bytes",
            ));
        }
        let mut entries = Vec::with_capacity(entries_len);
        for _ in 0..entries_len {
            entries.push(reader.string()?);
        }
        synced_registries.insert(registry_id, entries);
    }

    let mut modded_registry_json = BTreeMap::new();
    for _ in 0..modded_json_len {
        let registry_id = reader.string()?;
        let entries_len = reader.varint()?;
        if entries_len > reader.remaining() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "modded registry json entry count exceeds remaining bytes",
            ));
        }
        let mut entries = BTreeMap::new();
        for _ in 0..entries_len {
            let entry_id = reader.string()?;
            let bytes = reader.bytes()?;
            entries.insert(entry_id, bytes);
        }
        modded_registry_json.insert(registry_id, entries);
    }

    if reader.remaining() != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "trailing bytes in cache payload",
        ));
    }

    Ok(PackContentRegistry {
        blocks,
        items,
        recipes,
        shaped_patterns,
        tags,
        dimensions,
        block_drops,
        synced_registries,
        modded_registry_json,
        loot_table_count,
        jars_scanned,
        unparseable_recipes,
        elapsed_ms,
    })
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), io::Error> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let base_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("content-reg.mchreg");
    let tmp_name = format!("{base_name}.tmp.{}.{seq}", std::process::id());
    let tmp_path = path
        .parent()
        .map_or_else(|| PathBuf::from(&tmp_name), |parent| parent.join(&tmp_name));

    if let Err(err) = std::fs::write(&tmp_path, bytes) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        if path.exists() && std::fs::remove_file(path).is_ok() && std::fs::rename(&tmp_path, path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

/// Loads [`PackContentRegistry`] from a content-addressed binary cache in
/// `cache_dir`, or extracts and caches it atomically on miss/corruption.
/// Refuses (`InvalidInput`) if `cache_dir` is inside `pack_or_mods_dir`.
pub fn load_or_extract_pack_content_registry(
    pack_or_mods_dir: &Path,
    cache_dir: &Path,
) -> Result<CachedPackContentRegistry, io::Error> {
    load_or_extract_pack_content_registry_with_base_jars(pack_or_mods_dir, &[], cache_dir)
}

/// [`load_or_extract_pack_content_registry`] with base vanilla/loader data
/// JARs ingested first into the fingerprint and extracted registry. Base
/// JAR paths/sizes/mtimes are part of the cache key, so adding or changing
/// a base JAR invalidates the disk cache automatically.
pub fn load_or_extract_pack_content_registry_with_base_jars(
    pack_or_mods_dir: &Path,
    base_jars: &[PathBuf],
    cache_dir: &Path,
) -> Result<CachedPackContentRegistry, io::Error> {
    let started = Instant::now();
    ensure_cache_outside_pack(pack_or_mods_dir, cache_dir)?;

    let fingerprint =
        compute_pack_content_fingerprint_with_base_jars(pack_or_mods_dir, base_jars)?;
    let cache_path = cache_dir.join(format!("content-reg-{}.mchreg", hex16(&fingerprint)));

    if let Ok(bytes) = std::fs::read(&cache_path)
        && let Ok(registry) = decode_registry(&bytes, &fingerprint)
    {
        return Ok(CachedPackContentRegistry {
            registry,
            cache_hit: true,
            cache_bytes: bytes.len(),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        });
    }

    let registry = extract_pack_content_registry_with_base_jars(pack_or_mods_dir, base_jars)?;
    let encoded = encode_registry(&registry, &fingerprint);
    std::fs::create_dir_all(cache_dir)?;
    write_atomically(&cache_path, &encoded)?;

    Ok(CachedPackContentRegistry {
        registry,
        cache_hit: false,
        cache_bytes: encoded.len(),
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

/// Extracts the full content registry of a pack folder, a `mods/`
/// folder, a datapack folder, or a single `.jar`/`.zip` archive.
/// Read-only, parallel across CPU cores, deterministic output.
pub fn extract_pack_content_registry(
    pack_or_mods_dir: &Path,
) -> Result<PackContentRegistry, io::Error> {
    extract_pack_content_registry_with_base_jars(pack_or_mods_dir, &[])
}

/// [`extract_pack_content_registry`] with base data JARs scanned FIRST
/// (missing paths silently skipped), then pack `mods/` and `datapacks/`.
/// Recipes dedupe by `recipe.id` with last-writer-wins, so modpack/datapack
/// recipes override vanilla base-JAR recipes cleanly (shaped patterns stay
/// consistent with the winning recipe). Tags stay unioned and sorted-deduped.
pub fn extract_pack_content_registry_with_base_jars(
    pack_or_mods_dir: &Path,
    base_jars: &[PathBuf],
) -> Result<PackContentRegistry, io::Error> {
    let started = Instant::now();
    let (archives, datapack_dirs) = discover_pack_inputs(pack_or_mods_dir)?;
    let existing_base_jars: Vec<PathBuf> = base_jars
        .iter()
        .filter(|path| path.is_file())
        .cloned()
        .collect();
    let jars_scanned = existing_base_jars.len() + archives.len();

    let mut merged = Partial::default();
    // Base data JARs first, in caller order, so later pack archives win.
    for path in &existing_base_jars {
        scan_archive(path, &mut merged);
    }

    let workers = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(archives.len().max(1));
    let chunk = archives.len().div_ceil(workers).max(1);
    let partials: Vec<Partial> = std::thread::scope(|scope| {
        let handles: Vec<_> = archives
            .chunks(chunk)
            .map(|slice| {
                scope.spawn(move || {
                    let mut partial = Partial::default();
                    for path in slice {
                        scan_archive(path, &mut partial);
                    }
                    partial
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_default())
            .collect()
    });

    for partial in partials {
        merged.merge(partial);
    }
    // Loose datapack folders (unpacked) and a datapack root itself.
    if pack_or_mods_dir.is_dir() {
        for dir in &datapack_dirs {
            scan_loose_dir(dir, &mut merged);
        }
        if pack_or_mods_dir.join("data").is_dir() || pack_or_mods_dir.join("assets").is_dir() {
            scan_loose_dir(pack_or_mods_dir, &mut merged);
        }
    }

    // Last-writer-wins recipe dedup by id; shaped patterns follow the winner.
    let mut dedup: BTreeMap<String, ScannedRecipe> = BTreeMap::new();
    for scanned in merged.recipes {
        dedup.insert(scanned.recipe.id.clone(), scanned);
    }
    let mut recipes: Vec<RecipeEntry> = Vec::with_capacity(dedup.len());
    let mut shaped_patterns: BTreeMap<String, ShapedRecipePattern> = BTreeMap::new();
    for (_, scanned) in dedup {
        if let Some(pattern) = scanned.pattern {
            shaped_patterns.insert(scanned.recipe.id.clone(), pattern);
        }
        recipes.push(scanned.recipe);
    }
    let tags: BTreeMap<String, Vec<String>> = merged
        .tags
        .into_iter()
        .map(|(k, values)| (k, values.into_iter().collect()))
        .collect();
    Ok(PackContentRegistry {
        blocks: merged.blocks.into_iter().collect(),
        items: merged.items.into_iter().collect(),
        recipes,
        shaped_patterns,
        tags,
        dimensions: merged.dimensions.into_iter().collect(),
        block_drops: merged.block_drops,
        synced_registries: merged
            .synced_registries
            .into_iter()
            .map(|(registry_id, entries)| (registry_id, entries.into_iter().collect()))
            .collect(),
        modded_registry_json: merged.modded_registry_json,
        loot_table_count: merged.loot_tables.len(),
        jars_scanned,
        unparseable_recipes: merged.unparseable_recipes,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn is_vanilla_base_data_jar_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "server-mojang.jar"
        || lower.ends_with("-extra.jar")
        || (lower.starts_with("neoforge-") && lower.ends_with("-universal.jar"))
}

fn collect_base_data_jars_under(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    fn walk(dir: &Path, depth: usize, out: &mut BTreeSet<PathBuf>) {
        if depth > 8 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                walk(&path, depth + 1, out);
            } else if path.is_file()
                && path.file_name().is_some_and(|name| {
                    is_vanilla_base_data_jar_name(&name.to_string_lossy())
                })
            {
                out.insert(lexical_normalize(&path));
            }
        }
    }
    walk(dir, 0, out);
}

/// Structurally discovers existing base data JARs (`server-mojang.jar`,
/// `*-extra.jar`, `neoforge-*-universal.jar`) under `pack_dir/libraries`,
/// `extra_dirs`, and standard local MMT cache paths. Purely name/path
/// based, sorted & deduped, and never fails when anything is absent.
pub fn discover_vanilla_base_jars(
    pack_dir: Option<&Path>,
    extra_dirs: &[PathBuf],
) -> Vec<PathBuf> {
    let mut found: BTreeSet<PathBuf> = BTreeSet::new();
    if let Some(pack_dir) = pack_dir {
        collect_base_data_jars_under(&pack_dir.join("libraries"), &mut found);
    }
    for dir in extra_dirs {
        collect_base_data_jars_under(dir, &mut found);
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let packs = PathBuf::from(home).join(".mmt").join("packs");
        let version_dir = packs.join("minecraft").join("1.21.1");
        let server_jar = version_dir.join("server-mojang.jar");
        if server_jar.is_file() {
            found.insert(lexical_normalize(&server_jar));
        }
        collect_base_data_jars_under(&version_dir.join("libraries"), &mut found);
        let loaders_dir = packs.join("loaders");
        if let Ok(entries) = std::fs::read_dir(&loaders_dir) {
            let mut loader_dirs: Vec<PathBuf> =
                entries.flatten().map(|entry| entry.path()).collect();
            loader_dirs.sort();
            for dir in loader_dirs {
                if !dir.is_dir() {
                    continue;
                }
                let name = dir
                    .file_name()
                    .map(|name| name.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if !name.contains("1.21.1") {
                    continue;
                }
                collect_base_data_jars_under(&dir, &mut found);
            }
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_covers_both_eras() {
        let check = classify;
        assert_eq!(
            check("assets/ns/blockstates/thing.json"),
            Some((EntryKind::Block, "ns:thing".to_string()))
        );
        assert_eq!(
            check("assets/ns/models/item/thing.json"),
            Some((EntryKind::Item, "ns:thing".to_string()))
        );
        assert_eq!(
            check("data/ns/recipe/a/b.json"),
            Some((EntryKind::Recipe, "ns:a/b".to_string()))
        );
        assert_eq!(
            check("data/ns/recipes/old.json"),
            Some((EntryKind::Recipe, "ns:old".to_string()))
        );
        assert_eq!(
            check("assets/ns/recipes/old2.json"),
            Some((EntryKind::Recipe, "ns:old2".to_string()))
        );
        assert!(check("assets/ns/recipes/_factories.json").is_none());
        assert_eq!(
            check("data/ns/tags/block/planks.json"),
            Some((EntryKind::Tag, "block/ns:planks".to_string()))
        );
        assert_eq!(
            check("data/ns/tags/blocks/planks.json"),
            Some((EntryKind::Tag, "block/ns:planks".to_string()))
        );
        assert!(check("assets/ns/textures/thing.json").is_none());
        assert!(check("data/ns/advancement/recipe/x.json").is_none());
        assert_eq!(
            check("data/ns/worldgen/biome/deep/cave.json"),
            Some((
                EntryKind::SyncedRegistry("minecraft:worldgen/biome"),
                "ns:deep/cave".to_string()
            ))
        );
        assert_eq!(
            check("data/ns/damage_type/fire.json"),
            Some((
                EntryKind::SyncedRegistry("minecraft:damage_type"),
                "ns:fire".to_string()
            ))
        );
    }

    #[test]
    fn recipe_parse_handles_result_forms_and_malformed() {
        let shaped = br#"{"type":"minecraft:crafting_shaped","key":{"A":{"item":"minecraft:stone"}},"result":{"id":"ns:widget","count":2}}"#;
        let recipe = parse_recipe("ns:widget", shaped).expect("valid recipe");
        assert_eq!(recipe.recipe_type, "minecraft:crafting_shaped");
        assert_eq!(recipe.result_item, "ns:widget");
        assert_eq!(recipe.result_count, 2);
        assert_eq!(recipe.ingredient_keys, ["minecraft:stone"]);

        let smelt = br#"{"type":"minecraft:smelting","ingredient":{"item":"minecraft:cobblestone"},"result":"ns:out"}"#;
        let recipe = parse_recipe("ns:out", smelt).expect("valid smelting recipe");
        assert_eq!(recipe.result_item, "ns:out");
        assert_eq!(recipe.result_count, 1);
        assert_eq!(recipe.ingredient_keys, ["minecraft:cobblestone"]);

        assert!(parse_recipe("ns:bad", b"{not json").is_none());
        assert!(parse_recipe("ns:bad", b"[1,2]").is_none());
    }

    #[test]
    fn shaped_pattern_is_extracted_structurally() {
        let shaped = br##"{"type":"minecraft:crafting_shaped","pattern":["ABA"," C "],"key":{"A":{"item":"ns:rod"},"B":["ns:gem","#item/ns:stones"],"C":{"tag":"ns:stones"}},"result":{"id":"ns:widget","count":2}}"##;
        let (recipe, pattern) =
            parse_recipe_with_pattern("ns:widget", shaped).expect("valid shaped recipe");
        assert_eq!(recipe.ingredient_keys, ["ns:rod", "ns:gem", "#item/ns:stones", "#ns:stones"]);
        let pattern = pattern.expect("shaped pattern");
        assert_eq!(pattern.width, 3);
        assert_eq!(pattern.height, 2);
        assert_eq!(pattern.cells.len(), 6);
        assert_eq!(pattern.cells[0], ["ns:rod"]);
        assert_eq!(pattern.cells[1], ["ns:gem", "#item/ns:stones"]);
        assert_eq!(pattern.cells[2], ["ns:rod"]);
        assert!(pattern.cells[3].is_empty());
        assert_eq!(pattern.cells[4], ["#ns:stones"]);
        assert!(pattern.cells[5].is_empty());

        let bad = br#"{"type":"minecraft:crafting_shaped","pattern":["ABCD"],"key":{},"result":"ns:x"}"#;
        let (_, pattern) = parse_recipe_with_pattern("ns:x", bad).expect("recipe still parses");
        assert!(pattern.is_none());
    }

    #[test]
    fn tag_resolution_recurses_with_cycle_guard() {
        let mut tags = BTreeMap::new();
        tags.insert(
            "item/ns:planks".to_string(),
            vec!["#ns:wood".to_string(), "ns:oak".to_string()],
        );
        tags.insert(
            "item/ns:wood".to_string(),
            vec!["#ns:planks".to_string(), "ns:birch".to_string(), "ns:oak".to_string()],
        );
        let reg = PackContentRegistry {
            tags,
            ..Default::default()
        };
        assert_eq!(
            reg.resolve_item_tag("#ns:planks"),
            ["ns:birch", "ns:oak"]
        );
        assert_eq!(reg.resolve_item_tag("ns:planks"), ["ns:birch", "ns:oak"]);
        assert_eq!(reg.resolve_item_tag("#ns:missing"), Vec::<String>::new());
        assert_eq!(reg.resolve_ingredient_items("#ns:planks"), ["ns:birch", "ns:oak"]);
        assert_eq!(reg.resolve_ingredient_items("ns:oak"), ["ns:oak"]);
    }

    #[test]
    fn missing_path_is_an_error_not_a_panic() {
        assert!(matches!(
            extract_pack_content_registry(Path::new("/definitely/not/here/mchyper-x")),
            Err(e) if e.kind() == io::ErrorKind::NotFound
        ));
    }

    #[test]
    fn shapeless_cache_preserves_repetitions_and_choices() {
        let (entry, pattern) = parse_recipe_with_pattern("ns:mix", br##"{
            "type":"minecraft:crafting_shapeless",
            "ingredients":[[{"item":"ns:a"},{"tag":"ns:b"}],{"item":"ns:a"},{"item":"ns:a"}],
            "result":{"id":"ns:c","count":4}
        }"##).unwrap();
        assert_eq!(entry.ingredient_keys, ["ns:a", "#ns:b"]);
        let mut registry = PackContentRegistry::default();
        registry.shaped_patterns.insert(entry.id.clone(), pattern.unwrap());
        registry.recipes.push(entry);
        let bytes = encode_registry(&registry, &[9;32]);
        let restored = decode_registry(&bytes, &[9;32]).unwrap();
        let cells = &restored.shaped_patterns["ns:mix"].cells;
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[0], ["ns:a", "#ns:b"]);
        assert_eq!(cells[1], ["ns:a"]);
        assert_eq!(cells[2], ["ns:a"]);
    }

    #[test]
    fn binary_codec_roundtrip_and_strict_bounds_validation() {
        let mut tags = BTreeMap::new();
        tags.insert(
            "block/ns:stones".to_string(),
            vec!["minecraft:stone".to_string(), "ns:granite".to_string()],
        );
        let mut shaped_patterns = BTreeMap::new();
        shaped_patterns.insert(
            "ns:gem".to_string(),
            ShapedRecipePattern {
                width: 2,
                height: 2,
                cells: vec![
                    vec!["ns:stone".to_string()],
                    vec![],
                    vec![],
                    vec!["#item/ns:stones".to_string()],
                ],
            },
        );
        let reg = PackContentRegistry {
            blocks: vec!["ns:granite".to_string()],
            items: vec!["ns:granite".to_string(), "ns:gem".to_string()],
            recipes: vec![RecipeEntry {
                id: "ns:gem".to_string(),
                recipe_type: "minecraft:smelting".to_string(),
                result_item: "ns:gem".to_string(),
                result_count: 3,
                ingredient_keys: vec!["#block/ns:stones".to_string()],
            }],
            shaped_patterns,
            tags,
            dimensions: vec!["ns:void".to_string()],
            block_drops: BTreeMap::from([(
                "ns:ore".to_string(),
                vec![BlockDropRule {
                    item_id: "ns:gem".to_string(),
                    min_count: 2,
                    max_count: 4,
                }],
            )]),
            synced_registries: BTreeMap::from([(
                "minecraft:damage_type".to_string(),
                vec!["minecraft:generic".to_string(), "ns:custom".to_string()],
            )]),
            modded_registry_json: BTreeMap::from([(
                "minecraft:damage_type".to_string(),
                BTreeMap::from([(
                    "ns:custom".to_string(),
                    br#"{"message_id":"custom"}"#.to_vec(),
                )]),
            )]),
            loot_table_count: 5,
            jars_scanned: 2,
            unparseable_recipes: 1,
            elapsed_ms: 42,
        };
        let fp = [0xabu8; 32];
        let encoded = encode_registry(&reg, &fp);
        assert_eq!(&encoded[..8], CACHE_MAGIC);
        assert_eq!(encoded[8], CACHE_VERSION);

        let decoded = decode_registry(&encoded, &fp).expect("round-trip decode");
        assert_eq!(decoded, reg);

        // Wrong fingerprint fails closed.
        let mut other_fp = fp;
        other_fp[0] ^= 1;
        assert!(decode_registry(&encoded, &other_fp).is_err());

        // Every truncation prefix fails closed without panic.
        for len in 0..encoded.len() {
            assert!(decode_registry(&encoded[..len], &fp).is_err(), "len={len}");
        }

        // Re-signed forged huge section count fails bounds check without OOM.
        let mut forged = encoded.clone();
        let blocks_len_off = 8 + 1 + 32 + 4 * 8;
        forged[blocks_len_off..blocks_len_off + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        let payload_len = forged.len() - CACHE_TRAILER_LEN;
        let csum = payload_checksum(&forged[..payload_len]);
        forged[payload_len..].copy_from_slice(&csum.to_le_bytes());
        assert!(decode_registry(&forged, &fp).is_err());

        // Re-signed bad magic and bad version fail closed.
        let mut bad_magic = encoded.clone();
        bad_magic[0] = b'X';
        let csum = payload_checksum(&bad_magic[..payload_len]);
        bad_magic[payload_len..].copy_from_slice(&csum.to_le_bytes());
        assert!(decode_registry(&bad_magic, &fp).is_err());

        let mut bad_ver = encoded;
        bad_ver[8] = 99;
        let csum = payload_checksum(&bad_ver[..payload_len]);
        bad_ver[payload_len..].copy_from_slice(&csum.to_le_bytes());
        assert!(decode_registry(&bad_ver, &fp).is_err());
    }
}
