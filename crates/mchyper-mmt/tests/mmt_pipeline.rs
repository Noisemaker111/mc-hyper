//! Real-corpus pipeline tests: the shipped `map/atm10-8.7.jsonl`, the
//! multi-version/multi-loader bridge, and the IR optimizer end to end.

use std::collections::HashSet;
use std::path::PathBuf;

use mchyper_core::ShapeHash;
use mchyper_ir::{IrFunc, IrInst, IrOp, IrType};
use mchyper_mmt::loader::{
    detect_mod_descriptor, McVersion, MmtBridgeTable, MmtHookId, ModLoader,
};
use mchyper_mmt::map_jsonl::{parse_shape_hash_hex, ServerMapCorpus};
use mchyper_mmt::optimize::optimize_func;
use mchyper_mmt::FixFamily;

fn corpus_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../map/atm10-8.7.jsonl")
}

fn shape_hash_hex(line: &str) -> Option<String> {
    let start = line.find("\"shapeHash\":\"")? + "\"shapeHash\":\"".len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_string())
}

#[test]
fn real_atm10_corpus_loads_and_fails_closed() {
    let path = corpus_path();
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    // `../../map/...` per the brief, resolved from this crate's dir.
    assert!(text.lines().count() >= 2000);

    let corpus = ServerMapCorpus::from_jsonl(&text).expect("real corpus parses");
    let stats = corpus.stats();
    assert!(stats.total_rows >= 2000, "total_rows={}", stats.total_rows);
    assert!(stats.enabled_rows >= 300, "enabled_rows={}", stats.enabled_rows);
    assert!(corpus.rows().len() == stats.total_rows);

    // Independent scan of the raw file: collect enabled F1 hashes and
    // found hashes that are not also enabled (fail-closed disjoint set).
    let mut enabled_f1: Vec<String> = Vec::new();
    let mut enabled_hex: HashSet<String> = HashSet::new();
    let mut found_hex: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Some(hash) = shape_hash_hex(line) else {
            continue;
        };
        if line.contains("\"status\":\"fixed\"") || line.contains("\"status\":\"proven\"") {
            enabled_hex.insert(hash.clone());
            if line.contains("\"finder\":\"F1\"") {
                enabled_f1.push(hash);
            }
        } else if line.contains("\"status\":\"found\"") {
            found_hex.push(hash);
        }
    }
    assert!(!enabled_f1.is_empty(), "raw file has enabled F1 rows");

    let f1_hex = &enabled_f1[0];
    let shape = parse_shape_hash_hex(f1_hex).expect("real shapeHash parses");
    let row = corpus
        .lookup(&shape)
        .unwrap_or_else(|| panic!("enabled F1 shape {f1_hex} must look up"));
    assert_eq!(row.family, FixFamily::F1IndexedList);
    assert!(row.family.is_proven());
    assert!(row.matches_shape(&shape));
    assert!(mchyper_mmt::matches_shape(row, &shape));

    // A "found" (unfixed) row fails closed, as does the zero hash.
    let found = found_hex
        .iter()
        .find(|h| !enabled_hex.contains(*h))
        .expect("a found hash disjoint from enabled set");
    let found_shape = parse_shape_hash_hex(found).expect("found hash parses");
    assert!(corpus.lookup(&found_shape).is_none(), "found row {found} must fail closed");
    assert!(corpus.lookup(&ShapeHash::ZERO).is_none());
}

#[test]
fn multi_version_multi_loader_abstraction() {
    // --- Descriptor detection -------------------------------------------
    let neo = detect_mod_descriptor(&[(
        "META-INF/neoforge.mods.toml",
        "modLoader=\"javafml\"\n[[mods]]\nmodId=\"example_neo\"\nversion=\"1.2.3\"\n[mixin]\nconfig=\"example_neo.mixins.json\"\n",
    )]);
    assert_eq!(neo.loader, ModLoader::NeoForge);
    assert_eq!(neo.id, "example_neo");
    assert_eq!(neo.version, "1.2.3");
    assert_eq!(neo.target_mc, McVersion::Other(String::new()), "no mc string: {:?}", neo.target_mc);

    let forge = detect_mod_descriptor(&[(
        "META-INF/mods.toml",
        "modLoader=\"javafml\"\nloaderVersion=\"[47,)\"\n[[mods]]\nmodId=\"example_forge\"\nversion=\"4.5.6\"\n",
    )]);
    assert_eq!(forge.loader, ModLoader::Forge);
    assert_eq!(forge.id, "example_forge");

    let fabric = detect_mod_descriptor(&[(
        "fabric.mod.json",
        "{\"id\":\"example_fabric\",\"version\":\"0.1.0\",\"depends\":{\"minecraft\":\"1.21.1\"},\"mixins\":[\"example_fabric.mixins.json\"]}",
    )]);
    assert_eq!(fabric.loader, ModLoader::Fabric);
    assert_eq!(fabric.id, "example_fabric");
    assert_eq!(fabric.target_mc, McVersion::V1_21_1);
    assert_eq!(fabric.mixin_configs, vec!["example_fabric.mixins.json".to_string()]);

    let legacy = detect_mod_descriptor(&[(
        "mcmod.info",
        "[{\"modid\":\"old_forge\",\"version\":\"1.0\",\"mcversion\":\"1.12.2\"}]",
    )]);
    assert_eq!(legacy.loader, ModLoader::Forge);
    assert_eq!(legacy.id, "old_forge");
    assert_eq!(legacy.target_mc, McVersion::V1_12_2);

    let java = detect_mod_descriptor(&[(
        "src/main/java/com/example/ExampleMod.java",
        "package com.example;\n@Mod(\"java_source_mod\")\npublic class ExampleMod {}\n",
    )]);
    assert_eq!(java.loader, ModLoader::SourceOnly);
    assert_eq!(java.id, "java_source_mod");

    let java2 = detect_mod_descriptor(&[(
        "src/main/java/com/example/ExampleMod.java",
        "@Mod(modid = \"named_mod\", version = \"2.0\")\npublic class ExampleMod {}\n",
    )]);
    assert_eq!(java2.loader, ModLoader::SourceOnly);
    assert_eq!(java2.id, "named_mod");
    assert_eq!(java2.version, "2.0");

    // --- Bridge: one hook across versions/loaders -----------------------
    let table = MmtBridgeTable::new();
    let cases: [(McVersion, ModLoader, &str, &str); 4] = [
        (McVersion::V1_7_10, ModLoader::Forge, "net/minecraft/world/World", "getBlock"),
        (McVersion::V1_20_1, ModLoader::Forge, "net/minecraft/world/level/Level", "getBlockState"),
        (McVersion::V1_21_1, ModLoader::NeoForge, "net/minecraft/world/level/Level", "getBlockState"),
        (McVersion::V1_21_1, ModLoader::Fabric, "net/minecraft/world/level/World", "getBlockState"),
    ];
    for (mc, loader, owner, method) in &cases {
        assert_eq!(
            table.resolve(mc, *loader, owner, method),
            Some(MmtHookId::WorldGetBlockState),
            "{mc:?}/{loader:?} {owner}::{method}"
        );
    }
    // JDK collection contracts unify across versions too.
    for mc in [McVersion::V1_7_10, McVersion::V1_20_1, McVersion::V1_21_1] {
        assert_eq!(
            table.resolve(&mc, ModLoader::Forge, "java/util/List", "contains(Ljava/lang/Object;)Z"),
            Some(MmtHookId::ListIndexedContains)
        );
        assert_eq!(
            table.resolve(&mc, ModLoader::Fabric, "java/util/List", "indexOf"),
            Some(MmtHookId::ListIndexedIndexOf)
        );
    }
    assert_eq!(McVersion::parse("1.21.1").protocol_hint(), Some(767));
    assert_eq!(McVersion::parse("1.7.10").protocol_hint(), Some(5));
}

#[test]
fn ir_optimizer_folds_eliminates_and_binds() {
    // Synthetic enabled F1 corpus row keyed by the function shape.
    let shape = parse_shape_hash_hex("3a508ac90a0f93c2").expect("hex");
    let corpus = ServerMapCorpus::from_jsonl(
        "{\"status\":\"fixed\",\"finder\":\"F1\",\"where\":{\"shapeHash\":\"3a508ac90a0f93c2\"}}",
    )
    .expect("synthetic corpus");

    let mut func = IrFunc::new("(7*6)+(10-3)", IrType::I32, shape);
    let entry = func.add_block();
    let seven = func.alloc_value();
    let six = func.alloc_value();
    let prod = func.alloc_value();
    let ten = func.alloc_value();
    let three = func.alloc_value();
    let diff = func.alloc_value();
    let sum = func.alloc_value();
    let dead = func.alloc_value();
    for (value, op) in [
        (seven, IrOp::ConstI32(7)),
        (six, IrOp::ConstI32(6)),
        (prod, IrOp::Mul(seven, six)),
        (ten, IrOp::ConstI32(10)),
        (three, IrOp::ConstI32(3)),
        (diff, IrOp::Sub(ten, three)),
        (sum, IrOp::Add(prod, diff)),
        (dead, IrOp::ConstI32(999)),
    ] {
        assert!(func.push_inst(entry, IrInst::new(Some(value), IrType::I32, op)));
    }
    assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(sum))));

    let (out, stats) = optimize_func(&func, &corpus);
    assert!(stats.constants_folded >= 2, "folded={}", stats.constants_folded);
    assert!(stats.dead_insts_removed >= 1, "dead={}", stats.dead_insts_removed);
    assert_eq!(stats.server_map_applied, Some(FixFamily::F1IndexedList));

    // Exact semantic result: (7 * 6) + (10 - 3) == 49.
    assert_eq!((7 * 6) + (10 - 3), 49);
    let ret_inst = out.blocks[0]
        .insts
        .iter()
        .find(|i| matches!(i.op, IrOp::Ret(_)))
        .expect("Ret survives");
    let IrOp::Ret(ret_value) = ret_inst.op else {
        unreachable!()
    };
    let folded = out
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .find(|i| i.result == Some(ret_value))
        .expect("returned value is defined");
    assert_eq!(folded.op, IrOp::ConstI32(49));
    assert_eq!(folded.ty, IrType::I32);
    // The dead 999 instruction is gone; input func is untouched.
    assert!(out
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .all(|i| !matches!(i.op, IrOp::ConstI32(999))));
    assert_eq!(func.inst_count(), 9);
}
