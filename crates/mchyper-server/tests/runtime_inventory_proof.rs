//! Proof tests for `runtime_inventory` — the Convert-Once upfront whole-classpath
//! scanner (exact `ACC_NATIVE` leaf discovery, `data/**` JSON asset inventory,
//! reflection/`Unsafe`/`MethodHandles` footprint, and `mod_shims.rs` redundancy audit).

use mchyper_server::runtime_inventory::{
    RuntimeInventoryOptions, format_runtime_inventory_report,
    is_irreducible_native_boundary_owner, run_runtime_inventory,
};

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let len = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Builds a synthetic class with configurable methods (`(name, desc, access_flags)`)
/// and optional external `Methodref` calls.
fn build_class_with_methods(
    this_class: &str,
    methods: &[(&str, &str, u16)],
    method_refs: &[(&str, &str, &str)],
) -> Vec<u8> {
    let mut cp: Vec<Vec<u8>> = Vec::new();
    let add_utf8 = |cp: &mut Vec<Vec<u8>>, s: &str| -> u16 {
        let mut entry = vec![1u8];
        entry.extend_from_slice(&(s.len() as u16).to_be_bytes());
        entry.extend_from_slice(s.as_bytes());
        cp.push(entry);
        cp.len() as u16
    };
    let add_class = |cp: &mut Vec<Vec<u8>>, name: &str| -> u16 {
        let u = add_utf8(cp, name);
        let mut entry = vec![7u8];
        entry.extend_from_slice(&u.to_be_bytes());
        cp.push(entry);
        cp.len() as u16
    };

    let this_cls = add_class(&mut cp, this_class);
    let super_cls = add_class(&mut cp, "java/lang/Object");
    let code_attr = add_utf8(&mut cp, "Code");

    let mut method_idx = Vec::new();
    for &(name, desc, flags) in methods {
        let n = add_utf8(&mut cp, name);
        let d = add_utf8(&mut cp, desc);
        method_idx.push((n, d, flags));
    }
    for &(owner, name, desc) in method_refs {
        let cls = add_class(&mut cp, owner);
        let n = add_utf8(&mut cp, name);
        let d = add_utf8(&mut cp, desc);
        let mut nat = vec![12u8];
        nat.extend_from_slice(&n.to_be_bytes());
        nat.extend_from_slice(&d.to_be_bytes());
        cp.push(nat);
        let nat_idx = cp.len() as u16;
        let mut mr = vec![10u8];
        mr.extend_from_slice(&cls.to_be_bytes());
        mr.extend_from_slice(&nat_idx.to_be_bytes());
        cp.push(mr);
    }

    let mut out = Vec::new();
    out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&61u16.to_be_bytes());
    out.extend_from_slice(&((cp.len() + 1) as u16).to_be_bytes());
    for entry in cp {
        out.extend_from_slice(&entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes());
    out.extend_from_slice(&this_cls.to_be_bytes());
    out.extend_from_slice(&super_cls.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // interfaces
    out.extend_from_slice(&0u16.to_be_bytes()); // fields
    out.extend_from_slice(&(method_idx.len() as u16).to_be_bytes());
    for (n, d, flags) in method_idx {
        out.extend_from_slice(&flags.to_be_bytes());
        out.extend_from_slice(&n.to_be_bytes());
        out.extend_from_slice(&d.to_be_bytes());
        if flags & 0x0100 != 0 {
            // native method: 0 attributes
            out.extend_from_slice(&0u16.to_be_bytes());
        } else {
            // concrete method: 1 Code attribute (`return`)
            out.extend_from_slice(&1u16.to_be_bytes());
            out.extend_from_slice(&code_attr.to_be_bytes());
            out.extend_from_slice(&13u32.to_be_bytes());
            out.extend_from_slice(&1u16.to_be_bytes());
            out.extend_from_slice(&1u16.to_be_bytes());
            out.extend_from_slice(&1u32.to_be_bytes());
            out.push(0xB1);
            out.extend_from_slice(&0u16.to_be_bytes());
            out.extend_from_slice(&0u16.to_be_bytes());
        }
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    out
}

#[test]
fn irreducible_native_boundary_excludes_pure_java_mc_and_neoforge() {
    // True OS / IO / Net / Unsafe / Reflection / Hot Chunk Kernel stay native.
    assert!(is_irreducible_native_boundary_owner("java/io/FileInputStream"));
    assert!(is_irreducible_native_boundary_owner("java/nio/file/Files"));
    assert!(is_irreducible_native_boundary_owner("java/lang/reflect/Method"));
    assert!(is_irreducible_native_boundary_owner("sun/misc/Unsafe"));
    assert!(is_irreducible_native_boundary_owner("java/lang/Thread"));
    assert!(is_irreducible_native_boundary_owner("io/netty/channel/epoll/Native"));

    // Pure-Java Minecraft & NeoForge classes MUST be lifted from real JAR bytecode!
    assert!(!is_irreducible_native_boundary_owner("net/minecraft/world/item/ItemStack"));
    assert!(!is_irreducible_native_boundary_owner("net/minecraft/nbt/CompoundTag"));
    assert!(!is_irreducible_native_boundary_owner("net/minecraft/world/level/Level"));
    assert!(!is_irreducible_native_boundary_owner("net/neoforged/neoforge/common/ModConfigSpec"));
    assert!(!is_irreducible_native_boundary_owner("net/neoforged/fml/ModContainer"));
    assert!(!is_irreducible_native_boundary_owner("com/mojang/serialization/Codec"));
}

#[test]
fn runtime_inventory_catalogs_native_leaves_data_assets_and_redundant_shims() {
    let unique = format!(
        "mchyper-runtime-inv-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let root = std::env::temp_dir().join(unique);
    let libs_dir = root.join("libraries");
    let mods_dir = root.join("mods");
    std::fs::create_dir_all(&libs_dir).expect("mkdir libs");
    std::fs::create_dir_all(&mods_dir).expect("mkdir mods");

    // Synthetic Minecraft JAR: pure-Java `CompoundTag` (already shimmed in mod_shims.rs ->
    // MUST be flagged as redundant!) + `data/minecraft/recipe/oak_planks.json` + tag.
    let mc_cls = build_class_with_methods(
        "net/minecraft/nbt/CompoundTag",
        &[("getInt", "(Ljava/lang/String;)I", 0x0001)],
        &[],
    );
    let mc_jar = root.join("mc-server.jar");
    std::fs::write(
        &mc_jar,
        build_stored_zip(&[
            ("net/minecraft/nbt/CompoundTag.class", &mc_cls),
            ("data/minecraft/recipe/oak_planks.json", b"{\"type\":\"minecraft:crafting_shapeless\"}"),
            ("data/minecraft/tags/block/planks.json", b"{\"values\":[\"minecraft:oak_planks\"]}"),
        ]),
    )
    .expect("write mc jar");

    // Synthetic library JAR with 1 real `ACC_NATIVE` method (`0x0109 = public static native`).
    let native_lib_cls = build_class_with_methods(
        "io/netty/channel/epoll/Native",
        &[("epollWait0", "(IJI)I", 0x0109)],
        &[],
    );
    std::fs::write(
        libs_dir.join("netty-epoll.jar"),
        build_stored_zip(&[("io/netty/channel/epoll/Native.class", &native_lib_cls)]),
    )
    .expect("write lib jar");

    // Synthetic mod JAR calling reflection + Unsafe.
    let mod_cls = build_class_with_methods(
        "com/example/mod/Scanner",
        &[("init", "()V", 0x0009)],
        &[
            ("java/lang/Class", "getDeclaredField", "(Ljava/lang/String;)Ljava/lang/reflect/Field;"),
            ("sun/misc/Unsafe", "getObject", "(Ljava/lang/Object;J)Ljava/lang/Object;"),
        ],
    );
    std::fs::write(
        mods_dir.join("sample-mod.jar"),
        build_stored_zip(&[("com/example/mod/Scanner.class", &mod_cls)]),
    )
    .expect("write mod jar");

    let report = run_runtime_inventory(&RuntimeInventoryOptions {
        mc_jars: vec![mc_jar],
        libs_dirs: vec![libs_dir],
        jmod_dirs: Vec::new(),
        pack_dir: Some(root.clone()),
        top_n: 10,
    });

    assert_eq!(report.minecraft.classes_parsed, 1);
    assert_eq!(report.minecraft.native_methods, 0, "pure-Java MC class has 0 ACC_NATIVE leaves");
    assert_eq!(report.libraries.native_methods, 1);
    assert_eq!(
        report.non_jdk_native_methods,
        vec!["io/netty/channel/epoll/Native.epollWait0:(IJI)I".to_string()]
    );
    assert_eq!(report.data_assets.total_data_json_files, 2);
    assert_eq!(report.data_assets.by_namespace_category.get("minecraft:recipe"), Some(&1));
    assert_eq!(report.data_assets.by_namespace_category.get("minecraft:tags/block"), Some(&1));
    assert_eq!(report.mods.reflection_call_sites, 1);
    assert_eq!(report.mods.unsafe_call_sites, 1);
    assert!(
        report.shim_audit.redundant_in_mc_or_libs > 0,
        "CompoundTag in mc-server.jar must flag redundant manual shims in mod_shims.rs"
    );

    let text = format_runtime_inventory_report(&report);
    assert!(text.contains("io/netty/channel/epoll/Native.epollWait0:(IJI)I"));
    assert!(text.contains("net/minecraft/nbt/CompoundTag"));
    let _ = std::fs::remove_dir_all(&root);
}
