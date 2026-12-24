//! Phase 24 Wave 24C proofs:
//! 1. Full F1–F12 `ServerMapCorpus` JSONL round-trip with zero `Unknown`
//!    classifications and fail-closed `"found"` / zero-hash rejection.
//! 2. Fingerprinted external disk cache hit, pack-dir write refusal,
//!    jar-mutation invalidation, and corrupt-cache regeneration.
//! 3. Real RLCraft 2.9.3 warm reload proof when `$HOME/.mmt/packs/...`
//!    is mounted (gracefully skipped on Windows / environments without it).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_core::ShapeHash;
use mchyper_mmt::auto_map::{
    compute_pack_auto_map_fingerprint, load_or_generate_pack_auto_map,
};
use mchyper_mmt::map_jsonl::{parse_shape_hash_hex, ServerMapCorpus};
use mchyper_mmt::FixFamily;

// ------------------------------------------------------- synthetic jar + class

fn build_stored_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut jar: Vec<u8> = Vec::new();
    let mut central: Vec<(String, usize, usize)> = Vec::new();
    for (name, data) in entries {
        let offset = jar.len();
        jar.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes()); // stored
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
        jar.extend_from_slice(data);
        central.push((name.to_string(), offset, data.len()));
    }
    let cd_offset = jar.len();
    for (name, offset, size) in &central {
        jar.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(*size as u32).to_le_bytes());
        jar.extend_from_slice(&(*size as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(*offset as u32).to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
    }
    let cd_size = jar.len() - cd_offset;
    jar.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&(central.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(central.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(cd_size as u32).to_le_bytes());
    jar.extend_from_slice(&(cd_offset as u32).to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar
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

fn fixture_network_class() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/map/fixtures/classes/mod/mod/Network.class");
    fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "mchyper-wave24c-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

fn snapshot_tree(dir: &Path, root: &Path, out: &mut BTreeMap<PathBuf, u64>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            snapshot_tree(&path, root, out);
        } else if let Ok(meta) = entry.metadata() {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            out.insert(rel, meta.len());
        }
    }
}

fn pack_snapshot(pack_dir: &Path) -> BTreeMap<PathBuf, u64> {
    let mut out = BTreeMap::new();
    snapshot_tree(pack_dir, pack_dir, &mut out);
    out
}

// ------------------------------------------------------------------ tests

#[test]
fn all_twelve_families_roundtrip_without_unknown() {
    let families: [(&str, FixFamily); 12] = [
        ("F1", FixFamily::F1IndexedList),
        ("F2", FixFamily::F2Worklist),
        ("F3", FixFamily::F3NotifyCoalesce),
        ("F4", FixFamily::F4SlotScan),
        ("F5", FixFamily::F5SleepOnUnchanged),
        ("F6", FixFamily::F6SectionBitmask),
        ("F7", FixFamily::F7StorageDelta),
        ("F8", FixFamily::F8SoaKinetic),
        ("F9", FixFamily::F9SpatialGrid),
        ("F10", FixFamily::F10PathBackoff),
        ("F11", FixFamily::F11RecipeIndex),
        ("F12", FixFamily::F12Scalarize),
    ];

    let mut jsonl = String::new();
    let mut enabled_shapes: Vec<(ShapeHash, FixFamily)> = Vec::new();
    let mut found_shapes: Vec<ShapeHash> = Vec::new();

    for (idx, &(code, family)) in families.iter().enumerate() {
        let n = (idx + 1) as u64;
        let enabled_hex = format!("{n:02x}a1b2c3d4e5f601");
        let found_hex = format!("{n:02x}a1b2c3d4e5f602");
        let status = if idx % 2 == 0 { "proven" } else { "fixed" };

        jsonl.push_str(&format!(
            "{{\"status\":\"{status}\",\"finder\":\"{code}\",\"where\":{{\"shapeHash\":\"{enabled_hex}\"}}}}\n"
        ));
        jsonl.push_str(&format!(
            "{{\"status\":\"found\",\"finder\":\"{code}\",\"where\":{{\"shapeHash\":\"{found_hex}\"}}}}\n"
        ));

        enabled_shapes.push((
            parse_shape_hash_hex(&enabled_hex).expect("valid enabled hex"),
            family,
        ));
        found_shapes.push(parse_shape_hash_hex(&found_hex).expect("valid found hex"));
    }

    let corpus = ServerMapCorpus::from_jsonl(&jsonl).expect("F1..F12 jsonl loads cleanly");
    let stats = corpus.stats();

    assert_eq!(stats.total_rows, 24);
    assert_eq!(stats.enabled_rows, 12);
    assert_eq!(stats.count(FixFamily::Unknown), 0);
    assert!(corpus.rows().iter().all(|r| r.family != FixFamily::Unknown));

    for &(shape, family) in &enabled_shapes {
        assert_eq!(stats.count(family), 1);
        let row = corpus.lookup(&shape).expect("enabled row must match");
        assert_eq!(row.family, family);
        assert!(row.enabled);
    }

    for shape in &found_shapes {
        assert!(corpus.lookup(shape).is_none());
    }
    assert!(corpus.lookup(&ShapeHash::ZERO).is_none());
}

#[test]
fn auto_map_disk_cache_hit_and_jar_mutation_invalidation() {
    let root = unique_temp_dir("cache");
    let pack_dir = root.join("pack");
    let mods_dir = pack_dir.join("mods");
    let cache_dir = root.join("cache");
    fs::create_dir_all(&mods_dir).expect("create mods dir");
    fs::create_dir_all(&cache_dir).expect("create cache dir");

    let network_class = fixture_network_class();
    let slot_class = build_loop_poll_class("com/example/probe/SlotScanner", "scanSlot", 0);
    let jar1 = build_stored_jar(&[
        ("mod/Network.class", &network_class),
        ("com/example/probe/SlotScanner.class", &slot_class),
    ]);
    let jar1_path = mods_dir.join("alpha-probe.jar");
    fs::write(&jar1_path, &jar1).expect("write jar1");

    let tick_class = build_loop_poll_class("com/example/probe/TickPoller", "pollTick", 1);
    let jar2 = build_stored_jar(&[("com/example/probe/TickPoller.class", &tick_class)]);
    let jar2_path = mods_dir.join("beta-probe.jar");
    fs::write(&jar2_path, &jar2).expect("write jar2");

    let initial_pack_tree = pack_snapshot(&pack_dir);

    // Negative control: cache_dir inside pack_dir is refused with InvalidInput and writes zero files.
    for bad_cache in [
        pack_dir.clone(),
        pack_dir.join("cache"),
        mods_dir.join("nested/../cache"),
    ] {
        let err = load_or_generate_pack_auto_map(&pack_dir, &bad_cache, 0, true)
            .expect_err("cache_dir inside pack_dir must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(pack_snapshot(&pack_dir), initial_pack_tree);
    }

    // Cold call: generates cache atomically outside pack_dir.
    let cold = load_or_generate_pack_auto_map(&pack_dir, &cache_dir, 0, true)
        .expect("cold cached auto-map succeeds");
    assert!(!cold.cache_hit);
    assert!(cold.summary.is_some());
    assert!(!cold.corpus.is_empty());
    assert_eq!(cold.corpus.stats().count(FixFamily::Unknown), 0);
    assert!(cold.corpus.rows().iter().all(|r| r.family != FixFamily::Unknown));
    assert!(cold.jsonl_path.is_file());
    assert_eq!(
        cold.jsonl_path.file_name().and_then(|s| s.to_str()),
        Some(format!("auto-map-{}.jsonl", cold.fingerprint).as_str())
    );
    assert_eq!(pack_snapshot(&pack_dir), initial_pack_tree);

    // Policy change alters fingerprint cleanly without writing inside pack_dir.
    let no_trumps_fp = compute_pack_auto_map_fingerprint(&pack_dir, 0, false).expect("fp");
    assert_ne!(no_trumps_fp, cold.fingerprint);
    assert_eq!(pack_snapshot(&pack_dir), initial_pack_tree);

    // Warm call: hits disk cache without re-scanning jars.
    let warm = load_or_generate_pack_auto_map(&pack_dir, &cache_dir, 0, true)
        .expect("warm cached auto-map succeeds");
    assert!(warm.cache_hit);
    assert!(warm.summary.is_none());
    assert_eq!(warm.fingerprint, cold.fingerprint);
    assert_eq!(warm.jsonl_path, cold.jsonl_path);
    assert_eq!(warm.corpus.len(), cold.corpus.len());
    assert_eq!(warm.corpus.stats().count(FixFamily::Unknown), 0);
    assert_eq!(pack_snapshot(&pack_dir), initial_pack_tree);

    // Mutate jar2 (append a new class -> changes size and method count): must miss with a new fingerprint.
    let extra_class = build_loop_poll_class("com/example/probe/ExtraLoop", "runExtra", 3);
    let mutated_jar2 = build_stored_jar(&[
        ("com/example/probe/TickPoller.class", &tick_class),
        ("com/example/probe/ExtraLoop.class", &extra_class),
    ]);
    fs::write(&jar2_path, &mutated_jar2).expect("mutate jar2");

    let mutated = load_or_generate_pack_auto_map(&pack_dir, &cache_dir, 0, true)
        .expect("mutated jar triggers cache miss and regeneration");
    assert!(!mutated.cache_hit);
    assert!(mutated.summary.is_some());
    assert_ne!(mutated.fingerprint, cold.fingerprint);
    assert!(mutated.corpus.len() > cold.corpus.len());
    assert_eq!(mutated.corpus.stats().count(FixFamily::Unknown), 0);

    // Corrupt cache file: must recover via clean regeneration.
    fs::write(&mutated.jsonl_path, "{corrupt jsonl\n").expect("corrupt cache file");
    let recovered = load_or_generate_pack_auto_map(&pack_dir, &cache_dir, 0, true)
        .expect("corrupt cache regenerates");
    assert!(!recovered.cache_hit);
    assert!(recovered.summary.is_some());
    assert_eq!(recovered.fingerprint, mutated.fingerprint);
    assert_eq!(recovered.corpus.len(), mutated.corpus.len());

    fs::remove_dir_all(&root).expect("cleanup temp dir");
}

#[test]
fn real_rlcraft_cached_auto_map_warm_reload_proof() {
    let pack_dir = Path::new(concat!(env!("HOME"), "/.mmt/packs/rlcraft-2.9.3/server"));
    if !pack_dir.is_dir() {
        eprintln!("skipping real_rlcraft_cached_auto_map_warm_reload_proof: {} absent", pack_dir.display());
        return;
    }

    let cache_dir = PathBuf::from("/tmp/mchyper-automap-cache-proof");
    if cache_dir.exists() {
        fs::remove_dir_all(&cache_dir).expect("reset proof cache dir");
    }
    fs::create_dir_all(&cache_dir).expect("create proof cache dir");

    let cold = load_or_generate_pack_auto_map(pack_dir, &cache_dir, 32, true)
        .expect("cold cached rlcraft auto-map");
    assert!(!cold.cache_hit);
    assert!(cold.summary.is_some());
    assert!(!cold.corpus.is_empty());
    assert_eq!(cold.corpus.stats().count(FixFamily::Unknown), 0);

    let warm = load_or_generate_pack_auto_map(pack_dir, &cache_dir, 32, true)
        .expect("warm cached rlcraft auto-map");
    assert!(warm.cache_hit);
    assert!(warm.summary.is_none());
    assert_eq!(warm.fingerprint, cold.fingerprint);
    assert_eq!(warm.corpus.len(), cold.corpus.len());
    assert_eq!(warm.corpus.stats().count(FixFamily::Unknown), 0);

    let families_hit = warm.corpus.stats().by_family.len();
    println!(
        "rlcraft_auto_map_cache: jars=32 rows={} cold_ms={} warm_ms={} families_hit={}",
        warm.corpus.len(),
        cold.elapsed_ms,
        warm.elapsed_ms,
        families_hit
    );
}
