//! Phase 25 Wave 25D E2E proofs for the `mchyper-server` CLI binary:
//! 1. `--auto-map <pack> --out <external.jsonl>` emits a valid F1–F12
//!    `ServerMapCorpus` with zero `Unknown` rows, leaves `<pack>` untouched,
//!    and refuses `--out <pack>/evil.jsonl` with non-zero exit code.
//! 2. `--auto-map <pack> --cache-dir <external-cache>` reports
//!    `cache_hit=false` on cold run and `cache_hit=true` on warm re-run.
//! 3. `--help` documents the new flags (`--auto-map`, `--live-tick-ms`,
//!    `--aot-cache`) and `--serve --vanilla --live-tick-ms bogus` exits `2`.
//! 4. `--serve --pack` forwards `--live-tick-ms`, `--aot-cache`, and
//!    `--auto-map-limit` through `DropInOptions`, and `--serve --vanilla`
//!    forwards `--live-tick`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_mmt::FixFamily;
use mchyper_mmt::map_jsonl::ServerMapCorpus;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempRoot(PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        if self.0.exists() && fs::remove_dir_all(&self.0).is_err() {
            eprintln!("temp dir cleanup failed: {}", self.0.display());
        }
    }
}

fn temp_root(tag: &str) -> TempRoot {
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-cli-live-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp root");
    TempRoot(dir)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn build_stored_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut jar: Vec<u8> = Vec::new();
    let mut central: Vec<(String, usize, usize, u32)> = Vec::new();
    for (name, data) in entries {
        let offset = jar.len();
        let crc = crc32(data);
        jar.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&crc.to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
        jar.extend_from_slice(data);
        central.push((name.to_string(), offset, data.len(), crc));
    }
    let cd_offset = jar.len();
    for (name, offset, size, crc) in &central {
        jar.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&crc.to_le_bytes());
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

fn build_loop_poll_class(class_name: &str, method_name: &str) -> Vec<u8> {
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

    let jump_out = 14i16;
    let jump_back = -13i16;
    let scan_code = vec![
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
        0x84,
        0x01,
        0x01,
        0xa7,
        jump_back.to_be_bytes()[0],
        jump_back.to_be_bytes()[1],
        0x1a,
        0xac,
    ];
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

fn create_synthetic_pack(pack_dir: &Path) {
    let mods_dir = pack_dir.join("mods");
    fs::create_dir_all(&mods_dir).expect("create mods dir");
    fs::write(
        pack_dir.join("server.properties"),
        "motd=CLI Live Flags Probe\nmax-players=12\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25585\nonline-mode=false\n",
    )
    .expect("write server.properties");
    let class_bytes = build_loop_poll_class("com/example/probe/SlotScanner", "scanSlot");
    let jar_bytes = build_stored_jar(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\nloaderVersion=\"[4,)\"\n[[mods]]\nmodId=\"probe\"\nversion=\"1.0.0\"\n",
        ),
        ("com/example/probe/SlotScanner.class", &class_bytes),
    ]);
    fs::write(mods_dir.join("probe-mod.jar"), jar_bytes).expect("write probe-mod.jar");
}

fn snapshot_tree(dir: &Path, root: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            snapshot_tree(&path, root, out);
        } else if let Ok(bytes) = fs::read(&path) {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            out.insert(rel, bytes);
        }
    }
}

fn pack_snapshot(pack_dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    snapshot_tree(pack_dir, pack_dir, &mut out);
    out
}

#[test]
fn cli_auto_map_generates_valid_f1_f12_jsonl_and_refuses_inside_pack() {
    let root = temp_root("auto-map-out");
    let pack_dir = root.0.join("pack");
    create_synthetic_pack(&pack_dir);
    let initial_snapshot = pack_snapshot(&pack_dir);

    let external_jsonl = root.0.join("external").join("probe-map.jsonl");
    let out = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .args([
            "--auto-map",
            pack_dir.to_str().expect("utf8 pack"),
            "--out",
            external_jsonl.to_str().expect("utf8 external jsonl"),
        ])
        .output()
        .expect("run --auto-map --out");
    assert!(
        out.status.success(),
        "--auto-map --out failed: status={:?}\nstdout={}\nstderr={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("auto_map:") && stdout.contains("families=12"),
        "expected structured auto_map summary, got:\n{stdout}"
    );
    assert!(external_jsonl.is_file(), "external jsonl must be written");

    let jsonl_text = fs::read_to_string(&external_jsonl).expect("read generated jsonl");
    let corpus = ServerMapCorpus::from_jsonl(&jsonl_text).expect("parse generated jsonl");
    assert!(!corpus.is_empty(), "generated corpus must be non-empty");
    assert_eq!(
        corpus.stats().count(FixFamily::Unknown),
        0,
        "generated corpus must have zero Unknown rows"
    );
    assert!(
        corpus.rows().iter().all(|row| row.family != FixFamily::Unknown),
        "every row must resolve to a known FixFamily"
    );
    assert_eq!(
        pack_snapshot(&pack_dir),
        initial_snapshot,
        "pack directory must remain completely unmodified"
    );

    // Negative control: --out inside <pack> must fail closed and write zero files.
    let evil_jsonl = pack_dir.join("evil.jsonl");
    let bad = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .args([
            "--auto-map",
            pack_dir.to_str().expect("utf8 pack"),
            "--out",
            evil_jsonl.to_str().expect("utf8 evil jsonl"),
        ])
        .output()
        .expect("run negative control --auto-map --out inside pack");
    assert!(
        !bad.status.success(),
        "--out inside pack must exit non-zero, got {:?}",
        bad.status
    );
    assert_eq!(bad.status.code(), Some(2));
    assert!(!evil_jsonl.exists(), "evil.jsonl must not be created");
    assert_eq!(
        pack_snapshot(&pack_dir),
        initial_snapshot,
        "negative control must write zero files inside pack"
    );
}

#[test]
fn cli_auto_map_cache_dir_warm_hit() {
    let root = temp_root("auto-map-cache");
    let pack_dir = root.0.join("pack");
    create_synthetic_pack(&pack_dir);
    let initial_snapshot = pack_snapshot(&pack_dir);
    let cache_dir = root.0.join("external-cache");

    let first = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .args([
            "--auto-map",
            pack_dir.to_str().expect("utf8 pack"),
            "--cache-dir",
            cache_dir.to_str().expect("utf8 cache"),
        ])
        .output()
        .expect("run cold --auto-map --cache-dir");
    assert!(
        first.status.success(),
        "cold --cache-dir failed: stderr={}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_stdout = String::from_utf8_lossy(&first.stdout);
    assert!(
        first_stdout.contains("auto_map:") && first_stdout.contains("cache_hit=false"),
        "cold run must report cache_hit=false, got:\n{first_stdout}"
    );

    let second = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .args([
            "--auto-map",
            pack_dir.to_str().expect("utf8 pack"),
            "--cache-dir",
            cache_dir.to_str().expect("utf8 cache"),
        ])
        .output()
        .expect("run warm --auto-map --cache-dir");
    assert!(
        second.status.success(),
        "warm --cache-dir failed: stderr={}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_stdout = String::from_utf8_lossy(&second.stdout);
    assert!(
        second_stdout.contains("auto_map:") && second_stdout.contains("cache_hit=true"),
        "warm run must report cache_hit=true, got:\n{second_stdout}"
    );
    assert_eq!(
        pack_snapshot(&pack_dir),
        initial_snapshot,
        "cached auto-map must not modify pack"
    );
}

#[test]
fn cli_help_lists_new_flags_and_rejects_bad_live_tick_ms() {
    let help = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(help.status.success(), "--help must exit 0");
    let stdout = String::from_utf8_lossy(&help.stdout);
    for required in ["--auto-map", "--live-tick-ms", "--aot-cache"] {
        assert!(
            stdout.contains(required),
            "--help missing {required}:\n{stdout}"
        );
    }

    let bad_tick = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .args(["--serve", "--vanilla", "--live-tick-ms", "bogus"])
        .output()
        .expect("run --serve --vanilla --live-tick-ms bogus");
    assert_eq!(
        bad_tick.status.code(),
        Some(2),
        "invalid --live-tick-ms must exit 2, got {:?}\nstderr={}",
        bad_tick.status,
        String::from_utf8_lossy(&bad_tick.stderr)
    );
}

#[test]
fn cli_serve_forwards_live_tick_aot_cache_and_auto_map_limit() {
    let root = temp_root("serve-live-flags");
    let pack_dir = root.0.join("pack");
    create_synthetic_pack(&pack_dir);
    let initial_snapshot = pack_snapshot(&pack_dir);
    let ext_cache = root.0.join("ext-aot-cache");

    let pack_out = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .current_dir(&root.0)
        .args([
            "--serve",
            "--pack",
            pack_dir.to_str().expect("utf8 pack"),
            "--bind",
            "127.0.0.1:0",
            "--max-ticks",
            "2",
            "--live-tick-ms",
            "10",
            "--aot-cache",
            ext_cache.to_str().expect("utf8 cache"),
            "--auto-map-limit",
            "1",
        ])
        .output()
        .expect("run --serve --pack with live flags");
    assert!(
        pack_out.status.success(),
        "--serve --pack with live flags failed: status={:?}\nstdout={}\nstderr={}",
        pack_out.status,
        String::from_utf8_lossy(&pack_out.stdout),
        String::from_utf8_lossy(&pack_out.stderr)
    );
    let pack_stdout = String::from_utf8_lossy(&pack_out.stdout);
    assert!(
        pack_stdout.contains("live_tick: interval_ms=10")
            && pack_stdout.contains("auto_map:")
            && pack_stdout.contains(&format!("aot_cache={}", ext_cache.display())),
        "pack stdout missing expected live flags receipts:\n{pack_stdout}"
    );
    assert!(
        ext_cache.is_dir(),
        "external --aot-cache directory must be populated"
    );
    assert_eq!(
        pack_snapshot(&pack_dir),
        initial_snapshot,
        "--serve --pack must leave pack directory untouched"
    );

    let vanilla_out = Command::new(env!("CARGO_BIN_EXE_mchyper-server"))
        .current_dir(&root.0)
        .args([
            "--serve",
            "--vanilla",
            "--bind",
            "127.0.0.1:0",
            "--max-ticks",
            "1",
            "--live-tick",
        ])
        .output()
        .expect("run --serve --vanilla --live-tick");
    assert!(
        vanilla_out.status.success(),
        "--serve --vanilla --live-tick failed: stderr={}",
        String::from_utf8_lossy(&vanilla_out.stderr)
    );
    let vanilla_stdout = String::from_utf8_lossy(&vanilla_out.stdout);
    assert!(
        vanilla_stdout.contains("live_tick_ms=50"),
        "vanilla stdout missing live_tick_ms=50:\n{vanilla_stdout}"
    );
}
