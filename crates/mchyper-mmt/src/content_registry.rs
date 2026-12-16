//! Universal Modded Content Registry Extractor: purely structural
//! scan of every `.jar` / `.zip` datapack in a modpack folder across
//! eras (1.7.10-26.x). No JVM execution and no mod-specific names:
//! blocks, items, recipes, tags, loot tables, and custom dimensions
//! are recognised only by their standard Minecraft resource paths.
//! Malformed recipes are counted, never panicked on. Read-only.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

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

/// Deterministic, sorted content registry for a whole pack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackContentRegistry {
    /// Deduped, sorted canonical block ids.
    pub blocks: Vec<String>,
    /// Deduped, sorted canonical item ids.
    pub items: Vec<String>,
    /// Recipes sorted by id (then type/result for determinism).
    pub recipes: Vec<RecipeEntry>,
    /// `<kind>/<ns>:<path>` -> sorted values.
    pub tags: BTreeMap<String, Vec<String>>,
    /// Deduped, sorted canonical dimension ids.
    pub dimensions: Vec<String>,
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

#[derive(Debug, Default)]
struct Partial {
    blocks: BTreeSet<String>,
    items: BTreeSet<String>,
    recipes: Vec<RecipeEntry>,
    tags: BTreeMap<String, BTreeSet<String>>,
    dimensions: BTreeSet<String>,
    loot_tables: BTreeSet<String>,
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
        if !needs_content(kind) {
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
                EntryKind::LootTable => {
                    out.loot_tables.insert(id);
                }
                EntryKind::Recipe | EntryKind::Tag => {}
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
            EntryKind::Recipe => match parse_recipe(&id, &entry_bytes) {
                Some(recipe) => out.recipes.push(recipe),
                None => out.unparseable_recipes += 1,
            },
            EntryKind::Tag => {
                if let Some(values) = parse_tag_values(&entry_bytes) {
                    out.tags.entry(id).or_default().extend(values);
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

fn parse_recipe(id: &str, bytes: &[u8]) -> Option<RecipeEntry> {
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
    Some(RecipeEntry {
        id: id.to_string(),
        recipe_type,
        result_item,
        result_count,
        ingredient_keys,
    })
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
            EntryKind::LootTable => {
                out.loot_tables.insert(id);
            }
            EntryKind::Recipe | EntryKind::Tag => {
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                match kind {
                    EntryKind::Recipe => match parse_recipe(&id, &bytes) {
                        Some(recipe) => out.recipes.push(recipe),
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

/// Extracts the full content registry of a pack folder, a `mods/`
/// folder, a datapack folder, or a single `.jar`/`.zip` archive.
/// Read-only, parallel across CPU cores, deterministic output.
pub fn extract_pack_content_registry(
    pack_or_mods_dir: &Path,
) -> Result<PackContentRegistry, io::Error> {
    let started = Instant::now();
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
    let jars_scanned = archives.len();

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

    let mut merged = Partial::default();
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

    let mut recipes = merged.recipes;
    recipes.sort();
    let tags: BTreeMap<String, Vec<String>> = merged
        .tags
        .into_iter()
        .map(|(k, values)| (k, values.into_iter().collect()))
        .collect();
    Ok(PackContentRegistry {
        blocks: merged.blocks.into_iter().collect(),
        items: merged.items.into_iter().collect(),
        recipes,
        tags,
        dimensions: merged.dimensions.into_iter().collect(),
        loot_table_count: merged.loot_tables.len(),
        jars_scanned,
        unparseable_recipes: merged.unparseable_recipes,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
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
    fn missing_path_is_an_error_not_a_panic() {
        assert!(matches!(
            extract_pack_content_registry(Path::new("/definitely/not/here/mchyper-x")),
            Err(e) if e.kind() == io::ErrorKind::NotFound
        ));
    }
}
