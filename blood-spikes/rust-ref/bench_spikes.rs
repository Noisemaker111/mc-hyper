//! Matching Rust baseline for MC Hyper Blood Spike 1 (SoA f64x4 trackXZ + parallel 256-chunk mesher).
//! Compile on the build host:
//!   rustc -O -C target-cpu=x86-64-v3 bench_spikes.rs -o bin/bench_rust
//!   rustc -O -C target-cpu=x86-64-v3 -C overflow-checks=yes bench_spikes.rs -o bin/bench_rust_checked

use std::hint::black_box;
use std::sync::{Arc, Barrier};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

// ---------- Spike 1A: trackXZ (identical algorithm & data to native/mchyper/src/track.rs & spike1/track.blood) ----------

struct Rng(u64);
impl Rng {
    #[inline(always)]
    fn next(&mut self) -> u64 {
        let mut s = self.0;
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        self.0 = s;
        s
    }
    #[inline(always)]
    fn unit_f64(&mut self) -> f64 {
        (self.next() >> 11) as f64 / 9007199254740992.0
    }
}

struct SoaEntities {
    x: Vec<f64>,
    z: Vec<f64>,
    range: Vec<i32>,
}

fn bitset_words(ne: usize) -> usize {
    ne.div_ceil(64)
}

fn make_track_scene(seed: u64, np: usize, ne: usize) -> (SoaEntities, SoaEntities) {
    let mut r = Rng(seed);
    let mut px = Vec::with_capacity(np);
    let mut pz = Vec::with_capacity(np);
    let mut pr = Vec::with_capacity(np);
    for _ in 0..np {
        px.push((r.unit_f64() - 0.5) * 2000.0);
        pz.push((r.unit_f64() - 0.5) * 2000.0);
        pr.push(160i32);
    }
    let ranges = [48i32, 64, 80, 128, 160];
    let mut ex = Vec::with_capacity(ne);
    let mut ez = Vec::with_capacity(ne);
    let mut er = Vec::with_capacity(ne);
    for _ in 0..ne {
        ex.push((r.unit_f64() - 0.5) * 2000.0);
        ez.push((r.unit_f64() - 0.5) * 2000.0);
        er.push(ranges[(r.next() % 5) as usize]);
    }
    (
        SoaEntities { x: px, z: pz, range: pr },
        SoaEntities { x: ex, z: ez, range: er },
    )
}

#[inline(always)]
fn pair_circle(px: f64, pz: f64, pr: i32, ex: f64, ez: f64, er: i32) -> bool {
    let dx = px - ex;
    let dz = pz - ez;
    let r = er.min(pr) as f64;
    dx * dx + dz * dz <= r * r
}

fn sweep_scalar(players: &SoaEntities, entities: &SoaEntities, out: &mut [u64]) -> u64 {
    let np = players.x.len();
    let ne = entities.x.len();
    let w = bitset_words(ne);
    let mut total = 0u64;
    for p in 0..np {
        let row = &mut out[p * w..(p + 1) * w];
        row.fill(0);
        let (px, pz, pr) = (players.x[p], players.z[p], players.range[p]);
        for e in 0..ne {
            if pair_circle(px, pz, pr, entities.x[e], entities.z[e], entities.range[e]) {
                row[e >> 6] |= 1u64 << (e & 63);
            }
        }
        total += row.iter().map(|x| x.count_ones() as u64).sum::<u64>();
    }
    total
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn sweep_avx2(
    players: &SoaEntities,
    entities: &SoaEntities,
    out: &mut [u64],
    scratch_r2: &mut Vec<f64>,
) -> u64 {
    use std::arch::x86_64::*;
    const TILE: usize = 1024;
    let np = players.x.len();
    let ne = entities.x.len();
    let w = bitset_words(ne);
    let nonneg = entities.range.iter().all(|&r| r >= 0) && players.range.iter().all(|&r| r >= 0);
    if !nonneg {
        return sweep_scalar(players, entities, out);
    }
    scratch_r2.clear();
    scratch_r2.extend(entities.range.iter().map(|&r| (r as f64) * (r as f64)));

    let ex_ptr = entities.x.as_ptr();
    let ez_ptr = entities.z.as_ptr();
    let er2_ptr = scratch_r2.as_ptr();

    let mut t = 0usize;
    while t < ne {
        let te = (t + TILE).min(ne);
        for p in 0..np {
            let row = &mut out[p * w..(p + 1) * w];
            let px = players.x[p];
            let pz = players.z[p];
            let pr = players.range[p];
            let pxv = _mm256_set1_pd(px);
            let pzv = _mm256_set1_pd(pz);
            let pr2v = _mm256_set1_pd((pr as f64) * (pr as f64));
            let lanes4 = |idx: usize| -> u64 {
                let dx = _mm256_sub_pd(pxv, _mm256_loadu_pd(ex_ptr.add(idx)));
                let dz = _mm256_sub_pd(pzv, _mm256_loadu_pd(ez_ptr.add(idx)));
                let rr = _mm256_min_pd(_mm256_loadu_pd(er2_ptr.add(idx)), pr2v);
                let d1 = _mm256_add_pd(_mm256_mul_pd(dx, dx), _mm256_mul_pd(dz, dz));
                _mm256_movemask_pd(_mm256_cmp_pd::<_CMP_LE_OQ>(d1, rr)) as u64
            };
            let mut i = t;
            while i + 64 <= te {
                let mut word = 0u64;
                for k in 0..16 {
                    word |= lanes4(i + 4 * k) << (4 * k);
                }
                *row.get_unchecked_mut(i >> 6) = word;
                i += 64;
            }
            if i < te {
                let mut word = 0u64;
                while i + 4 <= te {
                    word |= lanes4(i) << (i & 63);
                    i += 4;
                }
                while i < te {
                    if pair_circle(px, pz, pr, entities.x[i], entities.z[i], entities.range[i]) {
                        word |= 1u64 << (i & 63);
                    }
                    i += 1;
                }
                *row.get_unchecked_mut(te >> 6) = word;
            }
        }
        t = te;
    }
    out[..np * w].iter().map(|x| x.count_ones() as u64).sum()
}

// ---------- Spike 1B: 256-chunk 16x16x256 parallel voxel mesher ----------

const CHUNK_X: usize = 16;
const CHUNK_Z: usize = 16;
const CHUNK_Y: usize = 256;
const CHUNK_VOXELS: usize = 65536;
const NUM_CHUNKS: usize = 256;
const WORKER_QUAD_CAP: usize = 131072;

#[derive(Copy, Clone, Eq, PartialEq)]
struct Quad {
    packed: u64,
}

struct VoxelChunk {
    blocks: Vec<u8>,
}

struct MeshWorker {
    quads: Vec<Quad>,
}

#[inline(always)]
fn hash3(x: u64, y: u64, z: u64) -> u64 {
    let mut h = x.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= y.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= z.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

fn generate_chunk(cx: i32, cz: i32) -> VoxelChunk {
    let mut blocks = vec![0u8; CHUNK_VOXELS];
    let mut heights = [64u64; 256];
    let base_wx = ((cx as i64) * 16) as u64;
    let base_wz = ((cz as i64) * 16) as u64;
    for z in 0..CHUNK_Z {
        for x in 0..CHUNK_X {
            let wx = base_wx.wrapping_add(x as u64);
            let wz = base_wz.wrapping_add(z as u64);
            let coarse = hash3(wx >> 3, 0, wz >> 3) & 63;
            let fine = hash3(wx >> 1, 1, wz >> 1) & 15;
            let h = 48 + ((coarse + fine) & 63) + (wx.wrapping_add(wz) & 7);
            heights[(z << 4) | x] = h;
        }
    }
    for y in 0..CHUNK_Y {
        let y_off = y << 8;
        for z in 0..CHUNK_Z {
            let yz_off = y_off | (z << 4);
            let wz = base_wz.wrapping_add(z as u64);
            for x in 0..CHUNK_X {
                let h = heights[(z << 4) | x] as usize;
                let id: u8 = if y < 4 {
                    4
                } else if y < h {
                    let wx = base_wx.wrapping_add(x as u64);
                    let cave_h = hash3(wx >> 1, (y as u64) >> 1, wz >> 1) & 31;
                    if y < h - 4 && cave_h < 6 {
                        0
                    } else if y == h - 1 {
                        3
                    } else if y + 4 >= h {
                        2
                    } else {
                        let ore = hash3(wx, y as u64, wz) & 63;
                        if ore == 0 { 5 } else { 1 }
                    }
                } else {
                    0
                };
                blocks[yz_off | x] = id;
            }
        }
    }
    VoxelChunk { blocks }
}

fn generate_world_chunks(n: usize) -> Vec<VoxelChunk> {
    (0..n)
        .map(|i| {
            let cx = (i & 15) as i32 - 8;
            let cz = (i >> 4) as i32 - 8;
            generate_chunk(cx, cz)
        })
        .collect()
}

fn mesh_chunk_into(blocks: &[u8], out: &mut Vec<Quad>) -> u64 {
    out.clear();
    let mut csum = 0u64;
    for y in 0..CHUNK_Y {
        let y_off = y << 8;
        for z in 0..CHUNK_Z {
            let yz_off = y_off | (z << 4);
            for x in 0..CHUNK_X {
                let idx = yz_off | x;
                let b = blocks[idx];
                if b == 0 {
                    continue;
                }
                let base_bits = (x as u64) | ((y as u64) << 4) | ((z as u64) << 12) | ((b as u64) << 19);
                if x == 0 || blocks[idx - 1] == 0 {
                    let q = base_bits;
                    out.push(Quad { packed: q });
                    csum = csum.wrapping_mul(1315423911) ^ q;
                }
                if x == 15 || blocks[idx + 1] == 0 {
                    let q = base_bits | (1u64 << 16);
                    out.push(Quad { packed: q });
                    csum = csum.wrapping_mul(1315423911) ^ q;
                }
                if z == 0 || blocks[idx - 16] == 0 {
                    let q = base_bits | (2u64 << 16);
                    out.push(Quad { packed: q });
                    csum = csum.wrapping_mul(1315423911) ^ q;
                }
                if z == 15 || blocks[idx + 16] == 0 {
                    let q = base_bits | (3u64 << 16);
                    out.push(Quad { packed: q });
                    csum = csum.wrapping_mul(1315423911) ^ q;
                }
                if y == 0 || blocks[idx - 256] == 0 {
                    let q = base_bits | (4u64 << 16);
                    out.push(Quad { packed: q });
                    csum = csum.wrapping_mul(1315423911) ^ q;
                }
                if y == 255 || blocks[idx + 256] == 0 {
                    let q = base_bits | (5u64 << 16);
                    out.push(Quad { packed: q });
                    csum = csum.wrapping_mul(1315423911) ^ q;
                }
            }
        }
    }
    csum
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let threads: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(4);
    let mode = args.get(2).map(|s| s.as_str()).unwrap_or("all");

    if mode == "all" || mode == "track" {
        let np = 100usize;
        let ne = 5000usize;
        let (players, entities) = make_track_scene(42, np, ne);
        let w = bitset_words(ne);
        let mut out_scalar = vec![0u64; np * w];
        let mut out_simd = vec![0u64; np * w];
        let mut scratch = Vec::with_capacity(ne);

        let ref_bits = sweep_scalar(&players, &entities, &mut out_scalar);
        let simd_bits = unsafe { sweep_avx2(&players, &entities, &mut out_simd, &mut scratch) };
        assert_eq!(ref_bits, simd_bits);
        assert_eq!(out_scalar, out_simd);

        for _ in 0..5 {
            black_box(sweep_scalar(&players, &entities, &mut out_scalar));
        }
        let mut best_scalar = u64::MAX;
        for _ in 0..40 {
            let t0 = Instant::now();
            black_box(sweep_scalar(&players, &entities, &mut out_scalar));
            best_scalar = best_scalar.min(t0.elapsed().as_nanos() as u64);
        }

        for _ in 0..10 {
            black_box(unsafe { sweep_avx2(&players, &entities, &mut out_simd, &mut scratch) });
        }
        let mut best_simd = u64::MAX;
        let mut sum_simd = 0u64;
        let reps_simd = 100u64;
        for _ in 0..reps_simd {
            let t0 = Instant::now();
            black_box(unsafe { sweep_avx2(&players, &entities, &mut out_simd, &mut scratch) });
            let dt = t0.elapsed().as_nanos() as u64;
            best_simd = best_simd.min(dt);
            sum_simd += dt;
        }
        let pairs = (np * ne) as f64;
        println!(
            "TRACK rust-scalar np={np} ne={ne} bits={ref_bits} best_ns={best_scalar} ns_per_pair={:.3}",
            best_scalar as f64 / pairs
        );
        println!(
            "TRACK rust-avx2   np={np} ne={ne} bits={simd_bits} best_ns={best_simd} ns_per_pair={:.3} mean_ns_per_pair={:.3}",
            best_simd as f64 / pairs,
            (sum_simd / reps_simd) as f64 / pairs
        );
    }

    if mode == "all" || mode == "mesh" {
        let chunks = Arc::new(generate_world_chunks(NUM_CHUNKS));

        // 1) Persistent barrier-synchronized thread pool (zero per-rep thread spawn overhead, fair vs PoolTasks).
        let reps = 15u64;
        let (best_ns, sum_ns, last) = if threads == 1 {
            let mut worker = MeshWorker {
                quads: Vec::with_capacity(WORKER_QUAD_CAP),
            };
            let run_once = |w: &mut MeshWorker| -> (u64, u64) {
                let mut q_total = 0u64;
                let mut c_total = 0u64;
                for c in chunks.iter() {
                    let cs = mesh_chunk_into(&c.blocks, &mut w.quads);
                    q_total += w.quads.len() as u64;
                    c_total ^= cs;
                }
                (q_total, c_total)
            };
            let warm = run_once(&mut worker);
            let mut best = u64::MAX;
            let mut sum = 0u64;
            let mut last = warm;
            for _ in 0..reps {
                let t0 = Instant::now();
                let res = run_once(&mut worker);
                black_box(res.1);
                let dt = t0.elapsed().as_nanos() as u64;
                best = best.min(dt);
                sum += dt;
                last = res;
            }
            assert_eq!(last, warm);
            (best, sum, last)
        } else {
            let start_bar = Arc::new(Barrier::new(threads + 1));
            let end_bar = Arc::new(Barrier::new(threads + 1));
            let stop = Arc::new(AtomicBool::new(false));
            let results: Arc<Vec<std::sync::Mutex<(u64, u64)>>> = Arc::new(
                (0..threads).map(|_| std::sync::Mutex::new((0, 0))).collect(),
            );
            let mut handles = Vec::with_capacity(threads);
            for w_idx in 0..threads {
                let chunks_c = Arc::clone(&chunks);
                let sb = Arc::clone(&start_bar);
                let eb = Arc::clone(&end_bar);
                let st = Arc::clone(&stop);
                let res_c = Arc::clone(&results);
                let start = (w_idx * NUM_CHUNKS) / threads;
                let end = ((w_idx + 1) * NUM_CHUNKS) / threads;
                handles.push(std::thread::spawn(move || {
                    let mut quads = Vec::with_capacity(WORKER_QUAD_CAP);
                    loop {
                        sb.wait();
                        if st.load(Ordering::Acquire) {
                            break;
                        }
                        let mut q_total = 0u64;
                        let mut c_total = 0u64;
                        for c in &chunks_c[start..end] {
                            let cs = mesh_chunk_into(&c.blocks, &mut quads);
                            q_total += quads.len() as u64;
                            c_total ^= cs;
                        }
                        *res_c[w_idx].lock().unwrap() = (q_total, c_total);
                        eb.wait();
                    }
                }));
            }
            let run_once = || -> (u64, u64) {
                start_bar.wait();
                end_bar.wait();
                let mut q_total = 0u64;
                let mut c_total = 0u64;
                for r in results.iter() {
                    let (q, c) = *r.lock().unwrap();
                    q_total += q;
                    c_total ^= c;
                }
                (q_total, c_total)
            };
            let warm = run_once();
            let mut best = u64::MAX;
            let mut sum = 0u64;
            let mut last = warm;
            for _ in 0..reps {
                let t0 = Instant::now();
                let res = run_once();
                black_box(res.1);
                let dt = t0.elapsed().as_nanos() as u64;
                best = best.min(dt);
                sum += dt;
                last = res;
            }
            assert_eq!(last, warm);
            stop.store(true, Ordering::Release);
            start_bar.wait();
            for h in handles {
                h.join().unwrap();
            }
            (best, sum, last)
        };
        println!(
            "MESH rust-pool    threads={threads} chunks={NUM_CHUNKS} quads={} checksum={} best_ms={:.3} mean_ms={:.3}",
            last.0,
            last.1,
            best_ns as f64 / 1_000_000.0,
            (sum_ns / reps) as f64 / 1_000_000.0
        );
    }
}
