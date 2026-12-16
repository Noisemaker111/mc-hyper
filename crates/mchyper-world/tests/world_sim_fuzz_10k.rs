//! Lighting invariants under place/remove churn, a 10,000-tick seeded
//! item-conservation fuzz over chests/furnaces/pipes/redstone, and
//! planted-bug self-checks proving `check_invariants` catches faults.

use mchyper_core::BlockPos;
use mchyper_world::lighting::LightGrid;
use mchyper_world::sim::{
    pos_key, BlockEntityKind, RedstoneNet, ScheduledTick, WorldSim,
};

/// Deterministic SplitMix64 PRNG (no external crates).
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

    fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            0
        } else {
            self.next_u64() % bound
        }
    }
}

#[test]
fn lighting_add_remove_and_sky_invariants() {
    // Exact Manhattan falloff from a single level-15 source.
    let mut grid = LightGrid::new(16, 16, 16);
    grid.set_block_light_source(8, 8, 8, 15);
    for y in 0..16usize {
        for z in 0..16usize {
            for x in 0..16usize {
                let d = (x.abs_diff(8) + y.abs_diff(8) + z.abs_diff(8)) as u8;
                let expected = 15u8.saturating_sub(d);
                assert_eq!(
                    grid.block_light_at(x, y, z),
                    Some(expected),
                    "falloff at ({x},{y},{z})"
                );
            }
        }
    }
    grid.check_invariants().expect("single source invariants");
    println!("lighting: exact Manhattan falloff 15-d verified over 4096 cells");

    // Removing the only source leaves zero light everywhere (no ghost).
    grid.remove_block_light_source(8, 8, 8);
    assert!(grid.block_light.iter().all(|&v| v == 0), "ghost light left");
    grid.check_invariants().expect("after removal invariants");

    // Overlapping sources: removing one restores the other's field.
    grid.set_block_light_source(4, 8, 8, 15);
    grid.set_block_light_source(6, 8, 8, 15);
    grid.remove_block_light_source(4, 8, 8);
    assert_eq!(grid.block_light_at(4, 8, 8), Some(13));
    assert_eq!(grid.block_light_at(5, 8, 8), Some(14));
    assert_eq!(grid.block_light_at(6, 8, 8), Some(15));
    assert_eq!(grid.block_light_at(0, 8, 8), Some(9));
    grid.check_invariants().expect("overlap removal invariants");
    grid.remove_block_light_source(6, 8, 8);
    assert!(grid.block_light.iter().all(|&v| v == 0));
    println!("lighting: overlapping-source removal restored neighbour light exactly");

    // A full opaque wall casts a complete shadow.
    let mut walled = LightGrid::new(16, 16, 16);
    walled.set_block_light_source(2, 8, 8, 15);
    for y in 0..16usize {
        for z in 0..16usize {
            walled.set_opacity(8, y, z, 15);
        }
    }
    assert_eq!(walled.block_light_at(8, 8, 8), Some(0));
    assert_eq!(walled.block_light_at(9, 8, 8), Some(0));
    assert_eq!(walled.block_light_at(15, 8, 8), Some(0));
    assert_eq!(walled.block_light_at(7, 8, 8), Some(10));
    walled.check_invariants().expect("walled invariants");

    // Sky light: full 15 down open columns, sideways BFS under a roof.
    let mut sky = LightGrid::new(16, 16, 16);
    for z in 0..16usize {
        for x in 0..8usize {
            sky.set_opacity(x, 15, z, 15);
        }
    }
    sky.recompute_sky_light();
    assert_eq!(sky.sky_light_at(12, 0, 3), Some(15));
    assert_eq!(sky.sky_light_at(0, 15, 0), Some(0));
    assert_eq!(sky.sky_light_at(7, 14, 0), Some(14));
    assert_eq!(sky.sky_light_at(0, 14, 0), Some(7));
    sky.check_invariants().expect("sky invariants");
    println!("lighting: sky column 15 + roof BFS falloff verified");

    // Seeded churn: place/remove sources and toggle walls, invariants
    // checked after EVERY step.
    let mut rng = SplitMix64::new(0x5EED_2026_1215);
    let mut churn = LightGrid::new(16, 16, 16);
    let mut live: Vec<(usize, usize, usize)> = Vec::new();
    let mut history: Vec<String> = Vec::new();
    for step in 0..300u32 {
        match rng.below(10) {
            0..=4 => {
                let (x, y, z) = (
                    rng.below(16) as usize,
                    rng.below(16) as usize,
                    rng.below(16) as usize,
                );
                let level = 1 + rng.below(15) as u8;
                history.push(format!("{step}:place({x},{y},{z})={level}"));
                churn.set_block_light_source(x, y, z, level);
                if !live.contains(&(x, y, z)) {
                    live.push((x, y, z));
                }
            }
            5..=6 => {
                if !live.is_empty() {
                    let idx = rng.below(live.len() as u64) as usize;
                    let (x, y, z) = live.swap_remove(idx);
                    history.push(format!("{step}:remove({x},{y},{z})"));
                    churn.remove_block_light_source(x, y, z);
                }
            }
            7 => {
                let (x, y, z) = (
                    rng.below(16) as usize,
                    rng.below(16) as usize,
                    rng.below(16) as usize,
                );
                let opacity = [0u8, 2, 15][rng.below(3) as usize];
                history.push(format!("{step}:opacity({x},{y},{z})={opacity}"));
                churn.set_opacity(x, y, z, opacity);
            }
            _ => churn.recompute_sky_light(),
        }
        if let Err(e) = churn.check_invariants() {
            panic!(
                "lighting invariant broke at step {step}: {e}\nhistory_tail={:?}",
                &history[history.len().saturating_sub(25)..]
            );
        }
    }
    // Drain every source: no ghost light may remain.
    for (x, y, z) in live {
        churn.remove_block_light_source(x, y, z);
    }
    churn.recompute_sky_light();
    assert!(
        churn.block_light.iter().all(|&v| v == 0),
        "ghost light after draining all sources"
    );
    churn.check_invariants().expect("drained invariants");
    println!("lighting: 300-step seeded place/remove/wall churn invariant-clean");
}

#[test]
fn world_sim_10k_step_conservation_fuzz() {
    let mut world = WorldSim::new();
    let chest_a = BlockPos::new(0, 0, 0);
    let pipe1 = BlockPos::new(1, 0, 0);
    let furnace = BlockPos::new(2, 0, 0);
    let pipe2 = BlockPos::new(3, 0, 0);
    let chest_b = BlockPos::new(4, 0, 0);
    let chest_c = BlockPos::new(2, 2, 0);

    world.add_block_entity(
        chest_a,
        BlockEntityKind::chest_with_items(4, &[(0, 7, 64), (1, 7, 32), (2, 9, 10)]),
    );
    world.add_block_entity(
        pipe1,
        BlockEntityKind::item_pipe(furnace, 3),
    );
    world.add_block_entity(
        furnace,
        BlockEntityKind::furnace(Some((7, 5)), 20_000),
    );
    world.add_block_entity(pipe2, BlockEntityKind::item_pipe(chest_b, 2));
    world.add_block_entity(chest_b, BlockEntityKind::chest(6));
    world.add_block_entity(
        chest_c,
        BlockEntityKind::chest_with_items(2, &[(0, 3, 17)]),
    );

    // A redstone source powers a decaying field from the origin corner.
    world.set_redstone_source(BlockPos::new(0, 0, 0), 15);
    assert_eq!(world.redstone_power_at(BlockPos::new(0, 0, 0)), 15);
    assert_eq!(world.redstone_power_at(BlockPos::new(3, 0, 0)), 12);
    let mut net = RedstoneNet::default();
    net.set_source(BlockPos::new(5, 5, 5), 4);
    assert_eq!(net.power_at(BlockPos::new(5, 5, 5)), 4);
    assert_eq!(net.power_at(BlockPos::new(8, 5, 5)), 1);
    assert_eq!(net.power_at(BlockPos::new(9, 5, 5)), 0);

    let initial_items = world.total_items();
    assert_eq!(initial_items, 64 + 32 + 10 + 5 + 17);
    world.check_invariants().expect("initial invariants");

    let mut rng = SplitMix64::new(0xC0FF_EE10_0000_0001);
    let (mut transferred, mut smelted, mut executed) = (0u64, 0u64, 0u64);
    for step in 0..10_000u64 {
        // Seeded redstone activity: scheduled pulses + source changes.
        if rng.below(37) == 0 {
            let at = world.tick + 1 + rng.below(20);
            world.schedule_tick(ScheduledTick {
                execute_tick: at,
                pos: BlockPos::new(
                    rng.below(6) as i32,
                    rng.below(3) as i32,
                    rng.below(3) as i32,
                ),
                priority: rng.below(11) as i32 - 5,
                signal: rng.below(16) as u8,
            });
        }
        if rng.below(53) == 0 {
            world.set_redstone_source(
                BlockPos::new(
                    rng.below(6) as i32,
                    rng.below(3) as i32,
                    rng.below(3) as i32,
                ),
                rng.below(16) as u8,
            );
        }
        let stats = world.step_tick();
        transferred += stats.items_transferred;
        smelted += stats.items_smelted;
        executed += stats.ticks_executed;
        assert_eq!(
            world.total_items(),
            initial_items,
            "item conservation broke at tick {step}"
        );
        world
            .check_invariants()
            .unwrap_or_else(|e| panic!("sim invariant broke at tick {step}: {e}"));
    }

    assert_eq!(world.tick, 10_000);
    assert!(transferred > 0, "pipes never moved items");
    assert!(smelted > 0, "furnace never smelted");
    assert!(executed > 0, "no scheduled tick ever fired");
    println!(
        "10k fuzz: ticks=10000 transferred={transferred} smelted={smelted} \
         scheduled_executed={executed} total_items={} (initial {initial_items}) invariant=ok",
        world.total_items()
    );
    println!("10k fuzz: furnace={:?}", world.block_entity(furnace));
    println!(
        "10k fuzz: chest_a_items={}",
        kind_items(world.block_entity(chest_a))
    );
    println!(
        "10k fuzz: chest_b_items={}",
        kind_items(world.block_entity(chest_b))
    );
}

fn kind_items(kind: Option<&BlockEntityKind>) -> u64 {
    match kind {
        Some(BlockEntityKind::Chest { slots }) => slots
            .iter()
            .filter_map(|s| s.map(|(_, c)| u64::from(c)))
            .sum(),
        _ => 0,
    }
}

#[test]
fn planted_bug_self_check() {
    // (a) A stale ghost light cell injected directly into the grid.
    let mut grid = LightGrid::new(8, 8, 8);
    grid.set_block_light_source(1, 1, 1, 15);
    grid.remove_block_light_source(1, 1, 1);
    assert!(grid.block_light.iter().all(|&v| v == 0));
    grid.check_invariants().expect("clean grid passes");
    let ghost_idx = (4 * 8 + 4) * 8 + 4; // (x,y,z) = (4,4,4), layout (y*depth+z)*width+x
    grid.block_light[ghost_idx] = 12;
    let err = grid.check_invariants().expect_err("ghost light must be caught");
    assert!(err.contains("ghost"), "unexpected error: {err}");
    println!("planted-bug: ghost light caught: {err}");

    // (b1) A corrupted zero-count stack in a chest.
    let mut world = WorldSim::new();
    let chest = BlockPos::new(0, 0, 0);
    world.add_block_entity(
        chest,
        BlockEntityKind::chest_with_items(3, &[(0, 42, 5)]),
    );
    world.step_tick();
    assert_eq!(world.total_items(), 5);
    world.check_invariants().expect("clean world passes");
    if let Some(BlockEntityKind::Chest { slots }) =
        world.block_entity_mut(chest)
    {
        slots[0] = Some((42, 0)); // planted corruption
    }
    let err = world
        .check_invariants()
        .expect_err("zero-count stack must be caught");
    println!("planted-bug: zero-count stack caught: {err}");
    if let Some(BlockEntityKind::Chest { slots }) =
        world.block_entity_mut(chest)
    {
        slots[0] = Some((42, 5)); // repair
    }
    world.check_invariants().expect("repaired world passes");

    // (b2) Corrupted redstone power above 15.
    world.redstone_power.insert(pos_key(chest), 16);
    let err = world
        .check_invariants()
        .expect_err("power 16 must be caught");
    assert!(err.contains("16"), "unexpected error: {err}");
    println!("planted-bug: redstone power 16 caught: {err}");
}
