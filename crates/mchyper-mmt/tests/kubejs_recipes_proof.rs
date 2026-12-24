//! Synthetic and real-pack proof for the Pure-Rust KubeJS Server-Script
//! Recipe Patcher over `PackContentRegistry` and `RecipeIndex`.

use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mchyper_mmt::content_registry::{
    extract_pack_content_registry, PackContentRegistry, RecipeEntry, RecipeIndex,
};
use mchyper_mmt::kubejs_recipes::{
    apply_kubejs_scripts, parse_kubejs_script, KubeJsApplyReport, KubeJsOp,
};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mchyper-kubejs-recipes-{tag}-{}",
        std::process::id()
    ));
    cleanup(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn cleanup(path: &Path) {
    if path.exists()
        && let Err(err) = fs::remove_dir_all(path)
    {
        eprintln!("cleanup {}: {err}", path.display());
    }
}

fn recipe(id: &str, recipe_type: &str, result_item: &str, result_count: u32, ingredients: &[&str]) -> RecipeEntry {
    RecipeEntry {
        id: id.to_string(),
        recipe_type: recipe_type.to_string(),
        result_item: result_item.to_string(),
        result_count,
        ingredient_keys: ingredients.iter().map(|s| (*s).to_string()).collect(),
    }
}

#[test]
fn synthetic_progression_script_patches_registry_and_rebuilds_index() {
    let root = temp_dir("progression");
    let scripts_dir = root.join("kubejs").join("server_scripts");
    fs::create_dir_all(&scripts_dir).expect("create server_scripts dir");

    let script = r#"
        // Replace old gear progression and add new crafting/smelting recipes.
        /* Block comment mentioning 'minecraft:stone' and https://example.com/a//b */
        ServerEvents.recipes(event => {
            event.remove({ output: Item.of('custom:old_gear', 2) })
            event.remove({ id: 'legacy:bronze_dust' })

            event.shaped('4x custom:gear', [
                ' A ',
                'ABA',
                ' A '
            ], {
                A: 'minecraft:iron_ingot',
                B: '#c:ingots/copper'
            }).id('custom:gear_override')

            event.shapeless(Item.of('custom:alloy_dust', 2), [
                'minecraft:redstone',
                '#c:dusts/iron'
            ])

            event.smelting('custom:refined_ingot', 'custom:raw_ore', 0.7, 200)

            // Unknown custom helper should be counted, never panicked on.
            applyCustomPackCompatHelper(event, 'https://example.com/compat')
        })
    "#;
    fs::write(scripts_dir.join("progression.js"), script).expect("write progression.js");

    let mut registry = PackContentRegistry {
        recipes: vec![
            recipe(
                "custom:old_gear_recipe",
                "minecraft:crafting_shaped",
                "custom:old_gear",
                1,
                &["minecraft:iron_ingot"],
            ),
            recipe(
                "legacy:bronze_dust",
                "minecraft:crafting_shapeless",
                "legacy:bronze_dust",
                1,
                &["minecraft:copper_ingot"],
            ),
            recipe(
                "vanilla:torch",
                "minecraft:crafting_shaped",
                "minecraft:torch",
                4,
                &["minecraft:coal", "minecraft:stick"],
            ),
            recipe(
                "vanilla:glass",
                "minecraft:smelting",
                "minecraft:glass",
                1,
                &["minecraft:sand"],
            ),
        ],
        ..Default::default()
    };

    let report = apply_kubejs_scripts(&root, &mut registry).expect("apply kubejs scripts");
    assert_eq!(report.scripts_scanned, 1);
    assert_eq!(report.ops_parsed, 5);
    assert_eq!(report.recipes_removed, 2);
    assert_eq!(report.recipes_added, 3);
    assert_eq!(report.unparsed_calls, 1);

    // 4 initial - 2 removed + 3 added = 5 recipes.
    assert_eq!(registry.recipes.len(), 5);
    assert!(!registry.recipes.iter().any(|r| r.result_item == "custom:old_gear"));
    assert!(!registry.recipes.iter().any(|r| r.id == "legacy:bronze_dust"));
    assert!(registry.recipes.iter().any(|r| r.id == "vanilla:torch"));
    assert!(registry.recipes.iter().any(|r| r.id == "vanilla:glass"));

    let gear = registry
        .recipes
        .iter()
        .find(|r| r.result_item == "custom:gear")
        .expect("newly added custom:gear");
    assert_eq!(gear.id, "kubejs:progression_0");
    assert_eq!(gear.recipe_type, "minecraft:crafting_shaped");
    assert_eq!(gear.result_count, 4);
    assert_eq!(
        gear.ingredient_keys,
        ["minecraft:iron_ingot", "#c:ingots/copper"]
    );

    let dust = registry
        .recipes
        .iter()
        .find(|r| r.result_item == "custom:alloy_dust")
        .expect("newly added custom:alloy_dust");
    assert_eq!(dust.id, "kubejs:progression_1");
    assert_eq!(dust.recipe_type, "minecraft:crafting_shapeless");
    assert_eq!(dust.result_count, 2);
    assert_eq!(dust.ingredient_keys, ["minecraft:redstone", "#c:dusts/iron"]);

    let ingot = registry
        .recipes
        .iter()
        .find(|r| r.result_item == "custom:refined_ingot")
        .expect("newly added custom:refined_ingot");
    assert_eq!(ingot.id, "kubejs:progression_2");
    assert_eq!(ingot.recipe_type, "minecraft:smelting");
    assert_eq!(ingot.result_count, 1);
    assert_eq!(ingot.ingredient_keys, ["custom:raw_ore"]);

    // Rebuild RecipeIndex and verify removed recipes are gone and added recipes resolve in < 1 ms.
    let index = RecipeIndex::from_registry(&registry);
    assert!(index.lookup_by_result("custom:old_gear").is_empty());
    assert!(index.lookup_by_result("legacy:bronze_dust").is_empty());

    let started = Instant::now();
    let mut hits_total = 0usize;
    for _ in 0..1_000 {
        let gear_hits = black_box(index.lookup_by_result("custom:gear"));
        let dust_hits = black_box(index.lookup_by_result("custom:alloy_dust"));
        let ingot_hits = black_box(index.lookup_by_result("custom:refined_ingot"));
        hits_total += gear_hits.len() + dust_hits.len() + ingot_hits.len();
    }
    let per_lookup = started.elapsed() / 1_000;
    assert_eq!(hits_total, 3_000);
    assert!(
        per_lookup < Duration::from_millis(1),
        "lookup latency exceeded 1ms: {per_lookup:?}"
    );

    let gear_idx = index.lookup_by_result("custom:gear")[0];
    assert_eq!(registry.recipes[gear_idx].result_count, 4);
    assert!(!index.lookup_by_ingredient("#c:ingots/copper").is_empty());

    cleanup(&root);
}

#[test]
fn deterministic_nested_scripts_type_mod_and_missing_dir() {
    let missing = temp_dir("missing");
    let mut empty_reg = PackContentRegistry::default();
    let missing_report =
        apply_kubejs_scripts(&missing, &mut empty_reg).expect("missing scripts dir ok");
    assert_eq!(
        missing_report,
        KubeJsApplyReport {
            scripts_scanned: 0,
            ops_parsed: 0,
            recipes_removed: 0,
            recipes_added: 0,
            unparsed_calls: 0,
            elapsed_ms: missing_report.elapsed_ms,
        }
    );
    cleanup(&missing);

    let root = temp_dir("nested");
    let sub_a = root.join("kubejs").join("server_scripts").join("a_early");
    let sub_b = root.join("kubejs").join("server_scripts").join("b_late");
    fs::create_dir_all(&sub_a).expect("create sub_a");
    fs::create_dir_all(&sub_b).expect("create sub_b");

    fs::write(
        sub_a.join("cleanup.js"),
        r#"
            ServerEvents.recipes(e => {
                e.remove({ type: 'oldpack:crushing' })
                e.remove({ mod: 'deprecated' })
            })
        "#,
    )
    .expect("write cleanup.js");
    fs::write(
        sub_b.join("cooking.js"),
        r#"
            ServerEvents.recipes(e => {
                e.blasting('2x custom:steel', 'minecraft:iron_ingot')
                e.smoking('custom:jerky', 'minecraft:beef')
            })
        "#,
    )
    .expect("write cooking.js");

    let mut reg = PackContentRegistry {
        recipes: vec![
            recipe("some:crush", "oldpack:crushing", "some:dust", 2, &["some:ore"]),
            recipe("deprecated:wand", "minecraft:crafting_shaped", "deprecated:wand", 1, &["minecraft:stick"]),
            recipe("keep:plank", "minecraft:crafting_shapeless", "minecraft:oak_planks", 4, &["minecraft:oak_log"]),
        ],
        ..Default::default()
    };

    let report = apply_kubejs_scripts(&root, &mut reg).expect("apply nested");
    assert_eq!(report.scripts_scanned, 2);
    assert_eq!(report.ops_parsed, 4);
    assert_eq!(report.recipes_removed, 2);
    assert_eq!(report.recipes_added, 2);
    assert_eq!(report.unparsed_calls, 0);
    assert_eq!(reg.recipes.len(), 3);
    assert!(reg.recipes.iter().any(|r| r.id == "keep:plank"));
    assert!(reg
        .recipes
        .iter()
        .any(|r| r.id == "kubejs:cooking_0" && r.recipe_type == "minecraft:blasting" && r.result_count == 2));
    assert!(reg
        .recipes
        .iter()
        .any(|r| r.id == "kubejs:cooking_1" && r.recipe_type == "minecraft:smoking" && r.result_count == 1));

    let (parsed, unparsed) = parse_kubejs_script("event.remove({ output: 'ns:x' })");
    assert_eq!(unparsed, 0);
    assert_eq!(parsed, vec![KubeJsOp::RemoveByOutput("ns:x".to_string())]);

    cleanup(&root);
}

#[test]
fn real_atm10_kubejs_scripts_proof() {
    let pack = PathBuf::from(concat!(env!("HOME"), "/.mmt/packs/atm10-8.7/server"));
    let scripts_dir = pack.join("kubejs").join("server_scripts");
    if !scripts_dir.is_dir() || !pack.join("mods").is_dir() {
        println!(
            "atm10_kubejs_apply: skipped ({} absent on this machine)",
            scripts_dir.display()
        );
        return;
    }

    let mut registry = extract_pack_content_registry(&pack).expect("extract ATM10 registry");
    let report = apply_kubejs_scripts(&pack, &mut registry).expect("apply ATM10 kubejs scripts");
    println!(
        "atm10_kubejs_apply: scripts={} ops={} removed={} added={} unparsed={} elapsed_ms={}",
        report.scripts_scanned,
        report.ops_parsed,
        report.recipes_removed,
        report.recipes_added,
        report.unparsed_calls,
        report.elapsed_ms,
    );

    assert!(
        report.scripts_scanned >= 150,
        "scripts_scanned={}",
        report.scripts_scanned
    );
    assert!(report.ops_parsed >= 50, "ops_parsed={}", report.ops_parsed);
    assert!(
        report.recipes_removed + report.recipes_added >= 10,
        "removed={} added={}",
        report.recipes_removed,
        report.recipes_added
    );

    let index = RecipeIndex::from_registry(&registry);
    if let Some(added) = registry.recipes.iter().find(|r| r.id.starts_with("kubejs:")) {
        assert!(!index.lookup_by_result(&added.result_item).is_empty());
    }
}
