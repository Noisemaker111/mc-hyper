//! Proof tests for pure-Rust mod dependency extraction and deterministic
//! topological load-order resolution (`mchyper_mmt::dep_graph`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_mmt::dep_graph::{
    DepGraphReport, DepOrdering, DepRelation, ModDepEdge, ModNode, analyze_pack_dependency_graph,
    parse_fabric_mod_json, parse_mcmod_info, parse_mods_toml, resolve_mod_load_order,
};

// ------------------------------------------------------------ stored zip builder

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

fn temp_root(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("mchyper-dep-graph-{tag}-{}-{nanos}", std::process::id()))
}

fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else if let Ok(bytes) = fs::read(&path) {
                let rel = path.strip_prefix(base).unwrap_or(&path).to_path_buf();
                out.insert(rel, bytes);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn edge(target_id: &str, relation: DepRelation, ordering: DepOrdering) -> ModDepEdge {
    ModDepEdge {
        target_id: target_id.to_string(),
        relation,
        ordering,
    }
}

fn node(mod_id: &str, deps: Vec<ModDepEdge>) -> ModNode {
    ModNode {
        mod_id: mod_id.to_string(),
        version: "1.0.0".to_string(),
        provides: Vec::new(),
        deps,
    }
}

#[test]
fn topological_order_missing_dep_incompatibility_and_cycle_detection() {
    // 1. Diamond graph with BEFORE/AFTER constraints + built-in platform deps.
    // Deliberately pass nodes in reverse alphabetical order to prove BTreeSet determinism.
    let diamond = vec![
        node(
            "top",
            vec![
                edge("mid_b", DepRelation::Required, DepOrdering::After),
                edge("mid_a", DepRelation::Required, DepOrdering::After),
            ],
        ),
        node(
            "mid_b",
            vec![edge("base", DepRelation::Required, DepOrdering::After)],
        ),
        node(
            "mid_a",
            vec![edge("base", DepRelation::Optional, DepOrdering::After)],
        ),
        node(
            "base",
            vec![
                edge("minecraft", DepRelation::Required, DepOrdering::None),
                edge("neoforge", DepRelation::Required, DepOrdering::None),
                edge("mid_a", DepRelation::Optional, DepOrdering::Before),
            ],
        ),
    ];
    let diamond_report = resolve_mod_load_order(&diamond);
    assert!(
        diamond_report.is_healthy(),
        "healthy diamond should report is_healthy() == true: {diamond_report:?}"
    );
    assert_eq!(diamond_report.total_mods, 4);
    assert_eq!(diamond_report.total_edges, 7);
    assert_eq!(
        diamond_report.boot_order,
        vec!["base", "mid_a", "mid_b", "top"]
    );

    // 2. Missing required dependency fails closed.
    let missing = vec![
        node(
            "alpha",
            vec![edge("ghost_lib", DepRelation::Required, DepOrdering::After)],
        ),
        node(
            "beta",
            vec![edge("optional_ghost", DepRelation::Optional, DepOrdering::None)],
        ),
    ];
    let missing_report = resolve_mod_load_order(&missing);
    assert!(!missing_report.is_healthy());
    assert_eq!(
        missing_report.missing_required,
        vec![("alpha".to_string(), "ghost_lib".to_string())]
    );

    // 3. Incompatible / breaks conflict fails closed.
    let incompat = vec![
        node(
            "mod_x",
            vec![edge("mod_y", DepRelation::Incompatible, DepOrdering::None)],
        ),
        node("mod_y", vec![]),
    ];
    let incompat_report = resolve_mod_load_order(&incompat);
    assert!(!incompat_report.is_healthy());
    assert_eq!(
        incompat_report.incompatibilities,
        vec![("mod_x".to_string(), "mod_y".to_string())]
    );

    // 4. Cycle (a -> b -> a) fails closed and reports cycle nodes.
    let cycle = vec![
        node("a", vec![edge("b", DepRelation::Required, DepOrdering::After)]),
        node("b", vec![edge("a", DepRelation::Required, DepOrdering::After)]),
        node("independent", vec![]),
    ];
    let cycle_report = resolve_mod_load_order(&cycle);
    assert!(!cycle_report.is_healthy());
    assert_eq!(
        cycle_report.cycle_nodes,
        vec!["a".to_string(), "b".to_string()]
    );
    assert_eq!(cycle_report.boot_order, vec!["independent".to_string()]);
}

#[test]
fn synthetic_jar_neoforge_toml_and_fabric_json_extraction() {
    let root = temp_root("synthetic");
    let pack_dir = root.join("pack");
    let mods_dir = pack_dir.join("mods");
    fs::create_dir_all(&mods_dir).expect("create synthetic mods dir");

    // Jar 1: NeoForge jar with multi-line description, provides alias, and built-in deps.
    let jar_core_toml = r#"
modLoader = "javafml"
loaderVersion = "[4,)"

[[mods]]
modId = "zeta_core"
version = "2.1.0"
provides = ["zeta_api"]
description = '''
Core library.
Fake text inside description: [[dependencies.zeta_core]] modId="fake"
'''

[[dependencies.zeta_core]]
modId = "neoforge"
type = "required"
ordering = "NONE"

[[dependencies.zeta_core]]
modId = "minecraft"
type = "required"
ordering = "NONE"
"#;
    fs::write(
        mods_dir.join("zeta-core.jar"),
        build_stored_jar(&[("META-INF/neoforge.mods.toml", jar_core_toml.as_bytes())]),
    )
    .expect("write zeta-core.jar");

    // Jar 2: Fabric jar depending on the provided alias `zeta_api` (alphabetically earlier ID!).
    let jar_fabric_json = r#"{
  "schemaVersion": 1,
  "id": "alpha_fabric",
  "version": "1.0.0",
  "provides": ["alpha_alias"],
  "depends": {
    "fabricloader": ">=0.15.0",
    "zeta_api": ">=2.0.0"
  },
  "suggests": {
    "optional_companion": "*"
  }
}"#;
    fs::write(
        mods_dir.join("alpha-fabric.jar"),
        build_stored_jar(&[("fabric.mod.json", jar_fabric_json.as_bytes())]),
    )
    .expect("write alpha-fabric.jar");

    // Jar 3: NeoForge addon depending on `alpha_fabric` (`ordering = "AFTER"`) and `zeta_core` (`ordering = "AFTER"`).
    let jar_addon_toml = r#"
[[mods]]
modId = "omega_addon"
version = "0.9.0"

[[dependencies.omega_addon]]
modId = "alpha_fabric"
type = "required"
ordering = "AFTER"

[[dependencies.omega_addon]]
modId = "zeta_core"
type = "required"
ordering = "AFTER"
"#;
    fs::write(
        mods_dir.join("omega-addon.jar"),
        build_stored_jar(&[("META-INF/neoforge.mods.toml", jar_addon_toml.as_bytes())]),
    )
    .expect("write omega-addon.jar");

    // Direct parser sanity check for legacy mcmod.info as well.
    let legacy = parse_mcmod_info(
        r#"[{"modid":"legacy_mod","version":"1.0","requiredMods":["Forge","baubles@[1.5,)"],"dependencies":["after:jei"]}]"#,
    );
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0].mod_id, "legacy_mod");
    assert_eq!(legacy[0].deps.len(), 3);
    assert_eq!(parse_mods_toml(jar_core_toml).len(), 1);
    assert!(parse_fabric_mod_json(jar_fabric_json).is_some());

    let before = snapshot_tree(&pack_dir);
    let report = analyze_pack_dependency_graph(&pack_dir).expect("analyze synthetic pack");
    let after = snapshot_tree(&pack_dir);

    assert_eq!(
        before, after,
        "analyze_pack_dependency_graph must be strictly read-only"
    );
    assert!(
        report.is_healthy(),
        "synthetic pack must be healthy: {report:?}"
    );
    assert_eq!(report.total_mods, 3);
    assert_eq!(report.total_edges, 7);
    assert_eq!(
        report.boot_order,
        vec![
            "zeta_core".to_string(),
            "alpha_fabric".to_string(),
            "omega_addon".to_string()
        ]
    );

    fs::remove_dir_all(&root).expect("cleanup synthetic pack");
}

fn print_real_pack_report(pack_label: &str, report: &DepGraphReport) {
    println!(
        "dep_graph: pack={} mods={} edges={} ordered={} missing={} cycles={} elapsed_ms={}",
        pack_label,
        report.total_mods,
        report.total_edges,
        report.boot_order.len(),
        report.missing_required.len(),
        report.cycle_nodes.len(),
        report.elapsed_ms,
    );
}

#[test]
fn real_atm10_and_rlcraft_pack_dependency_graph_proof() {
    let packs = [
        ("atm10-8.7", PathBuf::from("/srv/t3/.mmt/packs/atm10-8.7/server")),
        ("rlcraft-2.9.3", PathBuf::from("/srv/t3/.mmt/packs/rlcraft-2.9.3/server")),
    ];

    for (label, pack_dir) in &packs {
        if !pack_dir.is_dir() {
            eprintln!(
                "skipping real pack dep_graph proof for {label}: {} not present",
                pack_dir.display()
            );
            continue;
        }
        let report = analyze_pack_dependency_graph(pack_dir)
            .unwrap_or_else(|e| panic!("analyze_pack_dependency_graph failed for {label}: {e}"));
        print_real_pack_report(label, &report);
        assert!(report.total_mods > 0, "{label} should discover mods");
        assert!(!report.boot_order.is_empty(), "{label} should resolve boot_order");
        assert!(report.total_edges > 0, "{label} should extract dependency edges");
    }
}

#[test]
fn fabric_server_selects_declared_classes_and_rejects_unhandled_adapters() {
    use mchyper_mmt::dep_graph::fabric_server;
    let plan = |json: &str| fabric_server(&build_stored_jar(&[("fabric.mod.json", json.as_bytes())]));
    let common = plan(r#"{"entrypoints":{"main":["a.First", {"value":"a.Second","adapter":"default"}],"client":["c.Only"],"server":["s.Dedicated"]}}"#)
        .unwrap().unwrap();
    assert_eq!(common.main, ["a/First", "a/Second"]);
    assert_eq!(common.server, ["s/Dedicated"]);
    assert!(!common.client_only);
    let client = plan(r#"{"environment":"client","entrypoints":{"main":["c.Only"]}}"#)
        .unwrap().unwrap();
    assert!(client.client_only && client.main.is_empty());
    for bad in [
        r#"{"entrypoints":{"main":["a.Method::init"]}}"#,
        r#"{"entrypoints":{"server":[{"value":"b.Start","adapter":"unknown"}]}}"#,
        r#"{"entrypoints":[]}"#,
    ] {
        assert!(plan(bad).is_err());
    }
    assert!(fabric_server(&build_stored_jar(&[
        ("fabric.mod.json", b"{}"),
        ("META-INF/neoforge.mods.toml", b""),
    ])).unwrap().is_none());
}
