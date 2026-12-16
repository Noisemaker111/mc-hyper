//! Phase 26 Wave 26B E2E proof: `DropInServer` wires zero-Cranelift
//! `CachedObjectExecutor` over `manifest.mchaot` on cold and warm boots,
//! binds every core and extended C-ABI host hook (`1..=563`), lazily
//! maps `.o` files strictly on first symbol demand, executes native mod
//! methods against live `McRuntime`, and never touches `pack_dir`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_core::BlockPos;
use mchyper_jvmrt::mc_thunks::{McRuntime, mchyper_blockpos_new};
use mchyper_server::pack_runner::{
    DropInOptions, build_mc_hook_symbol_table, start_dropin_with_options,
};

fn temp_root(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-warm-cached-exec-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp root");
    dir
}

fn snapshot_dir_tree(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            snapshot_dir_tree(base, &path, out);
        } else if let Ok(bytes) = std::fs::read(&path) {
            let rel = path
                .strip_prefix(base)
                .expect("strip prefix")
                .to_string_lossy()
                .replace('\\', "/");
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
        let idx = u16::try_from(self.entries.len()).expect("cp index fits u16");
        self.entries.push(entry);
        idx
    }

    fn utf8(&mut self, s: &str) -> u16 {
        let bytes = s.as_bytes();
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

/// Builds a valid JVM `.class` containing:
/// - `add(II)I` (pure arithmetic `iload_0 + iload_1`)
/// - `bumpDirty(Ljava/lang/Object;)I` (host hook `562` = `HOOK_BE_MARK_DIRTY`)
fn build_fixture_class(class_name: &str) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let code_idx = cp.utf8("Code");
    let add_name = cp.utf8("add");
    let add_desc = cp.utf8("(II)I");
    let dirty_name = cp.utf8("bumpDirty");
    let dirty_desc = cp.utf8("(Ljava/lang/Object;)I");
    let mark_dirty_ref = cp.methodref("com/example/warmexec/FakeTile", "markDirty", "()I");

    // iload_0; iload_1; iadd; ireturn
    let add_attr = code_attribute(&[0x1a, 0x1b, 0x60, 0xac], 2, 2);
    // aload_0; invokevirtual FakeTile.markDirty()I; ireturn
    let dirty_code = [
        0x2a,
        0xb6,
        (mark_dirty_ref >> 8) as u8,
        mark_dirty_ref as u8,
        0xac,
    ];
    let dirty_attr = code_attribute(&dirty_code, 2, 1);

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
    out.extend_from_slice(&2_u16.to_be_bytes());

    for (name_idx, desc_idx, body) in [
        (add_name, add_desc, &add_attr),
        (dirty_name, dirty_desc, &dirty_attr),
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

#[test]
fn dropin_server_cold_then_warm_opens_cached_object_executor_and_executes() {
    let root = temp_root("cold-warm");
    let pack_dir = root.join("pack");
    let mods_dir = pack_dir.join("mods");
    let cache_dir = root.join("external-cache");
    std::fs::create_dir_all(&mods_dir).expect("create mods dir");
    std::fs::write(
        pack_dir.join("server.properties"),
        "motd=Warm Cached Exec\nmax-players=10\nnetwork-compression-threshold=256\nlevel-name=world\nserver-port=25577\nonline-mode=false\n",
    )
    .expect("write server.properties");

    let class_bytes = build_fixture_class("com/example/warmexec/Fixture");
    let jar_bytes = build_stored_jar(&[
        (
            "fabric.mod.json",
            br#"{"id":"warm-exec-fixture","version":"1.0.0","name":"Warm Exec Fixture"}"#,
        ),
        ("com/example/warmexec/Fixture.class", &class_bytes),
    ]);
    std::fs::write(mods_dir.join("warm-exec-fixture.jar"), &jar_bytes).expect("write jar");

    let mut before_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut before_tree);
    assert!(!before_tree.is_empty(), "fixture pack must contain files");

    let opts = DropInOptions {
        bind_override: Some("127.0.0.1:0".to_string()),
        aot_cache_dir: Some(cache_dir.clone()),
        aot_compile_limit: 4,
        sync_content: false,
        ..DropInOptions::default()
    };

    // Boot 1 (Cold): compiles `.o` + `manifest.mchaot`, opens CachedObjectExecutor lazily.
    let server1 = start_dropin_with_options(&pack_dir, opts.clone()).expect("cold boot");
    assert!(
        server1.aot_stats().jars_compiled >= 1,
        "expected >= 1 compiled jar on cold boot, got {:?}",
        server1.aot_stats()
    );
    assert_eq!(
        server1.aot_stats().cache_hits,
        0,
        "cold boot must have 0 cache hits"
    );
    assert!(
        server1.cached_executor_symbols() > 0,
        "cached executor must index manifest symbols after cold boot"
    );
    assert_eq!(
        server1.cached_executor_loaded_objects(),
        0,
        "lazy open must load 0 .o files before first symbol demand"
    );
    assert!(
        server1.cached_executor().is_some(),
        "cached_executor() must be Some after cold boot"
    );
    server1.shutdown();

    let mut after_cold_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut after_cold_tree);
    assert_eq!(
        before_tree, after_cold_tree,
        "pack_dir must remain untouched after cold boot"
    );

    // Boot 2 (Warm Reboot): 100% cache hit, lazy open, direct native execution.
    let server2 = start_dropin_with_options(&pack_dir, opts).expect("warm reboot");
    assert!(
        server2.aot_stats().cache_hits >= 1,
        "warm reboot must hit AOT cache, got {:?}",
        server2.aot_stats()
    );
    assert_eq!(
        server2.aot_stats().cache_hits,
        server2.aot_stats().jars_compiled,
        "warm reboot must be 100% cache hits"
    );
    assert!(
        server2.cached_executor_symbols() > 0,
        "warm reboot must expose manifest symbols"
    );
    assert_eq!(
        server2.cached_executor_loaded_objects(),
        0,
        "warm reboot must stay lazy (0 loaded objects) prior to symbol call"
    );

    {
        let exec_arc = server2
            .cached_executor()
            .expect("warm reboot cached_executor must be Some");
        let mut exec = exec_arc.lock().expect("lock cached executor");

        // Invoke compiled arithmetic method directly from disk `.o`.
        // SAFETY: `com/example/warmexec/Fixture::add` compiles to
        // `extern "C" fn(*mut u8, i32, i32) -> i32`.
        let sum = unsafe {
            exec.call_ctx_i32_arg2(
                "com/example/warmexec/Fixture::add",
                std::ptr::null_mut(),
                19,
                23,
            )
        }
        .expect("execute cached add(19, 23)");
        assert_eq!(sum, 42, "add(19, 23) must return exact 42");
        assert_eq!(
            exec.loaded_object_count(),
            1,
            "invoking first symbol must lazily load exactly 1 .o"
        );

        // Invoke compiled host-hook method (HOOK_BE_MARK_DIRTY = 562) against live McRuntime.
        let mut runtime = McRuntime::new();
        let rt_ptr = (&mut runtime as *mut McRuntime).cast::<()>();
        let pos_handle = mchyper_blockpos_new(rt_ptr, 4, -2);
        assert!(pos_handle >= 1, "BlockPos handle must be valid");
        // SAFETY: `com/example/warmexec/Fixture::bumpDirty` compiles to
        // `extern "C" fn(*mut u8, i32) -> i32`.
        let v1 = unsafe {
            exec.call_ctx_i32_arg1(
                "com/example/warmexec/Fixture::bumpDirty",
                rt_ptr.cast::<u8>(),
                pos_handle,
            )
        }
        .expect("execute cached bumpDirty #1");
        let v2 = unsafe {
            exec.call_ctx_i32_arg1(
                "com/example/warmexec/Fixture::bumpDirty",
                rt_ptr.cast::<u8>(),
                pos_handle,
            )
        }
        .expect("execute cached bumpDirty #2");
        assert_eq!(v1, 1, "first dirty mark returns version 1");
        assert_eq!(v2, 2, "second dirty mark returns version 2");
        assert_eq!(
            runtime
                .energy_fluid_table
                .get_version(BlockPos::new(4, 64, -2)),
            2
        );
    }

    assert_eq!(
        server2.cached_executor_loaded_objects(),
        1,
        "server2.cached_executor_loaded_objects() must report 1 after execution"
    );

    server2.shutdown();

    let mut after_warm_tree = BTreeMap::new();
    snapshot_dir_tree(&pack_dir, &pack_dir, &mut after_warm_tree);
    assert_eq!(
        before_tree, after_warm_tree,
        "pack_dir must remain 100% untouched across both boots"
    );

    let _cleanup = std::fs::remove_dir_all(&root);
}

#[test]
fn build_mc_hook_symbol_table_binds_core_and_extended_hooks() {
    let table = build_mc_hook_symbol_table();

    let assert_hook_range = |ids: &[u32], group: &str| {
        for &id in ids {
            let sym = format!("mchyper_hook_{id}");
            let ptr = table
                .get(&sym)
                .unwrap_or_else(|| panic!("missing {group} hook `{sym}`"));
            assert!(!ptr.is_null(), "{group} hook `{sym}` pointer is null");
        }
    };

    // Core list hooks (1..=5), indexed list hooks (101..=105), world hooks (201..=203).
    assert_hook_range(&[1, 2, 3, 4, 5], "core list");
    assert_hook_range(&[101, 102, 103, 104, 105], "indexed list");
    assert_hook_range(&[201, 202, 203], "core world");

    // MC thunk hooks (301..=334) and Server Map opt hooks (402..=411).
    assert_hook_range(
        &[
            301, 302, 303, 310, 311, 312, 313, 314, 315, 320, 321, 322, 323, 330, 331, 332, 333,
            334,
        ],
        "mc_thunks",
    );
    assert_hook_range(
        &[402, 403, 404, 405, 406, 407, 408, 409, 410, 411],
        "opt_hooks",
    );

    // Extended stdlib (501..=515).
    assert_hook_range(
        &[501, 502, 503, 504, 505, 510, 511, 512, 513, 514, 515],
        "stdlib",
    );

    // Item/world capability (520..=532).
    assert_hook_range(
        &[520, 521, 525, 526, 527, 528, 529, 530, 531, 532],
        "capability",
    );

    // Energy, fluid, redstone, and BlockEntity dirty-wake (540..=563).
    assert_hook_range(
        &[
            540, 541, 542, 543, 544, 545, 550, 551, 552, 553, 554, 555, 560, 561, 562, 563,
        ],
        "energy/fluid/redstone",
    );
}
