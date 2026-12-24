//! Multi-era proof for the Universal Modded Content Registry
//! Extractor: synthetic modern+legacy jars with an exact-count
//! oracle and a malformed-recipe negative control, plus real
//! ATM10 / RLCraft extraction on the build host (skipped when absent).

use std::hint::black_box;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mchyper_mmt::content_registry::{
    PackContentRegistry, RecipeIndex, compute_pack_content_fingerprint,
    extract_pack_content_registry, extract_pack_content_registry_with_base_jars,
    load_or_extract_pack_content_registry, load_or_extract_pack_content_registry_with_base_jars,
};

// ------------------------------------------------------------ zip writer

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffff_ffff
}

fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes()); // local header
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes()); // central
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method
        central.extend_from_slice(&0u16.to_le_bytes()); // time
        central.extend_from_slice(&0u16.to_le_bytes()); // date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes()); // EOCD
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment
    std::fs::write(path, out).expect("write synthetic jar");
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mchyper-content-registry-{tag}-{}",
        std::process::id()
    ));
    cleanup(&dir);
    std::fs::create_dir_all(dir.join("mods")).expect("create temp mods dir");
    dir
}

fn cleanup(path: &Path) {
    if let Err(err) = std::fs::remove_dir_all(path) {
        eprintln!("cleanup {}: {err}", path.display());
    }
}

fn print_summary(pack: &str, registry: &PackContentRegistry) {
    println!(
        "content_registry: pack={} jars={} blocks={} items={} recipes={} tags={} dims={} loot={} elapsed_ms={}",
        pack,
        registry.jars_scanned,
        registry.blocks.len(),
        registry.items.len(),
        registry.recipes.len(),
        registry.tags.len(),
        registry.dimensions.len(),
        registry.loot_table_count,
        registry.elapsed_ms,
    );
}

// ------------------------------------------------------------ synthetic

#[test]
fn synthetic_multi_jar_multi_era_extraction_is_exact() {
    let root = temp_dir("synthetic");
    let mods = root.join("mods");

    write_stored_zip(
        &mods.join("modern.jar"),
        &[
            ("assets/myns/blockstates/stone_block.json", b"{}"),
            ("assets/myns/models/item/stone_block.json", b"{}"),
            ("assets/myns/models/item/widget.json", b"{}"),
            (
                "data/myns/recipe/widget.json",
                br#"{"type":"minecraft:crafting_shaped","pattern":["A"],"key":{"A":{"item":"minecraft:stone"}},"result":{"id":"myns:widget","count":2}}"#,
            ),
            ("data/myns/recipe/bad.json", b"{not json"),
            (
                "data/myns/tags/block/stone_blocks.json",
                br#"{"values":["minecraft:stone","myns:stone_block"]}"#,
            ),
            (
                "data/myns/tags/item/widgets.json",
                br##"{"values":[{"id":"myns:widget"},{"id":"#myns:stone_blocks","required":false}]}"##,
            ),
            ("data/myns/dimension/void.json", b"{}"),
            ("data/myns/loot_table/blocks/stone_block.json", b"{}"),
            ("data/myns/advancement/recipes/widget.json", b"{}"),
            ("assets/myns/textures/widget.png", b"not json content"),
        ],
    );
    write_stored_zip(
        &mods.join("legacy.jar"),
        &[
            ("assets/legacyns/blockstates/old_block.json", b"{}"),
            ("assets/legacyns/models/item/old_item.json", b"{}"),
            (
                "assets/legacyns/recipes/old_widget.json",
                br#"{"type":"minecraft:crafting_shapeless","ingredients":[{"item":"minecraft:dirt"}],"result":{"item":"legacyns:old_item","count":1}}"#,
            ),
            (
                "data/legacyns/recipes/old_smelt.json",
                br#"{"type":"minecraft:smelting","ingredient":{"item":"minecraft:cobblestone"},"result":"legacyns:old_item"}"#,
            ),
            (
                "data/legacyns/tags/blocks/old_blocks.json",
                br#"{"values":["legacyns:old_block"]}"#,
            ),
            ("data/legacyns/loot_tables/entities/foo.json", b"{}"),
        ],
    );

    let registry = extract_pack_content_registry(&root).expect("extract synthetic pack");
    print_summary("synthetic", &registry);

    assert_eq!(registry.jars_scanned, 2);
    assert_eq!(registry.blocks, ["legacyns:old_block", "myns:stone_block"]);
    assert_eq!(
        registry.items,
        ["legacyns:old_item", "myns:stone_block", "myns:widget"]
    );
    assert_eq!(registry.dimensions, ["myns:void"]);
    assert_eq!(registry.loot_table_count, 2);
    assert_eq!(registry.unparseable_recipes, 1, "malformed recipe counted, not panicked");

    assert_eq!(registry.recipes.len(), 3);
    let ids: Vec<&str> = registry.recipes.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["legacyns:old_smelt", "legacyns:old_widget", "myns:widget"]);

    let widget = registry
        .recipes
        .iter()
        .find(|r| r.id == "myns:widget")
        .expect("widget recipe");
    assert_eq!(widget.recipe_type, "minecraft:crafting_shaped");
    assert_eq!(widget.result_item, "myns:widget");
    assert_eq!(widget.result_count, 2);
    assert_eq!(widget.ingredient_keys, ["minecraft:stone"]);

    let smelt = registry
        .recipes
        .iter()
        .find(|r| r.id == "legacyns:old_smelt")
        .expect("smelt recipe");
    assert_eq!(smelt.result_item, "legacyns:old_item");
    assert_eq!(smelt.result_count, 1);
    assert_eq!(smelt.ingredient_keys, ["minecraft:cobblestone"]);

    assert_eq!(registry.tags.len(), 3);
    let tag_values = |key: &str| {
        registry.tags.get(key).map(|values| {
            values.iter().map(String::as_str).collect::<Vec<_>>()
        })
    };
    assert_eq!(
        tag_values("block/myns:stone_blocks"),
        Some(vec!["minecraft:stone", "myns:stone_block"])
    );
    assert_eq!(tag_values("block/legacyns:old_blocks"), Some(vec!["legacyns:old_block"]));
    assert_eq!(
        tag_values("item/myns:widgets"),
        Some(vec!["#myns:stone_blocks", "myns:widget"])
    );

    let entries = registry.tag_entries();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().any(|e| e.kind == "block" && e.id == "myns:stone_blocks"));

    // F11 hash index: lookup by result and by ingredient.
    let index = RecipeIndex::from_registry(&registry);
    let by_result = index.lookup_by_result("myns:widget");
    assert_eq!(by_result.len(), 1);
    assert_eq!(registry.recipes[by_result[0]].id, "myns:widget");
    let by_ingredient = index.lookup_by_ingredient("minecraft:dirt");
    assert_eq!(by_ingredient.len(), 1);
    assert_eq!(registry.recipes[by_ingredient[0]].id, "legacyns:old_widget");
    assert!(index.lookup_by_result("myns:missing").is_empty());
    assert!(index.lookup_by_ingredient("myns:missing").is_empty());

    // Determinism: a second pass yields identical content.
    let again = extract_pack_content_registry(&root).expect("re-extract synthetic pack");
    assert_eq!(again.blocks, registry.blocks);
    assert_eq!(again.items, registry.items);
    assert_eq!(again.recipes, registry.recipes);
    assert_eq!(again.tags, registry.tags);
    assert_eq!(again.dimensions, registry.dimensions);

    cleanup(&root);
}

// ------------------------------------------------------------ loose datapack

#[test]
fn loose_datapack_dir_is_scanned() {
    let root = temp_dir("loose");
    let pack_dir = root.join("datapacks").join("loose_pack").join("data").join("loowns");
    std::fs::create_dir_all(pack_dir.join("recipe")).expect("loose pack dirs");
    std::fs::write(
        pack_dir.join("recipe").join("loose_widget.json"),
        br#"{"type":"minecraft:crafting_shapeless","ingredients":[{"item":"minecraft:sand"}],"result":{"item":"loowns:loose_widget"}}"#,
    )
    .expect("write loose recipe");

    let registry = extract_pack_content_registry(&root).expect("extract loose pack");
    assert_eq!(registry.recipes.len(), 1);
    assert_eq!(registry.recipes[0].id, "loowns:loose_widget");
    assert_eq!(registry.recipes[0].result_item, "loowns:loose_widget");

    cleanup(&root);
}

// ------------------------------------------------------------ shaped recipes + tags

#[test]
fn shaped_recipe_grids_and_nested_item_tags_resolve() {
    let root = temp_dir("shaped-tags");
    let mods = root.join("mods");
    write_stored_zip(
        &mods.join("shaped.jar"),
        &[
            (
                "data/gridns/recipe/grid.json",
                br##"{"type":"minecraft:crafting_shaped","pattern":["ABA"," C "],"key":{"A":[{"item":"gridns:stick"},{"item":"gridns:rod"}],"B":{"tag":"gridns:planks"},"C":{"item":"gridns:gem"}},"result":{"id":"gridns:widget","count":2}}"##,
            ),
            (
                "data/gridns/recipe/bad_shape.json",
                br#"{"type":"minecraft:crafting_shaped","pattern":["AAAA"],"key":{"A":{"item":"gridns:stick"}},"result":{"id":"gridns:bad","count":1}}"#,
            ),
            (
                "data/gridns/tags/item/planks.json",
                br##"{"values":["#gridns:wood","gridns:oak_planks","gridns:oak_planks"]}"##,
            ),
            (
                "data/gridns/tags/item/wood.json",
                br##"{"values":["#gridns:planks","gridns:birch_planks","gridns:oak_planks"]}"##,
            ),
        ],
    );

    let registry = extract_pack_content_registry(&root).expect("extract shaped pack");
    assert_eq!(registry.recipes.len(), 2);
    let grid = registry
        .shaped_patterns
        .get("gridns:grid")
        .expect("shaped pattern stored");
    assert_eq!((grid.width, grid.height), (3, 2));
    assert_eq!(grid.cells.len(), 6);
    assert_eq!(grid.cells[0], ["gridns:stick", "gridns:rod"]);
    assert_eq!(grid.cells[1], ["#gridns:planks"]);
    assert_eq!(grid.cells[2], ["gridns:stick", "gridns:rod"]);
    assert!(grid.cells[3].is_empty());
    assert_eq!(grid.cells[4], ["gridns:gem"]);
    assert!(grid.cells[5].is_empty());
    assert!(
        !registry.shaped_patterns.contains_key("gridns:bad"),
        "out-of-range pattern must not be stored"
    );

    // Recursive tag resolution with a direct+indirect cycle and dedup.
    assert_eq!(
        registry.resolve_item_tag("#gridns:planks"),
        ["gridns:birch_planks", "gridns:oak_planks"]
    );
    assert_eq!(
        registry.resolve_item_tag("gridns:planks"),
        ["gridns:birch_planks", "gridns:oak_planks"]
    );
    assert!(registry.resolve_item_tag("#gridns:missing").is_empty());
    assert_eq!(
        registry.resolve_item_tag("#gridns:wood"),
        ["gridns:birch_planks", "gridns:oak_planks"]
    );
    assert_eq!(
        registry.resolve_ingredient_items("#gridns:planks"),
        ["gridns:birch_planks", "gridns:oak_planks"]
    );
    assert_eq!(
        registry.resolve_ingredient_items("gridns:gem"),
        ["gridns:gem"]
    );
    // Expanded recipe keys never leak '#' references.
    for key in &registry.recipes[0].ingredient_keys {
        for item in registry.resolve_ingredient_items(key) {
            assert!(!item.starts_with('#'), "tag reference leaked: {item}");
        }
    }

    cleanup(&root);
}

// ------------------------------------------------------------ real packs

fn real_pack(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(format!("{}/.mmt/packs/{name}/server", env!("HOME")));
    path.join("mods").is_dir().then_some(path)
}

#[test]
fn real_atm10_extraction_proof() {
    let Some(pack) = real_pack("atm10-8.7") else {
        println!("content_registry: pack=atm10-8.7 skipped (absent on this machine)");
        return;
    };
    let registry = extract_pack_content_registry(&pack).expect("extract ATM10");
    print_summary("atm10-8.7", &registry);
    assert!(registry.jars_scanned >= 400, "jars={}", registry.jars_scanned);
    assert!(registry.blocks.len() >= 5_000, "blocks={}", registry.blocks.len());
    assert!(registry.items.len() >= 5_000, "items={}", registry.items.len());
    assert!(registry.recipes.len() >= 10_000, "recipes={}", registry.recipes.len());
    assert!(registry.tags.len() >= 500, "tags={}", registry.tags.len());
    assert!(!registry.dimensions.is_empty(), "dimensions must be non-empty");

    // Mutation-to-output: a real result must resolve through the index.
    let probe = registry
        .recipes
        .iter()
        .find(|r| !r.result_item.is_empty())
        .expect("at least one recipe with a plain result");
    let index = RecipeIndex::from_registry(&registry);
    let hits = index.lookup_by_result(&probe.result_item);
    assert!(!hits.is_empty(), "index must resolve {}", probe.result_item);
    assert_eq!(registry.recipes[hits[0]].result_item, probe.result_item);

    // O(1) proof: average lookup latency well under 1 ms.
    let started = Instant::now();
    let mut total = 0usize;
    for _ in 0..1_000 {
        total += black_box(index.lookup_by_result(&probe.result_item)).len();
    }
    let per_lookup = started.elapsed() / 1_000;
    assert!(total > 0);
    assert!(per_lookup < std::time::Duration::from_millis(1), "lookup latency {per_lookup:?}");
}

#[test]
fn real_rlcraft_extraction_proof() {
    let Some(pack) = real_pack("rlcraft-2.9.3") else {
        println!("content_registry: pack=rlcraft-2.9.3 skipped (absent on this machine)");
        return;
    };
    let registry = extract_pack_content_registry(&pack).expect("extract RLCraft");
    print_summary("rlcraft-2.9.3", &registry);
    assert!(registry.jars_scanned >= 150, "jars={}", registry.jars_scanned);
    assert!(
        registry.blocks.len() + registry.items.len() >= 500,
        "blocks+items={}",
        registry.blocks.len() + registry.items.len()
    );
    assert!(registry.recipes.len() >= 100, "recipes={}", registry.recipes.len());

    let probe = registry
        .recipes
        .iter()
        .find(|r| !r.ingredient_keys.is_empty())
        .expect("at least one recipe with ingredients");
    let index = RecipeIndex::from_registry(&registry);
    let hits = index.lookup_by_ingredient(&probe.ingredient_keys[0]);
    assert!(!hits.is_empty(), "index must resolve {}", probe.ingredient_keys[0]);
    assert!(registry.recipes[hits[0]]
        .ingredient_keys
        .contains(&probe.ingredient_keys[0]));
}

// ------------------------------------------------------------ disk cache proofs

fn cache_dir_for(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mchyper-regcache-{tag}-{}",
        std::process::id()
    ));
    cleanup(&dir);
    dir
}

fn hex16_str(digest: &[u8; 32]) -> String {
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn write_test_pack(root: &Path) {
    let mods = root.join("mods");
    write_stored_zip(
        &mods.join("alpha.jar"),
        &[
            ("assets/alphans/blockstates/ore.json", b"{}"),
            ("assets/alphans/models/item/ore.json", b"{}"),
            ("assets/alphans/models/item/ingot.json", b"{}"),
            (
                "data/alphans/recipe/ingot.json",
                br#"{"type":"minecraft:smelting","ingredient":{"item":"alphans:ore"},"result":{"id":"alphans:ingot","count":1}}"#,
            ),
            (
                "data/alphans/recipe/gear.json",
                br#"{"type":"minecraft:crafting_shaped","pattern":["ABA"," B "],"key":{"A":{"item":"alphans:ingot"},"B":{"tag":"alphans:ingots"}},"result":{"id":"alphans:gear","count":1}}"#,
            ),
            (
                "data/alphans/tags/item/ingots.json",
                br##"{"values":["#alphans:all_ingots","alphans:ingot"]}"##,
            ),
            (
                "data/alphans/tags/item/all_ingots.json",
                br##"{"values":["#alphans:ingots","alphans:raw_ingot"]}"##,
            ),
            ("data/alphans/dimension/skylands.json", b"{}"),
            ("data/alphans/loot_table/blocks/ore.json", b"{}"),
        ],
    );
}

fn assert_registry_fields_equal(a: &PackContentRegistry, b: &PackContentRegistry) {
    assert_eq!(a.blocks, b.blocks);
    assert_eq!(a.items, b.items);
    assert_eq!(a.recipes, b.recipes);
    assert_eq!(a.shaped_patterns, b.shaped_patterns);
    assert_eq!(a.tags, b.tags);
    assert_eq!(a.dimensions, b.dimensions);
    assert_eq!(a.synced_registries, b.synced_registries);
    assert_eq!(a.modded_registry_json, b.modded_registry_json);
    assert_eq!(a.loot_table_count, b.loot_table_count);
    assert_eq!(a.jars_scanned, b.jars_scanned);
    assert_eq!(a.unparseable_recipes, b.unparseable_recipes);
}

#[test]
fn synthetic_cache_hit_and_field_equality() {
    let root = temp_dir("cache-eq");
    let cache_dir = cache_dir_for("eq");
    write_test_pack(&root);

    let fp = compute_pack_content_fingerprint(&root).expect("fingerprint");
    let expected_file = cache_dir.join(format!("content-reg-{}.mchreg", hex16_str(&fp)));

    let cold = load_or_extract_pack_content_registry(&root, &cache_dir).expect("cold load");
    assert!(!cold.cache_hit, "first run must be a cache miss");
    assert!(cold.cache_bytes > 0);
    assert!(expected_file.is_file(), "expected cache file at {}", expected_file.display());
    assert_eq!(
        std::fs::metadata(&expected_file).expect("cache meta").len() as usize,
        cold.cache_bytes
    );

    let warm = load_or_extract_pack_content_registry(&root, &cache_dir).expect("warm load");
    assert!(warm.cache_hit, "second run must be a cache hit");
    assert_eq!(warm.cache_bytes, cold.cache_bytes);
    assert_registry_fields_equal(&cold.registry, &warm.registry);
    let cached_grid = warm
        .registry
        .shaped_patterns
        .get("alphans:gear")
        .expect("shaped pattern survives cache reload");
    assert_eq!((cached_grid.width, cached_grid.height), (3, 2));
    assert_eq!(cached_grid.cells.len(), 6);
    assert_eq!(cached_grid.cells[1], ["#alphans:ingots"]);
    assert_eq!(
        warm.registry.resolve_item_tag("#alphans:ingots"),
        ["alphans:ingot", "alphans:raw_ingot"]
    );

    cleanup(&cache_dir);
    cleanup(&root);
}

#[test]
fn corrupt_or_truncated_cache_recomputes_cleanly() {
    let root = temp_dir("cache-corrupt");
    let cache_dir = cache_dir_for("corrupt");
    write_test_pack(&root);

    let fp = compute_pack_content_fingerprint(&root).expect("fingerprint");
    let cache_file = cache_dir.join(format!("content-reg-{}.mchreg", hex16_str(&fp)));

    let cold = load_or_extract_pack_content_registry(&root, &cache_dir).expect("cold load");
    assert!(!cold.cache_hit);
    let valid_bytes = std::fs::read(&cache_file).expect("read valid cache");

    // Header magic corruption, mid-payload bit flip, trailer checksum flip, truncation.
    let mut header_bad = valid_bytes.clone();
    header_bad[0] ^= 0xff;
    let mut mid_bad = valid_bytes.clone();
    mid_bad[valid_bytes.len() / 2] ^= 0x01;
    let mut trailer_bad = valid_bytes.clone();
    let last = trailer_bad.len() - 1;
    trailer_bad[last] ^= 0x01;
    let truncated = valid_bytes[..valid_bytes.len() / 2].to_vec();

    for (label, corrupt) in [
        ("header", header_bad),
        ("mid_payload", mid_bad),
        ("trailer", trailer_bad),
        ("truncated", truncated),
    ] {
        std::fs::write(&cache_file, corrupt).expect("write corrupt cache");
        let recovered = load_or_extract_pack_content_registry(&root, &cache_dir)
            .unwrap_or_else(|e| panic!("{label} recovery failed: {e}"));
        assert!(!recovered.cache_hit, "{label}: corrupt file must not hit");
        assert_registry_fields_equal(&cold.registry, &recovered.registry);

        let warm_after = load_or_extract_pack_content_registry(&root, &cache_dir)
            .expect("warm reload after recovery");
        assert!(warm_after.cache_hit, "{label}: recovered cache must hit");
        assert_registry_fields_equal(&cold.registry, &warm_after.registry);
    }

    cleanup(&cache_dir);
    cleanup(&root);
}

#[test]
fn adding_or_modifying_jar_invalidates_fingerprint() {
    let root = temp_dir("cache-inv");
    let cache_dir = cache_dir_for("inv");
    write_test_pack(&root);

    let fp1 = compute_pack_content_fingerprint(&root).expect("fp1");
    let c1 = load_or_extract_pack_content_registry(&root, &cache_dir).expect("c1");
    assert!(!c1.cache_hit);
    let w1 = load_or_extract_pack_content_registry(&root, &cache_dir).expect("w1");
    assert!(w1.cache_hit);

    // Add a second jar -> fingerprint must change and trigger fresh extract.
    let beta_jar = root.join("mods").join("beta.jar");
    write_stored_zip(
        &beta_jar,
        &[
            ("assets/betans/blockstates/lamp.json", b"{}"),
            ("assets/betans/models/item/lamp.json", b"{}"),
        ],
    );
    let fp2 = compute_pack_content_fingerprint(&root).expect("fp2");
    assert_ne!(fp1, fp2, "adding a jar must change fingerprint");

    let c2 = load_or_extract_pack_content_registry(&root, &cache_dir).expect("c2");
    assert!(!c2.cache_hit, "new jar must invalidate cache");
    assert_eq!(c2.registry.jars_scanned, 2);
    assert!(c2.registry.blocks.contains(&"betans:lamp".to_string()));
    let w2 = load_or_extract_pack_content_registry(&root, &cache_dir).expect("w2");
    assert!(w2.cache_hit);

    // Modify existing jar -> fingerprint must change again.
    write_stored_zip(
        &beta_jar,
        &[
            ("assets/betans/blockstates/lamp.json", b"{}"),
            ("assets/betans/blockstates/beacon.json", b"{}"),
            ("assets/betans/models/item/lamp.json", b"{}"),
            ("assets/betans/models/item/beacon.json", b"{}"),
        ],
    );
    let fp3 = compute_pack_content_fingerprint(&root).expect("fp3");
    assert_ne!(fp2, fp3, "modifying a jar must change fingerprint");

    let c3 = load_or_extract_pack_content_registry(&root, &cache_dir).expect("c3");
    assert!(!c3.cache_hit, "modified jar must invalidate cache");
    assert!(c3.registry.blocks.contains(&"betans:beacon".to_string()));
    assert!(c3.registry.items.contains(&"betans:beacon".to_string()));

    cleanup(&cache_dir);
    cleanup(&root);
}

#[test]
fn cache_dir_inside_pack_fails_closed_with_invalid_input() {
    let root = temp_dir("cache-safety");
    write_test_pack(&root);

    let nested_nonexistent = root.join("cache");
    let existing_mods = root.join("mods");
    let dotted_escape = root.join("mods").join("sub").join("..").join("cache");

    for bad_cache in [
        root.as_path(),
        nested_nonexistent.as_path(),
        existing_mods.as_path(),
        dotted_escape.as_path(),
    ] {
        let err = load_or_extract_pack_content_registry(&root, bad_cache)
            .expect_err("cache_dir inside pack must fail closed");
        assert_eq!(
            err.kind(),
            io::ErrorKind::InvalidInput,
            "expected InvalidInput for {}",
            bad_cache.display()
        );
    }

    assert!(!nested_nonexistent.exists(), "must never create cache inside pack");
    cleanup(&root);
}

// ------------------------------------------------------------ base JAR ingestion

#[test]
fn base_jar_ingestion_last_writer_wins_and_cache_invalidation() {
    let root = temp_dir("base-jars");
    let cache_dir = cache_dir_for("base-jars");
    let base_dir = root.join("base");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let base_jar = base_dir.join("server-mojang.jar");
    write_stored_zip(
        &base_jar,
        &[
            (
                "data/minecraft/recipe/override_me.json",
                br#"{"type":"minecraft:crafting_shaped","pattern":["A"],"key":{"A":{"item":"minecraft:stone"}},"result":{"id":"minecraft:stone","count":1}}"#,
            ),
            (
                "data/minecraft/recipe/base_smelt.json",
                br#"{"type":"minecraft:smelting","ingredient":{"item":"minecraft:raw_iron"},"result":{"id":"minecraft:iron_ingot","count":1}}"#,
            ),
            (
                "data/minecraft/tags/block/mining.json",
                br##"{"values":["minecraft:stone","#minecraft:ores"]}"##,
            ),
            (
                "data/minecraft/tags/block/ores.json",
                br#"{"values":["minecraft:iron_ore","minecraft:coal_ore"]}"#,
            ),
            (
                "data/minecraft/tags/item/planks.json",
                br#"{"values":["minecraft:oak_planks","minecraft:birch_planks"]}"#,
            ),
            (
                "data/minecraft/tags/item/wood.json",
                br##"{"values":["#minecraft:planks","minecraft:oak_log"]}"##,
            ),
            (
                "data/minecraft/tags/fluid/water.json",
                br#"{"values":["minecraft:water","minecraft:flowing_water"]}"#,
            ),
            (
                "data/minecraft/tags/fluid/lava.json",
                br#"{"values":["minecraft:lava","minecraft:flowing_lava"]}"#,
            ),
        ],
    );
    write_stored_zip(
        &root.join("mods").join("override.jar"),
        &[
            (
                "data/minecraft/recipe/override_me.json",
                br#"{"type":"minecraft:crafting_shaped","pattern":["BB","BB"],"key":{"B":{"item":"minecraft:oak_planks"}},"result":{"id":"minecraft:chest","count":2}}"#,
            ),
            (
                "data/minecraft/tags/item/planks.json",
                br#"{"values":["minecraft:spruce_planks","minecraft:oak_planks"]}"#,
            ),
        ],
    );

    let missing = base_dir.join("missing.jar");
    let registry = extract_pack_content_registry_with_base_jars(&root, &[base_jar.clone(), missing])
        .expect("extract base + pack");
    assert_eq!(registry.jars_scanned, 2, "missing base JAR silently skipped");
    assert_eq!(registry.unparseable_recipes, 0);
    assert_eq!(registry.recipes.len(), 2, "override deduped by id");
    let ids: Vec<&str> = registry.recipes.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["minecraft:base_smelt", "minecraft:override_me"]);

    let overridden = registry
        .recipes
        .iter()
        .find(|r| r.id == "minecraft:override_me")
        .expect("override recipe");
    assert_eq!(overridden.result_item, "minecraft:chest");
    assert_eq!(overridden.result_count, 2);
    assert_eq!(overridden.ingredient_keys, ["minecraft:oak_planks"]);
    let pattern = registry
        .shaped_patterns
        .get("minecraft:override_me")
        .expect("winning shaped pattern");
    assert_eq!((pattern.width, pattern.height), (2, 2));
    assert!(
        pattern
            .cells
            .iter()
            .all(|cell| cell == &["minecraft:oak_planks".to_owned()]),
        "shaped pattern must belong to the winning override recipe: {pattern:?}"
    );
    let smelt = registry
        .recipes
        .iter()
        .find(|r| r.id == "minecraft:base_smelt")
        .expect("base smelting recipe");
    assert_eq!(smelt.result_item, "minecraft:iron_ingot");
    assert_eq!(smelt.ingredient_keys, ["minecraft:raw_iron"]);

    assert_eq!(
        registry.tags.get("item/minecraft:planks"),
        Some(&vec![
            "minecraft:birch_planks".to_owned(),
            "minecraft:oak_planks".to_owned(),
            "minecraft:spruce_planks".to_owned(),
        ]),
        "tags union base + pack values sorted/deduped"
    );
    assert_eq!(
        registry.resolve_block_tag("#minecraft:mining"),
        ["minecraft:coal_ore", "minecraft:iron_ore", "minecraft:stone"]
    );
    assert_eq!(
        registry.resolve_tag("block", "minecraft:mining"),
        ["minecraft:coal_ore", "minecraft:iron_ore", "minecraft:stone"]
    );
    assert_eq!(
        registry.resolve_item_tag("#minecraft:wood"),
        [
            "minecraft:birch_planks",
            "minecraft:oak_log",
            "minecraft:oak_planks",
            "minecraft:spruce_planks",
        ]
    );
    assert_eq!(
        registry.resolve_fluid_tag("#minecraft:water"),
        ["minecraft:flowing_water", "minecraft:water"]
    );
    assert_eq!(
        registry.resolve_fluid_tag("minecraft:lava"),
        ["minecraft:flowing_lava", "minecraft:lava"]
    );

    // Cache: cold miss -> warm hit, then base JAR change invalidates.
    let single_base = std::slice::from_ref(&base_jar);
    let cold = load_or_extract_pack_content_registry_with_base_jars(&root, single_base, &cache_dir)
        .expect("cold base cache load");
    assert!(!cold.cache_hit, "first run must miss");
    assert_eq!(cold.registry.recipes.len(), 2);
    let warm = load_or_extract_pack_content_registry_with_base_jars(&root, single_base, &cache_dir)
        .expect("warm base cache load");
    assert!(warm.cache_hit, "second run must hit");
    assert_registry_fields_equal(&cold.registry, &warm.registry);

    write_stored_zip(
        &base_jar,
        &[
            (
                "data/minecraft/recipe/override_me.json",
                br#"{"type":"minecraft:crafting_shaped","pattern":["A"],"key":{"A":{"item":"minecraft:stone"}},"result":{"id":"minecraft:stone","count":1}}"#,
            ),
            (
                "data/minecraft/recipe/base_smelt.json",
                br#"{"type":"minecraft:smelting","ingredient":{"item":"minecraft:raw_iron"},"result":{"id":"minecraft:gold_ingot","count":1}}"#,
            ),
            (
                "data/minecraft/recipe/base_extra.json",
                br#"{"type":"minecraft:smelting","ingredient":{"item":"minecraft:raw_copper"},"result":{"id":"minecraft:copper_ingot","count":1}}"#,
            ),
            (
                "data/minecraft/tags/item/planks.json",
                br#"{"values":["minecraft:oak_planks","minecraft:birch_planks"]}"#,
            ),
        ],
    );
    let changed = load_or_extract_pack_content_registry_with_base_jars(&root, single_base, &cache_dir)
        .expect("reload after base change");
    assert!(!changed.cache_hit, "changed base JAR must invalidate cache");
    assert!(
        changed
            .registry
            .recipes
            .iter()
            .any(|r| r.id == "minecraft:base_extra")
    );
    assert!(
        changed
            .registry
            .recipes
            .iter()
            .any(|r| r.id == "minecraft:base_smelt" && r.result_item == "minecraft:gold_ingot")
    );

    // Adding a second base JAR path to the slice also changes the key.
    let second_jar = base_dir.join("extra-universal.jar");
    write_stored_zip(
        &second_jar,
        &[(
            "data/minecraft/recipe/extra_smelt.json",
            br#"{"type":"minecraft:smelting","ingredient":{"item":"minecraft:sand"},"result":{"id":"minecraft:glass","count":1}}"#,
        )],
    );
    let two_base = [base_jar.clone(), second_jar];
    let expanded = load_or_extract_pack_content_registry_with_base_jars(&root, &two_base, &cache_dir)
        .expect("reload after adding base");
    assert!(!expanded.cache_hit, "added base JAR must invalidate cache");
    assert_eq!(expanded.registry.jars_scanned, 3);
    assert!(
        expanded
            .registry
            .recipes
            .iter()
            .any(|r| r.id == "minecraft:extra_smelt")
    );

    cleanup(&cache_dir);
    cleanup(&root);
}

fn find_real_server_mojang_jar() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for var in ["HOME", "USERPROFILE"] {
        if let Some(home) = std::env::var_os(var) {
            candidates.push(
                PathBuf::from(home)
                    .join(".mmt")
                    .join("packs")
                    .join("minecraft")
                    .join("1.21.1")
                    .join("server-mojang.jar"),
            );
        }
    }
    candidates.push(PathBuf::from(
        concat!(env!("HOME"), "/.mmt/packs/minecraft/1.21.1/server-mojang.jar"),
    ));
    candidates.into_iter().find(|path| path.is_file())
}

// ------------------------------------------------------------ synced datapack registries

#[test]
fn synthetic_synced_registries_extract_sorted_deduped_and_survive_cache() {
    let root = temp_dir("synced-registries");
    let cache_dir = cache_dir_for("synced-registries");
    let base_dir = root.join("base");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let base_jar = base_dir.join("server-mojang.jar");
    write_stored_zip(
        &base_jar,
        &[
            ("data/minecraft/worldgen/biome/plains.json", b"{}"),
            ("data/minecraft/damage_type/generic.json", b"{}"),
            ("data/minecraft/painting_variant/kebab.json", b"{}"),
            ("data/minecraft/enchantment/unbreaking.json", b"{}"),
            ("data/minecraft/banner_pattern/base.json", b"{}"),
            ("data/minecraft/dimension_type/overworld.json", b"{}"),
        ],
    );
    write_stored_zip(
        &root.join("mods").join("syncedmod.jar"),
        &[
            ("data/minecraft/damage_type/generic.json", b"{}"),
            ("data/minecraft/damage_type/zeta.json", b"{}"),
            ("data/minecraft/damage_type/alpha.json", b"{}"),
            ("data/modns/worldgen/biome/rainforest.json", b"{}"),
            ("data/modns/worldgen/biome/arctic.json", b"{}"),
            ("data/modns/worldgen/biome/rainforest.json", b"{}"),
            ("data/modns/damage_type/frostbite.json", b"{}"),
            ("data/modns/painting_variant/mod_art.json", b"{}"),
            ("data/modns/enchantment/soul_steal.json", b"{}"),
            ("data/modns/banner_pattern/mod_banner.json", b"{}"),
            ("data/modns/dimension_type/mod_dim.json", b"{}"),
            // Related registries that must also classify purely from paths.
            ("data/modns/wolf_variant/ember.json", b"{}"),
            ("data/modns/trim_material/ruby.json", b"{}"),
            ("data/modns/trim_pattern/spiral.json", b"{}"),
            ("data/modns/jukebox_song/anthem.json", b"{}"),
            ("data/modns/chat_type/whisper.json", b"{}"),
        ],
    );

    let single_base = std::slice::from_ref(&base_jar);
    let cold = load_or_extract_pack_content_registry_with_base_jars(&root, single_base, &cache_dir)
        .expect("cold synced-registry extract");
    assert!(!cold.cache_hit, "first run must be a cold miss");
    let registry = &cold.registry;
    let synced = &registry.synced_registries;

    let expected_damage = vec![
        "minecraft:generic".to_owned(),
        "minecraft:alpha".to_owned(),
        "minecraft:zeta".to_owned(),
        "modns:frostbite".to_owned(),
    ];
    let mut expected_damage_sorted = expected_damage.clone();
    expected_damage_sorted.sort();
    assert_eq!(
        synced.get("minecraft:damage_type"),
        Some(&expected_damage_sorted),
        "damage_type entries sorted and deduped across base+mod jars"
    );
    assert_eq!(
        synced.get("minecraft:worldgen/biome"),
        Some(&vec![
            "minecraft:plains".to_owned(),
            "modns:arctic".to_owned(),
            "modns:rainforest".to_owned(),
        ])
    );
    assert_eq!(
        synced.get("minecraft:painting_variant"),
        Some(&vec![
            "minecraft:kebab".to_owned(),
            "modns:mod_art".to_owned(),
        ])
    );
    assert_eq!(
        synced.get("minecraft:enchantment"),
        Some(&vec![
            "minecraft:unbreaking".to_owned(),
            "modns:soul_steal".to_owned(),
        ])
    );
    assert_eq!(
        synced.get("minecraft:banner_pattern"),
        Some(&vec![
            "minecraft:base".to_owned(),
            "modns:mod_banner".to_owned(),
        ])
    );
    assert_eq!(
        synced.get("minecraft:dimension_type"),
        Some(&vec![
            "minecraft:overworld".to_owned(),
            "modns:mod_dim".to_owned(),
        ])
    );
    assert_eq!(
        synced.get("minecraft:wolf_variant"),
        Some(&vec!["modns:ember".to_owned()])
    );
    assert_eq!(
        synced.get("minecraft:trim_material"),
        Some(&vec!["modns:ruby".to_owned()])
    );
    assert_eq!(
        synced.get("minecraft:trim_pattern"),
        Some(&vec!["modns:spiral".to_owned()])
    );
    assert_eq!(
        synced.get("minecraft:jukebox_song"),
        Some(&vec!["modns:anthem".to_owned()])
    );
    assert_eq!(
        synced.get("minecraft:chat_type"),
        Some(&vec!["modns:whisper".to_owned()])
    );

    let warm = load_or_extract_pack_content_registry_with_base_jars(&root, single_base, &cache_dir)
        .expect("warm synced-registry cache load");
    assert!(warm.cache_hit, "second run must hit v4 cache");
    assert_eq!(
        warm.registry.synced_registries, cold.registry.synced_registries,
        "synced_registries must survive v4 cache encode/decode"
    );
    assert_registry_fields_equal(&cold.registry, &warm.registry);

    cleanup(&cache_dir);
    cleanup(&root);
}

#[test]
fn real_vanilla_1_21_1_server_jar_extraction_proof() {
    let Some(jar) = find_real_server_mojang_jar() else {
        println!(
            "content_registry: real_vanilla_1_21_1 skipped (server-mojang.jar absent on this host)"
        );
        return;
    };
    let root = temp_dir("real-vanilla-base");
    let registry = extract_pack_content_registry_with_base_jars(&root, std::slice::from_ref(&jar))
        .expect("extract real 1.21.1 server-mojang.jar");
    print_summary("minecraft-1.21.1-server-mojang", &registry);
    assert_eq!(registry.jars_scanned, 1);
    assert!(registry.recipes.len() >= 1_000, "recipes={}", registry.recipes.len());
    assert!(registry.tags.len() >= 150, "tags={}", registry.tags.len());
    assert_eq!(
        registry.unparseable_recipes, 0,
        "all real 1.21.1 recipe JSONs must parse"
    );
    assert!(
        registry
            .recipes
            .iter()
            .any(|r| r.id == "minecraft:oak_planks" && r.result_item == "minecraft:oak_planks")
    );
    assert!(registry.tags.contains_key("block/minecraft:mineable/pickaxe"));
    assert!(registry.tags.contains_key("item/minecraft:planks"));
    assert!(registry.tags.contains_key("fluid/minecraft:water"));
    let planks = registry.resolve_item_tag("#minecraft:planks");
    assert!(
        planks.iter().any(|id| id == "minecraft:oak_planks"),
        "recursive item tag resolution: {} ids",
        planks.len()
    );
    let pickaxe = registry.resolve_block_tag("#minecraft:mineable/pickaxe");
    assert!(
        pickaxe.iter().any(|id| id == "minecraft:stone"),
        "recursive block tag resolution: {} ids",
        pickaxe.len()
    );
    assert_eq!(
        registry.resolve_fluid_tag("#minecraft:water"),
        ["minecraft:flowing_water", "minecraft:water"]
    );
    assert!(
        registry.block_drops.len() >= 800,
        "expected >= 800 real vanilla block loot tables, got {}",
        registry.block_drops.len()
    );
    let synced_count = |registry_id: &str| {
        registry
            .synced_registries
            .get(registry_id)
            .map_or(0, Vec::len)
    };
    let biomes = synced_count("minecraft:worldgen/biome");
    let damage_types = synced_count("minecraft:damage_type");
    let painting_variants = synced_count("minecraft:painting_variant");
    let enchantments = synced_count("minecraft:enchantment");
    let dimension_types = synced_count("minecraft:dimension_type");
    assert!(biomes >= 50, "worldgen/biome entries={biomes}");
    assert!(damage_types >= 40, "damage_type entries={damage_types}");
    assert!(
        painting_variants >= 30,
        "painting_variant entries={painting_variants}"
    );
    assert!(enchantments >= 30, "enchantment entries={enchantments}");
    assert!(
        dimension_types >= 3,
        "dimension_type entries={dimension_types}"
    );
    for entries in registry.synced_registries.values() {
        let mut sorted = entries.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(&sorted, entries, "synced registry entries sorted+deduped");
    }
    assert_eq!(
        registry.block_drops.get("minecraft:stone").map(|v| (v[0].item_id.as_str(), v[0].min_count)),
        Some(("minecraft:cobblestone", 1))
    );
    assert_eq!(
        registry.block_drops.get("minecraft:diamond_ore").map(|v| (v[0].item_id.as_str(), v[0].min_count)),
        Some(("minecraft:diamond", 1))
    );
    assert_eq!(
        registry.block_drops.get("minecraft:redstone_ore").map(|v| (v[0].item_id.as_str(), v[0].min_count, v[0].max_count)),
        Some(("minecraft:redstone", 4, 5))
    );
    assert_eq!(
        registry.block_drops.get("minecraft:grass_block").map(|v| (v[0].item_id.as_str(), v[0].min_count)),
        Some(("minecraft:dirt", 1))
    );
    assert_eq!(
        registry.block_drops.get("minecraft:oak_log").map(|v| (v[0].item_id.as_str(), v[0].min_count)),
        Some(("minecraft:oak_log", 1))
    );
    println!(
        "real_vanilla_1_21_1: recipes={} tags={} block_drops={} blocks={} items={} synced_biome={} synced_damage={} synced_painting={} synced_enchantment={} synced_dimension_type={}",
        registry.recipes.len(),
        registry.tags.len(),
        registry.block_drops.len(),
        registry.blocks.len(),
        registry.items.len(),
        biomes,
        damage_types,
        painting_variants,
        enchantments,
        dimension_types
    );
    cleanup(&root);
}

#[test]
fn real_atm10_cold_vs_warm_cache_proof() {
    let Some(pack) = real_pack("atm10-8.7") else {
        println!("atm10_registry_cache: skipped (absent on this machine)");
        return;
    };
    let cache_dir = cache_dir_for("atm10");

    let cold = load_or_extract_pack_content_registry(&pack, &cache_dir).expect("cold ATM10");
    assert!(!cold.cache_hit, "first ATM10 run must be cold miss");

    let warm = load_or_extract_pack_content_registry(&pack, &cache_dir).expect("warm ATM10");
    assert!(warm.cache_hit, "second ATM10 run must be warm cache hit");

    assert_registry_fields_equal(&cold.registry, &warm.registry);
    assert!(warm.registry.blocks.len() >= 50_000, "blocks={}", warm.registry.blocks.len());
    assert!(warm.registry.items.len() >= 70_000, "items={}", warm.registry.items.len());
    assert!(warm.registry.recipes.len() >= 80_000, "recipes={}", warm.registry.recipes.len());
    assert!(warm.registry.tags.len() >= 11_000, "tags={}", warm.registry.tags.len());
    assert!(warm.registry.dimensions.len() >= 25, "dims={}", warm.registry.dimensions.len());
    assert!(
        warm.elapsed_ms < 500,
        "warm reload too slow: {} ms",
        warm.elapsed_ms
    );

    let cache_mb = warm.cache_bytes as f64 / (1024.0 * 1024.0);
    println!(
        "atm10_registry_cache: cold_ms={} warm_ms={} cache_mb={:.2} blocks={} items={} recipes={} tags={} dims={}",
        cold.elapsed_ms,
        warm.elapsed_ms,
        cache_mb,
        warm.registry.blocks.len(),
        warm.registry.items.len(),
        warm.registry.recipes.len(),
        warm.registry.tags.len(),
        warm.registry.dimensions.len(),
    );

    cleanup(&cache_dir);
}

// ------------------------------------------------------------ modded registry JSON (R8)

#[test]
fn synthetic_modded_registry_json_extracts_exact_bytes_and_survives_v5_cache() {
    let root = temp_dir("modded-json");
    let cache_dir = cache_dir_for("modded-json");
    let plasma_json: &[u8] =
        br#"{"message_id":"plasma","scaling":"when_caused_by_living_non_player","exhaustion":0.25}"#;
    let banner_json: &[u8] = br#"{"asset_id":"custommod:banner","width":2,"height":3}"#;
    let anthem_json: &[u8] =
        br#"{"sound_event":"custommod:jukebox.plasma","length_in_seconds":12.5,"comparator_output":4}"#;
    let pennant_json: &[u8] = br#"{"asset_id":"custommod:pennant"}"#;
    let whisper_json: &[u8] = br#"{"narration_message":"chat.type.text.custommod.whisper"}"#;
    let dimension_json: &[u8] = br#"{"ambient_light":0.5,"has_skylight":true,"height":384}"#;
    let biome_json: &[u8] = br#"{"has_precipitation":true,"temperature":0.8,"downfall":0.6,"effects":{"sky_color":7907327,"fog_color":12638463,"water_color":4159204,"water_fog_color":329011},"spawns":{},"carvers":{},"features":[[]]}"#;
    let soul_edge_json: &[u8] = br#"{"description":{"translate":"enchantment.custommod.soul_edge"},"max_level":3,"supported_items":"custommod:soul_edgeable","weight":5,"anvil_cost":4}"#;
    let wolf_json: &[u8] = br#"{"asset_id":"custommod:wolf/ember"}"#;
    let trim_material_json: &[u8] =
        br#"{"asset_id":"custommod:trim_material/ruby","ingredient":"custommod:ruby","item_model":"custommod:ruby"}"#;
    let trim_pattern_json: &[u8] = br#"{"asset_id":"custommod:trim_pattern/spiral","pattern_item":"custommod:spiral_armor_trim_smithing_template","pattern":"custommod:spiral"}"#;
    write_stored_zip(
        &root.join("mods").join("custommod.jar"),
        &[
            ("data/custommod/damage_type/plasma.json", plasma_json),
            (
                "data/custommod/painting_variant/banner.json",
                banner_json,
            ),
            ("data/custommod/jukebox_song/anthem.json", anthem_json),
            ("data/custommod/banner_pattern/pennant.json", pennant_json),
            ("data/custommod/chat_type/whisper.json", whisper_json),
            (
                "data/custommod/dimension_type/void_realm.json",
                dimension_json,
            ),
            (
                "data/custommod/worldgen/biome/spatial_biome.json",
                biome_json,
            ),
            (
                "data/custommod/enchantment/soul_edge.json",
                soul_edge_json,
            ),
            ("data/custommod/wolf_variant/ember.json", wolf_json),
            (
                "data/custommod/trim_material/ruby.json",
                trim_material_json,
            ),
            (
                "data/custommod/trim_pattern/spiral.json",
                trim_pattern_json,
            ),
            // Vanilla entries must stay zero-decompression: never stored.
            (
                "data/minecraft/damage_type/generic.json",
                br#"{"message_id":"generic"}"#,
            ),
            ("data/minecraft/worldgen/biome/plains.json", b"{}"),
            ("data/minecraft/enchantment/sharpness.json", b"{}"),
            ("data/minecraft/wolf_variant/rusty.json", b"{}"),
            ("data/minecraft/trim_material/quartz.json", b"{}"),
            ("data/minecraft/trim_pattern/sentry.json", b"{}"),
        ],
    );

    let cold = load_or_extract_pack_content_registry(&root, &cache_dir)
        .expect("cold modded-json extract");
    assert!(!cold.cache_hit, "first run must be a cold miss");
    let registry = &cold.registry;

    // Synced ids still recorded for every entry, vanilla included.
    assert_eq!(
        registry.synced_registries.get("minecraft:damage_type").map(Vec::as_slice),
        Some(
            [
                "custommod:plasma".to_owned(),
                "minecraft:generic".to_owned()
            ]
            .as_slice()
        )
    );
    assert_eq!(
        registry
            .synced_registries
            .get("minecraft:painting_variant")
            .map(Vec::as_slice),
        Some(["custommod:banner".to_owned()].as_slice())
    );

    // Exact raw JSON bytes for the non-vanilla self-contained entries.
    let damage = registry
        .modded_registry_json
        .get("minecraft:damage_type")
        .expect("modded damage_type json stored");
    assert_eq!(damage.get("custommod:plasma").map(Vec::as_slice), Some(plasma_json));
    assert!(
        !damage.contains_key("minecraft:generic"),
        "vanilla minecraft:* entries must never be stored"
    );
    let painting = registry
        .modded_registry_json
        .get("minecraft:painting_variant")
        .expect("modded painting_variant json stored");
    assert_eq!(
        painting.get("custommod:banner").map(Vec::as_slice),
        Some(banner_json)
    );
    let jukebox = registry
        .modded_registry_json
        .get("minecraft:jukebox_song")
        .expect("modded jukebox_song json stored");
    assert_eq!(
        jukebox.get("custommod:anthem").map(Vec::as_slice),
        Some(anthem_json)
    );
    // All eleven synced registries (incl. the R9 additions) store the
    // exact non-vanilla JSON bytes; vanilla entries are never stored.
    let stored = |registry_id: &str, entry_id: &str| {
        registry
            .modded_registry_json
            .get(registry_id)
            .and_then(|entries| entries.get(entry_id))
            .map(Vec::as_slice)
    };
    assert_eq!(
        stored("minecraft:banner_pattern", "custommod:pennant"),
        Some(pennant_json)
    );
    assert_eq!(
        stored("minecraft:chat_type", "custommod:whisper"),
        Some(whisper_json)
    );
    assert_eq!(
        stored("minecraft:dimension_type", "custommod:void_realm"),
        Some(dimension_json)
    );
    assert_eq!(
        stored("minecraft:worldgen/biome", "custommod:spatial_biome"),
        Some(biome_json),
        "worldgen/biome JSON must be stored (R9)"
    );
    assert_eq!(
        stored("minecraft:enchantment", "custommod:soul_edge"),
        Some(soul_edge_json),
        "enchantment JSON must be stored (R9)"
    );
    assert_eq!(
        stored("minecraft:wolf_variant", "custommod:ember"),
        Some(wolf_json)
    );
    assert_eq!(
        stored("minecraft:trim_material", "custommod:ruby"),
        Some(trim_material_json)
    );
    assert_eq!(
        stored("minecraft:trim_pattern", "custommod:spiral"),
        Some(trim_pattern_json)
    );
    assert_eq!(
        registry
            .synced_registries
            .get("minecraft:worldgen/biome")
            .map(Vec::as_slice),
        Some(
            [
                "custommod:spatial_biome".to_owned(),
                "minecraft:plains".to_owned()
            ]
            .as_slice()
        )
    );
    assert_eq!(
        registry
            .synced_registries
            .get("minecraft:enchantment")
            .map(Vec::as_slice),
        Some(
            [
                "custommod:soul_edge".to_owned(),
                "minecraft:sharpness".to_owned()
            ]
            .as_slice()
        )
    );
    for (registry_id, vanilla_id) in [
        ("minecraft:worldgen/biome", "minecraft:plains"),
        ("minecraft:enchantment", "minecraft:sharpness"),
        ("minecraft:wolf_variant", "minecraft:rusty"),
        ("minecraft:trim_material", "minecraft:quartz"),
        ("minecraft:trim_pattern", "minecraft:sentry"),
    ] {
        assert!(
            stored(registry_id, vanilla_id).is_none()
                && !registry
                    .modded_registry_json
                    .get(registry_id)
                    .is_some_and(|entries| entries.contains_key(vanilla_id)),
            "vanilla entry {vanilla_id} must never be stored in {registry_id}"
        );
    }
    for entries in registry.modded_registry_json.values() {
        for entry_id in entries.keys() {
            assert!(
                !entry_id.starts_with("minecraft:"),
                "vanilla entry stored in modded map: {entry_id}"
            );
        }
    }

    // v5 cache file: version byte is 5 and the JSON survives the round-trip.
    let fp = compute_pack_content_fingerprint(&root).expect("fingerprint");
    let cache_file = cache_dir.join(format!("content-reg-{}.mchreg", hex16_str(&fp)));
    let cache_bytes = std::fs::read(&cache_file).expect("read v5 cache file");
    assert_eq!(cache_bytes[8], 5, "cache version byte must be 5");

    let warm = load_or_extract_pack_content_registry(&root, &cache_dir)
        .expect("warm modded-json load");
    assert!(warm.cache_hit, "second run must hit the v5 cache");
    assert_eq!(warm.registry.modded_registry_json, cold.registry.modded_registry_json);
    assert_registry_fields_equal(&cold.registry, &warm.registry);

    cleanup(&cache_dir);
    cleanup(&root);
}
