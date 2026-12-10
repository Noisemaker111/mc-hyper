//! Parity in real JVMs: the bridge.md Java declarations bind to libmchyper.so on Java 8, 17, 21 and 25 via a plain
//! System.load, and every kernel's output equals Java's own computation (the real 26.3 AABB/Vec3 classes on Java 25)
//! on randomized edge-case inputs and on real region chunks, on both the AVX2 and the scalar path.

#[path = "common/jvm.rs"]
mod jvm;

#[test]
fn parity_in_real_jvms() {
    let lib = jvm::library();
    let classes = jvm::compile();
    let regions = jvm::regions(3);
    assert!(!regions.is_empty(), "no real region files under ~/.mmt/packs (mmt server-check creates them)");
    for feature in jvm::JDKS {
        let r = jvm::run(feature, &lib, &classes, "parity", &regions);
        print!("--- Java {feature}\n{}", r.stdout);
        assert!(r.ok && r.stdout.trim_end().ends_with("PASS"), "Java {feature} failed:\n{}\n{}", r.stdout, r.stderr);
        assert!(r.stdout.contains("OK compression chunks="), "no real chunks checked on Java {feature}");
    }
}
