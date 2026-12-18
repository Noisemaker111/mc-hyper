//! Proof tests for the whole-pack Pareto gap census (`pack_gap_census`).

use std::path::PathBuf;

use mchyper_jvmrt::platform_loader::discover_pack_class_dirs;
use mchyper_server::pack_gap_census::{
    PackGapOptions, format_gap_census_json, format_gap_census_report, scan_pack_gaps,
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

/// Builds a minimal valid JVM 17 class with one static `()V` method and
/// explicit external `Methodref` entries + optional Utf8 constants.
fn build_minimal_class(
    this_class: &str,
    method_refs: &[(&str, &str, &str)],
    extra_utf8: &[&str],
    code: &[u8],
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
    let code_attr_name = add_utf8(&mut cp, "Code");
    let m_name = add_utf8(&mut cp, "run");
    let m_desc = add_utf8(&mut cp, "()V");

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
    for &s in extra_utf8 {
        let _ = add_utf8(&mut cp, s);
    }

    let mut out = Vec::new();
    out.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&61u16.to_be_bytes()); // Java 17
    out.extend_from_slice(&((cp.len() + 1) as u16).to_be_bytes());
    for entry in cp {
        out.extend_from_slice(&entry);
    }
    out.extend_from_slice(&0x0021u16.to_be_bytes()); // public super
    out.extend_from_slice(&this_cls.to_be_bytes());
    out.extend_from_slice(&super_cls.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // interfaces
    out.extend_from_slice(&0u16.to_be_bytes()); // fields
    out.extend_from_slice(&1u16.to_be_bytes()); // 1 method
    out.extend_from_slice(&0x0009u16.to_be_bytes()); // public static
    out.extend_from_slice(&m_name.to_be_bytes());
    out.extend_from_slice(&m_desc.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes()); // 1 attr: Code
    out.extend_from_slice(&code_attr_name.to_be_bytes());
    let attr_len = (12 + code.len()) as u32;
    out.extend_from_slice(&attr_len.to_be_bytes());
    out.extend_from_slice(&2u16.to_be_bytes()); // max_stack
    out.extend_from_slice(&2u16.to_be_bytes()); // max_locals
    out.extend_from_slice(&(code.len() as u32).to_be_bytes());
    out.extend_from_slice(code);
    out.extend_from_slice(&0u16.to_be_bytes()); // exception table
    out.extend_from_slice(&0u16.to_be_bytes()); // code attrs
    out.extend_from_slice(&0u16.to_be_bytes()); // class attrs
    out
}

#[test]
fn whole_pack_census_ranks_platform_liftable_host_boundary_siblings_and_libs() {
    let unique = format!(
        "mchyper-pack-gap-census-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let root: PathBuf = std::env::temp_dir().join(unique);
    let mods_dir = root.join("mods");
    let libs_dir = root.join("libraries");
    std::fs::create_dir_all(&mods_dir).expect("mkdir mods");
    std::fs::create_dir_all(&libs_dir).expect("mkdir libs");

    // Library jar providing a real pure-Java utility class (`com/example/util/FastMath`).
    let lib_cls = build_minimal_class("com/example/util/FastMath", &[], &[], &[0xB1]);
    let lib_jar = build_stored_zip(&[("com/example/util/FastMath.class", &lib_cls)]);
    std::fs::write(libs_dir.join("platform-util.jar"), lib_jar).expect("write lib jar");

    // Mod A defines a sibling API class and calls FastMath (in libs),
    // Files.exists (host I/O) and System.nanoTime (registered tick clock),
    // Level.getCapability + ModContainer.registerConfig (pure-Java platform-liftable!),
    // client renderer (client-only), and registers a server config (`SubPack/general.toml`).
    let mod_a_cls = build_minimal_class(
        "mod/alpha/AlphaApi",
        &[
            ("com/example/util/FastMath", "clamp", "(III)I"),
            ("java/nio/file/Files", "exists", "(Ljava/lang/Object;)Z"),
            ("java/lang/System", "nanoTime", "()J"),
            (
                "net/minecraft/world/level/Level",
                "getCapability",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
            ),
            ("net/minecraft/client/Minecraft", "getInstance", "()Ljava/lang/Object;"),
            (
                "net/neoforged/fml/ModContainer",
                "registerConfig",
                "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/String;)V",
            ),
        ],
        &["SubPack/general.toml", "SubPack/client.toml"],
        &[0xB1], // return
    );
    std::fs::write(
        mods_dir.join("alpha.jar"),
        build_stored_zip(&[("mod/alpha/AlphaApi.class", &mod_a_cls)]),
    )
    .expect("write alpha.jar");

    // Mod B calls sibling `mod/alpha/AlphaApi`, the same FastMath class (so
    // FastMath unlocks 2 mods!), and an unsupported opcode (`0xA8` jsr).
    let mod_b_cls = build_minimal_class(
        "mod/beta/BetaWorker",
        &[
            ("mod/alpha/AlphaApi", "run", "()V"),
            ("com/example/util/FastMath", "lerp", "(FFF)F"),
            ("com/example/missing/RareHelper", "ping", "()V"),
        ],
        &[],
        &[0xA8, 0x00, 0x03, 0xB1], // jsr +3; return
    );
    std::fs::write(
        mods_dir.join("beta.jar"),
        build_stored_zip(&[("mod/beta/BetaWorker.class", &mod_b_cls)]),
    )
    .expect("write beta.jar");

    let census = scan_pack_gaps(
        &root,
        &PackGapOptions {
            libs_dirs: vec![libs_dir],
            top_n: 10,
        },
    )
    .expect("scan pack gaps");

    assert_eq!(census.jars_scanned, 2);
    assert_eq!(census.jars_failed, 0);
    assert_eq!(census.classes_parsed, 2);
    assert_eq!(census.pack_defined_classes, 2);
    assert_eq!(census.lib_indexed_classes, 1);
    assert_eq!(census.refs_pack_sibling, 1, "Beta -> AlphaApi must resolve as sibling");
    assert_eq!(census.refs_client_only, 1, "Minecraft client call must be excluded from server gaps");
    assert_eq!(census.refs_shimmed, 1, "System.nanoTime resolves to the registered tick clock");
    assert_eq!(census.refs_thin_host_boundary, 1);
    assert_eq!(census.top_host_boundary_methods[0].key, "java/nio/file/Files.exists:(Ljava/lang/Object;)Z");
    assert_eq!(
        census.refs_platform_liftable, 5,
        "FastMath x2 + RareHelper x1 + Level.getCapability + ModContainer.registerConfig (pure-Java MC/NeoForge are liftable!)"
    );
    assert_eq!(census.refs_platform_liftable_in_libs, 2, "FastMath is present in --libs");

    assert_eq!(census.top_liftable_classes[0].key, "com/example/util/FastMath");
    assert_eq!(census.top_liftable_classes[0].mods_unlocked, 2);
    assert!(census.top_liftable_classes[0].present_in_libs);

    assert_eq!(census.top_unsupported_opcodes.len(), 1);
    assert_eq!(census.top_unsupported_opcodes[0].key, "0xA8 jsr");
    assert_eq!(census.top_unsupported_opcodes[0].mods_unlocked, 1);

    assert_eq!(census.handshake.config_register_mods, 1);
    assert_eq!(
        census.handshake.extracted_toml_literals,
        vec!["SubPack/general.toml".to_owned()],
        "client.toml must be filtered out while server toml is kept"
    );

    let report = format_gap_census_report(&census);
    assert!(report.contains("[in-libs]"), "report must flag liftable lib classes: {report}");
    assert!(report.contains("0xA8 jsr"), "report must show unsupported opcode: {report}");

    let json = format_gap_census_json(&census);
    assert!(json.contains("\"jars_scanned\":2"));
    assert!(json.contains("\"refs_platform_liftable_in_libs\":2"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn nested_jarjar_classes_index_as_pack_siblings_and_jmod_libs_are_indexed() {
    let unique = format!(
        "mchyper-pack-gap-census-jarjar-jmod-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let root: PathBuf = std::env::temp_dir().join(unique);
    let mods_dir = root.join("mods");
    let libs_dir = root.join("libraries");
    std::fs::create_dir_all(&mods_dir).expect("mkdir mods");
    std::fs::create_dir_all(&libs_dir).expect("mkdir libs");

    // Nested Jar-in-Jar library class defined only inside the outer mod jar.
    let inner_cls = build_minimal_class("mod/bundled/InnerApi", &[], &[], &[0xB1]);
    // The second nested entry has deliberately invalid class bytes: a
    // central-directory-only scan still indexes its name without ever
    // decompressing or parsing nested `.class` payloads.
    let inner_jar = build_stored_zip(&[
        ("mod/bundled/InnerApi.class", &inner_cls),
        ("mod/bundled/UnparsedMarker.class", &[0x00, 0x01, 0x02]),
    ]);

    // Outer mod defines its own class and bundles the inner jar. Its own call
    // into the bundled class must resolve locally (not as an unindexed gap).
    let outer_cls = build_minimal_class(
        "mod/alpha/OuterMod",
        &[("mod/bundled/InnerApi", "run", "()V")],
        &[],
        &[0xB1],
    );
    std::fs::write(
        mods_dir.join("alpha.jar"),
        build_stored_zip(&[
            ("mod/alpha/OuterMod.class", &outer_cls),
            ("META-INF/jarjar/inner.jar", &inner_jar),
        ]),
    )
    .expect("write alpha.jar");

    // A second mod references the class from inside `alpha.jar`'s nested jar,
    // plus a class present only in a `.jmod` library archive.
    let beta_cls = build_minimal_class(
        "mod/beta/BetaConsumer",
        &[
            ("mod/bundled/InnerApi", "run", "()V"),
            ("com/example/jmod/JmodUtil", "ping", "()V"),
        ],
        &[],
        &[0xB1],
    );
    std::fs::write(
        mods_dir.join("beta.jar"),
        build_stored_zip(&[("mod/beta/BetaConsumer.class", &beta_cls)]),
    )
    .expect("write beta.jar");

    // `.jmod` archive with the standard 4-byte `JM` header prefix and
    // `classes/<name>.class` entry layout.
    let jmod_cls = build_minimal_class("com/example/jmod/JmodUtil", &[], &[], &[0xB1]);
    let jmod_zip = build_stored_zip(&[
        ("classes/com/example/jmod/JmodUtil.class", &jmod_cls),
        ("lib/empty", &[0u8; 4]),
    ]);
    let mut jmod_bytes = vec![b'J', b'M', 0x01, 0x00];
    jmod_bytes.extend_from_slice(&jmod_zip);
    std::fs::write(libs_dir.join("platform.jmod"), jmod_bytes).expect("write jmod");

    let census = scan_pack_gaps(
        &root,
        &PackGapOptions {
            libs_dirs: vec![libs_dir],
            top_n: 10,
        },
    )
    .expect("scan pack gaps");

    assert_eq!(census.jars_scanned, 2);
    assert_eq!(
        census.pack_defined_classes, 4,
        "outer + two nested jar class names + beta classes"
    );
    assert_eq!(
        census.classes_skipped, 0,
        "nested jar class names must be read from ZIP central directories without parsing class bytes"
    );
    assert_eq!(census.refs_pack_sibling, 1, "Beta -> nested InnerApi must resolve as sibling");
    assert_eq!(
        census.refs_platform_liftable, 1,
        "only JmodUtil remains a liftable platform ref"
    );
    assert_eq!(
        census.refs_platform_liftable_in_libs, 1,
        "JMOD classes/* entries must be indexed into --libs"
    );
    assert_eq!(census.lib_indexed_classes, 1);
    assert_eq!(census.top_liftable_classes[0].key, "com/example/jmod/JmodUtil");
    assert!(census.top_liftable_classes[0].present_in_libs);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn repeatable_libs_dirs_index_jar_and_jmod_classes_and_discover_dirs_in_order() {
    let unique = format!(
        "mchyper-pack-gap-census-multi-libs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let root: PathBuf = std::env::temp_dir().join(unique);
    let mods_dir = root.join("mods");
    let pack_libraries = root.join("libraries");
    let libs_jar_dir = root.join("neoforge-libs");
    let libs_jmod_dir = root.join("jdk-jmods");
    let extra_dir = root.join("extra-libs");
    let missing_dir = root.join("does-not-exist");
    for dir in [
        &mods_dir,
        &pack_libraries,
        &libs_jar_dir,
        &libs_jmod_dir,
        &extra_dir,
    ] {
        std::fs::create_dir_all(dir).expect("mkdir");
    }

    // First `--libs` directory: a plain `.jar` library class.
    let jar_lib_cls = build_minimal_class("com/example/lib/JarLib", &[], &[], &[0xB1]);
    std::fs::write(
        libs_jar_dir.join("platform-lib.jar"),
        build_stored_zip(&[("com/example/lib/JarLib.class", &jar_lib_cls)]),
    )
    .expect("write lib jar");

    // Second `--libs` directory: a `.jmod` archive providing a JDK class.
    let jmod_cls = build_minimal_class("java/util/JmodOnly", &[], &[], &[0xB1]);
    let jmod_zip = build_stored_zip(&[
        ("classes/java/util/JmodOnly.class", &jmod_cls),
        ("lib/empty", &[0u8; 4]),
    ]);
    let mut jmod_bytes = vec![b'J', b'M', 0x01, 0x00];
    jmod_bytes.extend_from_slice(&jmod_zip);
    std::fs::write(libs_jmod_dir.join("java.base.jmod"), jmod_bytes).expect("write jmod");

    // Mod references both library classes plus a JDK class absent from jmods.
    let mod_cls = build_minimal_class(
        "mod/alpha/Consumer",
        &[
            ("com/example/lib/JarLib", "run", "()V"),
            ("java/util/JmodOnly", "value", "()I"),
            ("java/util/MissingJdk", "value", "()I"),
        ],
        &[],
        &[0xB1],
    );
    std::fs::write(
        mods_dir.join("consumer.jar"),
        build_stored_zip(&[("mod/alpha/Consumer.class", &mod_cls)]),
    )
    .expect("write consumer.jar");

    let census = scan_pack_gaps(
        &root,
        &PackGapOptions {
            libs_dirs: vec![libs_jar_dir.clone(), libs_jmod_dir.clone()],
            top_n: 10,
        },
    )
    .expect("scan pack gaps");

    assert_eq!(census.lib_indexed_classes, 2, "classes from both --libs dirs");
    assert_eq!(census.jmod_indexed_classes, 1, "only the .jmod class");
    assert_eq!(census.refs_platform_liftable, 1);
    assert_eq!(census.refs_platform_liftable_in_libs, 1);
    assert_eq!(census.refs_jdk_stdlib, 2);
    assert_eq!(census.refs_jdk_stdlib_in_jmods, 1);
    assert_eq!(census.top_liftable_classes[0].key, "com/example/lib/JarLib");
    assert!(census.top_liftable_classes[0].present_in_libs);
    let jmod_row = census
        .top_jdk_stdlib_methods
        .iter()
        .find(|row| row.key.starts_with("java/util/JmodOnly."))
        .expect("JmodOnly JDK row");
    assert!(jmod_row.present_in_libs);
    let missing_row = census
        .top_jdk_stdlib_methods
        .iter()
        .find(|row| row.key.starts_with("java/util/MissingJdk."))
        .expect("MissingJdk JDK row");
    assert!(!missing_row.present_in_libs);

    let report = format_gap_census_report(&census);
    assert!(report.contains("jmod_classes=1"), "report: {report}");
    assert!(report.contains("jdk_in_jmods"), "report: {report}");
    assert!(report.contains("in_jmods=1 missing=1"), "report: {report}");
    let json = format_gap_census_json(&census);
    assert!(json.contains("\"jmod_indexed_classes\":1"));
    assert!(json.contains("\"refs_jdk_stdlib_in_jmods\":1"));

    // Auto-discovery order: pack mods/, pack libraries/, then extras in order,
    // skipping missing paths and deduplicating repeated directories.
    let discovered = discover_pack_class_dirs(
        &root,
        &[
            extra_dir.clone(),
            missing_dir.clone(),
            pack_libraries.clone(),
            libs_jar_dir.clone(),
            extra_dir.clone(),
            libs_jmod_dir.clone(),
        ],
    );
    assert_eq!(
        discovered,
        vec![
            mods_dir.clone(),
            pack_libraries.clone(),
            extra_dir.clone(),
            libs_jar_dir.clone(),
            libs_jmod_dir.clone(),
        ]
    );

    let empty_pack = root.join("empty-pack");
    std::fs::create_dir_all(&empty_pack).expect("mkdir empty pack");
    let discovered_without_pack_dirs =
        discover_pack_class_dirs(&empty_pack, &[missing_dir, extra_dir.clone()]);
    assert_eq!(discovered_without_pack_dirs, vec![extra_dir]);

    let _ = std::fs::remove_dir_all(&root);
}
