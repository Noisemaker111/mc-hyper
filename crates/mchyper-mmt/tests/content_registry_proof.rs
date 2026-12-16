//! Multi-era proof for the Universal Modded Content Registry
//! Extractor: synthetic modern+legacy jars with an exact-count
//! oracle and a malformed-recipe negative control, plus real
//! ATM10 / RLCraft extraction on dev-box (skipped when absent).

use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mchyper_mmt::content_registry::{
    extract_pack_content_registry, PackContentRegistry, RecipeIndex,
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

// ------------------------------------------------------------ real packs

fn real_pack(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(format!("/srv/t3/.mmt/packs/{name}/server"));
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
