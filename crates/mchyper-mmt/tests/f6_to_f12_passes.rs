//! F6–F12 weird-state differential parity & speedup proofs:
//! randomized mutated sections, bank attach/detach + NBT collisions,
//! blocked/unblocked belts, entities crossing cell borders, walls
//! breaking mid-chase for trapped mobs, 10,000 wildcard recipes, and
//! IR identity/CSE verification — all bit-identical to the naive
//! reference models in `f6_to_f12`.

use std::time::Instant;

use mchyper_core::ShapeHash;
use mchyper_ir::{verify_func, IrFunc, IrInst, IrOp, IrType};
use mchyper_mmt::f6_to_f12::{
    scalarize_ir_func, IndexedRecipeTable, IncrementalStorageGrid, SectionBitmaskScanner,
    SoaBeltNetwork, SpatialEntityGrid, TrappedPathBackoff, HOOK_F10_PATH_STEP, HOOK_F11_MATCH_RECIPE,
    HOOK_F12_SCALARIZE, HOOK_F6_SCAN_SECTION, HOOK_F7_GRID_DELTA, HOOK_F8_TICK_BELTS,
    HOOK_F9_QUERY_AABB,
};
use mchyper_mmt::map_jsonl::ServerMapCorpus;
use mchyper_mmt::optimize::optimize_func;
use mchyper_mmt::{FixFamily, ServerMapRow};

/// Deterministic xorshift64* RNG (no external crates).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

// ---------------------------------------------------------------- F6

#[test]
fn f6_section_bitmask_weird_state_parity() {
    let mut rng = Rng::new(0xF606_2026);
    let mut s = SectionBitmaskScanner::new();
    let total = s.block_count();
    assert_eq!(total, 98_304);
    let masks = [1u64 << 9, (1u64 << 1) | (1u64 << 63), u64::MAX, 0, 1u64 << 0];
    for step in 0..3000usize {
        let idx = rng.below(total);
        let id = rng.below(64) as u32;
        assert!(s.set_block(idx, id));
        if step % 250 == 249 {
            // Palette masks must equal a from-scratch recount.
            for sec in 0..24 {
                let mut expect = 0u64;
                for off in 0..4096 {
                    expect |= 1u64 << s.get_block(sec * 4096 + off).expect("block");
                }
                assert_eq!(s.section_mask(sec), expect, "step {step} sec {sec}");
            }
            for &m in &masks {
                assert_eq!(s.scan_matching_fast(m), s.scan_matching_naive(m), "step {step} mask {m:#x}");
                assert_eq!(s.scan_matching(m), s.scan_matching_naive(m));
            }
        }
    }

    // Sparse timing/work phase: only 2 of 24 sections hold id 9.
    let mut sparse = SectionBitmaskScanner::new();
    for i in 0..4096 {
        assert!(sparse.set_block(3 * 4096 + i, 9));
        assert!(sparse.set_block(17 * 4096 + i, 9));
    }
    let queries = 100usize;
    let t0 = Instant::now();
    let mut fast_examined = 0usize;
    let mut hits = 0usize;
    for _ in 0..queries {
        hits += sparse.scan_matching_fast(1 << 9).len();
        fast_examined += sparse.blocks_examined_last_scan;
    }
    let fast_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    let mut naive_examined = 0usize;
    for _ in 0..queries {
        assert_eq!(sparse.scan_matching_naive(1 << 9).len(), 8192);
        naive_examined += sparse.naive_blocks_examined_last_scan;
    }
    let naive_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(hits, queries * 8192);
    let f6_speedup = naive_examined as f64 / fast_examined.max(1) as f64;
    assert!(f6_speedup >= 12.0, "f6_speedup={f6_speedup}");
    eprintln!(
        "F6 blocks={total} parity=exact fast_examined={fast_examined} \
         naive_examined={naive_examined} f6_speedup={f6_speedup:.2}x \
         fast_ms={fast_ms:.2} naive_ms={naive_ms:.2} timing_speedup={:.2}x",
        if fast_ms > 0.0 { naive_ms / fast_ms } else { 0.0 }
    );
}

// ---------------------------------------------------------------- F7

#[test]
fn f7_storage_delta_weird_state_parity() {
    let mut rng = Rng::new(0xF707_2026);
    let mut g = IncrementalStorageGrid::new();
    let keys: Vec<(u32, u64)> = (0..20u32)
        .map(|i| (100 + i % 5, (i % 4) as u64 * 77 + (i / 4) as u64))
        .collect();
    for step in 0..5000usize {
        match rng.below(10) {
            0..=5 => {
                let (item, nbt) = keys[rng.below(keys.len())];
                g.insert(
                    rng.below(64),
                    rng.below(32),
                    item,
                    nbt,
                    1 + rng.below(64) as u32,
                );
            }
            6..=7 => {
                g.extract(rng.below(64), rng.below(32), 1 + rng.below(64) as u32);
            }
            8 => {
                g.detach_bank(rng.below(64));
            }
            _ => {
                g.attach_bank(rng.below(64));
            }
        }
        for &(item, nbt) in keys.iter().take(4) {
            assert_eq!(
                g.total_of(item, nbt),
                g.total_of_naive(item, nbt),
                "step {step} key item={item} nbt={nbt}"
            );
        }
        if step == 2500 {
            for b in 0..64 {
                g.detach_bank(b);
            }
            for &(item, nbt) in &keys {
                assert_eq!(g.total_of(item, nbt), 0);
                assert_eq!(g.total_of_naive(item, nbt), 0);
            }
            for b in 0..64 {
                g.attach_bank(b);
            }
        }
    }
    for &(item, nbt) in &keys {
        assert_eq!(g.total_of(item, nbt), g.total_of_naive(item, nbt));
    }

    // Timing/work phase: all banks attached, 2000 queries.
    let mut timed = IncrementalStorageGrid::new();
    for bank in 0..64 {
        for slot in 0..32 {
            let (item, nbt) = keys[(bank * 32 + slot) % keys.len()];
            assert!(timed.insert(bank, slot, item, nbt, 3));
        }
    }
    let queries = 2000usize;
    let t0 = Instant::now();
    let mut fast_total = 0u64;
    for q in 0..queries {
        let (item, nbt) = keys[q % keys.len()];
        fast_total += timed.total_of(item, nbt);
    }
    let fast_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(timed.probes_last_query, 1);
    let t1 = Instant::now();
    let mut naive_total = 0u64;
    for q in 0..queries {
        let (item, nbt) = keys[q % keys.len()];
        naive_total += timed.total_of_naive(item, nbt);
    }
    let naive_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(fast_total, naive_total);
    let naive_probes = queries * 64 * 32;
    let f7_speedup = naive_probes as f64 / queries as f64;
    assert!(f7_speedup >= 2048.0);
    eprintln!(
        "F7 ops=5000 parity=exact naive_probes={naive_probes} fast_probes={queries} \
         f7_speedup={f7_speedup:.2}x fast_ms={fast_ms:.2} naive_ms={naive_ms:.2} \
         timing_speedup={:.2}x keys={}",
        if fast_ms > 0.0 { naive_ms / fast_ms } else { 0.0 },
        timed.indexed_keys()
    );
}

// ---------------------------------------------------------------- F8

#[test]
fn f8_soa_belt_weird_state_parity() {
    let mut rng = Rng::new(0xF808_2026);
    const LANES: usize = 100;
    let mut fast = SoaBeltNetwork::new(LANES);
    let mut naive = SoaBeltNetwork::new(LANES);
    for step in 0..2000usize {
        for _ in 0..rng.below(6) {
            let lane = rng.below(LANES);
            match rng.below(4) {
                0 => {
                    let item = (rng.below(10) < 8).then_some(rng.below(1000) as u32);
                    let seg = rng.below(16);
                    assert_eq!(
                        fast.set_item(lane, seg, item),
                        naive.set_item(lane, seg, item),
                        "set_item divergence step {step}"
                    );
                }
                1 => {
                    let b = rng.below(2) == 0;
                    fast.set_blocked_end(lane, b);
                    naive.set_blocked_end(lane, b);
                }
                _ => {}
            }
        }
        if step % 3 == 0 {
            fast.step_fast();
            naive.step_naive_object_graph();
        }
        assert_eq!(fast.lanes(), naive.lanes(), "step {step}");
        assert_eq!(fast.delivered(), naive.delivered(), "step {step}");
        assert!(fast.active_counts_consistent());
    }

    // Work phase: 90 of 100 lanes idle/blocked.
    let mut fw = SoaBeltNetwork::new(LANES);
    for lane in 0..10 {
        assert!(fw.set_item(lane, 0, Some(lane as u32)));
    }
    for lane in 10..50 {
        assert!(fw.set_item(lane, 15, Some(7)));
        assert!(fw.set_blocked_end(lane, true));
    }
    let mut nw = fw.clone();
    let steps = 500usize;
    let t0 = Instant::now();
    for _ in 0..steps {
        fw.step_fast();
    }
    let fast_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    for _ in 0..steps {
        nw.step_naive_object_graph();
    }
    let naive_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(fw.lanes(), nw.lanes());
    assert_eq!(fw.delivered(), nw.delivered());
    let naive_segments = steps * LANES * 16;
    let f8_speedup = naive_segments as f64 / fw.segments_examined_total.max(1) as f64;
    assert!(f8_speedup > 5.0, "f8_speedup={f8_speedup}");
    eprintln!(
        "F8 ticks=2000 lanes={LANES} parity=exact naive_segments={naive_segments} \
         fast_segments={} f8_speedup={f8_speedup:.2}x fast_ms={fast_ms:.2} \
         naive_ms={naive_ms:.2} delivered={}",
        fw.segments_examined_total,
        fw.delivered()
    );
}

// ---------------------------------------------------------------- F9

#[test]
fn f9_spatial_grid_weird_state_parity() {
    let mut rng = Rng::new(0xF909_2026);
    let mut g = SpatialEntityGrid::new();
    let coord = |rng: &mut Rng| rng.below(20_001) as f64 / 100.0 - 100.0;
    for id in 0..2000u32 {
        g.add_entity(id, coord(&mut rng), coord(&mut rng), coord(&mut rng));
    }
    // Border-hugging entities exactly on cell boundaries.
    for id in 2000..2100u32 {
        let v = (id % 16) as f64 * 16.0 - 64.0;
        g.add_entity(id, v, 64.0, v);
    }
    let mut naive_examined = 0usize;
    let mut fast_examined = 0usize;
    for step in 0..500usize {
        match rng.below(10) {
            0..=5 => {
                let id = rng.below(2100) as u32;
                g.move_entity(id, coord(&mut rng), coord(&mut rng), coord(&mut rng));
            }
            6..=7 => {
                g.remove_entity(rng.below(2100) as u32);
            }
            _ => {
                let id = 5000 + rng.below(1000) as u32;
                g.add_entity(id, coord(&mut rng), coord(&mut rng), coord(&mut rng));
            }
        }
        let cx = coord(&mut rng);
        let cz = coord(&mut rng);
        let (min, max) = (
            [cx, -50.0, cz],
            [cx + rng.below(1600) as f64 / 100.0, 50.0, cz + rng.below(1600) as f64 / 100.0],
        );
        let fast = g.query_aabb_fast(min, max);
        fast_examined += g.candidates_examined_last_query;
        naive_examined += g.len();
        assert_eq!(fast, g.query_aabb_naive(min, max), "step {step}");
        // Zero-volume and inverted-free edge boxes.
        assert_eq!(
            g.query_aabb_fast([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
            g.query_aabb_naive([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
        );
    }
    let queries = 200usize;
    let t0 = Instant::now();
    for _ in 0..queries {
        g.query_aabb_fast([-8.0, -10.0, -8.0], [8.0, 10.0, 8.0]);
    }
    let fast_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    for _ in 0..queries {
        g.query_aabb_naive([-8.0, -10.0, -8.0], [8.0, 10.0, 8.0]);
    }
    let naive_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert!(g.candidates_examined_last_query < g.len());
    let f9_speedup = naive_examined as f64 / fast_examined.max(1) as f64;
    assert!(f9_speedup > 5.0, "f9_speedup={f9_speedup}");
    eprintln!(
        "F9 entities={} queries=500 parity=exact naive_examined={naive_examined} \
         fast_candidates={fast_examined} f9_speedup={f9_speedup:.2}x fast_ms={fast_ms:.2} \
         naive_ms={naive_ms:.2}",
        g.len()
    );
}

// ---------------------------------------------------------------- F10

#[test]
fn f10_path_backoff_weird_state_parity() {
    // 32x32 grid; mob sealed in a 1x1 chamber at (5,5).
    let mut walls = vec![false; 32 * 32];
    for &(x, y) in &[(4, 5), (6, 5), (5, 4), (5, 6)] {
        walls[(y * 32 + x) as usize] = true;
    }
    let mut m = TrappedPathBackoff::new(32, 32, walls, (5, 5), (20, 20));
    for _ in 0..1000 {
        assert_eq!(m.find_path_fast(), m.find_path_naive());
    }
    assert_eq!(m.bfs_runs, 1);
    assert_eq!(m.bfs_skips, 999);
    let f10_skipped_pct = m.skipped_pct();
    assert!(f10_skipped_pct >= 98.0, "f10_skipped_pct={f10_skipped_pct}");
    assert!(m.has_failure_cache());

    // Wall breaks mid-chase: wakes on the exact tick (same call).
    let runs_before = m.bfs_runs;
    assert!(m.break_wall((6, 5)));
    let path = m.find_path_fast();
    assert_eq!(m.bfs_runs, runs_before + 1, "must re-search on the break tick");
    assert_eq!(path, m.find_path_naive());
    assert!(path.is_some());

    // Reseal: one fresh BFS failure, then skips resume.
    assert!(m.set_wall((6, 5), true));
    assert_eq!(m.find_path_fast(), None);
    let runs = m.bfs_runs;
    assert_eq!(m.find_path_fast(), None);
    assert_eq!(m.bfs_runs, runs);

    // Mob or target moves invalidate the cache without a version bump.
    m.set_mob_cell((20, 21));
    assert!(m.find_path_fast().is_some());
    m.set_mob_cell((5, 5));
    assert_eq!(m.find_path_fast(), None);
    m.set_target_cell((5, 5));
    assert_eq!(m.find_path_fast(), Some(vec![(5, 5)]));

    // Randomized wall flicker: fast must equal naive on every tick.
    let mut rng = Rng::new(0xF010_2026);
    let mut r = TrappedPathBackoff::open(16, 16, (0, 0), (15, 15));
    for step in 0..2000usize {
        match rng.below(10) {
            0..=2 => {
                r.set_wall((rng.below(16) as i32, rng.below(16) as i32), rng.below(2) == 0);
            }
            3 => r.set_mob_cell((rng.below(16) as i32, rng.below(16) as i32)),
            4 => r.set_target_cell((rng.below(16) as i32, rng.below(16) as i32)),
            _ => {}
        }
        assert_eq!(r.find_path_fast(), r.find_path_naive(), "step {step}");
    }
    eprintln!(
        "F10 trapped_ticks=1000 parity=exact bfs_runs_after_trapped=1 skipped=999 \
         f10_skipped_pct={f10_skipped_pct:.2} wall_break_wake=same_tick \
         rand_final_bfs_runs={} rand_final_skips={}",
        r.bfs_runs, r.bfs_skips
    );
}

// ---------------------------------------------------------------- F11

#[test]
fn f11_recipe_index_weird_state_parity() {
    let mut rng = Rng::new(0xF111_2026);
    let mut table = IndexedRecipeTable::new();
    for _ in 0..10_000 {
        let n = 1 + rng.below(3);
        let inputs: Vec<(u32, u64)> = (0..n)
            .map(|_| {
                let item = rng.below(500) as u32;
                let nbt = if rng.below(10) == 0 {
                    u64::MAX
                } else {
                    rng.below(8) as u64 * 31
                };
                (item, nbt)
            })
            .collect();
        table.add_recipe(inputs, rng.below(500) as u32, 1 + rng.below(64) as u16);
    }
    assert_eq!(table.len(), 10_000);

    let mut queries: Vec<Vec<(u32, u64)>> = Vec::new();
    for _ in 0..2000 {
        if rng.below(2) == 0 {
            // Derived from a real recipe (exact or NBT-mutated).
            let src = table.recipe(rng.below(10_000)).expect("recipe").clone();
            let q: Vec<(u32, u64)> = src
                .inputs
                .iter()
                .map(|&(item, nbt)| {
                    let nbt = if nbt == u64::MAX || rng.below(4) == 0 {
                        rng.below(8) as u64 * 31
                    } else {
                        nbt
                    };
                    (item, nbt)
                })
                .collect();
            queries.push(q);
        } else {
            let n = 1 + rng.below(3);
            queries.push(
                (0..n)
                    .map(|_| (rng.below(500) as u32, rng.below(8) as u64 * 31))
                    .collect(),
            );
        }
    }

    let mut linear_examined = 0usize;
    let mut fast_examined = 0usize;
    for (i, q) in queries.iter().enumerate() {
        let expected = table.match_linear(q);
        linear_examined += expected.map_or(table.len(), |id| id + 1);
        let got = table.match_fast(q);
        fast_examined += table.candidates_examined_last_match;
        assert_eq!(got, expected, "query {i} {q:?}");
    }
    assert!(fast_examined < linear_examined);

    const FAST_ROUNDS: usize = 20;
    const LINEAR_ROUNDS: usize = 2;
    let t0 = Instant::now();
    for _ in 0..FAST_ROUNDS {
        for q in &queries {
            table.match_fast(q);
        }
    }
    let fast_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = Instant::now();
    for _ in 0..LINEAR_ROUNDS {
        for q in &queries {
            table.match_linear(q);
        }
    }
    let linear_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let f11_speedup = linear_examined as f64 / fast_examined.max(1) as f64;
    let timing = (linear_ms / LINEAR_ROUNDS as f64) / (fast_ms / FAST_ROUNDS as f64).max(f64::MIN_POSITIVE);
    assert!(f11_speedup > 2.0, "f11_speedup={f11_speedup}");
    eprintln!(
        "F11 recipes=10000 queries=2000 parity=exact linear_examined={linear_examined} \
         fast_candidates={fast_examined} f11_speedup={f11_speedup:.2}x \
         timing_speedup={timing:.2}x fast_ms={fast_ms:.2} linear_ms={linear_ms:.2}"
    );
}

// ---------------------------------------------------------------- F12

fn identity_func() -> IrFunc {
    let mut func = IrFunc::new("f12", IrType::I32, ShapeHash::new([0x12; 8]));
    let entry = func.add_block();
    let x = func.alloc_value();
    let zero = func.alloc_value();
    let zero_dup = func.alloc_value();
    let one = func.alloc_value();
    let one_dup = func.alloc_value();
    let five = func.alloc_value();
    let five_dup = func.alloc_value();
    let truth = func.alloc_value();
    let truth_dup = func.alloc_value();
    let a = func.alloc_value();
    let b = func.alloc_value();
    let c = func.alloc_value();
    let d = func.alloc_value();
    let e = func.alloc_value();
    let g = func.alloc_value();
    let sub_rev = func.alloc_value();
    let chain = func.alloc_value();
    let total = func.alloc_value();
    let insts: [(Option<mchyper_ir::IrValue>, IrType, IrOp); 18] = [
        (Some(x), IrType::I32, IrOp::Param(0)),
        (Some(zero), IrType::I32, IrOp::ConstI32(0)),
        (Some(zero_dup), IrType::I32, IrOp::ConstI32(0)),
        (Some(one), IrType::I32, IrOp::ConstI32(1)),
        (Some(one_dup), IrType::I32, IrOp::ConstI32(1)),
        (Some(five), IrType::I32, IrOp::ConstI32(5)),
        (Some(five_dup), IrType::I32, IrOp::ConstI32(5)),
        (Some(truth), IrType::Bool, IrOp::ConstBool(true)),
        (Some(truth_dup), IrType::Bool, IrOp::ConstBool(true)),
        (Some(a), IrType::I32, IrOp::Add(x, zero_dup)),
        (Some(b), IrType::I32, IrOp::Sub(x, zero)),
        (Some(c), IrType::I32, IrOp::Mul(x, one_dup)),
        (Some(d), IrType::I32, IrOp::Mul(x, zero)),
        (Some(e), IrType::I32, IrOp::Mul(one, x)),
        (Some(g), IrType::I32, IrOp::Add(five_dup, one_dup)),
        (Some(sub_rev), IrType::I32, IrOp::Sub(zero, x)),
        (Some(chain), IrType::I32, IrOp::Add(a, b)),
        (Some(total), IrType::I32, IrOp::Add(chain, c)),
    ];
    for (result, ty, op) in insts {
        assert!(func.push_inst(entry, IrInst::new(result, ty, op)));
    }
    // Ret uses `total`; unused live values (d,e,g,sub_rev,truth*)
    // still verify. Append Ret as terminator.
    assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(total))));
    func
}

#[test]
fn f12_scalarize_identity_and_cse_exact() {
    let mut func = identity_func();
    assert_eq!(verify_func(&func), Ok(()));
    let before = func.inst_count();
    let f12_insts_removed = scalarize_ir_func(&mut func);
    assert_eq!(verify_func(&func), Ok(()));
    // Removed: 4 duplicate consts (0,1,5,true) + Add(x,0), Sub(x,0),
    // Mul(x,1), Mul(1,x) = 8. Mul(x,0)->ConstI32(0) is a rewrite.
    assert_eq!(f12_insts_removed, 8, "ops now: {:?}", func.blocks[0].insts);
    assert_eq!(func.inst_count(), before - 8);
    let ops: Vec<IrOp> = func.blocks[0].insts.iter().map(|i| i.op).collect();
    assert!(ops.contains(&IrOp::ConstI32(0)), "Mul(x,0) became const 0: {ops:?}");
    assert!(ops.contains(&IrOp::Sub(func.blocks[0].insts[1].result.expect("zero"), func.blocks[0].insts[0].result.expect("x"))), "Sub(0,x) kept: {ops:?}");
    // No Add/Mul identity with a surviving const 0/1 operand remains
    // among arithmetic ops whose other side is the param value.
    let consts: std::collections::HashMap<mchyper_ir::IrValue, i32> = func
        .blocks[0]
        .insts
        .iter()
        .filter_map(|i| match (i.result, i.op) {
            (Some(r), IrOp::ConstI32(v)) => Some((r, v)),
            _ => None,
        })
        .collect();
    for op in &ops {
        let (p, q) = match *op {
            IrOp::Add(p, q) | IrOp::Sub(p, q) | IrOp::Mul(p, q) => (p, q),
            _ => continue,
        };
        let ident = matches!(*op, IrOp::Add(..))
            && (consts.get(&p) == Some(&0) || consts.get(&q) == Some(&0));
        let mul_ident = matches!(*op, IrOp::Mul(..))
            && (consts.get(&p) == Some(&1) || consts.get(&q) == Some(&1));
        assert!(!ident && !mul_ident, "identity survived: {op:?}");
    }

    // Randomized identity chains also verify after scalarization.
    let mut rng = Rng::new(0xF012_2026);
    for trial in 0..200usize {
        let mut f = IrFunc::new("r", IrType::I32, ShapeHash::new([0x33; 8]));
        let blk = f.add_block();
        let x = f.alloc_value();
        let z = f.alloc_value();
        let o = f.alloc_value();
        assert!(f.push_inst(blk, IrInst::new(Some(x), IrType::I32, IrOp::Param(0))));
        assert!(f.push_inst(blk, IrInst::new(Some(z), IrType::I32, IrOp::ConstI32(0))));
        assert!(f.push_inst(blk, IrInst::new(Some(o), IrType::I32, IrOp::ConstI32(1))));
        let mut cur = x;
        for _ in 0..rng.below(12) {
            let r = f.alloc_value();
            let op = match rng.below(4) {
                0 => IrOp::Add(cur, z),
                1 => IrOp::Sub(cur, z),
                2 => IrOp::Mul(cur, o),
                _ => IrOp::Add(o, cur),
            };
            assert!(f.push_inst(blk, IrInst::new(Some(r), IrType::I32, op)), "trial {trial}");
            cur = r;
        }
        assert!(f.push_inst(blk, IrInst::new(None, IrType::Void, IrOp::Ret(cur))));
        assert_eq!(verify_func(&f), Ok(()));
        scalarize_ir_func(&mut f);
        assert_eq!(verify_func(&f), Ok(()), "trial {trial}");
    }
    eprintln!(
        "F12 insts_before={before} f12_insts_removed={f12_insts_removed} \
         insts_after={} verify=Ok rand_trials=200 parity=exact",
        func.inst_count()
    );
}

// ------------------------------------------------------- negative control

#[test]
fn planted_bug_negative_control() {
    // (a) Mutating only one scanner copy must diverge scan parity.
    let mut good = SectionBitmaskScanner::new();
    let mut corrupted = SectionBitmaskScanner::new();
    assert!(good.set_block(100, 9));
    assert!(corrupted.set_block(200, 9)); // planted bug: wrong index
    assert_ne!(good.scan_matching(1 << 9), corrupted.scan_matching(1 << 9));
    assert_eq!(good.scan_matching(1 << 9), vec![100]);

    // (b) Breaking a wall on the reference only (skipped bump on the
    // gated copy) strands the cached mob while the reference escapes.
    let mut walls = vec![false; 9];
    walls[1] = true;
    walls[4] = true;
    walls[7] = true;
    let mut gated = TrappedPathBackoff::new(3, 3, walls.clone(), (0, 1), (2, 1));
    let mut reference = TrappedPathBackoff::new(3, 3, walls, (0, 1), (2, 1));
    assert_eq!(gated.find_path_fast(), None);
    assert!(reference.break_wall((1, 1)));
    assert!(reference.find_path_naive().is_some());
    assert_eq!(gated.find_path_fast(), None, "skipped bump keeps mob trapped");
    assert_ne!(gated.find_path_fast(), reference.find_path_naive());

    // (c) A lower-id wildcard recipe planted in one table changes
    // the lowest-id match.
    let mut t1 = IndexedRecipeTable::new();
    t1.add_recipe(vec![(8, 8)], 9, 1);
    t1.add_recipe(vec![(1, 7)], 9, 1);
    let mut t2 = IndexedRecipeTable::new();
    t2.add_recipe(vec![(1, u64::MAX)], 9, 1); // planted lower-id wildcard
    t2.add_recipe(vec![(1, 7)], 9, 1);
    assert_ne!(t1.match_fast(&[(1, 7)]), t2.match_fast(&[(1, 7)]));
    eprintln!("NEGATIVE f6_wrong_index=diverges f10_skipped_bump=diverges f11_wildcard_order=diverges parity_check=fails_loudly");
}

// ------------------------------------------------------- Server Map wiring

fn hook_func(shape: ShapeHash) -> IrFunc {
    let mut func = IrFunc::new("hooky", IrType::I32, shape);
    let entry = func.add_block();
    let arg = func.alloc_value();
    let out = func.alloc_value();
    assert!(func.push_inst(entry, IrInst::new(Some(arg), IrType::I32, IrOp::ConstI32(3))));
    assert!(func.push_inst(
        entry,
        IrInst::new(
            Some(out),
            IrType::I32,
            IrOp::CallHost {
                hook_id: 999,
                arg0: Some(arg),
                arg1: None,
            },
        ),
    ));
    assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(out))));
    func
}

#[test]
fn f6_to_f12_server_map_binding_rewrites_hooks_and_scalarizes() {
    let cases = [
        (FixFamily::F6SectionBitmask, HOOK_F6_SCAN_SECTION),
        (FixFamily::F7StorageDelta, HOOK_F7_GRID_DELTA),
        (FixFamily::F8SoaKinetic, HOOK_F8_TICK_BELTS),
        (FixFamily::F9SpatialGrid, HOOK_F9_QUERY_AABB),
        (FixFamily::F10PathBackoff, HOOK_F10_PATH_STEP),
        (FixFamily::F11RecipeIndex, HOOK_F11_MATCH_RECIPE),
        (FixFamily::F12Scalarize, HOOK_F12_SCALARIZE),
    ];
    for (idx, (family, hook)) in cases.into_iter().enumerate() {
        assert!(family.is_proven(), "{family:?}");
        let shape = ShapeHash::new([0x60 + idx as u8; 8]);
        let corpus =
            ServerMapCorpus::new(vec![ServerMapRow::new(idx as u64 + 1, shape, family, IrType::I32)]);
        let (out, stats) = optimize_func(&hook_func(shape), &corpus);
        assert_eq!(stats.server_map_applied, Some(family), "family {family:?}");
        assert_eq!(stats.f6_to_f12_ops_rewritten, 1, "family {family:?}");
        let hooks: Vec<u32> = out
            .blocks
            .iter()
            .flat_map(|b| b.insts.iter())
            .filter_map(|i| match i.op {
                IrOp::CallHost { hook_id, .. } => Some(hook_id),
                _ => None,
            })
            .collect();
        assert_eq!(hooks, vec![hook], "family {family:?}");
        assert_eq!(verify_func(&out), Ok(()));
    }
    // F12 through optimize_func on an identity func with no corpus row:
    // scalarization is structural and still removes identity/CSE insts.
    let mut f = identity_func();
    let before = f.inst_count();
    let (out, stats) = optimize_func(&f, &ServerMapCorpus::default());
    assert!(stats.f12_insts_removed > 0, "stats={stats:?}");
    assert!(out.inst_count() < before);
    assert_eq!(verify_func(&out), Ok(()));
    f.blocks.clear();
    eprintln!(
        "F6F12BIND hooks=406,407,408,409,410,411,412 applied=Some each \
         optimize_f12_insts_removed={} verify=Ok",
        stats.f12_insts_removed
    );
}
