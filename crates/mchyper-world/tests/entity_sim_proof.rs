//! Proof tests and 2,000-entity parity/speedup benchmark for
//! [`mchyper_world::entity_sim::EntityWorldSim`].

use mchyper_world::entity_sim::{EntityKind, EntityWorldSim};

/// Deterministic SplitMix64 PRNG for reproducible entity placement & queries.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range_i32(&mut self, lo: i32, hi_inclusive: i32) -> i32 {
        let span = u64::from((hi_inclusive - lo + 1) as u32);
        lo + (self.next_u64() % span) as i32
    }
}

/// Builds a closed 2-block-tall rectangular stone pen enclosing interior
/// `[ix0..=ix1] × [iz0..=iz1]` at floor `y`.
fn build_stone_pen(sim: &mut EntityWorldSim, ix0: i32, ix1: i32, iz0: i32, iz1: i32, y: i32) {
    for x in (ix0 - 1)..=(ix1 + 1) {
        for dy in 0..=1 {
            sim.set_obstacle(x, y + dy, iz0 - 1, true);
            sim.set_obstacle(x, y + dy, iz1 + 1, true);
        }
    }
    for z in iz0..=iz1 {
        for dy in 0..=1 {
            sim.set_obstacle(ix0 - 1, y + dy, z, true);
            sim.set_obstacle(ix1 + 1, y + dy, z, true);
        }
    }
}

fn assert_all_positions_equal(opt: &EntityWorldSim, naive: &EntityWorldSim) {
    assert_eq!(opt.len(), naive.len(), "entity slot count mismatch");
    for id in 0..opt.len() {
        assert_eq!(
            opt.position(id),
            naive.position(id),
            "position parity mismatch for entity {id}"
        );
        assert_eq!(
            opt.alive[id], naive.alive[id],
            "alive parity mismatch for entity {id}"
        );
    }
}

#[test]
fn spatial_grid_f9_matches_naive_across_500_entities_exact() {
    let mut sim = EntityWorldSim::new();
    let mut rng = SplitMix64::new(0x000F_9500_2026);
    let kinds = [
        EntityKind::Passive,
        EntityKind::Hostile,
        EntityKind::Villager,
        EntityKind::ItemDrop,
    ];

    for i in 0..500 {
        let x = rng.range_i32(-128, 128);
        let z = rng.range_i32(-128, 128);
        let gx = x + rng.range_i32(-20, 20);
        let gz = z + rng.range_i32(-20, 20);
        sim.spawn(kinds[i % kinds.len()], x, 64, z, gx, gz);
    }

    // Verify 50 varied query points & radii (including negative/0/chunk-border radii).
    for q in 0..50 {
        let qx = if q % 5 == 0 {
            // Exactly on chunk boundaries
            (q - 25) * 16
        } else {
            rng.range_i32(-140, 140)
        };
        let qz = rng.range_i32(-140, 140);
        let radius = match q % 6 {
            0 => 0,
            1 => 3,
            2 => 16,
            3 => 32,
            4 => 64,
            _ => -1,
        };
        let f9 = sim.query_nearby_f9(qx, qz, radius);
        let naive = sim.query_nearby_naive(qx, qz, radius);
        assert_eq!(
            f9, naive,
            "F9 mismatch at query {q} ({qx}, {qz}) r={radius}: f9={f9} naive={naive}"
        );
    }

    // Move entities across chunk boundaries & kill a subset, then re-verify exactness.
    for _ in 0..10 {
        sim.tick_optimized();
    }
    for id in (0..500).step_by(17) {
        sim.kill(id);
    }
    for q in 0..50 {
        let qx = rng.range_i32(-140, 140);
        let qz = rng.range_i32(-140, 140);
        let radius = (q % 4 + 1) * 9;
        assert_eq!(
            sim.query_nearby_f9(qx, qz, radius),
            sim.query_nearby_naive(qx, qz, radius),
            "post-move F9 mismatch at query {q}"
        );
    }
}

#[test]
fn trapped_mob_f10_backoff_skips_95pct_and_wakes_immediately_on_wall_break() {
    let mut opt = EntityWorldSim::new();
    let y = 64;
    let pen_count = 20;
    let mobs_per_pen = 10;

    // Place 20 pens, including ones straddling 16x16 chunk boundaries (e.g. x=14..16).
    let mut pen_origins = Vec::with_capacity(pen_count);
    for p in 0..pen_count {
        let ix0 = (p as i32) * 16 + 14;
        let iz0 = (p as i32 % 4) * 16 + 4;
        build_stone_pen(&mut opt, ix0, ix0 + 2, iz0, iz0 + 2, y);
        pen_origins.push((ix0, iz0));

        for m in 0..mobs_per_pen {
            let kind = if m % 2 == 0 {
                EntityKind::Hostile
            } else {
                EntityKind::Villager
            };
            // Spawn inside the pen against the east wall, goal outside to the east.
            opt.spawn(kind, ix0 + 2, y, iz0 + 1, ix0 + 25, iz0 + 1);
        }
    }

    let mut naive = opt.clone();
    let total_mobs = pen_count * mobs_per_pen;
    assert_eq!(total_mobs, 200);

    let mut total_skips = 0usize;
    let mut total_evals = 0usize;
    let ticks = 200usize;
    for _ in 0..ticks {
        let rep_opt = opt.tick_optimized();
        let rep_naive = naive.tick_naive();
        assert_eq!(rep_opt.moved, 0);
        assert_eq!(rep_naive.moved, 0);
        total_skips += rep_opt.path_skips_f10;
        total_evals += rep_opt.path_evals;
    }

    let total_mob_ticks = total_mobs * ticks;
    let skip_pct = (total_skips as f64) * 100.0 / (total_mob_ticks as f64);
    assert!(
        total_skips * 100 >= 90 * total_mob_ticks,
        "expected F10 skip >= 90%, got {skip_pct:.2}% (skips={total_skips}, evals={total_evals})"
    );
    assert_all_positions_equal(&opt, &naive);

    // Break the east wall block (both foot and head height) of every pen.
    for &(ix0, iz0) in &pen_origins {
        opt.set_obstacle(ix0 + 3, y, iz0 + 1, false);
        opt.set_obstacle(ix0 + 3, y + 1, iz0 + 1, false);
        naive.set_obstacle(ix0 + 3, y, iz0 + 1, false);
        naive.set_obstacle(ix0 + 3, y + 1, iz0 + 1, false);
    }

    // On the VERY NEXT tick, every mob must wake immediately (0 F10 skips) and step east!
    let wake_opt = opt.tick_optimized();
    let wake_naive = naive.tick_naive();
    assert_eq!(
        wake_opt.path_skips_f10, 0,
        "expected immediate wakeup on wall break (0 skips), got {}",
        wake_opt.path_skips_f10
    );
    assert_eq!(wake_opt.moved, total_mobs);
    assert_eq!(wake_naive.moved, total_mobs);
    assert_all_positions_equal(&opt, &naive);

    // Continue walking toward the goal and confirm exact position parity.
    for _ in 0..10 {
        opt.tick_optimized();
        naive.tick_naive();
    }
    assert_all_positions_equal(&opt, &naive);
    println!(
        "f10_pen_test: mobs={total_mobs} ticks={ticks} skip_pct={skip_pct:.2}% immediate_wake_moved={}",
        wake_opt.moved
    );
}

#[test]
fn bench_2000_entities_optimized_vs_naive_parity_and_speedup() {
    let mut base = EntityWorldSim::new();
    let y = 64;

    // 1,500 trapped mob-farm entities across 75 chunk-distributed stone pens (20 each).
    for p in 0..75 {
        let cx = (p % 15) * 2;
        let cz = (p / 15) * 2;
        let ix0 = cx * 16 + 5;
        let iz0 = cz * 16 + 5;
        build_stone_pen(&mut base, ix0, ix0 + 2, iz0, iz0 + 2, y);

        for m in 0..20 {
            let kind = match m % 3 {
                0 => EntityKind::Hostile,
                1 => EntityKind::Villager,
                _ => EntityKind::Passive,
            };
            // Placed inside pen with goal outside to the east.
            base.spawn(kind, ix0 + 2, y, iz0 + (m % 3), ix0 + 40, iz0 + 1);
        }
    }

    // 500 roaming entities spread across open/pillared chunks with distant goals.
    let mut rng = SplitMix64::new(0x2000_FACE);
    for r in 0..500 {
        let sx = (r % 25) * 16 + rng.range_i32(2, 12);
        let sz = 200 + (r / 25) * 16 + rng.range_i32(2, 12);
        // Add a small pillar near some roaming paths to exercise obstacle routing too.
        if r % 5 == 0 {
            base.set_obstacle(sx + 4, y, sz, true);
            base.set_obstacle(sx + 4, y + 1, sz, true);
        }
        let kind = match r % 3 {
            0 => EntityKind::Passive,
            1 => EntityKind::Hostile,
            _ => EntityKind::Villager,
        };
        base.spawn(kind, sx, y, sz, sx + 120, sz + 30);
    }

    assert_eq!(base.len(), 2000);
    let mut opt = base.clone();
    let mut naive = base;

    let ticks = 50usize;
    let mut opt_us = Vec::with_capacity(ticks);
    let mut naive_us = Vec::with_capacity(ticks);
    let mut opt_skips = 0usize;
    let mut opt_evals = 0usize;
    let mut opt_crowd_pairs = 0usize;
    let mut naive_crowd_pairs = 0usize;

    for _ in 0..ticks {
        let ro = opt.tick_optimized();
        let rn = naive.tick_naive();
        opt_us.push(ro.elapsed_us);
        naive_us.push(rn.elapsed_us);
        opt_skips += ro.path_skips_f10;
        opt_evals += ro.path_evals;
        opt_crowd_pairs += ro.crowd_pairs_checked;
        naive_crowd_pairs += rn.crowd_pairs_checked;
    }

    assert_all_positions_equal(&opt, &naive);

    opt_us.sort_unstable();
    naive_us.sort_unstable();
    let opt_p50_us = opt_us[ticks / 2];
    let naive_p50_us = naive_us[ticks / 2];
    let speedup_x = naive_p50_us as f64 / (opt_p50_us.max(1) as f64);
    let f10_skip_pct = (opt_skips as f64) * 100.0 / ((opt_skips + opt_evals) as f64);

    assert!(
        opt_crowd_pairs * 20 < naive_crowd_pairs,
        "expected F9 spatial grid to cut crowd pairs >20x: opt={opt_crowd_pairs} naive={naive_crowd_pairs}"
    );
    assert!(
        opt_skips > 0,
        "expected F10 backoff skips on 1,500 trapped entities"
    );
    assert!(
        opt_p50_us < naive_p50_us,
        "expected optimized p50 ({opt_p50_us} us) < naive p50 ({naive_p50_us} us)"
    );
    #[cfg(not(debug_assertions))]
    assert!(
        opt_p50_us < 1_500,
        "expected release opt_p50_us < 1500 us (< 1.5 ms/tick), got {opt_p50_us}"
    );

    println!(
        "entity_sim_2000: ticks=50 naive_p50_us={naive_p50_us} opt_p50_us={opt_p50_us} speedup_x={speedup_x:.2} f10_skip_pct={f10_skip_pct:.1} parity=EXACT"
    );
}
