use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_mmt::access_widener::scan_pack_access_rules;
use mchyper_mmt::pack_config::inspect_pack_configs;
use mchyper_mmt::pack_import::inspect_existing_server;

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "mchyper-pack-config-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn write_file(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write test file");
}

fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .expect("read dir for snapshot")
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path.strip_prefix(base).expect("relative path").to_path_buf();
                let bytes = fs::read(&path).expect("read file for snapshot");
                out.insert(rel, bytes);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn synthetic_pack_configs_kubejs_and_datapacks_exact_and_read_only() {
    let root = unique_temp_dir("synthetic");

    let toml_bytes = b"[general]\nenabled = true\nmax_ticks = 20\n\n[network]\npacket_cap = 64\n";
    let json_bytes = br#"{"difficulty": "hard", "spawn_radius": 16, "allow_flight": false}"#;
    let cfg_bytes = b"# Legacy config\ngeneral {\n    B:enableFeature=true\n    I:rate=40\n}\n";
    let snbt_bytes = b"{\n\tversion: 1,\n\tauto_save: true,\n\tgrid_size: 32\n}\n";
    let default_toml_bytes = b"[server_defaults]\nchunk_limit = 8\n";

    write_file(&root.join("config/core.toml"), toml_bytes);
    write_file(&root.join("config/sub/rules.json"), json_bytes);
    write_file(&root.join("config/legacy.cfg"), cfg_bytes);
    write_file(&root.join("config/quests/chapter.snbt"), snbt_bytes);
    write_file(&root.join("config/readme.txt"), b"ignored non-config file");
    write_file(&root.join("defaultconfigs/defaults.toml"), default_toml_bytes);

    let recipes_js = br#"
ServerEvents.recipes(event => {
  event.remove({ output: 'example:old_gear' });
  event.shaped('example:new_gear', [' A ', 'A A', ' A '], { A: 'example:ingot' });
});

ServerEvents.tags('item', event => {
  event.add('c:gears', 'example:new_gear');
});
"#;
    let startup_js = br#"
StartupEvents.registry('item', event => {
  event.create('example:custom_dust');
});
"#;
    write_file(&root.join("kubejs/server_scripts/recipes.js"), recipes_js);
    write_file(&root.join("kubejs/startup_scripts/items.js"), startup_js);
    write_file(
        &root.join("kubejs/client_scripts/ui.ts"),
        b"ClientEvents.lang('en_us', event => {});\n",
    );

    write_file(
        &root.join("datapacks/custom_pack/pack.mcmeta"),
        br#"{"pack":{"pack_format":48,"description":"synthetic"}}"#,
    );
    // Directory without pack.mcmeta must not be counted as a datapack.
    fs::create_dir_all(root.join("datapacks/incomplete_folder"))
        .expect("create incomplete datapack dir");

    let before = snapshot_tree(&root);
    let inv = inspect_pack_configs(&root).expect("inspect synthetic pack");
    let inv_repeat = inspect_pack_configs(&root).expect("repeat inspection is deterministic");
    let after = snapshot_tree(&root);

    assert_eq!(before, after, "inspection must be 100% read-only");
    assert_eq!(inv.config_files, 5);
    assert_eq!(inv.toml_files, 2);
    assert_eq!(inv.json_files, 1);
    assert_eq!(inv.cfg_files, 1);
    assert_eq!(inv.properties_files, 0);
    assert_eq!(inv.snbt_files, 1);
    assert_eq!(inv.defaultconfig_files, 1);
    assert_eq!(
        inv.total_config_bytes,
        (toml_bytes.len()
            + json_bytes.len()
            + cfg_bytes.len()
            + snbt_bytes.len()
            + default_toml_bytes.len()) as u64
    );
    // 2 TOML tables (general, network) + 3 JSON keys + 1 CFG section (general) + 3 SNBT keys + 1 default TOML table = 10
    assert_eq!(inv.estimated_top_level_keys, 10);

    assert_eq!(inv.kubejs_server_scripts, 1);
    assert_eq!(inv.kubejs_startup_scripts, 1);
    assert_eq!(inv.kubejs_client_scripts, 1);
    assert_eq!(inv.total_kubejs_scripts(), 3);
    assert_eq!(inv.kubejs_recipe_hooks, 3); // ServerEvents.recipes + event.remove + event.shaped
    assert_eq!(inv.kubejs_tag_hooks, 1); // ServerEvents.tags
    assert_eq!(inv.kubejs_loot_hooks, 0);
    assert_eq!(inv.kubejs_startup_hooks, 1); // StartupEvents.registry
    assert_eq!(inv.datapacks, 1);

    // Deterministic counts across runs.
    assert_eq!(inv.config_files, inv_repeat.config_files);
    assert_eq!(inv.total_config_bytes, inv_repeat.total_config_bytes);
    assert_eq!(inv.kubejs_recipe_hooks, inv_repeat.kubejs_recipe_hooks);
    assert_eq!(inv.datapacks, inv_repeat.datapacks);

    // Unified doctor building blocks compose cleanly on the synthetic pack.
    let profile = inspect_existing_server(&root).expect("server profile");
    let access_plan = scan_pack_access_rules(&root).expect("access plan");
    assert!(profile.has_config);
    assert!(profile.has_kubejs);
    assert!(profile.has_datapacks);
    assert_eq!(access_plan.jars_scanned, 0);
    assert_eq!(access_plan.merged_rules.len(), 0);

    fs::remove_dir_all(&root).expect("clean up synthetic temp dir");
}

#[test]
fn empty_missing_commented_scripts_and_world_datapacks_handled_cleanly() {
    let missing = Path::new("/definitely/not/present/mchyper-pack-config-missing");
    let err = inspect_pack_configs(missing).expect_err("missing dir must return NotFound");
    assert_eq!(err.kind(), io::ErrorKind::NotFound);

    let empty = unique_temp_dir("empty");
    let empty_inv = inspect_pack_configs(&empty).expect("empty pack succeeds with zero counts");
    assert_eq!(empty_inv.config_files, 0);
    assert_eq!(empty_inv.kubejs_server_scripts, 0);
    assert_eq!(empty_inv.datapacks, 0);
    assert_eq!(empty_inv.total_config_bytes, 0);
    fs::remove_dir_all(&empty).expect("clean up empty dir");

    let root = unique_temp_dir("edge-cases");
    write_file(
        &root.join("config/extra.json5"),
        b"{\n  // json5 comment\n  rate: 12,\n  /* block */\n  enabled: true,\n}\n",
    );
    write_file(
        &root.join("config/tuning.properties"),
        b"# comment\n! alt comment\nmax-ticks=40\nbatch-size:16\n",
    );
    write_file(
        &root.join("kubejs/server_scripts/nested/loot_and_comments.js"),
        br#"
// ServerEvents.recipes(event => { event.remove({}); });
/*
  ServerEvents.tags('item', event => {});
  event.shaped('x', ['A'], { A: 'y' });
*/
console.log("ServerEvents.lootTables event.custom");
myevent.shaped('ignored', ['A'], { A: 'b' });
ServerEvents.recipes(event => {
  event.removeAll({ mod: 'unused' }); // must not match event.remove
  event.shapeless('example:a', ['example:b']);
  event.custom({ type: 'example:crush' });
});
ServerEvents.lootTables(event => {
  event.addBlockLootModifier('example:ore');
});
"#,
    );
    write_file(
        &root.join("server.properties"),
        b"level-name=custom_world\n",
    );
    write_file(&root.join("datapacks/root_pack.zip"), b"PK\x05\x06");
    write_file(&root.join("world/datapacks/world_pack.zip"), b"PK\x05\x06");
    write_file(
        &root.join("custom_world/datapacks/unpacked/pack.mcmeta"),
        b"{}",
    );

    let inv = inspect_pack_configs(&root).expect("inspect edge cases");
    assert_eq!(inv.config_files, 2);
    assert_eq!(inv.json_files, 1);
    assert_eq!(inv.properties_files, 1);
    assert_eq!(inv.estimated_top_level_keys, 4); // 2 json5 + 2 properties
    assert_eq!(inv.kubejs_server_scripts, 1);
    assert_eq!(inv.kubejs_recipe_hooks, 3); // ServerEvents.recipes + event.shapeless + event.custom
    assert_eq!(inv.kubejs_tag_hooks, 0);
    assert_eq!(inv.kubejs_loot_hooks, 1); // ServerEvents.lootTables
    assert_eq!(inv.datapacks, 3); // root_pack.zip + world_pack.zip + custom_world/datapacks/unpacked

    fs::remove_dir_all(&root).expect("clean up edge-case dir");
}

#[test]
fn real_dev_box_atm10_and_rlcraft_pack_config_proof() {
    let targets = [
        ("atm10-8.7", Path::new(concat!(env!("HOME"), "/.mmt/packs/atm10-8.7/server"))),
        ("rlcraft-2.9.3", Path::new(concat!(env!("HOME"), "/.mmt/packs/rlcraft-2.9.3/server"))),
    ];

    for (name, path) in targets {
        if !path.is_dir() {
            eprintln!("skipping {name} pack_config proof: {} absent", path.display());
            continue;
        }
        let inv = inspect_pack_configs(path).expect("inspect real pack configs");
        println!(
            "pack_configs: pack={} configs={} kubejs_server={} recipe_hooks={} datapacks={} elapsed_ms={}",
            name,
            inv.config_files,
            inv.kubejs_server_scripts,
            inv.kubejs_recipe_hooks,
            inv.datapacks,
            inv.elapsed_ms,
        );
        assert!(
            inv.config_files > 0,
            "expected config_files > 0 in present pack {name} ({}), got 0",
            path.display()
        );
    }
}
