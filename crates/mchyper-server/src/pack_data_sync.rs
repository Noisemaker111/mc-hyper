//! Generic pack data-sync subsystem extracted from `vanilla_session`:
//! builds the 1.21.1 Configuration registry/tag/recipe bursts and the
//! legacy modded registry-sync payloads purely structurally from an
//! extracted [`PackContentRegistry`]. No mod or game names are
//! hardcoded: every id is classified only by its standard Minecraft
//! resource path / namespace.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::OnceLock;

use mchyper_jvmrt::mc_thunks::ModdedBlockStateLayout;
use mchyper_mmt::content_registry::{ALL_SYNCED_REGISTRIES, PackContentRegistry};
use mchyper_proto::json_nbt::encode_json_bytes_to_network_nbt;
use mchyper_proto::modded_sync::{
    ModdedRegistrySnapshot, ModdedRegistrySyncPayload, RegistryIdEntry, SyncLoader,
    UpdateRecipesS2C, WireRecipe,
};
use mchyper_proto::neoforge_1_21_1::FrozenRegistryPayload;
use mchyper_proto::recipe_1_21_1::{
    COOKING_CATEGORY_MISC, CRAFTING_CATEGORY_MISC, Ingredient1211, ItemStack1211, Recipe1211,
    RecipeHolder1211, ShapedRecipe1211, ShapelessRecipe1211, SimpleCookingRecipe1211,
    StonecuttingRecipe1211, UpdateRecipes1211S2C, starter_vanilla_1_21_1_recipes_with,
};
use mchyper_proto::vanilla_1_21_1::{
    RegistryDataS2C, RegistryEntry, TagEntry, UpdateTagsS2C,
    full_vanilla_1_21_1_registries, full_vanilla_1_21_1_registries_known_pack,
    vanilla_1_21_1_core_gameplay_tags,
};

use crate::layouts_1_21_1;

/// Maximum entries per registry in Configuration `ModdedRegistrySyncPayload`.
pub const MAX_SYNC_REGISTRY_ENTRIES: usize = 256;
/// Maximum recipes sent in Play join `UpdateRecipesS2C`.
pub const MAX_SYNC_RECIPES: usize = 64;

pub(crate) fn is_valid_namespaced(value: &str) -> bool {
    let Some((namespace, path)) = value.split_once(':') else {
        return false;
    };
    if namespace.is_empty() || path.is_empty() || path.contains(':') {
        return false;
    }
    let namespace_ok = namespace
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    let path_ok = path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'));
    namespace_ok && path_ok
}

pub(crate) fn build_registry_entries(ids: &[String]) -> Vec<RegistryIdEntry> {
    // Prioritize non-vanilla modded entries so base-JAR `minecraft:*`
    // assets never crowd out modded blocks/items under the cap.
    let modded = ids
        .iter()
        .filter(|name| is_valid_namespaced(name) && !name.starts_with("minecraft:"));
    let vanilla = ids
        .iter()
        .filter(|name| is_valid_namespaced(name) && name.starts_with("minecraft:"));
    modded
        .chain(vanilla)
        .take(MAX_SYNC_REGISTRY_ENTRIES)
        .enumerate()
        .map(|(idx, name)| RegistryIdEntry {
            id: i32::try_from(idx).unwrap_or(i32::MAX),
            name: name.clone(),
        })
        .collect()
}

pub fn build_modded_registry_sync(
    loader: SyncLoader,
    registry: &PackContentRegistry,
) -> ModdedRegistrySyncPayload {
    ModdedRegistrySyncPayload {
        loader,
        snapshots: vec![
            ModdedRegistrySnapshot {
                registry_name: "minecraft:block".to_owned(),
                entries: build_registry_entries(&registry.blocks),
            },
            ModdedRegistrySnapshot {
                registry_name: "minecraft:item".to_owned(),
                entries: build_registry_entries(&registry.items),
            },
        ],
    }
}

pub fn build_update_recipes(registry: &PackContentRegistry) -> UpdateRecipesS2C {
    let modded = registry.recipes.iter().filter(|entry| {
        is_valid_namespaced(&entry.id)
            && is_valid_namespaced(&entry.result_item)
            && !entry.id.starts_with("minecraft:")
    });
    let vanilla = registry.recipes.iter().filter(|entry| {
        is_valid_namespaced(&entry.id)
            && is_valid_namespaced(&entry.result_item)
            && entry.id.starts_with("minecraft:")
    });
    let recipes = modded
        .chain(vanilla)
        .take(MAX_SYNC_RECIPES)
        .map(|entry| {
            let recipe_type = if is_valid_namespaced(&entry.recipe_type) {
                entry.recipe_type.clone()
            } else {
                "minecraft:crafting_special".to_owned()
            };
            let result_count = i32::try_from(entry.result_count.max(1)).unwrap_or(1);
            let ingredients = entry
                .ingredient_keys
                .iter()
                .map(|key| key.trim_start_matches('#').to_owned())
                .filter(|key| is_valid_namespaced(key))
                .collect();
            WireRecipe {
                id: entry.id.clone(),
                recipe_type,
                result_item: entry.result_item.clone(),
                result_count,
                ingredients,
            }
        })
        .collect();
    UpdateRecipesS2C { recipes }
}

pub fn vanilla_item_protocol_id(name: &str) -> Option<i32> {
    static ITEM_IDS: OnceLock<HashMap<&'static str, i32>> = OnceLock::new();
    ITEM_IDS
        .get_or_init(|| {
            layouts_1_21_1::ITEM_REGISTRY
                .iter()
                .map(|(id, item_name)| (*item_name, *id))
                .collect()
        })
        .get(name)
        .copied()
}

pub fn vanilla_block_protocol_id(name: &str) -> Option<i32> {
    static BLOCK_IDS: OnceLock<HashMap<&'static str, i32>> = OnceLock::new();
    BLOCK_IDS
        .get_or_init(|| {
            layouts_1_21_1::BLOCK_REGISTRY
                .iter()
                .map(|(id, block_name)| (*block_name, *id))
                .collect()
        })
        .get(name)
        .copied()
}

pub fn vanilla_fluid_protocol_id(name: &str) -> Option<i32> {
    match name {
        "minecraft:water" => Some(1),
        "minecraft:flowing_water" => Some(2),
        "minecraft:lava" => Some(3),
        "minecraft:flowing_lava" => Some(4),
        _ => None,
    }
}

/// Protocol-id table for `minecraft:item`: every vanilla 1.21.1 item at
/// its exact vanilla numeric id (`0..=max_vanilla`), plus any extra
/// non-vanilla entries (from executed `DeferredRegister` registrations)
/// at `max_vanilla + 1`, `max_vanilla + 2`, ... in deterministic sorted
/// order. Purely structural: no mod names are hardcoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemProtocolTable {
    entries: Vec<(i32, String)>,
    by_name: HashMap<String, i32>,
    max_vanilla_id: i32,
    modded_items: Vec<String>,
}

impl ItemProtocolTable {
    /// Vanilla-only table: all [`layouts_1_21_1::ITEM_REGISTRY`] entries
    /// at their exact vanilla ids, with no modded items.
    pub fn vanilla() -> Self {
        Self::with_modded_items(&[])
    }

    /// Vanilla table plus the given extra non-vanilla items, assigned
    /// `max_vanilla + 1..` in deterministic sorted (deduped) order.
    /// Invalid names and names already present in the vanilla registry
    /// are filtered out (vanilla ids are never reassigned).
    pub fn with_modded_items(modded_items: &[String]) -> Self {
        let mut entries: Vec<(i32, String)> = layouts_1_21_1::ITEM_REGISTRY
            .iter()
            .map(|(id, name)| (*id, (*name).to_owned()))
            .collect();
        entries.sort_by_key(|(id, _)| *id);
        let max_vanilla_id = entries.iter().map(|(id, _)| *id).max().unwrap_or(-1);
        let mut by_name: HashMap<String, i32> = entries
            .iter()
            .map(|(id, name)| (name.clone(), *id))
            .collect();
        let vanilla_names: BTreeSet<&str> =
            layouts_1_21_1::ITEM_REGISTRY.iter().map(|(_, name)| *name).collect();
        let modded: Vec<String> = modded_items
            .iter()
            .filter(|name| is_valid_namespaced(name) && !vanilla_names.contains(name.as_str()))
            .cloned()
            .collect::<BTreeSet<String>>()
            .into_iter()
            .collect();
        for (offset, name) in modded.iter().enumerate() {
            let id = max_vanilla_id
                .saturating_add(1)
                .saturating_add(i32::try_from(offset).unwrap_or(i32::MAX));
            entries.push((id, name.clone()));
            by_name.insert(name.clone(), id);
        }
        Self {
            entries,
            by_name,
            max_vanilla_id,
            modded_items: modded,
        }
    }

    /// Table built from executed `DeferredRegister` captures grouped by
    /// registry: only non-vanilla `minecraft:item` entries whose
    /// namespace appears in `negotiated_namespaces` are included, at
    /// `max_vanilla + 1..` in sorted order. With no such entries this is
    /// exactly [`Self::vanilla`].
    pub fn for_captured(
        captured_by_registry: &BTreeMap<String, Vec<String>>,
        negotiated_namespaces: &BTreeSet<String>,
    ) -> Self {
        let vanilla_names: BTreeSet<&str> =
            layouts_1_21_1::ITEM_REGISTRY.iter().map(|(_, name)| *name).collect();
        let modded = negotiated_modded_entries(
            captured_by_registry,
            "minecraft:item",
            negotiated_namespaces,
            &vanilla_names,
        );
        Self::with_modded_items(&modded)
    }

    /// Protocol id for `name`, if present in this table.
    pub fn lookup(&self, name: &str) -> Option<i32> {
        self.by_name.get(name).copied()
    }

    /// All `(protocol_id, name)` entries in wire order: vanilla entries
    /// first (exact ids), then modded items at `max_vanilla + 1..`.
    pub fn entries(&self) -> &[(i32, String)] {
        &self.entries
    }

    /// Extra non-vanilla item names in this table, sorted.
    pub fn modded_items(&self) -> &[String] {
        &self.modded_items
    }

    /// Highest vanilla item protocol id (`max_vanilla`).
    pub fn max_vanilla_id(&self) -> i32 {
        self.max_vanilla_id
    }

    /// Whether this table carries any modded (non-vanilla) items.
    pub fn has_modded_items(&self) -> bool {
        !self.modded_items.is_empty()
    }
}

/// Exact `Block.BLOCK_STATE_REGISTRY` wire-id table for a connection,
/// matching `NeoForgeRegistryCallbacks$BlockCallbacks.onBake()`:
/// every vanilla 1.21.1 block keeps its exact `0..BLOCK_STATE_COUNT`
/// default state id, and each negotiated modded block in
/// `FrozenRegistryPayload("minecraft:block")` order appends its exact
/// `StateDefinition` state range starting at `BLOCK_STATE_COUNT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockStateProtocolTable {
    modded_states: BTreeMap<String, (i32, ModdedBlockStateLayout)>,
    total_states: usize,
}

impl BlockStateProtocolTable {
    /// Vanilla-only table (`0..BLOCK_STATE_COUNT`).
    #[must_use]
    pub fn vanilla() -> Self {
        Self {
            modded_states: BTreeMap::new(),
            total_states: layouts_1_21_1::BLOCK_STATE_COUNT,
        }
    }

    /// Builds the exact baked table for a connection from captured
    /// `DeferredRegister` blocks, negotiated namespaces, and materialized
    /// `StateDefinition` layouts (`state_count`, `default_offset`).
    #[must_use]
    pub fn for_captured(
        captured_by_registry: &BTreeMap<String, Vec<String>>,
        negotiated_namespaces: &BTreeSet<String>,
        layouts: &BTreeMap<String, ModdedBlockStateLayout>,
    ) -> Self {
        let vanilla_block_names: BTreeSet<&str> = layouts_1_21_1::BLOCK_REGISTRY
            .iter()
            .map(|(_, name)| *name)
            .collect();
        let modded_blocks = negotiated_modded_entries(
            captured_by_registry,
            "minecraft:block",
            negotiated_namespaces,
            &vanilla_block_names,
        );
        let mut next_state = layouts_1_21_1::BLOCK_STATE_COUNT;
        let mut modded_states = BTreeMap::new();
        for block_name in modded_blocks {
            let layout = layouts.get(&block_name).cloned().unwrap_or_default();
            let count = layout.state_count.max(1);
            let base_id = i32::try_from(next_state).unwrap_or(i32::MAX);
            modded_states.insert(block_name, (base_id, layout));
            next_state = next_state.saturating_add(count);
        }
        Self {
            modded_states,
            total_states: next_state,
        }
    }

    /// Builds the exact baked table for a live NeoForge connection using ONLY
    /// blocks whose `StateDefinition` layout was verified by materialization
    /// (falling back to all captured blocks only when `layouts` is empty, e.g.
    /// synthetic tests without block suppliers). Matching `build_frozen_registry_payloads_with_layouts`,
    /// this guarantees NeoForge's `BlockCallbacks.onBake()` and MC Hyper agree
    /// 100% bit-for-bit on every synced `BLOCKSTATE_TO_ID_MAP` ID.
    #[must_use]
    pub fn for_materialized(
        captured_by_registry: &BTreeMap<String, Vec<String>>,
        negotiated_namespaces: &BTreeSet<String>,
        layouts: &BTreeMap<String, ModdedBlockStateLayout>,
    ) -> Self {
        if layouts.is_empty() {
            return Self::for_captured(captured_by_registry, negotiated_namespaces, layouts);
        }
        let mut filtered = captured_by_registry.clone();
        if let Some(blocks) = filtered.get_mut("minecraft:block") {
            blocks.retain(|name| layouts.contains_key(name));
        }
        Self::for_captured(&filtered, negotiated_namespaces, layouts)
    }

    /// Default `BlockState` wire id for a modded block (returns `None`
    /// for vanilla or unknown blocks).
    #[must_use]
    pub fn lookup_modded_default(&self, block_name: &str) -> Option<i32> {
        self.mod_state_id(block_name, &[])
    }

    /// `(base_state_id, state_count)` for a modded block.
    #[must_use]
    pub fn lookup_modded_range(&self, block_name: &str) -> Option<(i32, usize)> {
        let (base, layout) = self.modded_states.get(block_name)?;
        Some((*base, layout.state_count.max(1)))
    }

    /// Resolve palette properties to the connection's wire state. Older
    /// saves without any properties use the registered default.
    pub(crate) fn mod_state_id(&self, block_name: &str, properties: &[(String, String)]) -> Option<i32> {
        let (base, layout) = self.modded_states.get(block_name)?;
        let offset = if properties.is_empty() {
            layout.default_offset.min(layout.state_count.saturating_sub(1))
        } else {
            layout.offset_for(properties)?
        };
        Some(base.saturating_add(i32::try_from(offset).unwrap_or(i32::MAX)))
    }

    /// Resolve a state before putting it in a persistent chunk palette.
    pub(crate) fn mod_state_properties(&self, block_name: &str, state: i32) -> Option<Vec<(String, String)>> {
        let (base, layout) = self.modded_states.get(block_name)?;
        let offset = usize::try_from(state.checked_sub(*base)?).ok()?;
        layout.properties_at(offset)
    }

    /// Total baked states (`BLOCK_STATE_COUNT + sum(modded state counts)`).
    #[must_use]
    pub fn total_states(&self) -> usize {
        self.total_states
    }

    /// Deterministically sorted `(block_name, default_state_id)` pairs for
    /// all negotiated modded blocks in this table.
    #[must_use]
    pub fn modded_defaults_sorted(&self) -> Vec<(String, i32)> {
        self.modded_states
            .keys()
            .filter_map(|key| self.lookup_modded_default(key).map(|id| (key.clone(), id)))
            .collect()
    }
}

/// Captured entries of `registry_id` that are valid, non-vanilla, and
/// whose namespace is in `negotiated_namespaces`, sorted and deduped.
fn negotiated_modded_entries(
    captured_by_registry: &BTreeMap<String, Vec<String>>,
    registry_id: &str,
    negotiated_namespaces: &BTreeSet<String>,
    vanilla_names: &BTreeSet<&str>,
) -> Vec<String> {
    let Some(entries) = captured_by_registry.get(registry_id) else {
        return Vec::new();
    };
    let mut selected = BTreeSet::new();
    for entry in entries {
        if !is_valid_namespaced(entry) || vanilla_names.contains(entry.as_str()) {
            continue;
        }
        let Some((namespace, _path)) = entry.split_once(':') else {
            continue;
        };
        if negotiated_namespaces.contains(namespace) {
            selected.insert(entry.clone());
        }
    }
    selected.into_iter().collect()
}

/// Builds `FrozenRegistryPayload`s for `minecraft:item` and
/// `minecraft:block` from executed `DeferredRegister` captures grouped
/// by registry. A payload is emitted only when at least one captured
/// non-vanilla entry's namespace is in `negotiated_namespaces`; it then
/// includes ALL vanilla `(id, name)` pairs first (exact vanilla ids),
/// followed by the captured negotiated-namespace modded entries at
/// `max_vanilla + 1..` in sorted order. With no negotiated modded
/// entries (bare NeoForge, or packs without executed `--mod-jar`
/// registrations) this returns an empty `Vec`, leaving existing
/// NeoForge handshakes 100% unchanged.
pub fn build_frozen_registry_payloads(
    captured_by_registry: &BTreeMap<String, Vec<String>>,
    negotiated_namespaces: &BTreeSet<String>,
) -> Vec<FrozenRegistryPayload> {
    build_frozen_registry_payloads_with_layouts(
        captured_by_registry,
        negotiated_namespaces,
        &BTreeMap::new(),
    )
}

/// Same as [`build_frozen_registry_payloads`], but when `layouts` is non-empty
/// only emits `minecraft:block` entries whose `StateDefinition` layout was
/// materialized so client `BLOCKSTATE_TO_ID_MAP` baking matches 1:1.
pub fn build_frozen_registry_payloads_with_layouts(
    captured_by_registry: &BTreeMap<String, Vec<String>>,
    negotiated_namespaces: &BTreeSet<String>,
    layouts: &BTreeMap<String, ModdedBlockStateLayout>,
) -> Vec<FrozenRegistryPayload> {
    let mut payloads = Vec::new();
    let item_table = ItemProtocolTable::for_captured(captured_by_registry, negotiated_namespaces);
    if item_table.has_modded_items() {
        payloads.push(FrozenRegistryPayload {
            registry_name: "minecraft:item".to_owned(),
            ids: item_table.entries().to_vec(),
            aliases: Vec::new(),
        });
    }
    let vanilla_block_names: BTreeSet<&str> =
        layouts_1_21_1::BLOCK_REGISTRY.iter().map(|(_, name)| *name).collect();
    let mut modded_blocks = negotiated_modded_entries(
        captured_by_registry,
        "minecraft:block",
        negotiated_namespaces,
        &vanilla_block_names,
    );
    if !layouts.is_empty() {
        modded_blocks.retain(|name| layouts.contains_key(name));
    }
    if !modded_blocks.is_empty() {
        let mut ids: Vec<(i32, String)> = layouts_1_21_1::BLOCK_REGISTRY
            .iter()
            .map(|(id, name)| (*id, (*name).to_owned()))
            .collect();
        ids.sort_by_key(|(id, _)| *id);
        let max_vanilla_block = ids.iter().map(|(id, _)| *id).max().unwrap_or(-1);
        for (offset, name) in modded_blocks.iter().enumerate() {
            let id = max_vanilla_block
                .saturating_add(1)
                .saturating_add(i32::try_from(offset).unwrap_or(i32::MAX));
            ids.push((id, name.clone()));
        }
        payloads.push(FrozenRegistryPayload {
            registry_name: "minecraft:block".to_owned(),
            ids,
            aliases: Vec::new(),
        });
    }
    payloads
}

pub(crate) fn map_protocol_tag_ids(
    resolved: Vec<String>,
    lookup: impl Fn(&str) -> Option<i32>,
) -> Vec<i32> {
    let mut ids: BTreeSet<i32> = BTreeSet::new();
    for name in resolved {
        if let Some(id) = lookup(&name) {
            ids.insert(id);
        }
    }
    ids.into_iter().collect()
}

/// Counts datapack synced-registry entries discovered in `registry` as
/// `(vanilla_minecraft_entries, modded_entries)`. Purely structural:
/// entries are classified by their `minecraft:` namespace prefix.
pub fn registry_entry_counts(registry: Option<&PackContentRegistry>) -> (usize, usize) {
    let Some(registry) = registry else {
        return (0, 0);
    };
    let mut vanilla = 0usize;
    let mut modded = 0usize;
    for entries in registry.synced_registries.values() {
        for id in entries {
            if id.starts_with("minecraft:") {
                vanilla += 1;
            } else {
                modded += 1;
            }
        }
    }
    (vanilla, modded)
}

/// Builds the 1.21.1 Configuration `RegistryDataS2C` burst for a real
/// desktop client, merging vanilla (`minecraft:*`) datapack registry
/// entries discovered in `registry.synced_registries` into the matching
/// packets. When `known_pack_vanilla` is true the client loads entry data
/// from its bundled `minecraft:core` known pack, so appended vanilla
/// entries carry `nbt_data: None`.
///
/// Non-vanilla entries of all eleven synced registries
/// ([`ALL_SYNCED_REGISTRIES`]) are appended with real
/// Network NBT converted from their datapack JSON, but only when the
/// entry's namespace appears in `negotiated_namespaces` (derived
/// structurally from the client's negotiated Configuration + Play
/// channels). Vanilla clients negotiate no namespaces and therefore
/// receive zero modded entries. Entries whose JSON fails NBT encoding
/// are skipped, never fabricated, and never panic.
pub fn build_real_1_21_1_registries(
    registry: Option<&PackContentRegistry>,
    known_pack_vanilla: bool,
    negotiated_namespaces: &BTreeSet<String>,
) -> Vec<RegistryDataS2C> {
    build_with_catalog(registry, known_pack_vanilla, negotiated_namespaces, None)
}

pub(crate) fn build_with_catalog(
    registry: Option<&PackContentRegistry>,
    known_pack_vanilla: bool,
    negotiated_namespaces: &BTreeSet<String>,
    catalog: Option<&[RegistryDataS2C]>,
) -> Vec<RegistryDataS2C> {
    let mut registries = if let Some(catalog) = catalog {
        let mut packets = catalog.to_vec();
        if known_pack_vanilla {
            for entry in packets.iter_mut().flat_map(|p| &mut p.entries) {
                entry.nbt_data = None;
            }
        }
        packets
    } else if known_pack_vanilla {
        full_vanilla_1_21_1_registries_known_pack()
    } else {
        full_vanilla_1_21_1_registries()
    };
    // Count vanilla synced entries discovered from JARs for telemetry,
    // without ever emitting `nbt_data: None` for non-core `minecraft:*`
    // entries (e.g. modpack-added `data/minecraft/trim_material/*.json`),
    // which would cause real 1.21.1 clients to disconnect with
    // `FileNotFoundException` when resolving the `minecraft:core` known pack.
    let mut synced_from_jar = 0usize;
    if known_pack_vanilla
        && let Some(registry) = registry
    {
        for packet in &registries {
            let Some(jar_entries) = registry.synced_registries.get(&packet.registry_id) else {
                continue;
            };
            let known_core: BTreeSet<&str> = packet
                .entries
                .iter()
                .map(|entry| entry.id.as_str())
                .collect();
            for id in jar_entries {
                if known_core.contains(id.as_str()) {
                    synced_from_jar += 1;
                }
            }
        }
    }
    // Negotiated-namespace modded entries with real NBT payloads.
    let mut modded_nbt_entries = 0usize;
    if !negotiated_namespaces.is_empty()
        && let Some(registry) = registry
    {
        for packet in &mut registries {
            if !ALL_SYNCED_REGISTRIES.contains(&packet.registry_id.as_str()) {
                continue;
            }
            let Some(json_entries) = registry
                .modded_registry_json
                .get(&packet.registry_id)
            else {
                continue;
            };
            let mut present: BTreeSet<String> = packet
                .entries
                .iter()
                .map(|entry| entry.id.clone())
                .collect();
            for (entry_id, json_bytes) in json_entries {
                if present.contains(entry_id) {
                    continue;
                }
                let Some((namespace, _path)) = entry_id.split_once(':') else {
                    continue;
                };
                if !negotiated_namespaces.contains(namespace) {
                    continue;
                }
                let Ok(nbt_bytes) = encode_json_bytes_to_network_nbt(json_bytes) else {
                    continue;
                };
                packet.entries.push(RegistryEntry {
                    id: entry_id.clone(),
                    nbt_data: Some(nbt_bytes),
                });
                present.insert(entry_id.clone());
                modded_nbt_entries += 1;
            }
        }
    }
    let total_entries: usize = registries.iter().map(|packet| packet.entries.len()).sum();
    trace_wire(format!(
        "registries_1_21_1 count={} total_entries={} synced_from_jar={} modded_nbt_entries={}",
        registries.len(),
        total_entries,
        synced_from_jar,
        modded_nbt_entries
    ));
    registries
}

/// Builds the 1.21.1 Configuration `UpdateTagsS2C` from the extracted
/// content registry when it carries `minecraft:` block/item tags; falls
/// back to the hand-typed core gameplay tag table only when no registry
/// (or no `minecraft:` block/item tags) exists.
pub fn build_real_1_21_1_tags(registry: Option<&PackContentRegistry>) -> UpdateTagsS2C {
    let Some(registry) = registry else {
        return vanilla_1_21_1_core_gameplay_tags();
    };
    let has_minecraft_block_or_item = registry
        .tags
        .keys()
        .any(|key| key.starts_with("block/minecraft:") || key.starts_with("item/minecraft:"));
    if !has_minecraft_block_or_item {
        return vanilla_1_21_1_core_gameplay_tags();
    }
    let mut block_tags: Vec<TagEntry> = Vec::new();
    let mut item_tags: Vec<TagEntry> = Vec::new();
    let mut fluid_tags: Vec<TagEntry> = Vec::new();
    for key in registry.tags.keys() {
        let Some((kind, tag_name)) = key.split_once('/') else {
            continue;
        };
        match kind {
            "block" => {
                let ids = map_protocol_tag_ids(
                    registry.resolve_block_tag(tag_name),
                    vanilla_block_protocol_id,
                );
                if !ids.is_empty() || tag_name.starts_with("minecraft:") {
                    block_tags.push(TagEntry {
                        name: tag_name.to_owned(),
                        ids,
                    });
                }
            }
            "item" => {
                let ids =
                    map_protocol_tag_ids(registry.resolve_item_tag(tag_name), vanilla_item_protocol_id);
                if !ids.is_empty() || tag_name.starts_with("minecraft:") {
                    item_tags.push(TagEntry {
                        name: tag_name.to_owned(),
                        ids,
                    });
                }
            }
            "fluid" => {
                let ids = map_protocol_tag_ids(
                    registry.resolve_fluid_tag(tag_name),
                    vanilla_fluid_protocol_id,
                );
                if !ids.is_empty() || tag_name.starts_with("minecraft:") {
                    fluid_tags.push(TagEntry {
                        name: tag_name.to_owned(),
                        ids,
                    });
                }
            }
            _ => {}
        }
    }
    for (name, ids) in [
        ("minecraft:water", vec![1, 2]),
        ("minecraft:lava", vec![3, 4]),
    ] {
        if !fluid_tags.iter().any(|tag| tag.name == name) {
            fluid_tags.push(TagEntry {
                name: name.to_owned(),
                ids,
            });
        }
    }
    UpdateTagsS2C {
        registries: vec![
            ("minecraft:block".to_owned(), block_tags),
            ("minecraft:item".to_owned(), item_tags),
            ("minecraft:fluid".to_owned(), fluid_tags),
        ],
    }
}

/// Maximum recipes sent in real 1.21.1 desktop `UpdateRecipes1211S2C`.
const MAX_REAL_SYNC_RECIPES: usize = 4096;

fn resolve_wire_ingredient(
    registry: &PackContentRegistry,
    keys: &[String],
    item_table: &ItemProtocolTable,
) -> Option<Ingredient1211> {
    let mut items = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for key in keys {
        for resolved in registry.resolve_ingredient_items(key) {
            if let Some(id) = item_table.lookup(&resolved)
                && seen_ids.insert(id)
            {
                items.push(ItemStack1211::new(id, 1));
                if items.len() >= 16 {
                    break;
                }
            }
        }
        if items.len() >= 16 {
            break;
        }
    }
    if items.is_empty() {
        None
    } else {
        Some(Ingredient1211 { items })
    }
}

/// Builds an exact Minecraft 1.21.1 `UpdateRecipes1211S2C` packet for real
/// desktop clients (Vanilla 1.21.1 and NeoForge 21.1.267 + JEI). When the
/// registry carries any `minecraft:` recipe (real JAR data), the packet is
/// built 100% generically from `registry.recipes`; starter tables are only
/// used as a fallback when no `minecraft:` recipes exist (JAR-less tests).
pub fn build_real_1_21_1_recipes(registry: &PackContentRegistry) -> UpdateRecipes1211S2C {
    build_real_1_21_1_recipes_with_items(registry, &ItemProtocolTable::vanilla())
}

/// Like [`build_real_1_21_1_recipes`], but resolves both recipe results
/// and recipe ingredients through `item_table`, so crafting, smelting,
/// blasting, smoking, and stonecutting recipes whose ingredients or
/// results are registered modded items (executed `DeferredRegister`
/// entries in this per-connection table) encode cleanly into
/// `UpdateRecipes1211S2C` at their frozen-registry protocol ids.
pub fn build_real_1_21_1_recipes_with_items(
    registry: &PackContentRegistry,
    item_table: &ItemProtocolTable,
) -> UpdateRecipes1211S2C {
    let has_minecraft_recipes = registry
        .recipes
        .iter()
        .any(|entry| entry.id.starts_with("minecraft:"));
    let mut packet = if has_minecraft_recipes {
        UpdateRecipes1211S2C::default()
    } else {
        starter_vanilla_1_21_1_recipes_with(|name| item_table.lookup(name)).unwrap_or_default()
    };
    let mut seen_ids: BTreeSet<String> = packet.recipes.iter().map(|r| r.id.clone()).collect();
    let mut appended = 0_usize;
    for entry in &registry.recipes {
        if appended >= MAX_REAL_SYNC_RECIPES {
            break;
        }
        if !is_valid_namespaced(&entry.id) || seen_ids.contains(&entry.id) {
            continue;
        }
        let Some(result_id) = item_table.lookup(&entry.result_item) else {
            continue;
        };
        let result_count = i32::try_from(entry.result_count.clamp(1, 64)).unwrap_or(1);
        let result = ItemStack1211::new(result_id, result_count);
        let recipe = match entry.recipe_type.as_str() {
            "minecraft:crafting_shaped" => {
                let Some(pattern) = registry.shaped_patterns.get(&entry.id) else {
                    continue;
                };
                if !(1..=3).contains(&pattern.width)
                    || !(1..=3).contains(&pattern.height)
                    || pattern.cells.len() != usize::from(pattern.width) * usize::from(pattern.height)
                {
                    continue;
                }
                let mut ingredients = Vec::with_capacity(pattern.cells.len());
                let mut valid = true;
                let mut non_empty = 0_usize;
                for cell in &pattern.cells {
                    if cell.is_empty() {
                        ingredients.push(Ingredient1211::empty());
                    } else if let Some(ing) = resolve_wire_ingredient(registry, cell, item_table) {
                        non_empty += 1;
                        ingredients.push(ing);
                    } else {
                        valid = false;
                        break;
                    }
                }
                if !valid || non_empty == 0 {
                    continue;
                }
                Recipe1211::CraftingShaped(ShapedRecipe1211 {
                    group: String::new(),
                    category: CRAFTING_CATEGORY_MISC,
                    width: i32::from(pattern.width),
                    height: i32::from(pattern.height),
                    ingredients,
                    result,
                    show_notification: true,
                })
            }
            "minecraft:crafting_shapeless" => {
                let cells = registry.shaped_patterns.get(&entry.id).map_or_else(
                    || entry.ingredient_keys.iter().map(std::slice::from_ref).collect::<Vec<_>>(),
                    |pattern| pattern.cells.iter().map(Vec::as_slice).collect(),
                );
                if !(1..=9).contains(&cells.len()) {
                    continue;
                }
                let mut ingredients = Vec::with_capacity(cells.len());
                let mut valid = true;
                for cell in cells {
                    if let Some(ing) = resolve_wire_ingredient(registry, cell, item_table) {
                        ingredients.push(ing);
                    } else {
                        valid = false;
                        break;
                    }
                }
                if !valid {
                    continue;
                }
                Recipe1211::CraftingShapeless(ShapelessRecipe1211 {
                    group: String::new(),
                    category: CRAFTING_CATEGORY_MISC,
                    ingredients,
                    result,
                })
            }
            "minecraft:smelting" if !entry.ingredient_keys.is_empty() => {
                let Some(ingredient) = resolve_wire_ingredient(registry, &entry.ingredient_keys, item_table) else {
                    continue;
                };
                Recipe1211::Smelting(SimpleCookingRecipe1211 {
                    group: String::new(),
                    category: COOKING_CATEGORY_MISC,
                    ingredient,
                    result,
                    experience: 0.1,
                    cooking_time: 200,
                })
            }
            "minecraft:blasting" if !entry.ingredient_keys.is_empty() => {
                let Some(ingredient) = resolve_wire_ingredient(registry, &entry.ingredient_keys, item_table) else {
                    continue;
                };
                Recipe1211::Blasting(SimpleCookingRecipe1211 {
                    group: String::new(),
                    category: COOKING_CATEGORY_MISC,
                    ingredient,
                    result,
                    experience: 0.1,
                    cooking_time: 100,
                })
            }
            "minecraft:smoking" if !entry.ingredient_keys.is_empty() => {
                let Some(ingredient) = resolve_wire_ingredient(registry, &entry.ingredient_keys, item_table) else {
                    continue;
                };
                Recipe1211::Smoking(SimpleCookingRecipe1211 {
                    group: String::new(),
                    category: COOKING_CATEGORY_MISC,
                    ingredient,
                    result,
                    experience: 0.1,
                    cooking_time: 100,
                })
            }
            "minecraft:campfire_cooking" if !entry.ingredient_keys.is_empty() => {
                let Some(ingredient) = resolve_wire_ingredient(registry, &entry.ingredient_keys, item_table) else {
                    continue;
                };
                Recipe1211::CampfireCooking(SimpleCookingRecipe1211 {
                    group: String::new(),
                    category: COOKING_CATEGORY_MISC,
                    ingredient,
                    result,
                    experience: 0.1,
                    cooking_time: 600,
                })
            }
            "minecraft:stonecutting" if !entry.ingredient_keys.is_empty() => {
                let Some(ingredient) = resolve_wire_ingredient(registry, &entry.ingredient_keys, item_table) else {
                    continue;
                };
                Recipe1211::Stonecutting(StonecuttingRecipe1211 {
                    group: String::new(),
                    ingredient,
                    result,
                })
            }
            _ => continue,
        };
        seen_ids.insert(entry.id.clone());
        packet.recipes.push(RecipeHolder1211 {
            id: entry.id.clone(),
            recipe,
        });
        appended += 1;
    }
    packet
}

pub(crate) fn trace_wire_enabled() -> bool {
    static TRACE_WIRE: OnceLock<bool> = OnceLock::new();
    *TRACE_WIRE.get_or_init(|| std::env::var_os("MCHYPER_TRACE_WIRE").is_some())
}

pub(crate) fn trace_wire(message: String) {
    if trace_wire_enabled() {
        eprintln!("[wire] {message}");
    }
}

/// Structurally discovers per-item server config names without rescanning
/// mod jars: collects `<prefix>_` patterns observed in nested
/// `<pack>/config/<dir>/<prefix>_*.toml` files (skipping client, common,
/// and startup configs), then maps every registry item, block, and recipe
/// id/result `<ns>:<path>` whose path starts with an observed prefix to
/// `<ns>/<path>.toml`.
pub fn discover_dynamic_item_server_configs(
    pack_dir: &Path,
    registry: &PackContentRegistry,
) -> Vec<String> {
    let mut prefixes = BTreeSet::new();
    collect_nested_config_prefixes(&pack_dir.join("config"), &mut prefixes);
    if prefixes.is_empty() {
        return Vec::new();
    }
    let mut configs = BTreeSet::new();
    for id in &registry.items {
        register_dynamic_server_config(id, &prefixes, &mut configs);
    }
    for id in &registry.blocks {
        register_dynamic_server_config(id, &prefixes, &mut configs);
    }
    for recipe in &registry.recipes {
        register_dynamic_server_config(&recipe.id, &prefixes, &mut configs);
        register_dynamic_server_config(&recipe.result_item, &prefixes, &mut configs);
    }
    configs.into_iter().collect()
}

fn register_dynamic_server_config(
    id: &str,
    prefixes: &BTreeSet<String>,
    configs: &mut BTreeSet<String>,
) {
    let Some((namespace, path)) = id.split_once(':') else {
        return;
    };
    if namespace.is_empty()
        || namespace.starts_with('#')
        || path.is_empty()
        || !prefixes
            .iter()
            .any(|prefix| path.starts_with(prefix.as_str()))
    {
        return;
    }
    configs.insert(format!("{namespace}/{path}.toml"));
}

fn collect_nested_config_prefixes(config_dir: &Path, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(config_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_nested_config_prefixes(&path, 1, out);
        }
    }
}

fn walk_nested_config_prefixes(dir: &Path, depth: usize, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < 4 {
                walk_nested_config_prefixes(&path, depth + 1, out);
            }
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        let lower = file_name.to_ascii_lowercase();
        let Some(stem) = lower.strip_suffix(".toml") else {
            continue;
        };
        if is_non_server_config_stem(stem) {
            continue;
        }
        let Some(prefix_end) = stem.find('_') else {
            continue;
        };
        if prefix_end == 0 || prefix_end + 1 >= stem.len() {
            continue;
        }
        out.insert(stem[..=prefix_end].to_owned());
    }
}

fn is_non_server_config_stem(stem: &str) -> bool {
    matches!(stem, "client" | "common" | "startup")
        || stem.ends_with("-client")
        || stem.ends_with("_client")
        || stem.ends_with("-common")
        || stem.ends_with("_common")
        || stem.ends_with("-startup")
        || stem.ends_with("_startup")
}

/// Load the locally generated 1.21.1 data before binding the server socket.
pub(crate) fn load_inline_registries() -> std::io::Result<Option<Vec<RegistryDataS2C>>> {
    use mchyper_proto::packets::Packet;
    use std::io::{Error, ErrorKind::InvalidData};
    let path = match std::env::var_os("MCHYPER_REGISTRIES_1_21_1") {
        Some(explicit) => std::path::PathBuf::from(explicit),
        None => {
            let adjacent = std::env::current_exe()?.with_file_name("1.21.1.registries");
            if !adjacent.try_exists()? {
                return Ok(None);
            }
            adjacent
        }
    };
    // Stock 1.21.1, all eleven inline registries in wire order. Check before
    // decoding so a corrupt or wrong-version cache cannot alter world IDs.
    const SHA256: &str = "668da8f06c79d5bdd447d9f11f47311dce54401b4936a724bdb1849289adcece";
    let invalid = || Error::new(InvalidData, "invalid 1.21.1 inline registry cache");
    if std::fs::metadata(&path)?.len() != 79_826 {
        return Err(invalid());
    }
    let data = std::fs::read(path)?;
    if mchyper_mmt::sha256_hex(&data) != SHA256 {
        return Err(invalid());
    }
    let mut input = data.as_slice();
    let mut packets = Vec::new();
    let mut names = BTreeSet::new();
    while !input.is_empty() {
        let (prefix, rest) = input.split_at_checked(4).ok_or_else(invalid)?;
        let size = u32::from_be_bytes(prefix.try_into().map_err(|_| invalid())?) as usize;
        let (bytes, tail) = rest.split_at_checked(size).ok_or_else(invalid)?;
        let packet = RegistryDataS2C::decode(bytes).map_err(|_| invalid())?;
        let mut ids = BTreeSet::new();
        if !ALL_SYNCED_REGISTRIES.contains(&packet.registry_id.as_str())
            || !names.insert(packet.registry_id.clone())
            || packet.entries.is_empty()
            || packet.entries.iter().any(|e| e.nbt_data.is_none() || !ids.insert(&e.id))
            || packet.encode() != bytes
        {
            return Err(invalid());
        }
        packets.push(packet);
        input = tail;
    }
    if names.len() != ALL_SYNCED_REGISTRIES.len() {
        return Err(invalid());
    }
    Ok(Some(packets))
}
