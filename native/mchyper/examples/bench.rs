//! `cargo run --release -p mchyper --example bench [-- --jdk 21]`
//! 1. Kernel-only timings in Rust (no JNI) against this CPU's floor, AVX2 vs scalar reference.
//! 2. End-to-end in a real JVM (tests/java/Harness.java bench mode): copy from Java objects into off-heap SoA,
//!    one JNI call, read every result back, against the same work done in plain Java.
//! Writes results/<utc stamp>-native-kernels-bench.jsonl (one JSON object per line) and prints a summary.

#[path = "../tests/common/jvm.rs"]
mod jvm;

use mchyper::{aabb, track};
use std::hint::black_box;
use std::io::Write;
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn best_ns(reps: usize, mut f: impl FnMut()) -> u64 {
    for _ in 0..reps.min(10) {
        f();
    }
    (0..reps)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_nanos() as u64
        })
        .min()
        .unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let jdk: u32 = args.iter().position(|a| a == "--jdk").map(|i| args[i + 1].parse().unwrap()).unwrap_or(21);
    let mut lines: Vec<String> = Vec::new();
    let mut rec = |s: String| {
        println!("{s}");
        lines.push(s);
    };

    // ---- tracking sweep: kernel only. Floor: 4 f64 lanes/op, ~7 vector ops per 4 pairs at ~2 ops/cycle on 4.2 GHz,
    // so ~0.9 ns per 4 pairs; 500k pairs (100 players x 5,000 entities) -> ~105 us of pure ALU at 1 core.
    let mut r = Rng(42);
    for &(np, ne) in &[(1usize, 64usize), (10, 1000), (100, 5000), (100, 20000), (1, 5200)] {
        let p: Vec<(f64, f64, i32)> = (0..np).map(|_| ((r.f() - 0.5) * 2000.0, (r.f() - 0.5) * 2000.0, 160)).collect();
        let e: Vec<(f64, f64, i32)> = (0..ne).map(|_| ((r.f() - 0.5) * 2000.0, (r.f() - 0.5) * 2000.0, [48, 64, 80, 128, 160][(r.next() % 5) as usize])).collect();
        let (px, pz, pr): (Vec<f64>, Vec<f64>, Vec<i32>) = (p.iter().map(|v| v.0).collect(), p.iter().map(|v| v.1).collect(), p.iter().map(|v| v.2).collect());
        let (ex, ez, er): (Vec<f64>, Vec<f64>, Vec<i32>) = (e.iter().map(|v| v.0).collect(), e.iter().map(|v| v.1).collect(), e.iter().map(|v| v.2).collect());
        let ps = track::Side { x: &px, z: &pz, range: &pr };
        let es = track::Side { x: &ex, z: &ez, range: &er };
        let mut out = vec![0u64; np * track::words(ne)];
        let mut sc = track::Scratch::default();
        let reps = (50_000_000 / (np * ne)).clamp(20, 20000);
        for (variant, avx2) in [("rust-scalar", false), ("rust-avx2", true)] {
            let ns = best_ns(reps, || {
                black_box(track::sweep_with(avx2, track::CIRCLE, ps, es, None, &mut out, &mut sc));
            });
            let pairs = (np * ne) as f64;
            rec(format!(
                r#"{{"kernel":"track","variant":"{variant}","n":{ne},"m":{np},"ns":{ns},"ns_per_pair":{:.3}}}"#,
                ns as f64 / pairs
            ));
        }
    }

    // ---- box query: kernel only (grid build + all queries). Floor for n boxes x n queries with ~k candidates each:
    // n*k/4 vector compares at ~6 loads + 6 cmps + 5 ands each; reported per query.
    for &n in &[16usize, 48, 128, 512, 2000, 5000, 20000] {
        let spread = (n as f64).sqrt() * 12.0;
        let mut c: [Vec<f64>; 6] = Default::default();
        let centers: Vec<(f64, f64)> = (0..8).map(|_| ((r.f() - 0.5) * spread, (r.f() - 0.5) * spread)).collect();
        for _ in 0..n {
            let (x, z) = if r.next() % 4 != 0 {
                let k = (r.next() % 8) as usize;
                let rad = if k < 2 { (n as f64 / 85.0).sqrt().max(2.0) } else { 24.0 };
                (centers[k].0 + (r.f() - 0.5) * rad, centers[k].1 + (r.f() - 0.5) * rad)
            } else {
                ((r.f() - 0.5) * spread, (r.f() - 0.5) * spread)
            };
            let (w, h) = [(0.25, 0.25), (0.6, 1.8), (0.6, 1.95), (0.9, 1.4), (1.3965, 1.6), (0.6, 1.8), (0.25, 0.25), (0.9, 1.4)][(r.next() % 8) as usize];
            let y = 64.0 + (r.f() * 4.0).floor();
            for (k, v) in [x - w / 2.0, y, z - w / 2.0, x + w / 2.0, y + h, z + w / 2.0].into_iter().enumerate() {
                c[k].push(v);
            }
        }
        let q: [Vec<f64>; 6] = std::array::from_fn(|k| c[k].iter().map(|v| if k < 3 { v - 0.2 } else { v + 0.2 }).collect());
        let bs = aabb::Soa { col: std::array::from_fn(|k| c[k].as_slice()) };
        let qs = aabb::Soa { col: std::array::from_fn(|k| q[k].as_slice()) };
        let mut off = vec![0i32; n + 1];
        let mut idx = vec![0i32; n * 64];
        let mut ctx = aabb::Ctx::new();
        let reps = (2_000_000 / n).clamp(20, 20000);
        let mut hits = 0;
        for (variant, avx2) in [("rust-scalar", false), ("rust-avx2", true)] {
            let ns = best_ns(reps, || {
                let mut o = aabb::Out { offsets: &mut off, indices: &mut idx, total: 0 };
                ctx.query_with(avx2, bs, qs, None, &mut o);
                hits = o.total;
            });
            rec(format!(r#"{{"kernel":"aabb","variant":"{variant}","n":{n},"m":{n},"ns":{ns},"hits":{hits},"ns_per_query":{:.1}}}"#, ns as f64 / n as f64));
        }
        if n <= 5000 {
            let ns = best_ns((reps / 10).max(3), || {
                let mut o = aabb::Out { offsets: &mut off, indices: &mut idx, total: 0 };
                aabb::query_reference(bs, qs, None, &mut o);
            });
            rec(format!(r#"{{"kernel":"aabb","variant":"rust-bruteforce-ref","n":{n},"m":{n},"ns":{ns}}}"#));
        }
    }

    // ---- end to end in a real JVM
    let lib = jvm::library();
    let classes = jvm::compile();
    let regions = jvm::regions(3);
    let run = jvm::run(jdk, &lib, &classes, "bench", &regions);
    for l in run.stdout.lines() {
        if let Some(j) = l.strip_prefix("BENCH ") {
            rec(j.to_string());
        } else {
            println!("{l}");
        }
    }
    assert!(run.ok, "JVM bench failed:\n{}", run.stderr);

    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let dir = jvm::manifest().join("../../results");
    std::fs::create_dir_all(&dir).unwrap();
    let stamp = std::process::Command::new("date").args(["-u", "+%Y%m%d-%H%M%S"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|_| unix.to_string());
    let path = dir.join(format!("{stamp}-native-kernels-bench.jsonl"));
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(f, r#"{{"meta":true,"cpu":"Xeon E3-1270 v6","loadavg":"{}","jdk":{jdk}}}"#, load.trim()).unwrap();
    for l in &lines {
        writeln!(f, "{l}").unwrap();
    }
    println!("wrote {}", path.display());
}
