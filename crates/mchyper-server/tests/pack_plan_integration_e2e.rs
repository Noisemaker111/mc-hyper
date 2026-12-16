//! Phase 29 Wave 29B E2E proofs:
//! 1. `DropInServer` warm reboot hits both fingerprinted F1–F12 `auto_map`
//!    and `MCHREG01` content-registry disk caches plus `AOT` `.o` cache,
//!    applies KubeJS recipe tweaks, and leaves `pack_dir` completely untouched.
//! 2. `prepare_dropin_runtime_plan` executes the unified 7-stage pipeline
//!    (cold miss -> warm hit on both caches) and rejects `cache_dir` inside
//!    or equal to `pack_dir`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_mmt::map_jsonl::ServerMapCorpus;
use mchyper_server::pack_runner::{
    DropInOptions, prepare_dropin_runtime_plan, start_dropin_with_options,
};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("temp cleanup failed for {}: {err}", self.0.display());
        }
    }
}

fn temp_dir(tag: &str) -> TempDir {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = std::env::temp_dir().join(format!(
        "mchyper-pack-plan-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create temp dir");
    TempDir(path)
}

fn snapshot_dir_tree(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("read dir")
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            snapshot_dir_tree(base, &path, out);
        } else {
            let rel = path
                .strip_prefix(base)
                .expect("strip prefix")
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = std::fs::read(&path).expect("read file bytes");
            out.insert(rel, bytes);
        }
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn build_stored_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = u32::try_from(data.len()).expect("entry fits u32");
        let name_len = u16::try_from(name_bytes.len()).expect("name fits u16");
        let offset = u32::try_from(out.len()).expect("offset fits u32");

        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len()).expect("cd offset fits u32");
    let cd_size = u32::try_from(central.len()).expect("cd size fits u32");
    let count = u16::try_from(entries.len()).expect("entry count fits u16");
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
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

    fn push(&mut self, entry: Vec<u8>) -> u16 {
        if let Some(pos) = self.entries.iter().position(|e| *e == entry) {
            return u16::try_from(pos).expect("cp index fits u16");
        }
        let idx = u16::try_from(self.entries.len()).expect("cp index fits u16");
        self.entries.push(entry);
        idx
    }

    fn utf8(&mut self, text: &str) -> u16 {
        let bytes = text.as_bytes();
        let mut entry = Vec::with_capacity(3 + bytes.len());
        entry.push(1);
        entry.extend_from_slice(&u16::try_from(bytes.len()).expect("utf8 len").to_be_bytes());
        entry.extend_from_slice(bytes);
        self.push(entry)
    }

    fn class(&mut self, name: &str) -> u16 {
        let name_idx = self.utf8(name);
        let mut entry = Vec::with_capacity(3);
        entry.push(7);
        entry.extend_from_slice(&name_idx.to_be_bytes());
        self.push(entry)
    }

    fn name_and_type(&mut self, name: &str, descriptor: &str) -> u16 {
        let name_idx = self.utf8(name);
        let desc_idx = self.utf8(descriptor);
        let mut entry = Vec::with_capacity(5);
        entry.push(12);
        entry.extend_from_slice(&name_idx.to_be_bytes());
        entry.extend_from_slice(&desc_idx.to_be_bytes());
        self.push(entry)
    }

    fn methodref(&mut self, owner: &str, name: &str, descriptor: &str) -> u16 {
        let class_idx = self.class(owner);
        let nat_idx = self.name_and_type(name, descriptor);
        let mut entry = Vec::with_capacity(5);
        entry.push(10);
        entry.extend_from_slice(&class_idx.to_be_bytes());
        entry.extend_from_slice(&nat_idx.to_be_bytes());
        self.push(entry)
    }
}

fn code_attribute(bytecode: &[u8], max_stack: u16, max_locals: u16) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&max_stack.to_be_bytes());
    out.extend_from_slice(&max_locals.to_be_bytes());
    out.extend_from_slice(&u32::try_from(bytecode.len()).expect("code len").to_be_bytes());
    out.extend_from_slice(bytecode);
    out.extend_from_slice(&0_u16.to_be_bytes());
    out.extend_from_slice(&0_u16.to_be_bytes());
    out
}

/// Builds a valid JVM `.class` containing both a pure arithmetic method (`add`)
/// for AOT compilation and a poll-loop method (`method_name`) for F5 auto-map
/// detection.
fn build_mod_class(class_name: &str, method_name: &str, extra_nops: usize) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let code_idx = cp.utf8("Code");
    let add_name = cp.utf8("add");
    let add_desc = cp.utf8("(II)I");
    let poll_ref = cp.methodref(class_name, "poll", "(I)I");
    let poll_name = cp.utf8("poll");
    let poll_desc = cp.utf8("(I)I");
    let scan_name = cp.utf8(method_name);
    let scan_desc = cp.utf8("(I)I");

    let add_attr = code_attribute(&[0x1a, 0x1b, 0x60, 0xac], 2, 2);
    let poll_attr = code_attribute(&[0x1a, 0xac], 2, 1);

    let jump_out = i16::try_from(14 + extra_nops).expect("jump_out fits i16");
    let jump_back = -i16::try_from(13 + extra_nops).expect("jump_back fits i16");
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
    let scan_attr = code_attribute(&scan_code, 4, 2);

    let mut out = Vec::new();
    out.extend_from_slice(&0xcafe_babe_u32.to_be_bytes());
    out.extend_from_slice(&0_u16.to_be_bytes());
    out.extend_from_slice(&52_u16.to_be_bytes());
    out.extend_from_slice(&u16::try_from(cp.entries.len()).expect("cp len").to_be_bytes());
    for entry in cp.entries.iter().skip(1) {
        out.extend_from_slice(entry);
    }
    out.extend_from_slice(&0x0021_u16.to_be_bytes());
    out.extend_from_slice(&this_idx.to_be_bytes());
    out.extend_from_slice(&super_idx.to_be_bytes());
    out.extend_from_slice(&0_u16.to_be_bytes());
    out.extend_from_slice(&0_u16.to_be_bytes());
    out.extend_from_slice(&3_u16.to_be_bytes());

    for (name_idx, desc_idx, body) in [
        (add_name, add_desc, &add_attr),
        (poll_name, poll_desc, &poll_attr),
        (scan_name, scan_desc, &scan_attr),
    ] {
        out.extend_from_slice(&0x0009_u16.to_be_bytes());
        out.extend_from_slice(&name_idx.to_be_bytes());
        out.extend_from_slice(&desc_idx.to_be_bytes());
        out.extend_from_slice(&1_u16.to_be_bytes());
        out.extend_from_slice(&code_idx.to_be_bytes());
        out.extend_from_slice(&u32::try_from(body.len()).expect("attr len").to_be_bytes());
        out.extend_from_slice(body);
    }

    out.extend_from_slice(&0_u16.to_be_bytes());
    out
}

fn create_synthetic_modpack(pack_dir: &Path) {
    let mods_dir = pack_dir.join("mods");
    let config_dir = pack_dir.join("config");
    let scripts_dir = pack_dir.join("kubejs").join("server_scripts");
    std::fs::create_dir_all(&mods_dir).expect("create mods dir");
    std::fs::create_dir_all(&config_dir).expect("create config dir");
    std::fs::create_dir_all(&scripts_dir).expect("create kubejs scripts dir");

    std::fs::write(
        pack_dir.join("server.properties"),
        "motd=Pack Plan Integration Pack\nmax-players=16\nnetwork-compression-threshold=256\n",
    )
    .expect("write server.properties");

    let alpha_class = build_mod_class("com/example/plan/AlphaMod", "scanAlpha", 0);
    let beta_class = build_mod_class("com/example/plan/BetaMod", "scanBeta", 2);

    let alpha_jar = build_stored_jar(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"alpha_plan\"\nversion=\"1.0.0\"\n",
        ),
        ("com/example/plan/AlphaMod.class", &alpha_class),
        ("assets/planpack/blockstates/alpha_block.json", b"{}"),
        ("assets/planpack/models/item/alpha_ingot.json", b"{}"),
        (
            "data/planpack/recipe/old_widget.json",
            br#"{"type":"minecraft:crafting_shaped","pattern":["A"],"key":{"A":{"item":"planpack:alpha_ingot"}},"result":{"id":"planpack:old_widget","count":1}}"#,
        ),
    ]);
    let beta_jar = build_stored_jar(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"beta_plan\"\nversion=\"1.0.0\"\n",
        ),
        ("com/example/plan/BetaMod.class", &beta_class),
        ("assets/planpack/blockstates/beta_block.json", b"{}"),
        ("assets/planpack/models/item/beta_dust.json", b"{}"),
        (
            "data/planpack/recipe/kept_widget.json",
            br#"{"type":"minecraft:crafting_shaped","pattern":["B"],"key":{"B":{"item":"planpack:beta_dust"}},"result":{"id":"planpack:kept_widget","count":2}}"#,
        ),
    ]);
    std::fs::write(mods_dir.join("alpha-plan.jar"), alpha_jar).expect("write alpha jar");
    std::fs::write(mods_dir.join("beta-plan.jar"), beta_jar).expect("write beta jar");

    std::fs::write(
        config_dir.join("planpack-common.toml"),
        b"[general]\nenabled = true\nmax_batch = 64\n",
    )
    .expect("write config");

    std::fs::write(
        scripts_dir.join("pack_tweaks.js"),
        r#"
ServerEvents.recipes(event => {
    event.remove({ id: 'planpack:old_widget' })
    event.shaped('2x planpack:new_widget', [
        'AA'
    ], {
        A: 'planpack:alpha_ingot'
    }).id('planpack:new_widget_recipe')
})
"#,
    )
    .expect("write kubejs script");
}

#[test]
fn dropin_server_warm_reboot_hits_fingerprinted_auto_map_and_content_cache() {
    let root = temp_dir("warm-reboot");
    let pack_dir = root.0.join("pack");
    let cache_dir = root.0.join("external-cache");
    create_synthetic_modpack(&pack_dir);

    let mut before_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut before_tree);

    let opts = DropInOptions {
        bind_override: Some("127.0.0.1:0".to_string()),
        aot_cache_dir: Some(cache_dir.clone()),
        aot_compile_limit: 4,
        auto_map_limit: 4,
        sync_content: true,
        ..DropInOptions::default()
    };

    // Boot 1 (Cold): populates fingerprinted auto-map, MCHREG01 content registry, and AOT .o cache.
    let server1 = start_dropin_with_options(&pack_dir, opts.clone()).expect("cold boot");
    assert!(
        !server1.auto_map_cache_hit(),
        "cold boot must miss fingerprinted auto-map cache"
    );
    assert!(
        !server1.content_cache_hit(),
        "cold boot must miss MCHREG01 content cache"
    );
    let jsonl1 = server1
        .auto_map_jsonl_path()
        .expect("auto_map_jsonl_path must be populated on cold boot")
        .to_path_buf();
    assert!(jsonl1.is_file(), "cold auto-map JSONL must exist");
    assert!(
        jsonl1.starts_with(&cache_dir) && !jsonl1.starts_with(&pack_dir),
        "auto-map JSONL must reside in external cache_dir"
    );
    let summary1 = server1
        .auto_map_summary()
        .expect("auto_map_summary must be populated when auto_map_limit > 0");
    assert!(
        summary1.rows_generated >= 1,
        "expected >= 1 auto-map row, got {}",
        summary1.rows_generated
    );
    assert!(
        server1.cached_executor_symbols() > 0,
        "expected cached_executor_symbols > 0 on cold boot"
    );
    assert!(server1.kubejs_recipes_removed() >= 1);
    assert!(server1.kubejs_recipes_added() >= 1);
    server1.shutdown();

    // Boot 2 (Warm): same pack + same external cache_dir hits fingerprinted auto-map, content, and AOT caches.
    let server2 = start_dropin_with_options(&pack_dir, opts).expect("warm reboot");
    assert!(
        server2.auto_map_cache_hit(),
        "warm reboot must hit fingerprinted auto-map cache"
    );
    assert!(
        server2.content_cache_hit(),
        "warm reboot must hit MCHREG01 content cache"
    );
    assert!(
        server2.aot_stats().cache_hits >= 1,
        "warm reboot must have AOT cache_hits >= 1, got {:?}",
        server2.aot_stats()
    );
    let jsonl2 = server2
        .auto_map_jsonl_path()
        .expect("auto_map_jsonl_path must be populated on warm reboot")
        .to_path_buf();
    assert_eq!(jsonl2, jsonl1, "fingerprinted JSONL path must match");
    let summary2 = server2
        .auto_map_summary()
        .expect("auto_map_summary must remain populated on warm reboot");
    let corpus = ServerMapCorpus::from_jsonl(
        &std::fs::read_to_string(&jsonl2).expect("read warm auto-map JSONL"),
    )
    .expect("parse warm auto-map JSONL");
    assert_eq!(summary2.rows_generated, corpus.len());
    assert!(server2.cached_executor_symbols() > 0);
    server2.shutdown();

    let mut after_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut after_tree);
    assert_eq!(
        before_tree, after_tree,
        "DropInServer must not add, delete, or modify any file inside pack_dir across cold + warm boots"
    );
}

#[test]
fn prepare_dropin_runtime_plan_cold_then_warm_and_rejects_inside_pack() {
    let root = temp_dir("runtime-plan");
    let pack_dir = root.0.join("pack");
    let cache_dir = root.0.join("plan-cache");
    create_synthetic_modpack(&pack_dir);

    let mut before_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut before_tree);

    let cold = prepare_dropin_runtime_plan(&pack_dir, &cache_dir, 4)
        .expect("cold prepare_dropin_runtime_plan");
    assert!(
        !cold.content_cache_hit && !cold.auto_map_cache_hit,
        "cold plan must miss both content and auto-map caches"
    );
    assert_eq!(cold.profile.mods.len(), 2);
    assert_eq!(cold.config_inventory.config_files, 1);
    assert_eq!(cold.config_inventory.kubejs_server_scripts, 1);
    assert_eq!(cold.content_registry.blocks.len(), 2);
    assert!(cold.kubejs_removed_recipes >= 1);
    assert!(cold.kubejs_added_recipes >= 1);
    assert!(!cold.auto_map_corpus.is_empty());

    let warm = prepare_dropin_runtime_plan(&pack_dir, &cache_dir, 4)
        .expect("warm prepare_dropin_runtime_plan");
    assert!(
        warm.content_cache_hit && warm.auto_map_cache_hit,
        "warm plan must hit both content and auto-map caches"
    );
    assert_eq!(warm.content_registry.blocks, cold.content_registry.blocks);
    assert_eq!(warm.content_registry.items, cold.content_registry.items);
    assert_eq!(warm.content_registry.recipes, cold.content_registry.recipes);
    assert_eq!(warm.auto_map_corpus.len(), cold.auto_map_corpus.len());

    let inside_err = prepare_dropin_runtime_plan(&pack_dir, &pack_dir.join("illegal-cache"), 4)
        .expect_err("cache_dir inside pack_dir must be rejected");
    assert!(!inside_err.is_empty());

    let equal_err = prepare_dropin_runtime_plan(&pack_dir, &pack_dir, 4)
        .expect_err("cache_dir equal to pack_dir must be rejected");
    assert!(!equal_err.is_empty());

    let mut after_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut after_tree);
    assert_eq!(
        before_tree, after_tree,
        "prepare_dropin_runtime_plan must not touch pack_dir"
    );
}
