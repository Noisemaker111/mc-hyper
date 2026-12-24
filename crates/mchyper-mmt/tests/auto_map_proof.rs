//! Universal auto-map generator proofs:
//! 1. Synthetic multi-jar auto-map + MC Hyper Trumps suppression +
//!    pack_dir write refusal + atomic JSONL round-trip + all 12
//!    structural family classifiers (`F1`–`F12`).
//! 2. Real multi-era pack proof on RLCraft 2.9.3 (Forge 1.12.2) and
//!    ATM10 8.7 (NeoForge 1.21.1) when `$HOME/.mmt/packs/...` is
//!    present (gracefully skipped on Windows / environments without them).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mchyper_core::ShapeHash;
use mchyper_ir::{IrFunc, IrInst, IrOp, IrType};
use mchyper_mmt::auto_map::{
    classify_structural_families, format_shape_hash_hex, generate_pack_auto_map, AutoMapRequest,
};
use mchyper_mmt::map_jsonl::ServerMapCorpus;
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
    body.extend_from_slice(&4u16.to_be_bytes()); // max_stack
    body.extend_from_slice(&max_locals.to_be_bytes());
    body.extend_from_slice(&(code.len() as u32).to_be_bytes());
    body.extend_from_slice(code);
    body.extend_from_slice(&0u16.to_be_bytes()); // exception table
    body.extend_from_slice(&0u16.to_be_bytes()); // attributes
    body
}

/// Builds a class with `poll(I)I` and a loop+early-return `scanSlot(I)I`
/// matching F4/F5/F8, plus `extra_nops` so distinct classes get distinct
/// `ShapeHash`es.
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

    let poll_code: [u8; 2] = [0x1a, 0xac]; // iload_0; ireturn
    let poll_body = code_attribute(&poll_code, 1);

    // Bytecode for scanSlot(int n):
    // 0: iload_0
    // 1: ifgt 6 (+5)
    // 4: iconst_0
    // 5: ireturn
    // 6: iconst_0
    // 7: istore_1
    // 8: iload_1
    // 9: iload_0
    // 10: if_icmpge 24 (+14 + extra_nops)
    // 13: iload_1
    // 14: invokestatic poll(I)I
    // 17: pop
    // ... extra_nops ...
    // 18+k: iinc 1, 1
    // 21+k: goto 8 (-(13+k))
    // 24+k: iload_0
    // 25+k: ireturn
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
    out.extend_from_slice(&0u16.to_be_bytes()); // interfaces
    out.extend_from_slice(&0u16.to_be_bytes()); // fields
    out.extend_from_slice(&2u16.to_be_bytes()); // 2 methods
    for (n_idx, d_idx, body) in [
        (poll_name, poll_desc, &poll_body),
        (scan_name, scan_desc, &scan_body),
    ] {
        out.extend_from_slice(&0x0009u16.to_be_bytes()); // public static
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
        "mchyper-automap-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

// ------------------------------------------------------------------ tests

#[test]
fn synthetic_multi_jar_auto_map_trumps_and_jsonl_round_trip() {
    let root = unique_temp_dir("synth");
    let pack_dir = root.join("pack");
    let mods_dir = pack_dir.join("mods");
    let out_dir = root.join("out");
    fs::create_dir_all(&mods_dir).expect("create mods dir");
    fs::create_dir_all(&out_dir).expect("create out dir");

    // Jar 1: real F1 visited-list class + synthetic F4/F5 loop-poll class.
    let network_class = fixture_network_class();
    let slot_class = build_loop_poll_class("com/example/SyntheticSlots", "scanSlots", 0);
    let jar1 = build_stored_jar(&[
        (
            "META-INF/neoforge.mods.toml",
            b"modLoader=\"javafml\"\n[[mods]]\nmodId=\"gameplay-probe\"\nversion=\"1.0.0\"\n",
        ),
        ("mod/Network.class", &network_class),
        ("com/example/SyntheticSlots.class", &slot_class),
    ]);
    fs::write(mods_dir.join("a-gameplay.jar"), &jar1).expect("write jar1");

    // Jar 2: performance-mixin mod where LightingEngineMixin is suppressed
    // by MC Hyper Trumps while FancyGameplayMixin is preserved.
    let suppressed_mixin_class =
        build_loop_poll_class("com/example/perf/mixin/LightingEngineMixin", "tickLight", 1);
    let preserved_mixin_class =
        build_loop_poll_class("com/example/perf/mixin/FancyGameplayMixin", "tickHats", 2);
    let jar2 = build_stored_jar(&[
        (
            "fabric.mod.json",
            b"{\"id\":\"perf-mixin-probe\",\"version\":\"1.0.0\",\"depends\":{\"minecraft\":\"1.21.1\"},\"mixins\":[\"perf.mixins.json\"]}",
        ),
        (
            "perf.mixins.json",
            b"{\"package\":\"com.example.perf.mixin\",\"mixins\":[\"LightingEngineMixin\",\"FancyGameplayMixin\"]}",
        ),
        (
            "com/example/perf/mixin/LightingEngineMixin.class",
            &suppressed_mixin_class,
        ),
        (
            "com/example/perf/mixin/FancyGameplayMixin.class",
            &preserved_mixin_class,
        ),
    ]);
    fs::write(mods_dir.join("b-perf-mixin.jar"), &jar2).expect("write jar2");

    // Safety check: writing out_jsonl inside pack_dir must be strictly refused.
    for bad_out in [
        pack_dir.join("auto-map.jsonl"),
        mods_dir.join("auto-map.jsonl"),
        pack_dir.join("nested/../inside.jsonl"),
    ] {
        let err = generate_pack_auto_map(&AutoMapRequest {
            pack_dir: pack_dir.clone(),
            out_jsonl: Some(bad_out.clone()),
            max_jars: 0,
            respect_trumps_suppressions: true,
        })
        .expect_err("out_jsonl inside pack_dir must be refused");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(!bad_out.exists(), "refused path must not be created");
    }

    // Run with MC Hyper Trumps suppression enabled + atomic JSONL output.
    let out_jsonl = out_dir.join("synthetic.jsonl");
    let (rows, summary) = generate_pack_auto_map(&AutoMapRequest {
        pack_dir: pack_dir.clone(),
        out_jsonl: Some(out_jsonl.clone()),
        max_jars: 0,
        respect_trumps_suppressions: true,
    })
    .expect("auto-map succeeds");

    assert_eq!(summary.jars_scanned, 2);
    assert!(summary.methods_scanned >= 4);
    assert_eq!(summary.rows_generated, rows.len());
    assert!(summary.rows_generated >= 3, "rows={rows:?}");
    assert_eq!(summary.classes_suppressed, 1, "summary={summary:?}");
    assert!(summary.family_counts.contains_key("F1"));
    assert!(summary.family_counts.contains_key("F4"));
    assert!(summary.family_counts.contains_key("F5"));

    let mut dedup_keys: BTreeSet<([u8; 8], String)> = BTreeSet::new();
    for row in &rows {
        assert!(!row.shape.is_zero(), "non-zero ShapeHash required");
        assert!(row.enabled);
        assert!(row.family.is_proven());
        assert!(dedup_keys.insert((*row.shape.as_bytes(), format!("{:?}", row.family))));
    }

    // Round-trip emitted JSONL through ServerMapCorpus::from_jsonl.
    let jsonl_text = fs::read_to_string(&out_jsonl).expect("read emitted jsonl");
    assert_eq!(jsonl_text.lines().count(), rows.len());
    let corpus = ServerMapCorpus::from_jsonl(&jsonl_text).expect("JSONL round-trips cleanly");
    assert_eq!(corpus.rows().len(), rows.len());
    for (emitted, parsed) in rows.iter().zip(corpus.rows().iter()) {
        assert_eq!(parsed.shape, emitted.shape);
        assert!(!parsed.shape.is_zero());
        assert!(parsed.enabled);
        if matches!(
            emitted.family,
            FixFamily::F1IndexedList
                | FixFamily::F2Worklist
                | FixFamily::F3NotifyCoalesce
                | FixFamily::F4SlotScan
        ) {
            let hit = corpus
                .lookup(&emitted.shape)
                .unwrap_or_else(|| panic!("shape {} lookup", format_shape_hash_hex(&emitted.shape)));
            assert_eq!(hit.shape, emitted.shape);
        }
    }

    // Without Trumps suppression, the perf-mixin class is not skipped.
    let (unsuppressed_rows, unsuppressed_summary) = generate_pack_auto_map(&AutoMapRequest {
        pack_dir: pack_dir.clone(),
        out_jsonl: None,
        max_jars: 0,
        respect_trumps_suppressions: false,
    })
    .expect("unsuppressed auto-map succeeds");
    assert_eq!(unsuppressed_summary.classes_suppressed, 0);
    assert!(unsuppressed_rows.len() > rows.len());

    // max_jars cap limits scanned jars cleanly.
    let (_, capped_summary) = generate_pack_auto_map(&AutoMapRequest {
        pack_dir: pack_dir.clone(),
        out_jsonl: None,
        max_jars: 1,
        respect_trumps_suppressions: true,
    })
    .expect("max_jars=1 succeeds");
    assert_eq!(capped_summary.jars_scanned, 1);

    eprintln!(
        "auto_map: pack=synthetic jars={} methods={} rows={} suppressed={} elapsed_ms={}",
        summary.jars_scanned,
        summary.methods_scanned,
        summary.rows_generated,
        summary.classes_suppressed,
        summary.elapsed_ms
    );

    fs::remove_dir_all(&root).expect("cleanup temp dir");
}

#[test]
fn classifier_covers_all_twelve_structural_families() {
    // Build a synthetic IrFunc exercising all F1..F12 structural shapes:
    // - 2 back-edges (F6), list new/push/contains in loop (F1, F2, F7, F12)
    // - 3 branches + 3 host calls + arith + eq + 2 range cmps in loop (F3, F4, F8, F9, F10, F11)
    // - early-return branch + host call (F5)
    let mut func = IrFunc::new("all_twelve", IrType::I32, ShapeHash::new([0x42; 8]));
    let b0 = func.add_block();
    let b1 = func.add_block();
    let b2 = func.add_block();
    let b3 = func.add_block();
    let b4 = func.add_block();

    let p = func.alloc_value();
    let zero = func.alloc_value();
    let cond0 = func.alloc_value();
    assert!(func.push_inst(b0, IrInst::new(Some(p), IrType::I32, IrOp::Param(0))));
    assert!(func.push_inst(b0, IrInst::new(Some(zero), IrType::I32, IrOp::ConstI32(0))));
    assert!(func.push_inst(b0, IrInst::new(Some(cond0), IrType::Bool, IrOp::Gt(p, zero))));
    assert!(func.push_inst(
        b0,
        IrInst::new(
            None,
            IrType::Void,
            IrOp::BranchIf {
                cond: cond0,
                then_block: b2,
                else_block: b1,
            },
        ),
    ));

    // b1: early return
    assert!(func.push_inst(b1, IrInst::new(None, IrType::Void, IrOp::Ret(zero))));

    // b2: loop header + body
    let list = func.alloc_value();
    let pushed = func.alloc_value();
    let contains = func.alloc_value();
    let sum = func.alloc_value();
    let cmp1 = func.alloc_value();
    let cmp2 = func.alloc_value();
    let eq = func.alloc_value();
    let h1 = func.alloc_value();
    let h2 = func.alloc_value();
    let h3 = func.alloc_value();
    assert!(func.push_inst(b2, IrInst::new(Some(list), IrType::Ref, IrOp::ListNew)));
    assert!(func.push_inst(
        b2,
        IrInst::new(Some(pushed), IrType::Bool, IrOp::ListPush { list, elem: p }),
    ));
    assert!(func.push_inst(
        b2,
        IrInst::new(Some(contains), IrType::Bool, IrOp::ListContains { list, elem: p }),
    ));
    assert!(func.push_inst(b2, IrInst::new(Some(sum), IrType::I32, IrOp::Add(p, zero))));
    assert!(func.push_inst(b2, IrInst::new(Some(cmp1), IrType::Bool, IrOp::Lt(sum, p))));
    assert!(func.push_inst(b2, IrInst::new(Some(cmp2), IrType::Bool, IrOp::Ge(sum, zero))));
    assert!(func.push_inst(b2, IrInst::new(Some(eq), IrType::Bool, IrOp::Eq(sum, zero))));
    assert!(func.push_inst(
        b2,
        IrInst::new(
            Some(h1),
            IrType::I32,
            IrOp::CallHost {
                hook_id: 1,
                arg0: Some(sum),
                arg1: None,
            },
        ),
    ));
    assert!(func.push_inst(
        b2,
        IrInst::new(
            Some(h2),
            IrType::I32,
            IrOp::CallHost {
                hook_id: 2,
                arg0: Some(h1),
                arg1: None,
            },
        ),
    ));
    assert!(func.push_inst(
        b2,
        IrInst::new(
            Some(h3),
            IrType::I32,
            IrOp::CallHost {
                hook_id: 3,
                arg0: Some(h2),
                arg1: None,
            },
        ),
    ));
    assert!(func.push_inst(
        b2,
        IrInst::new(
            None,
            IrType::Void,
            IrOp::BranchIf {
                cond: eq,
                then_block: b1,
                else_block: b3,
            },
        ),
    ));

    // b3: second branch inside loop + back-edge to b2
    assert!(func.push_inst(
        b3,
        IrInst::new(
            None,
            IrType::Void,
            IrOp::BranchIf {
                cond: cmp1,
                then_block: b2,
                else_block: b4,
            },
        ),
    ));

    // b4: third branch inside loop + second back-edge to b2
    assert!(func.push_inst(
        b4,
        IrInst::new(
            None,
            IrType::Void,
            IrOp::BranchIf {
                cond: cmp2,
                then_block: b2,
                else_block: b1,
            },
        ),
    ));

    let families = classify_structural_families(&func);
    assert_eq!(
        families,
        vec![
            FixFamily::F1IndexedList,
            FixFamily::F2Worklist,
            FixFamily::F3NotifyCoalesce,
            FixFamily::F4SlotScan,
            FixFamily::F5SleepOnUnchanged,
            FixFamily::F6SectionBitmask,
            FixFamily::F7StorageDelta,
            FixFamily::F8SoaKinetic,
            FixFamily::F9SpatialGrid,
            FixFamily::F10PathBackoff,
            FixFamily::F11RecipeIndex,
            FixFamily::F12Scalarize,
        ]
    );
}

#[test]
fn real_multi_era_packs_rlcraft_and_atm10_auto_map() {
    let packs: &[(&str, &str, usize)] = &[
        ("rlcraft-2.9.3", concat!(env!("HOME"), "/.mmt/packs/rlcraft-2.9.3/server"), 100),
        ("atm10-8.7", concat!(env!("HOME"), "/.mmt/packs/atm10-8.7/server"), 1000),
    ];

    let available: Vec<_> = packs
        .iter()
        .filter(|(_, p, _)| Path::new(p).is_dir())
        .collect();
    if available.is_empty() {
        eprintln!("skipping real pack auto-map proof: $HOME/.mmt/packs absent");
        return;
    }

    let out_dir = unique_temp_dir("real-packs");
    fs::create_dir_all(&out_dir).expect("create temp out dir");

    for &&(name, dir_str, min_rows) in &available {
        let out_jsonl = out_dir.join(format!("{name}.jsonl"));
        let (rows, summary) = generate_pack_auto_map(&AutoMapRequest {
            pack_dir: PathBuf::from(dir_str),
            out_jsonl: Some(out_jsonl.clone()),
            max_jars: 0,
            respect_trumps_suppressions: true,
        })
        .unwrap_or_else(|e| panic!("auto-map {name}: {e}"));

        println!(
            "auto_map: pack={name} jars={} methods={} rows={} suppressed={} elapsed_ms={}",
            summary.jars_scanned,
            summary.methods_scanned,
            summary.rows_generated,
            summary.classes_suppressed,
            summary.elapsed_ms
        );

        assert!(
            summary.rows_generated >= min_rows,
            "{name}: rows_generated {} < {min_rows}",
            summary.rows_generated
        );
        assert_eq!(rows.len(), summary.rows_generated);
        assert!(rows.iter().all(|r| !r.shape.is_zero()));

        let text = fs::read_to_string(&out_jsonl).expect("read pack jsonl");
        let corpus = ServerMapCorpus::from_jsonl(&text).expect("pack jsonl round-trip");
        assert_eq!(corpus.rows().len(), rows.len());
    }

    fs::remove_dir_all(&out_dir).expect("cleanup temp out dir");
}
