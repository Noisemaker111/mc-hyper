//! Per-call cost of the runtime invoke path, in seconds instead of a pack run.
//!
//!   cargo run --profile iterate -p mchyper-server --example call_overhead -- [CALLS] [PADDING]
//!
//! Runs `fixtures/bench/CallBench` loops (static, virtual and JDK `String`
//! calls) on a loader set up like a session loader: default shims, the
//! Cranelift executor and the JDK platform index. `PADDING` extra empty
//! classes are defined first, because a session defines every class of
//! every selected jar and lookups that scale with loaded classes only show
//! up at that size. Each line reports microseconds per call and the
//! result, which must match across builds.
use std::sync::Arc;
use std::time::Instant;

use mchyper_aot::real_mod_aot::CraneliftClassloaderExecutor;
use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::heap::JValue;
use mchyper_jvmrt::mc_thunks::McRuntime;
use mchyper_jvmrt::mod_shims::register_default_mod_shims;
use mchyper_jvmrt::platform_loader::{PlatformClassIndex, discover_jmods_dir};

const BENCH: &[u8] = include_bytes!("../../../fixtures/bench/CallBench.class");
/// Calls per top-level invocation; keeps each one under the session's
/// per-invocation step budget.
const CHUNK: i32 = 50_000;

/// A minimal public class `name` extending `java/lang/Object`.
fn empty_class(name: &str) -> Vec<u8> {
    fn utf8(out: &mut Vec<u8>, text: &str) {
        out.push(1);
        out.extend_from_slice(&u16::try_from(text.len()).unwrap().to_be_bytes());
        out.extend_from_slice(text.as_bytes());
    }
    // Magic, version 65.0, then a 4-entry pool: #1 name, #2 Class #1,
    // #3 Object, #4 Class #3.
    let mut out = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65, 0, 5];
    utf8(&mut out, name);
    out.extend_from_slice(&[7, 0, 1]);
    utf8(&mut out, "java/lang/Object");
    out.extend_from_slice(&[7, 0, 3]);
    // ACC_PUBLIC|ACC_SUPER, this #2, super #4, no interfaces, fields,
    // methods or attributes.
    out.extend_from_slice(&[0x00, 0x21, 0, 2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0]);
    out
}

fn main() {
    let mut args = std::env::args().skip(1);
    let calls: i32 = args.next().map_or(1_000_000, |v| v.parse().expect("CALLS"));
    let padding: usize = args.next().map_or(200_000, |v| v.parse().expect("PADDING"));

    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    loader.set_native_executor(Box::new(CraneliftClassloaderExecutor::new()));
    let jmods = discover_jmods_dir().expect("JDK jmods (set JAVA_HOME to a JDK 21)");
    loader.set_platform_index(Arc::new(PlatformClassIndex::from_dirs(&[jmods.as_path()])));
    let mut rt = McRuntime::new();

    let started = Instant::now();
    for i in 0..padding {
        loader.define_class_bytes(&empty_class(&format!("pad/P{i}"))).expect("padding class");
    }
    let bench = loader.define_class_bytes(BENCH).expect("CallBench");
    println!("setup\t{padding} padding classes in {} ms", started.elapsed().as_millis());

    let profile_top: usize = std::env::var("MCHYPER_PROFILE_METHODS").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    for method in ["staticCalls", "virtualCalls", "stringCalls"] {
        // Warm once so class loading and native compilation are excluded.
        loader.invoke_static(&bench, method, "(I)I", &[JValue::I32(16)], &mut rt).expect(method);
        if profile_top > 0 {
            loader.enable_method_profile();
        }
        let started = Instant::now();
        let mut done = 0;
        let mut checksum = 0_i64;
        while done < calls {
            let n = CHUNK.min(calls - done);
            let result = loader.invoke_static(&bench, method, "(I)I", &[JValue::I32(n)], &mut rt);
            match result {
                Ok(Some(JValue::I32(value))) => checksum += i64::from(value),
                other => panic!("{method}({n}) -> {other:?}"),
            }
            done += n;
        }
        let elapsed = started.elapsed();
        println!(
            "{method}\t{:.3} us/call\t{calls} calls in {} ms\tchecksum {checksum}",
            elapsed.as_secs_f64() * 1e6 / f64::from(calls),
            elapsed.as_millis()
        );
        if profile_top > 0 {
            for (name, count, incl, own) in loader.take_method_profile().into_iter().take(profile_top) {
                println!("  self {:>8} us  incl {:>8} us  calls {count:>8}  {name}", own / 1000, incl / 1000);
            }
        }
    }
}
