//! Crown-jewel end-to-end proof: real `.java` and deflated `.jar` mods
//! (with a compiled `.class` entry) load through `ModRuntime`, are
//! F1-optimized against the production Server Map, compiled to native
//! Cranelift machine code, and executed inside a live `HyperServer`
//! tick engine — zero JVM. A second test benches the stock linear
//! build against the F1 indexed build of the same `.java` loop.

use std::path::PathBuf;

use mchyper_jvmrt::host_abi::RuntimeContext;
use mchyper_mmt::bundle::SourceKind;
use mchyper_server::mod_runtime::ModRuntime;
use mchyper_server::server::{HyperServer, ServerConfig};

const PIPE_SOURCE: &str = r#"
import java.util.ArrayList;
import java.util.List;

@Mod("pipe_source")
public class PipeSource {
  public static int walkVisited(int n) {
    List<Integer> visited = new ArrayList<>();
    while (visited.size() < n) {
      int i = visited.size();
      if (!visited.contains(i)) { visited.add(i); }
    }
    return visited.size();
  }
}
"#;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "mchyper-live-mod-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// One DEFLATE stored block (BTYPE=00): valid raw deflate that every
/// method-8 ZIP reader inflates back to `data`.
fn deflate_stored(data: &[u8]) -> Vec<u8> {
    assert!(data.len() < 65_536, "stored block fixture stays one block");
    let mut out = Vec::with_capacity(data.len() + 5);
    out.push(0x01); // BFINAL=1, BTYPE=00, byte-aligned (start of stream)
    out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    out.extend_from_slice(&(!(data.len() as u16)).to_le_bytes());
    out.extend_from_slice(data);
    out
}

/// Builds a real ZIP/JAR whose entries use compression method 8
/// (deflate) with correct CRC-32s and a central directory.
fn build_deflated_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut jar: Vec<u8> = Vec::new();
    let mut central: Vec<(String, usize, u32, usize, usize)> = Vec::new();
    for (name, data) in entries {
        let compressed = deflate_stored(data);
        let crc = crc32(data);
        let offset = jar.len();
        jar.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&8u16.to_le_bytes()); // deflated
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&crc.to_le_bytes());
        jar.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
        jar.extend_from_slice(&compressed);
        central.push((name.to_string(), offset, crc, compressed.len(), data.len()));
    }
    let cd_offset = jar.len();
    for (name, offset, crc, compressed_len, raw_len) in &central {
        jar.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&8u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&crc.to_le_bytes());
        jar.extend_from_slice(&(*compressed_len as u32).to_le_bytes());
        jar.extend_from_slice(&(*raw_len as u32).to_le_bytes());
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

fn push_utf8(cp: &mut Vec<u8>, text: &str) {
    cp.push(1);
    cp.extend_from_slice(&(text.len() as u16).to_be_bytes());
    cp.extend_from_slice(text.as_bytes());
}

fn push_class(cp: &mut Vec<u8>, name_index: u16) {
    cp.push(7);
    cp.extend_from_slice(&name_index.to_be_bytes());
}

fn push_name_and_type(cp: &mut Vec<u8>, name: u16, descriptor: u16) {
    cp.push(12);
    cp.extend_from_slice(&name.to_be_bytes());
    cp.extend_from_slice(&descriptor.to_be_bytes());
}

fn push_methodref(cp: &mut Vec<u8>, class: u16, name_and_type: u16) {
    cp.push(10);
    cp.extend_from_slice(&class.to_be_bytes());
    cp.extend_from_slice(&name_and_type.to_be_bytes());
}

/// A compiled `drawer/DrawerMod` class: `public static int
/// walkVisited(int n)` running the same size-driven visited-list loop:
/// `while (visited.size() < n) { int i = visited.size();
/// visited.contains(i); if (visited.size() == i) visited.add(i); }
/// return visited.size();` with int arguments passed straight to the
/// list hooks. (The guard branches on the int size, not the boolean
/// `contains` result, mirroring bytecode `if_icmp*` usage.)
fn drawer_class() -> Vec<u8> {
    let mut cp: Vec<u8> = Vec::new();
    push_utf8(&mut cp, "drawer/DrawerMod"); // 1
    push_class(&mut cp, 1); // 2
    push_utf8(&mut cp, "java/lang/Object"); // 3
    push_class(&mut cp, 3); // 4
    push_utf8(&mut cp, "java/util/ArrayList"); // 5
    push_class(&mut cp, 5); // 6
    push_utf8(&mut cp, "<init>"); // 7
    push_utf8(&mut cp, "()V"); // 8
    push_name_and_type(&mut cp, 7, 8); // 9
    push_methodref(&mut cp, 6, 9); // 10
    push_utf8(&mut cp, "size"); // 11
    push_utf8(&mut cp, "()I"); // 12
    push_name_and_type(&mut cp, 11, 12); // 13
    push_methodref(&mut cp, 6, 13); // 14
    push_utf8(&mut cp, "contains"); // 15
    push_utf8(&mut cp, "(Ljava/lang/Object;)Z"); // 16
    push_name_and_type(&mut cp, 15, 16); // 17
    push_methodref(&mut cp, 6, 17); // 18
    push_utf8(&mut cp, "add"); // 19
    push_name_and_type(&mut cp, 19, 16); // 20
    push_methodref(&mut cp, 6, 20); // 21
    push_utf8(&mut cp, "walkVisited"); // 22
    push_utf8(&mut cp, "(I)I"); // 23
    push_utf8(&mut cp, "Code"); // 24

    // Bytecode (offsets are absolute pc values in comments).
    let code: [u8; 49] = [
        0xbb, 0x00, 0x06, // 0: new ArrayList (classref #6)
        0x59, // 3: dup
        0xb7, 0x00, 0x0a, // 4: invokespecial <init>
        0x4c, // 7: astore_1
        0x2b, // 8: aload_1            (loop header)
        0xb6, 0x00, 0x0e, // 9: invokevirtual size
        0x1a, // 12: iload_0
        0xa2, 0x00, 0x1f, // 13: if_icmpge +31 -> 44
        0x2b, // 16: aload_1            (body)
        0xb6, 0x00, 0x0e, // 17: invokevirtual size
        0x3d, // 20: istore_2          (i = visited.size())
        0x2b, // 21: aload_1
        0x1c, // 22: iload_2
        0xb6, 0x00, 0x12, // 23: invokevirtual contains
        0x57, // 26: pop
        0x2b, // 27: aload_1
        0xb6, 0x00, 0x0e, // 28: invokevirtual size
        0x1c, // 31: iload_2
        0xa0, 0x00, 0x09, // 32: if_icmpne +9 -> 41
        0x2b, // 35: aload_1
        0x1c, // 36: iload_2
        0xb6, 0x00, 0x15, // 37: invokevirtual add
        0x57, // 40: pop
        0xa7, 0xff, 0xdf, // 41: goto -33 -> 8
        0x2b, // 44: aload_1            (exit)
        0xb6, 0x00, 0x0e, // 45: invokevirtual size
        0xac, // 48: ireturn
    ];
    let code_attr_len = (2 + 2 + 4 + code.len() + 2 + 2) as u32;

    let mut class: Vec<u8> = Vec::new();
    class.extend_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    class.extend_from_slice(&0u16.to_be_bytes()); // minor
    class.extend_from_slice(&52u16.to_be_bytes()); // major (Java 8)
    class.extend_from_slice(&25u16.to_be_bytes()); // constant_pool_count
    class.extend_from_slice(&cp);
    class.extend_from_slice(&0x0021u16.to_be_bytes()); // public super
    class.extend_from_slice(&2u16.to_be_bytes()); // this_class
    class.extend_from_slice(&4u16.to_be_bytes()); // super_class
    class.extend_from_slice(&0u16.to_be_bytes()); // interfaces
    class.extend_from_slice(&0u16.to_be_bytes()); // fields
    class.extend_from_slice(&1u16.to_be_bytes()); // methods
    class.extend_from_slice(&0x0009u16.to_be_bytes()); // public static
    class.extend_from_slice(&22u16.to_be_bytes()); // walkVisited
    class.extend_from_slice(&23u16.to_be_bytes()); // (I)I
    class.extend_from_slice(&1u16.to_be_bytes()); // attributes
    class.extend_from_slice(&24u16.to_be_bytes()); // Code
    class.extend_from_slice(&code_attr_len.to_be_bytes());
    class.extend_from_slice(&3u16.to_be_bytes()); // max_stack
    class.extend_from_slice(&3u16.to_be_bytes()); // max_locals
    class.extend_from_slice(&(code.len() as u32).to_be_bytes());
    class.extend_from_slice(&code);
    class.extend_from_slice(&0u16.to_be_bytes()); // exception table
    class.extend_from_slice(&0u16.to_be_bytes()); // code attributes
    class.extend_from_slice(&0u16.to_be_bytes()); // class attributes
    class
}

#[test]
fn dual_jar_and_java_mods_compile_and_run_in_live_server() {
    let mods_dir = temp_dir("dual-mods");
    let world_dir = temp_dir("dual-world");
    std::fs::write(mods_dir.join("pipe_source.java"), PIPE_SOURCE).expect("write java mod");
    let toml = "modLoader=\"javafml\"\n[[mods]]\nmodId=\"drawer_mod\"\nversion=\"1.0.0\"\n";
    let class_bytes = drawer_class();
    let jar = build_deflated_jar(&[
        ("META-INF/neoforge.mods.toml", toml.as_bytes()),
        ("drawer/DrawerMod.class", &class_bytes),
    ]);
    std::fs::write(mods_dir.join("drawer_mod.jar"), &jar).expect("write jar mod");

    let map_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../map/atm10-8.7.jsonl");
    let runtime =
        ModRuntime::load_from_path(&mods_dir, Some(map_path.as_path())).expect("load dual mods");
    let summary = *runtime.summary();
    eprintln!(
        "dual load: mods_loaded={} methods_compiled={} methods_f1_optimized={} \
         total_native_bytes={} server_map_rows={} server_map_enabled={} skipped={}",
        summary.mods_loaded,
        summary.methods_compiled,
        summary.methods_f1_optimized,
        summary.total_native_bytes,
        summary.server_map_rows,
        summary.server_map_enabled,
        runtime.skipped_methods(),
    );
    assert_eq!(summary.mods_loaded, 2);
    assert_eq!(summary.server_map_rows, 2149);
    assert_eq!(summary.server_map_enabled, 352);
    assert!(
        summary.methods_compiled >= 2,
        "methods_compiled={}",
        summary.methods_compiled
    );
    assert!(
        summary.methods_f1_optimized >= 2,
        "methods_f1_optimized={}",
        summary.methods_f1_optimized
    );
    assert!(summary.total_native_bytes > 0, "native bytes must be real");
    assert!(
        runtime
            .methods()
            .iter()
            .any(|m| m.source_kind == SourceKind::JavaSource && m.method_name == "walkVisited"),
        "java-origin walkVisited must be compiled: {:?}",
        runtime.methods().iter().map(|m| (m.mod_id.clone(), m.source_kind)).collect::<Vec<_>>()
    );
    assert!(
        runtime
            .methods()
            .iter()
            .any(|m| m.source_kind == SourceKind::JarBytecode && m.method_name == "walkVisited"),
        "jar-origin walkVisited must be compiled: {:?}",
        runtime.methods().iter().map(|m| (m.mod_id.clone(), m.source_kind)).collect::<Vec<_>>()
    );
    for method in runtime.methods() {
        eprintln!(
            "compiled mod={} class={} method={} kind={:?} f1_ops={} native_bytes={} params={}",
            method.mod_id,
            method.class_name,
            method.method_name,
            method.source_kind,
            method.f1_ops_rewritten,
            method.native_bytes,
            method.param_count,
        );
        assert!(method.native_bytes > 0);
        assert!(method.f1_ops_rewritten > 0, "every dual method is F1-optimized");
    }

    // Direct native execution of each origin before the live tick run.
    let mut jar_ctx = RuntimeContext::new();
    let jar_result = runtime
        .call_method_1_in_mod("drawer_mod", "walkVisited", &mut jar_ctx, 41)
        .expect("call jar-origin walkVisited");
    assert_eq!(jar_result, 41);
    assert!(jar_ctx.indexed_contains_calls > 0, "jar F1 contains must run");
    let mut java_ctx = RuntimeContext::new();
    let java_result = runtime
        .call_method_1_in_mod("pipe_source", "walkVisited", &mut java_ctx, 43)
        .expect("call java-origin walkVisited");
    assert_eq!(java_result, 43);
    assert!(java_ctx.indexed_contains_calls > 0, "java F1 contains must run");
    eprintln!(
        "dual direct: jar walkVisited(41)={jar_result} indexed_contains={} | \
         java walkVisited(43)={java_result} indexed_contains={}",
        jar_ctx.indexed_contains_calls, java_ctx.indexed_contains_calls,
    );

    // Both origins inside the live tick engine for 5 ticks.
    let mut server = HyperServer::start(ServerConfig {
        bind_addr: "127.0.0.1:0".to_string(),
        world_dir: Some(world_dir.clone()),
        ..ServerConfig::default()
    })
    .expect("start live server");
    server
        .attach_mod_runtime(runtime, "walkVisited", 37)
        .expect("attach mod runtime");
    let metrics = server.step_ticks(5).expect("step 5 live ticks");
    assert_eq!(metrics.ticks_run, 5);
    let stats = server.mod_tick_stats();
    for stat in &stats {
        eprintln!(
            "tick stat: mod={} class={} method={} kind={:?} invocations={} last_result={} \
             indexed_contains={} linear_contains={}",
            stat.mod_id,
            stat.class_name,
            stat.method_name,
            stat.source_kind,
            stat.invocations,
            stat.last_result,
            stat.indexed_contains_calls,
            stat.linear_contains_calls,
        );
    }
    assert_eq!(stats.len(), 2, "both mod origins must tick: {stats:?}");
    for expected_mod in ["drawer_mod", "pipe_source"] {
        let stat = stats
            .iter()
            .find(|stat| stat.mod_id == expected_mod)
            .unwrap_or_else(|| panic!("tick stat for {expected_mod} missing: {stats:?}"));
        assert_eq!(stat.invocations, 5, "{expected_mod} must run every tick");
        assert_eq!(stat.last_result, 37, "{expected_mod} walkVisited(37) must return 37");
        assert!(
            stat.indexed_contains_calls > 0,
            "{expected_mod} F1 contains must run inside ticks"
        );
    }
    let trace = server.export_parity_trace_json();
    assert!(trace.contains("mod_tick:drawer_mod:walkVisited=37"), "trace={trace}");
    assert!(trace.contains("mod_tick:pipe_source:walkVisited=37"), "trace={trace}");
    server.shutdown();

    let removed_mods = std::fs::remove_dir_all(&mods_dir);
    let removed_world = std::fs::remove_dir_all(&world_dir);
    assert!(removed_mods.is_ok() && removed_world.is_ok(), "cleanup failed");
}

#[test]
fn live_server_native_f1_speedup_proof() {
    let bench = ModRuntime::run_bench_unoptimized_vs_f1(PIPE_SOURCE, "walkVisited", 3000)
        .expect("run linear-vs-F1 native bench");
    eprintln!(
        "F1SPEEDUP n={} result={} linear_result={} f1_result={} linear_us={} f1_us={} \
         speedup_x={:.2} linear_bytes={} f1_bytes={} linear_contains_calls={} \
         indexed_contains_calls={}",
        bench.n,
        bench.result,
        bench.linear_result,
        bench.f1_result,
        bench.linear_us,
        bench.f1_us,
        bench.speedup_x,
        bench.linear_bytes,
        bench.f1_bytes,
        bench.linear_contains_calls,
        bench.indexed_contains_calls,
    );
    assert_eq!(bench.n, 3000);
    assert_eq!(bench.linear_result, 3000);
    assert_eq!(bench.f1_result, 3000);
    assert_eq!(bench.result, 3000);
    assert!(bench.linear_contains_calls > 0, "linear contains must run");
    assert!(bench.indexed_contains_calls > 0, "F1 contains must run");
    assert!(bench.linear_bytes > 0 && bench.f1_bytes > 0, "native code must be real");
    assert!(
        bench.f1_us < bench.linear_us,
        "F1 must beat linear: linear_us={} f1_us={}",
        bench.linear_us,
        bench.f1_us
    );
    assert!(bench.speedup_x > 1.0, "speedup_x={}", bench.speedup_x);
}
