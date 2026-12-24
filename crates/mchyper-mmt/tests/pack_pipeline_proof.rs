//! Unified read-only modpack runtime plan proofs:
//! 1. Synthetic multi-jar pack (valid bytecode + Forge AT + assets/recipes +
//!    config + KubeJS recipe script) verifying cold miss -> warm cache hit,
//!    exact invariant counts, zero mutation of `pack_dir`, and `InvalidInput`
//!    refusal when `cache_dir` lies inside or equals `pack_dir`.
//! 2. Real RLCraft 2.9.3 cold + warm proof when
//!    `$HOME/.mmt/packs/rlcraft-2.9.3/server` is present (skipped gracefully
//!    on Windows or hosts without the fixture pack).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_mmt::pack_pipeline::{PackPipelineRequest, prepare_pack_runtime_plan};

// ------------------------------------------------------------ zip + class builders

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

fn crc32(data: &[u8]) -> u32 {
    let table = crc_table();
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn build_stored_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let crc = crc32(data);
        let offset = out.len() as u32;
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

struct CpBuilder {
    entries: Vec<Vec<u8>>,
}

impl CpBuilder {
    fn new() -> Self {
        Self {
            entries: vec![Vec::new()],
        }
    }

    fn add(&mut self, entry: Vec<u8>) -> u16 {
        if let Some(pos) = self.entries.iter().position(|e| *e == entry) {
            return pos as u16;
        }
        self.entries.push(entry);
        (self.entries.len() - 1) as u16
    }

    fn utf8(&mut self, text: &str) -> u16 {
        let mut entry = vec![1u8];
        entry.extend_from_slice(&(text.len() as u16).to_be_bytes());
        entry.extend_from_slice(text.as_bytes());
        self.add(entry)
    }

    fn class(&mut self, name: &str) -> u16 {
        let name_idx = self.utf8(name);
        let mut entry = vec![7u8];
        entry.extend_from_slice(&name_idx.to_be_bytes());
        self.add(entry)
    }

    fn name_and_type(&mut self, name: &str, desc: &str) -> u16 {
        let n = self.utf8(name);
        let d = self.utf8(desc);
        let mut entry = vec![12u8];
        entry.extend_from_slice(&n.to_be_bytes());
        entry.extend_from_slice(&d.to_be_bytes());
        self.add(entry)
    }

    fn methodref(&mut self, class_name: &str, name: &str, desc: &str) -> u16 {
        let c = self.class(class_name);
        let nt = self.name_and_type(name, desc);
        let mut entry = vec![10u8];
        entry.extend_from_slice(&c.to_be_bytes());
        entry.extend_from_slice(&nt.to_be_bytes());
        self.add(entry)
    }
}

fn code_attribute(code: &[u8], max_locals: u16) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&4u16.to_be_bytes());
    body.extend_from_slice(&max_locals.to_be_bytes());
    body.extend_from_slice(&(code.len() as u32).to_be_bytes());
    body.extend_from_slice(code);
    body.extend_from_slice(&0u16.to_be_bytes());
    body.extend_from_slice(&0u16.to_be_bytes());
    body
}

fn build_loop_poll_class(class_name: &str, method_name: &str, extra_nops: usize) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let code_idx = cp.utf8("Code");
    let poll_ref = cp.methodref(class_name, "poll", "(I)I");
    let poll_name = cp.utf8("poll");
    let poll_desc = cp.utf8("(I)I");
    let scan_name = cp.utf8(method_name);
    let scan_desc = cp.utf8("(I)I");

    let poll_code: [u8; 2] = [0x1a, 0xac];
    let poll_body = code_attribute(&poll_code, 1);

    let jump_out = (14 + extra_nops) as i16;
    let jump_back = -((13 + extra_nops) as i16);
    let mut scan_code = vec![
        0x1a,
        0x9d,
        0x00,
        0x05,
        0x03,
        0xac,
        0x03,
        0x3c,
        0x1b,
        0x1a,
        0xa2,
        jump_out.to_be_bytes()[0],
        jump_out.to_be_bytes()[1],
        0x1b,
        0xb8,
        poll_ref.to_be_bytes()[0],
        poll_ref.to_be_bytes()[1],
        0x57,
    ];
    scan_code.resize(scan_code.len() + extra_nops, 0x00);
    scan_code.extend_from_slice(&[
        0x84,
        0x01,
        0x01,
        0xa7,
        jump_back.to_be_bytes()[0],
        jump_back.to_be_bytes()[1],
        0x1a,
        0xac,
    ]);
    let scan_body = code_attribute(&scan_code, 2);

    let mut out = Vec::new();
    out.extend_from_slice(&0xcafe_babe_u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&52u16.to_be_bytes());
    out.extend_from_slice(&(cp.entries.len() as u16).to_be_bytes());
    for entry in cp.entries.iter().skip(1) {
        out.extend_from_slice(entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes());
    out.extend_from_slice(&this_idx.to_be_bytes());
    out.extend_from_slice(&super_idx.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes());
    for (n_idx, d_idx, body) in [
        (poll_name, poll_desc, &poll_body),
        (scan_name, scan_desc, &scan_body),
    ] {
        out.extend_from_slice(&0x0009u16.to_be_bytes());
        out.extend_from_slice(&n_idx.to_be_bytes());
        out.extend_from_slice(&d_idx.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&code_idx.to_be_bytes());
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    out
}

// ------------------------------------------------------------ tree helpers

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "mchyper-pack-pipeline-{tag}-{}-{nanos}",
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

// ------------------------------------------------------------ proofs

#[test]
fn synthetic_pack_pipeline_cold_then_warm_and_read_only_safety() {
    let root = unique_temp_dir("synthetic");
    let pack_dir = root.join("pack");
    let cache_dir = root.join("cache");
    let mods_dir = pack_dir.join("mods");
    let config_dir = pack_dir.join("config");
    let scripts_dir = pack_dir.join("kubejs").join("server_scripts");
    fs::create_dir_all(&mods_dir).expect("create mods dir");
    fs::create_dir_all(&config_dir).expect("create config dir");
    fs::create_dir_all(&scripts_dir).expect("create kubejs scripts dir");

    let alpha_class = build_loop_poll_class("org/example/AlphaLoop", "scanSlot", 0);
    let beta_class = build_loop_poll_class("org/example/BetaScanner", "scanSlot", 1);

    let alpha_jar = build_stored_jar(&[
        (
            "META-INF/mods.toml",
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"alpha_mod\"\nversion=\"1.0.0\"\n",
        ),
        (
            "META-INF/accesstransformer.cfg",
            b"public org.example.TargetBox\npublic-f org.example.TargetBox f_energy\n",
        ),
        ("org/example/AlphaLoop.class", &alpha_class),
        ("assets/sample/blockstates/alpha_block.json", b"{}"),
        ("assets/sample/models/item/alpha_block.json", b"{}"),
        (
            "data/sample/recipe/old_widget.json",
            br#"{"type":"sample:crafting_shaped","pattern":["A"],"key":{"A":{"item":"sample:base_ingot"}},"result":{"id":"sample:old_widget","count":1}}"#,
        ),
    ]);
    fs::write(mods_dir.join("alpha_mod.jar"), alpha_jar).expect("write alpha_mod.jar");

    let beta_jar = build_stored_jar(&[
        (
            "META-INF/mods.toml",
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"beta_mod\"\nversion=\"1.0.0\"\n",
        ),
        ("org/example/BetaScanner.class", &beta_class),
        ("assets/sample/blockstates/beta_block.json", b"{}"),
        ("assets/sample/models/item/beta_item.json", b"{}"),
        (
            "data/sample/recipe/kept_widget.json",
            br#"{"type":"sample:crafting_shaped","pattern":["A"],"key":{"A":{"item":"sample:base_ingot"}},"result":{"id":"sample:kept_widget","count":2}}"#,
        ),
    ]);
    fs::write(mods_dir.join("beta_mod.jar"), beta_jar).expect("write beta_mod.jar");

    fs::write(
        config_dir.join("sample-common.toml"),
        b"[general]\nenabled = true\nmax_ticks = 20\n",
    )
    .expect("write config");

    fs::write(
        scripts_dir.join("pack_tweaks.js"),
        r#"
ServerEvents.recipes(event => {
    event.remove({ id: 'sample:old_widget' })
    event.shaped('2x sample:new_widget', [
        'AA'
    ], {
        A: 'sample:base_ingot'
    }).id('sample:new_widget_recipe')
})
"#,
    )
    .expect("write kubejs script");

    let before_snapshot = snapshot_tree(&pack_dir);

    let req = PackPipelineRequest {
        pack_dir: pack_dir.clone(),
        cache_dir: cache_dir.clone(),
        auto_map_max_jars: 16,
        apply_kubejs: true,
    };

    // Cold run: both disk caches must miss and populate `cache_dir`.
    let cold = prepare_pack_runtime_plan(&req).expect("cold pipeline run");
    let cold_summary = cold.format_summary();
    println!("COLD {cold_summary}");

    assert_eq!(cold.profile.mods.len(), 2);
    assert_eq!(cold.coexistence.active_families.len(), 12);
    assert!(cold.access_plan.at_files_found >= 1);
    assert_eq!(cold.access_plan.merged_rules.len(), 2);
    assert_eq!(cold.config_inventory.config_files, 1);
    assert_eq!(cold.config_inventory.kubejs_server_scripts, 1);
    assert_eq!(cold.content_registry.blocks.len(), 2);
    assert!(cold.content_registry.recipes.len() >= 2);
    assert!(cold.kubejs_removed_recipes >= 1);
    assert!(cold.kubejs_added_recipes >= 1);
    assert!(!cold.auto_map_corpus.is_empty());
    assert!(!cold.content_cache_hit, "cold run must miss MCHREG01 cache");
    assert!(!cold.auto_map_cache_hit, "cold run must miss auto_map cache");
    assert!(
        cold.content_registry
            .recipes
            .iter()
            .all(|r| r.id != "sample:old_widget"),
        "KubeJS removal should take effect in PackRuntimePlan"
    );
    assert!(
        cold.content_registry
            .recipes
            .iter()
            .any(|r| r.result_item == "sample:new_widget" && r.result_count == 2),
        "KubeJS addition should appear in PackRuntimePlan"
    );
    assert!(cold_summary.starts_with("pack_plan: mods=2 active=12/12 "));

    // Warm run: same cache_dir must hit both caches with identical counts.
    let warm = prepare_pack_runtime_plan(&req).expect("warm pipeline run");
    let warm_summary = warm.format_summary();
    println!("WARM {warm_summary}");

    assert!(warm.content_cache_hit, "warm run must hit MCHREG01 cache");
    assert!(warm.auto_map_cache_hit, "warm run must hit auto_map cache");
    assert_eq!(warm.profile.mods.len(), cold.profile.mods.len());
    assert_eq!(
        warm.coexistence.active_families,
        cold.coexistence.active_families
    );
    assert_eq!(
        warm.coexistence.suppressed_mixin_entries,
        cold.coexistence.suppressed_mixin_entries
    );
    assert_eq!(
        warm.access_plan.merged_rules.len(),
        cold.access_plan.merged_rules.len()
    );
    assert_eq!(warm.config_inventory.config_files, cold.config_inventory.config_files);
    assert_eq!(warm.content_registry.blocks, cold.content_registry.blocks);
    assert_eq!(warm.content_registry.items, cold.content_registry.items);
    assert_eq!(warm.content_registry.recipes, cold.content_registry.recipes);
    assert_eq!(warm.kubejs_removed_recipes, cold.kubejs_removed_recipes);
    assert_eq!(warm.kubejs_added_recipes, cold.kubejs_added_recipes);
    assert_eq!(warm.auto_map_corpus.len(), cold.auto_map_corpus.len());

    // Negative controls: cache_dir inside or equal to pack_dir fails closed.
    let inside_req = PackPipelineRequest {
        pack_dir: pack_dir.clone(),
        cache_dir: pack_dir.join("illegal-cache"),
        auto_map_max_jars: 16,
        apply_kubejs: true,
    };
    let inside_err = prepare_pack_runtime_plan(&inside_req).expect_err("cache inside pack_dir");
    assert_eq!(inside_err.kind(), io::ErrorKind::InvalidInput);

    let equal_req = PackPipelineRequest {
        pack_dir: pack_dir.clone(),
        cache_dir: pack_dir.clone(),
        auto_map_max_jars: 16,
        apply_kubejs: true,
    };
    let equal_err = prepare_pack_runtime_plan(&equal_req).expect_err("cache == pack_dir");
    assert_eq!(equal_err.kind(), io::ErrorKind::InvalidInput);

    let after_snapshot = snapshot_tree(&pack_dir);
    assert_eq!(
        after_snapshot, before_snapshot,
        "pack_dir must remain byte-for-byte untouched across cold, warm, and refused runs"
    );

    cleanup(&root);
}

#[test]
fn real_rlcraft_full_pack_pipeline_cold_and_warm_proof() {
    let pack_dir = PathBuf::from(concat!(env!("HOME"), "/.mmt/packs/rlcraft-2.9.3/server"));
    if !pack_dir.is_dir() {
        eprintln!(
            "skipping real_rlcraft_full_pack_pipeline_cold_and_warm_proof: {} not present",
            pack_dir.display()
        );
        return;
    }

    let cache_dir = PathBuf::from("/tmp/mchyper-p28-pipeline-rlcraft");
    cleanup(&cache_dir);

    let req = PackPipelineRequest {
        pack_dir,
        cache_dir: cache_dir.clone(),
        auto_map_max_jars: 32,
        apply_kubejs: true,
    };

    let cold = prepare_pack_runtime_plan(&req).expect("RLCraft cold pack pipeline");
    assert_eq!(cold.coexistence.active_families.len(), 12);
    assert!(!cold.content_cache_hit);
    assert!(!cold.auto_map_cache_hit);
    println!("RLCRAFT_COLD {}", cold.format_summary());

    let warm = prepare_pack_runtime_plan(&req).expect("RLCraft warm pack pipeline");
    assert_eq!(warm.coexistence.active_families.len(), 12);
    assert!(warm.content_cache_hit);
    assert!(warm.auto_map_cache_hit);
    assert_eq!(warm.profile.mods.len(), cold.profile.mods.len());
    assert_eq!(
        warm.content_registry.recipes.len(),
        cold.content_registry.recipes.len()
    );
    assert_eq!(warm.auto_map_corpus.len(), cold.auto_map_corpus.len());
    println!("RLCRAFT_WARM {}", warm.format_summary());

    cleanup(&cache_dir);
}
