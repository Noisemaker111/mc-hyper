//! Pack-cache proof: build -> save -> load -> query -> incremental
//! reuse over two synthetic jars, plus corrupt-cache fail-closed.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use mchyper_ir::pack_cache::{CachedMethod, FLAG_PURE_LOCAL, PackCache, QueryFilter};

// ------------------------------------------------------- synthetic class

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

    fn integer(&mut self, value: i32) -> u16 {
        let mut entry = vec![3u8];
        entry.extend_from_slice(&value.to_be_bytes());
        self.add(entry)
    }
}

fn u2(value: u16) -> [u8; 2] {
    value.to_be_bytes()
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

/// A class with `val()I` (ldc of `value`, times two) and `add(II)I`.
fn build_class(class_name: &str, value: i32) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let int_idx = cp.integer(value);
    let code_idx = cp.utf8("Code");
    let val_name = cp.utf8("val");
    let val_desc = cp.utf8("()I");
    let add_name = cp.utf8("add");
    let add_desc = cp.utf8("(II)I");

    let mut val_code: Vec<u8> = Vec::new();
    if int_idx <= 255 {
        val_code.extend_from_slice(&[0x12, int_idx as u8]);
    } else {
        val_code.push(0x13);
        val_code.extend_from_slice(&u2(int_idx));
    }
    val_code.extend_from_slice(&[0x05, 0x68, 0xac]); // iconst_2; imul; ireturn
    let val_attr = code_attribute(&val_code, 1);

    let add_code: Vec<u8> = vec![0x15, 0, 0x15, 1, 0x60, 0xac]; // iload_0; iload_1; iadd; ireturn
    let add_attr = code_attribute(&add_code, 2);

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&0xcafe_babe_u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&52u16.to_be_bytes());
    out.extend_from_slice(&(cp.entries.len() as u16).to_be_bytes());
    for entry in cp.entries.iter().skip(1) {
        out.extend_from_slice(entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes());
    out.extend_from_slice(&u2(this_idx));
    out.extend_from_slice(&u2(super_idx));
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes());
    for (name_idx, desc_idx, body) in [
        (val_name, val_desc, &val_attr),
        (add_name, add_desc, &add_attr),
    ] {
        out.extend_from_slice(&0x0009u16.to_be_bytes()); // public static
        out.extend_from_slice(&u2(name_idx));
        out.extend_from_slice(&u2(desc_idx));
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&u2(code_idx));
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    out
}

/// Wraps one class in a Stored-method jar.
fn build_jar(entry_name: &str, class_bytes: &[u8]) -> Vec<u8> {
    let name = entry_name.as_bytes();
    let mut jar: Vec<u8> = Vec::new();
    jar.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    jar.extend_from_slice(&20u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes()); // stored
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u32.to_le_bytes());
    jar.extend_from_slice(&(class_bytes.len() as u32).to_le_bytes());
    jar.extend_from_slice(&(class_bytes.len() as u32).to_le_bytes());
    jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(name);
    jar.extend_from_slice(class_bytes);
    let cd_offset = jar.len();
    jar.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    jar.extend_from_slice(&20u16.to_le_bytes());
    jar.extend_from_slice(&20u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes()); // stored
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u32.to_le_bytes());
    jar.extend_from_slice(&(class_bytes.len() as u32).to_le_bytes());
    jar.extend_from_slice(&(class_bytes.len() as u32).to_le_bytes());
    jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u32.to_le_bytes());
    jar.extend_from_slice(&0u32.to_le_bytes());
    jar.extend_from_slice(name);
    let cd_size = jar.len() - cd_offset;
    jar.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&1u16.to_le_bytes());
    jar.extend_from_slice(&1u16.to_le_bytes());
    jar.extend_from_slice(&(cd_size as u32).to_le_bytes());
    jar.extend_from_slice(&(cd_offset as u32).to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar
}

fn temp_case(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mchyper-ir-pack-cache-proof-{}-{label}",
        std::process::id()
    ));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("clear stale temp case dir");
    }
    std::fs::create_dir_all(&dir).expect("create temp case dir");
    dir
}

fn write_file(path: &Path, bytes: &[u8]) {
    let mut file = std::fs::File::create(path).expect("create file");
    file.write_all(bytes).expect("write file");
}

fn assert_methods_equal(a: &[CachedMethod], b: &[CachedMethod]) {
    assert_eq!(a.len(), b.len(), "method count round-trips");
    for (left, right) in a.iter().zip(b.iter()) {
        assert_eq!(left.jar_idx, right.jar_idx);
        assert_eq!(left.class_name, right.class_name);
        assert_eq!(left.method_name, right.method_name);
        assert_eq!(left.shape_hash, right.shape_hash);
        assert_eq!(left.block_count, right.block_count);
        assert_eq!(left.inst_count, right.inst_count);
        assert_eq!(left.param_count, right.param_count);
        assert_eq!(left.flags, right.flags);
        assert!(!left.shape_hash.is_zero(), "lifted shape is non-zero");
        assert!(left.inst_count > 0, "lifted method has instructions");
    }
}

#[test]
fn build_save_load_query_and_incremental_reuse() {
    let base = temp_case("roundtrip");
    let mods = base.join("mods");
    std::fs::create_dir_all(&mods).expect("create mods dir");
    write_file(
        &mods.join("a.jar"),
        &build_jar("Alpha.class", &build_class("Alpha", 7)),
    );
    write_file(
        &mods.join("b.jar"),
        &build_jar("Beta.class", &build_class("Beta", 42)),
    );
    let cache_path = base.join("pack.bin");

    // Fresh build: both jars lifted (2 methods each).
    let (cache, stats) = PackCache::build_or_update(&mods, None).expect("fresh build");
    assert_eq!(stats.jars, 2);
    assert_eq!(stats.built_jars, 2);
    assert_eq!(stats.reused_jars, 0);
    assert_eq!(stats.methods, 4);
    assert_eq!(cache.jars.len(), 2);
    assert_eq!(cache.jars[0].file_name, "a.jar");
    assert_eq!(cache.jars[1].file_name, "b.jar");
    assert_eq!(cache.jars[0].lifted_count, 2);
    assert_eq!(cache.jars[1].lifted_count, 2);
    let built_methods = cache.cached_methods();
    assert_eq!(built_methods.len(), 4);
    for method in &built_methods {
        assert_ne!(
            method.flags & FLAG_PURE_LOCAL,
            0,
            "pure arithmetic lifts as pure-local: {method:?}"
        );
    }
    assert!(
        built_methods
            .iter()
            .any(|m| m.class_name == "Alpha" && m.method_name == "val")
    );
    assert!(
        built_methods
            .iter()
            .any(|m| m.class_name == "Beta" && m.method_name == "add")
    );

    // Binary round-trip is exact.
    let written = cache.save_binary(&cache_path).expect("save binary");
    assert!(written > 16, "binary cache is non-empty");
    assert_eq!(
        std::fs::metadata(&cache_path)
            .expect("cache metadata")
            .len() as usize,
        written
    );
    let loaded = PackCache::load_binary(&cache_path).expect("load binary");
    assert_eq!(loaded.jars, cache.jars);
    assert_methods_equal(&loaded.cached_methods(), &built_methods);

    // Queries: flags, substring, and shape filters all hit.
    let pure = loaded.query(QueryFilter::flags(FLAG_PURE_LOCAL, 2));
    assert_eq!(pure.total_matches, 4);
    assert_eq!(pure.samples.len(), 2);
    assert_eq!(pure.methods_scanned, 4);
    let by_name = loaded.query(QueryFilter {
        substring: Some("Alpha".to_owned()),
        ..QueryFilter::default()
    });
    assert_eq!(by_name.total_matches, 2);
    let shape = built_methods[0].shape_hash;
    let by_shape = loaded.query(QueryFilter {
        shape_hash: Some(shape),
        ..QueryFilter::default()
    });
    assert!(by_shape.total_matches >= 1, "shape query finds its method");

    // Incremental rebuild: nothing changed, zero re-lifting.
    let (again, stats2) =
        PackCache::build_or_update(&mods, Some(&cache_path)).expect("incremental rebuild");
    assert_eq!(stats2.reused_jars, 2);
    assert_eq!(stats2.built_jars, 0);
    assert_eq!(stats2.methods, 4);
    assert_methods_equal(&again.cached_methods(), &built_methods);

    // Mutate one jar: it alone is rebuilt, the other is reused.
    let old_beta_sha = cache.jars[1].sha256;
    write_file(
        &mods.join("b.jar"),
        &build_jar("Beta.class", &build_class("Beta", 99)),
    );
    let (mutated, stats3) =
        PackCache::build_or_update(&mods, Some(&cache_path)).expect("rebuild after mutation");
    assert_eq!(stats3.reused_jars, 1);
    assert_eq!(stats3.built_jars, 1);
    assert_eq!(stats3.methods, 4);
    assert_eq!(
        mutated.jars[0], cache.jars[0],
        "unchanged jar metadata reused verbatim"
    );
    assert_ne!(mutated.jars[1].sha256, old_beta_sha, "mutated jar rehashed");
    assert_eq!(mutated.jars[1].lifted_count, 2);
    assert_eq!(mutated.cached_methods().len(), 4);
    assert!(
        mutated
            .cached_methods()
            .iter()
            .any(|m| m.class_name == "Beta" && m.method_name == "val")
    );

    std::fs::remove_dir_all(&base).expect("clean roundtrip temp dir");
}

#[test]
fn corrupt_and_truncated_cache_files_fail_closed() {
    let base = temp_case("corrupt");
    let good_path = base.join("good.bin");
    let cache = PackCache::empty();
    cache.save_binary(&good_path).expect("save empty cache");
    let good = std::fs::read(&good_path).expect("read good cache");

    let truncated = base.join("truncated.bin");
    write_file(&truncated, &good[..good.len() - 1]);
    assert!(
        PackCache::load_binary(&truncated).is_err(),
        "truncated cache errors"
    );

    let bad_magic = base.join("bad-magic.bin");
    let mut bytes = good.clone();
    bytes[0] = b'X';
    write_file(&bad_magic, &bytes);
    assert!(
        PackCache::load_binary(&bad_magic).is_err(),
        "bad magic errors"
    );

    let garbage = base.join("garbage.bin");
    write_file(&garbage, b"MCIRgarbagegarbage");
    assert!(
        PackCache::load_binary(&garbage).is_err(),
        "garbage cache errors"
    );

    // The untouched good file still loads cleanly.
    assert!(PackCache::load_binary(&good_path).is_ok());

    std::fs::remove_dir_all(&base).expect("clean corrupt temp dir");
}
