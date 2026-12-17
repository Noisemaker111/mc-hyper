//! Structural real-mod native AOT proof:
//! 1. Synthetic `.jar` holding hand-assembled arithmetic, branch, and
//!    loop static methods `(I)I`, `(II)I`, `(III)I` runs everywhere: the
//!    pipeline lifts, JIT-compiles, emits real `.o` bytes, proves
//!    bit-for-bit parity against the IR interpreter, and the test also
//!    executes the compiled native functions directly against exact
//!    expected values.
//! 2. Real unmodified ATM10 mod jars (skipped cleanly when the pack is
//!    absent, e.g. on CI) are structurally lifted, compiled to Cranelift
//!    native code + `.o` bytes, and parity-verified with zero JVM.

use std::path::PathBuf;

use mchyper_aot::cranelift_jit::CraneliftCompiler;
use mchyper_aot::real_mod_aot::{compile_and_verify_jar_aot, RealJarAotReport};
use mchyper_ir::classfile::{extract_jar_classes, lift_class_method, parse_class};

// ------------------------------------------------- synthetic class/jar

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
}

fn code_attribute(code: &[u8], max_stack: u16, max_locals: u16) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&max_stack.to_be_bytes());
    body.extend_from_slice(&max_locals.to_be_bytes());
    body.extend_from_slice(&(code.len() as u32).to_be_bytes());
    body.extend_from_slice(code);
    body.extend_from_slice(&0u16.to_be_bytes());
    body.extend_from_slice(&0u16.to_be_bytes());
    body
}

struct MethodSpec {
    access: u16,
    name: &'static str,
    descriptor: &'static str,
    max_stack: u16,
    max_locals: u16,
    code: Vec<u8>,
}

fn build_class(class_name: &str, methods: &[MethodSpec]) -> Vec<u8> {
    let mut cp = CpBuilder::new();
    let this_idx = cp.class(class_name);
    let super_idx = cp.class("java/lang/Object");
    let code_idx = cp.utf8("Code");
    let method_refs: Vec<(u16, u16, u16, Vec<u8>)> = methods
        .iter()
        .map(|m| {
            (
                m.access,
                cp.utf8(m.name),
                cp.utf8(m.descriptor),
                code_attribute(&m.code, m.max_stack, m.max_locals),
            )
        })
        .collect();
    let mut out: Vec<u8> = Vec::new();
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
    out.extend_from_slice(&(methods.len() as u16).to_be_bytes());
    for (access, name_idx, desc_idx, body) in &method_refs {
        out.extend_from_slice(&access.to_be_bytes());
        out.extend_from_slice(&name_idx.to_be_bytes());
        out.extend_from_slice(&desc_idx.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&code_idx.to_be_bytes());
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(body);
    }
    out.extend_from_slice(&0u16.to_be_bytes());
    out
}

fn build_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut jar: Vec<u8> = Vec::new();
    let mut central: Vec<Vec<u8>> = Vec::new();
    for (entry_name, class_bytes) in entries {
        let name = entry_name.as_bytes();
        let local_offset = u32::try_from(jar.len()).expect("jar fits u32 offsets");
        jar.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(class_bytes.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(class_bytes.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(name);
        jar.extend_from_slice(class_bytes);

        let mut cd: Vec<u8> = Vec::new();
        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&(class_bytes.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(class_bytes.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&local_offset.to_le_bytes());
        cd.extend_from_slice(name);
        central.push(cd);
    }
    let cd_offset = u32::try_from(jar.len()).expect("jar fits u32 offsets");
    let cd_start = jar.len();
    for cd in &central {
        jar.extend_from_slice(cd);
    }
    let cd_size = u32::try_from(jar.len() - cd_start).expect("cd fits u32");
    let count = u16::try_from(central.len()).expect("entry count fits u16");
    jar.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    jar.extend_from_slice(&0u16.to_be_bytes());
    jar.extend_from_slice(&0u16.to_be_bytes());
    jar.extend_from_slice(&count.to_le_bytes());
    jar.extend_from_slice(&count.to_le_bytes());
    jar.extend_from_slice(&cd_size.to_le_bytes());
    jar.extend_from_slice(&cd_offset.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar
}

fn synthetic_class() -> Vec<u8> {
    // (I)I: if (x <= 0) return 7 - x; else return x * 3 + 1;
    // pc0: iload_0; iconst_0; if_icmple -> pc11
    // pc5: iload_0; iconst_3; imul; iconst_1; iadd; ireturn
    // pc11: bipush 7; iload_0; isub; ireturn
    let mix1 = vec![
        0x1a, 0x03, 0xa4, 0x00, 0x09, 0x1a, 0x06, 0x68, 0x04, 0x60, 0xac, 0x10, 0x07, 0x1a,
        0x64, 0xac,
    ];

    // (II)I: if (a > b) return a * 5 - b; else return b * 3 + a;
    // pc0: iload_0; iload_1; if_icmple -> pc11
    // pc5: iload_0; iconst_5; imul; iload_1; isub; ireturn
    // pc11: iload_1; iconst_3; imul; iload_0; iadd; ireturn
    let mix2 = vec![
        0x1a, 0x1b, 0xa4, 0x00, 0x09, 0x1a, 0x08, 0x68, 0x1b, 0x64, 0xac, 0x1b, 0x06, 0x68,
        0x1a, 0x60, 0xac,
    ];

    // (III)I: real backward-branch loop header `while (a == a + 1)`
    // (zero-trip for every 32-bit a) plus branch/arithmetic:
    // if (a > b) return a * 2 + b + c; else return a + b * 3 - c;
    // pc0: goto pc9
    // pc3: iinc 3, 1; goto pc9
    // pc9: iload_0; iload_0; iconst_1; iadd; if_icmpne -> pc19
    // pc16: goto pc3
    // pc19: iload_0; iload_1; if_icmple -> pc32
    // pc24: iload_0; iconst_2; imul; iload_1; iadd; iload_2; iadd; ireturn
    // pc32: iload_0; iload_1; iconst_3; imul; iadd; iload_2; isub; ireturn
    let mix3 = vec![
        0xa7, 0x00, 0x09, 0x84, 0x03, 0x01, 0xa7, 0x00, 0x03, 0x1a, 0x1a, 0x04, 0x60, 0xa0,
        0x00, 0x06, 0xa7, 0xff, 0xf3, 0x1a, 0x1b, 0xa4, 0x00, 0x0b, 0x1a, 0x05, 0x68, 0x1b,
        0x60, 0x1c, 0x60, 0xac, 0x1a, 0x1b, 0x06, 0x68, 0x60, 0x1c, 0x64, 0xac,
    ];

    build_class(
        "proof/PureMath",
        &[
            MethodSpec {
                access: 0x0009,
                name: "mix1",
                descriptor: "(I)I",
                max_stack: 2,
                max_locals: 1,
                code: mix1,
            },
            MethodSpec {
                access: 0x0009,
                name: "mix2",
                descriptor: "(II)I",
                max_stack: 2,
                max_locals: 2,
                code: mix2,
            },
            MethodSpec {
                access: 0x0009,
                name: "mix3",
                descriptor: "(III)I",
                max_stack: 2,
                max_locals: 4,
                code: mix3,
            },
        ],
    )
}

fn expected_mix1(x: i32) -> i32 {
    if x <= 0 {
        7i32.wrapping_sub(x)
    } else {
        x.wrapping_mul(3).wrapping_add(1)
    }
}

fn expected_mix2(a: i32, b: i32) -> i32 {
    if a > b {
        a.wrapping_mul(5).wrapping_sub(b)
    } else {
        b.wrapping_mul(3).wrapping_add(a)
    }
}

fn expected_mix3(a: i32, b: i32, c: i32) -> i32 {
    if a > b {
        a.wrapping_mul(2).wrapping_add(b).wrapping_add(c)
    } else {
        a.wrapping_add(b.wrapping_mul(3)).wrapping_sub(c)
    }
}

#[test]
fn synthetic_jar_native_aot_lift_object_and_parity_proof() {
    let class_bytes = synthetic_class();
    let jar = build_jar(&[("proof/PureMath.class", &class_bytes)]);

    let report = compile_and_verify_jar_aot(&jar, 64)
        .expect("synthetic jar compiles and verifies without error");
    println!(
        "synthetic_jar: classes={} inspected={} lifted={} compiled_native={} object_bytes={} \
         parity_verified={} mismatches={} elapsed_ms={}",
        report.jar_classes,
        report.methods_inspected,
        report.methods_lifted,
        report.methods_compiled_native,
        report.total_object_bytes,
        report.parity_verified,
        report.parity_mismatches,
        report.elapsed_ms,
    );
    for receipt in &report.compiled_receipts {
        println!(
            "  receipt: {}.{}{} ir_insts={} object_bytes={}",
            receipt.class_name,
            receipt.method_name,
            receipt.descriptor,
            receipt.ir_insts,
            receipt.object_bytes
        );
    }

    assert_eq!(report.jar_classes, 1, "one class entry extracted");
    assert!(report.methods_inspected >= 3, "three methods inspected");
    assert!(report.methods_lifted >= 3, "three methods lifted cleanly");
    assert!(
        report.methods_compiled_native >= 3,
        ">= 3 methods compiled native, got {}",
        report.methods_compiled_native
    );
    assert!(
        report.total_object_bytes > 0,
        "real .o object bytes emitted: {}",
        report.total_object_bytes
    );
    assert!(
        report.parity_verified >= 3,
        ">= 3 methods parity-verified, got {}",
        report.parity_verified
    );
    assert_eq!(report.parity_mismatches, 0, "zero parity mismatches");
    assert_eq!(
        report.compiled_receipts.len(),
        report.methods_compiled_native,
        "one receipt per compiled method"
    );
    let receipt_bytes: usize = report.compiled_receipts.iter().map(|r| r.object_bytes).sum();
    assert_eq!(
        receipt_bytes, report.total_object_bytes,
        "receipt bytes sum to total object bytes"
    );
    for receipt in &report.compiled_receipts {
        assert!(receipt.object_bytes > 0, "receipt has object bytes");
        assert!(receipt.ir_insts > 0, "receipt has lifted IR instructions");
        assert!(
            receipt.descriptor == "(I)I"
                || receipt.descriptor == "(II)I"
                || receipt.descriptor == "(III)I",
            "compiled descriptor {}",
            receipt.descriptor
        );
    }

    // Independently lift + JIT-execute the exact same real class methods
    // from the jar and assert exact expected native results.
    let entries = extract_jar_classes(&jar).expect("extract synthetic jar");
    let class_bytes = entries
        .iter()
        .find(|(name, _)| name == "proof/PureMath.class")
        .map(|(_, bytes)| bytes.as_slice())
        .expect("class entry present");
    let class = parse_class(class_bytes).expect("parse synthetic class");

    let compiler = CraneliftCompiler::new();
    let mix1 = lift_class_method(&class, "mix1").expect("lift mix1");
    let native1 = compiler.compile_with_ctx(&mix1, 1).expect("compile mix1");
    for x in [0i32, 1, 7, 42, -3] {
        assert_eq!(
            native1
                .call_ctx_1(std::ptr::null_mut(), x)
                .expect("call_mix1"),
            expected_mix1(x),
            "mix1 native({x})"
        );
    }

    let mix2 = lift_class_method(&class, "mix2").expect("lift mix2");
    let native2 = compiler.compile_with_ctx(&mix2, 2).expect("compile mix2");
    for (a, b) in [
        (0i32, 0i32),
        (1, 7),
        (7, 1),
        (42, -3),
        (-3, 42),
        (42, 7),
    ] {
        assert_eq!(
            native2
                .call_ctx_2(std::ptr::null_mut(), a, b)
                .expect("call_mix2"),
            expected_mix2(a, b),
            "mix2 native({a},{b})"
        );
    }

    let mix3 = lift_class_method(&class, "mix3").expect("lift mix3");
    let native3 = compiler.compile_with_ctx(&mix3, 3).expect("compile mix3");
    for (a, b, c) in [
        (0i32, 0i32, 0i32),
        (1, 7, 42),
        (7, 1, 42),
        (42, 7, -3),
        (-3, 1, 0),
    ] {
        assert_eq!(
            native3
                .call_ctx_3(std::ptr::null_mut(), a, b, c)
                .expect("call_mix3"),
            expected_mix3(a, b, c),
            "mix3 native({a},{b},{c})"
        );
    }
}

// ---------------------------------------------- real ATM10 jar proof

fn find_atm10_mods_dir() -> Option<PathBuf> {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))?;
    let dir = base.join(".mmt/packs/atm10-8.7/server/mods");
    dir.is_dir().then_some(dir)
}

const TARGET_JAR_PREFIXES: [&str; 9] = [
    "pipez",
    "functionalstorage",
    "elevatorid",
    "waystones",
    "trashcans",
    "ironfurnaces",
    "titanium",
    "appliedenergistics2",
    "mekanism-",
];

#[test]
fn real_atm10_jars_native_aot_parity_proof() {
    let Some(mods_dir) = find_atm10_mods_dir() else {
        println!("atm10 mods dir absent; skipping real unmodified jar native AOT proof");
        return;
    };
    let mut jars: Vec<PathBuf> = std::fs::read_dir(&mods_dir)
        .expect("read mods dir")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let Some(name) = path.file_name() else {
                return false;
            };
            let lower = name.to_string_lossy().to_lowercase();
            lower.ends_with(".jar")
                && TARGET_JAR_PREFIXES
                    .iter()
                    .any(|prefix| lower.starts_with(prefix))
        })
        .collect();
    jars.sort_by(|a, b| a.file_name().unwrap_or_default().cmp(b.file_name().unwrap_or_default()));
    if jars.is_empty() {
        println!("no matching ATM10 target jars present; skipping real jar proof");
        return;
    }

    const MAX_METHODS_PER_JAR: usize = 30_000;
    let mut total_jar_classes = 0usize;
    let mut total_inspected = 0usize;
    let mut total_lifted = 0usize;
    let mut total_compiled = 0usize;
    let mut total_object_bytes = 0usize;
    let mut total_parity_verified = 0usize;
    let mut total_parity_mismatches = 0usize;
    let mut jars_with_native = 0usize;

    for jar in &jars {
        let jar_bytes = std::fs::read(jar).expect("read mod jar");
        let report: RealJarAotReport =
            compile_and_verify_jar_aot(&jar_bytes, MAX_METHODS_PER_JAR)
                .unwrap_or_else(|e| panic!("{}: AOT pipeline: {e}", jar.display()));
        println!(
            "real_jar={} classes={} inspected={} lifted={} compiled_native={} \
             object_bytes={} parity_verified={} mismatches={} elapsed_ms={}",
            jar.file_name().unwrap_or_default().to_string_lossy(),
            report.jar_classes,
            report.methods_inspected,
            report.methods_lifted,
            report.methods_compiled_native,
            report.total_object_bytes,
            report.parity_verified,
            report.parity_mismatches,
            report.elapsed_ms,
        );
        assert_eq!(
            report.parity_mismatches, 0,
            "{}: exact bit-for-bit parity across all inputs",
            jar.display()
        );
        assert_eq!(
            report.compiled_receipts.len(),
            report.methods_compiled_native,
            "{}: receipt per compiled method",
            jar.display()
        );
        if report.methods_compiled_native > 0 {
            jars_with_native += 1;
            assert!(
                report.total_object_bytes > 0,
                "{}: compiled methods emitted .o bytes",
                jar.display()
            );
        }
        total_jar_classes += report.jar_classes;
        total_inspected += report.methods_inspected;
        total_lifted += report.methods_lifted;
        total_compiled += report.methods_compiled_native;
        total_object_bytes += report.total_object_bytes;
        total_parity_verified += report.parity_verified;
        total_parity_mismatches += report.parity_mismatches;
    }

    println!(
        "atm10_real_jar_native_aot_summary: jars={} jars_with_native={} classes={} inspected={} \
         lifted={} compiled_native={} total_object_bytes={} parity_verified={} \
         parity_mismatches={}",
        jars.len(),
        jars_with_native,
        total_jar_classes,
        total_inspected,
        total_lifted,
        total_compiled,
        total_object_bytes,
        total_parity_verified,
        total_parity_mismatches,
    );
    assert!(
        jars_with_native >= 2,
        "multiple real ATM10 jars compiled native methods, got {jars_with_native}"
    );
    assert!(
        total_compiled > 20,
        "more than 20 real lifted mod methods compiled natively, got {total_compiled}"
    );
    assert!(
        total_object_bytes > 0,
        "real lifted mod methods emitted .o bytes: {total_object_bytes}"
    );
    assert_eq!(total_parity_mismatches, 0, "zero real-jar parity mismatches");
}
