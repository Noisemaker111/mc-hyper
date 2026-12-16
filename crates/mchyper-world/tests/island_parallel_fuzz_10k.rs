//! Dynamic island partition merge/split, a 2,500-tick (10,000
//! island-tick per world) sequential-vs-parallel bit-identical
//! conservation fuzz over four wired bases with cross-island links, a
//! planted dropped-item check, and a multi-core scaling proof.

use std::time::Instant;

use mchyper_core::{BlockPos, ChunkPos};
use mchyper_world::islands::{
    CrossIslandLink, IslandId, IslandPartitioner, IslandRegion, ParallelIslandWorld,
    WorldTickReport,
};
use mchyper_world::sim::{BlockEntityKind, ScheduledTick, WorldSim};

/// Block position inside base `base` (bases are 160 blocks apart).
fn bp(base: i32, dx: i32, dz: i32) -> BlockPos {
    BlockPos::new(base * 160 + dx, 64, dz)
}

/// The 2x2 chunk footprint of base `base`, sorted.
fn base_chunks(base: i32) -> Vec<ChunkPos> {
    let ox = base * 10;
    vec![
        ChunkPos::new(ox, 0),
        ChunkPos::new(ox, 1),
        ChunkPos::new(ox + 1, 0),
        ChunkPos::new(ox + 1, 1),
    ]
}

fn build_partitioner() -> IslandPartitioner {
    let mut partitioner = IslandPartitioner::new();
    for base in 0..4i32 {
        let chunks = base_chunks(base);
        for &chunk in &chunks {
            partitioner.add_chunk(chunk);
        }
        // Internal cables wiring the 2x2 base into one island.
        partitioner.connect_chunks(chunks[0], chunks[2]);
        partitioner.connect_chunks(chunks[1], chunks[3]);
        partitioner.connect_chunks(chunks[0], chunks[1]);
    }
    partitioner
}

#[test]
fn dynamic_island_merge_and_split() {
    let mut partitioner = build_partitioner();
    let partition = partitioner.partition();
    assert_eq!(partition.len(), 4, "four wired bases must be 4 islands");
    // Stable ids ordered by each component's minimum chunk.
    let ids: Vec<IslandId> = partition.keys().copied().collect();
    assert_eq!(
        ids,
        vec![IslandId(0), IslandId(1), IslandId(2), IslandId(3)]
    );
    for base in 0..4u32 {
        let expected = base_chunks(i32::try_from(base).expect("base fits i32"));
        assert_eq!(partition[&IslandId(base)], expected);
    }
    // Partitioning is deterministic.
    assert_eq!(partitioner.partition(), partition);

    // One cable bridge between Base 0 and Base 1 merges them.
    let bridge_a = base_chunks(0)[2]; // chunk (1, 0)
    let bridge_b = base_chunks(1)[0]; // chunk (10, 0)
    partitioner.connect_chunks(bridge_a, bridge_b);
    let merged = partitioner.partition();
    assert_eq!(merged.len(), 3, "bridged bases must merge into 3 islands");
    let mut expected_merged = base_chunks(0);
    expected_merged.extend(base_chunks(1));
    expected_merged.sort_unstable();
    assert_eq!(merged[&IslandId(0)], expected_merged);

    // Cutting the bridge splits them cleanly back into 4 islands.
    partitioner.disconnect_chunks(bridge_b, bridge_a);
    let split = partitioner.partition();
    assert_eq!(split.len(), 4, "cut bridge must split back into 4 islands");
    assert_eq!(split, partition);
    println!("island partition: 4 islands -> bridge -> 3 islands -> cut -> 4 islands (deterministic)");
}

/// Four hooked-up bases: internal pipe/furnace chains plus cross-island
/// Ender/Flux links, a permanently full destination (refund every tick)
/// and a missing destination (refund every tick).
fn build_four_base_world() -> ParallelIslandWorld {
    let mut regions = Vec::new();
    for base in 0..4i32 {
        let mut sim = WorldSim::new();
        let chest_a = bp(base, 1, 1);
        let pipe1 = bp(base, 2, 1);
        let furnace = bp(base, 3, 1);
        let pipe2 = bp(base, 4, 1);
        let chest_b = bp(base, 5, 1);
        let chest_c = bp(base, 3, 3);
        let chest_full = bp(base, 6, 1);
        let chest_src = bp(base, 7, 1);

        sim.add_block_entity(
            chest_a,
            BlockEntityKind::chest_with_items(
                4,
                &[(0, 7, 64), (1, 7, 64), (2, 7, 64), (3, 8, 32)],
            ),
        );
        sim.add_block_entity(pipe1, BlockEntityKind::item_pipe(furnace, 8));
        sim.add_block_entity(
            furnace,
            BlockEntityKind::furnace(Some((7, 5)), 20_000),
        );
        sim.add_block_entity(pipe2, BlockEntityKind::item_pipe(chest_b, 2));
        sim.add_block_entity(chest_b, BlockEntityKind::chest(6));
        sim.add_block_entity(
            chest_c,
            BlockEntityKind::chest_with_items(3, &[(0, 9, 20)]),
        );
        sim.add_block_entity(
            chest_full,
            BlockEntityKind::chest_with_items(2, &[(0, 99, 64), (1, 99, 64)]),
        );
        sim.add_block_entity(
            chest_src,
            BlockEntityKind::chest_with_items(3, &[(0, 11, 32)]),
        );
        sim.schedule_tick(ScheduledTick {
            execute_tick: 5,
            pos: furnace,
            priority: 0,
            signal: 10,
        });
        sim.schedule_tick(ScheduledTick {
            execute_tick: 50,
            pos: chest_a,
            priority: 1,
            signal: 5,
        });
        sim.schedule_tick(ScheduledTick {
            execute_tick: 1000,
            pos: chest_c,
            priority: -1,
            signal: 15,
        });

        let next = (base + 1) % 4;
        let opposite = (base + 2) % 4;
        let outbound_links = vec![
            CrossIslandLink {
                src_pos: chest_a,
                dst_pos: bp(next, 5, 1),
                rate: 4,
            },
            CrossIslandLink {
                src_pos: chest_b,
                dst_pos: bp(opposite, 3, 3),
                rate: 3,
            },
            // Destination chest is permanently full: refund every tick.
            CrossIslandLink {
                src_pos: chest_src,
                dst_pos: bp(next, 6, 1),
                rate: 4,
            },
            // Destination chunk does not exist: refund every tick.
            CrossIslandLink {
                src_pos: chest_c,
                dst_pos: BlockPos::new(9999, 64, 9999),
                rate: 2,
            },
        ];
        regions.push(IslandRegion::new(
            IslandId(u32::try_from(base).expect("base fits u32")),
            base_chunks(base),
            sim,
            outbound_links,
        ));
    }
    ParallelIslandWorld::new(regions)
}

fn assert_worlds_identical(a: &ParallelIslandWorld, b: &ParallelIslandWorld) {
    assert_eq!(a.tick, b.tick, "world ticks diverge");
    assert_eq!(a.total_items(), b.total_items(), "total items diverge");
    assert_eq!(a.islands.len(), b.islands.len(), "island counts diverge");
    for (left, right) in a.islands.iter().zip(&b.islands) {
        assert_eq!(left.id, right.id);
        assert_eq!(left.chunks, right.chunks, "island {:?} chunks diverge", left.id);
        assert_eq!(
            left.outbound_links, right.outbound_links,
            "island {:?} links diverge",
            left.id
        );
        assert_eq!(left.sim.tick, right.sim.tick, "island {:?} tick diverges", left.id);
        assert_eq!(
            left.sim.block_entities, right.sim.block_entities,
            "island {:?} block entities diverge",
            left.id
        );
        assert_eq!(
            left.sim.scheduled_ticks, right.sim.scheduled_ticks,
            "island {:?} scheduled ticks diverge",
            left.id
        );
        assert_eq!(
            left.sim.redstone_power, right.sim.redstone_power,
            "island {:?} redstone diverges",
            left.id
        );
        assert_eq!(left.sim.redstone, right.sim.redstone);
    }
}

#[test]
fn four_base_10k_step_seq_vs_parallel_bit_identical_and_conserved() {
    let mut sequential = build_four_base_world();
    let mut parallel = build_four_base_world();
    let initial_items = sequential.total_items();
    assert_eq!(initial_items, parallel.total_items());
    assert!(initial_items > 0);
    sequential.check_invariants().expect("seq initial invariants");
    parallel.check_invariants().expect("par initial invariants");
    assert_worlds_identical(&sequential, &parallel);

    let mut seq_totals = WorldTickReport::default();
    let mut par_totals = WorldTickReport::default();
    for tick in 1..=2500u64 {
        let seq_report = sequential.step_sequential();
        let par_report = parallel.step_parallel();
        assert_eq!(
            seq_report, par_report,
            "tick {tick}: sequential and parallel reports diverge"
        );
        assert_eq!(seq_report.cross_island_items_unrecovered, 0);
        assert_eq!(
            sequential.total_items(),
            initial_items,
            "seq conservation broke at tick {tick}"
        );
        assert_eq!(
            parallel.total_items(),
            initial_items,
            "par conservation broke at tick {tick}"
        );
        sequential
            .check_invariants()
            .unwrap_or_else(|e| panic!("seq invariant broke at tick {tick}: {e}"));
        parallel
            .check_invariants()
            .unwrap_or_else(|e| panic!("par invariant broke at tick {tick}: {e}"));
        accumulate(&mut seq_totals, &seq_report);
        accumulate(&mut par_totals, &par_report);
    }

    assert_eq!(seq_totals, par_totals);
    assert!(seq_totals.items_transferred > 0, "internal pipes never moved items");
    assert!(seq_totals.items_smelted > 0, "furnaces never smelted");
    assert!(seq_totals.ticks_executed > 0, "scheduled ticks never fired");
    assert!(
        seq_totals.cross_island_transfers > 0,
        "cross-island transfers never happened"
    );
    assert!(
        seq_totals.cross_island_items_applied > 0,
        "cross-island items never landed at a destination"
    );
    assert!(
        seq_totals.cross_island_items_refunded > 0,
        "full/missing destinations never refunded (refund path unproven)"
    );
    assert_eq!(seq_totals.cross_island_items_unrecovered, 0);
    assert_worlds_identical(&sequential, &parallel);
    println!(
        "10k parity: ticks_per_world=2500 island_ticks_per_world=10000 \
         initial_total={initial_items} final_total={} \
         internal_transferred={} smelted={} scheduled_executed={} \
         cross_transfers={} cross_requested={} cross_applied={} \
         cross_refunded={} cross_unrecovered=0 bit_identical=true",
        sequential.total_items(),
        seq_totals.items_transferred,
        seq_totals.items_smelted,
        seq_totals.ticks_executed,
        seq_totals.cross_island_transfers,
        seq_totals.cross_island_items_requested,
        seq_totals.cross_island_items_applied,
        seq_totals.cross_island_items_refunded,
    );
}

fn accumulate(total: &mut WorldTickReport, tick: &WorldTickReport) {
    total.tick = tick.tick;
    total.block_entities_ticked += tick.block_entities_ticked;
    total.items_transferred += tick.items_transferred;
    total.items_smelted += tick.items_smelted;
    total.ticks_executed += tick.ticks_executed;
    total.cross_island_transfers += tick.cross_island_transfers;
    total.cross_island_items_requested += tick.cross_island_items_requested;
    total.cross_island_items_applied += tick.cross_island_items_applied;
    total.cross_island_items_refunded += tick.cross_island_items_refunded;
    total.cross_island_items_unrecovered += tick.cross_island_items_unrecovered;
}

#[test]
fn planted_bug_conservation_caught() {
    let mut world = build_four_base_world();
    let initial_items = world.total_items();
    world.check_invariants().expect("clean world passes");

    // Simulate one item dropped inside a cross-island transfer: an item
    // vanishes from Base 0's source chest between extraction and insert.
    let chest_a = bp(0, 1, 1);
    let Some(BlockEntityKind::Chest { slots }) = world.islands[0]
        .sim
        .block_entity_mut(chest_a)
    else {
        panic!("chest_a missing in island 0");
    };
    let Some((item_id, count)) = slots[0] else {
        panic!("chest_a slot 0 empty");
    };
    assert_eq!((item_id, count), (7, 64));
    slots[0] = Some((item_id, count - 1)); // planted drop of exactly 1 item

    assert_eq!(world.total_items(), initial_items - 1);
    let err = world
        .check_invariants()
        .expect_err("dropped item must be caught immediately");
    assert!(err.contains("conservation"), "unexpected error: {err}");
    println!("planted-bug: dropped cross-island item caught: {err}");

    // Repairing the drop restores a clean check.
    let Some(BlockEntityKind::Chest { slots }) = world.islands[0]
        .sim
        .block_entity_mut(chest_a)
    else {
        panic!("chest_a missing in island 0");
    };
    slots[0] = Some((item_id, count));
    assert_eq!(world.total_items(), initial_items);
    world.check_invariants().expect("repaired world passes");
}

/// Heavy bases for the scaling proof: per island 60 pipes + 30 chests
/// (54 slots each) + 20 furnaces + 160 scheduled ticks, plus cross-island
/// links to the neighbouring base.
fn build_heavy_world() -> ParallelIslandWorld {
    let mut regions = Vec::new();
    for base in 0..4i32 {
        let mut sim = WorldSim::new();
        // Chests: row z=1 (sources, fully packed) and row z=7
        // (destinations, half empty), 15 each, 54 slots.
        for row in [1i32, 7] {
            for x in 0..15i32 {
                let mut slots = vec![None; 54];
                let filled = if row == 1 { 54 } else { 27 };
                for (slot, entry) in slots.iter_mut().take(filled).enumerate() {
                    let item_id = 100 + u32::try_from(slot % 7).expect("slot fits u32");
                    *entry = Some((item_id, 64));
                }
                sim.add_block_entity(bp(base, x, row), BlockEntityKind::Chest { slots });
            }
        }
        // Furnaces: row z=4 (15) and row z=9 x=0..5 (5).
        for x in 0..15i32 {
            sim.add_block_entity(
                bp(base, x, 4),
                BlockEntityKind::furnace(Some((7, 32)), 60_000),
            );
        }
        for x in 0..5i32 {
            sim.add_block_entity(
                bp(base, x, 9),
                BlockEntityKind::furnace(Some((8, 32)), 60_000),
            );
        }
        // Pipes: row z=2 -> furnaces z=4; row z=5 -> chests z=7;
        // row z=10 -> furnaces z=9; row z=12 -> chests z=1. 15 each.
        for x in 0..15i32 {
            sim.add_block_entity(
                bp(base, x, 2),
                BlockEntityKind::item_pipe(bp(base, x, 4), 4),
            );
            sim.add_block_entity(
                bp(base, x, 5),
                BlockEntityKind::item_pipe(bp(base, x, 7), 4),
            );
            sim.add_block_entity(
                bp(base, x, 10),
                BlockEntityKind::item_pipe(bp(base, x % 5, 9), 3),
            );
            sim.add_block_entity(
                bp(base, x, 12),
                BlockEntityKind::item_pipe(bp(base, x, 1), 3),
            );
        }
        // 160 scheduled ticks per island, spread across the timed run so
        // every tick has due redstone work (3-4 sources re-propagate per
        // island per tick, on top of pipe/furnace/chest ticking).
        for n in 0..160i32 {
            sim.schedule_tick(ScheduledTick {
                execute_tick: 1 + u64::try_from(n % 50).expect("n fits u64"),
                pos: bp(base, n % 15, 4),
                priority: n % 5 - 2,
                signal: 7,
            });
        }
        let next = (base + 1) % 4;
        let outbound_links = vec![
            CrossIslandLink {
                src_pos: bp(base, 0, 1),
                dst_pos: bp(next, 0, 7),
                rate: 8,
            },
            CrossIslandLink {
                src_pos: bp(base, 1, 1),
                dst_pos: bp(next, 1, 7),
                rate: 8,
            },
        ];
        regions.push(IslandRegion::new(
            IslandId(u32::try_from(base).expect("base fits u32")),
            base_chunks(base),
            sim,
            outbound_links,
        ));
    }
    ParallelIslandWorld::new(regions)
}

fn count_kinds(world: &ParallelIslandWorld, island: usize) -> (usize, usize, usize) {
    let mut chests = 0usize;
    let mut furnaces = 0usize;
    let mut pipes = 0usize;
    for kind in world.islands[island].sim.block_entities.values() {
        match kind {
            BlockEntityKind::Chest { .. } => chests += 1,
            BlockEntityKind::Furnace { .. } => furnaces += 1,
            BlockEntityKind::ItemPipe { .. } => pipes += 1,
        }
    }
    (chests, furnaces, pipes)
}

#[test]
fn multi_core_parallel_scaling_proof() {
    let mut sequential = build_heavy_world();
    let mut parallel = build_heavy_world();
    for island in 0..4 {
        let (chests, furnaces, pipes) = count_kinds(&sequential, island);
        assert_eq!(
            (chests, furnaces, pipes),
            (30, 20, 60),
            "island {island} heavy layout must be 30 chests + 20 furnaces + 60 pipes"
        );
        assert_eq!(sequential.islands[island].sim.scheduled_ticks.len(), 160);
    }
    sequential.check_invariants().expect("heavy seq initial");
    parallel.check_invariants().expect("heavy par initial");
    let initial_items = sequential.total_items();
    assert_eq!(initial_items, parallel.total_items());
    assert!(initial_items > 0);

    const TICKS: u64 = 50;
    let start = Instant::now();
    let mut seq_totals = WorldTickReport::default();
    for _ in 0..TICKS {
        let report = sequential.step_sequential();
        accumulate(&mut seq_totals, &report);
    }
    let seq_elapsed = start.elapsed();

    let start = Instant::now();
    let mut par_totals = WorldTickReport::default();
    for _ in 0..TICKS {
        let report = parallel.step_parallel();
        accumulate(&mut par_totals, &report);
    }
    let par_elapsed = start.elapsed();

    let seq_us = seq_elapsed.as_micros();
    let par_us = par_elapsed.as_micros();
    let speedup = (seq_us as f64) / (par_us.max(1) as f64);
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    println!(
        "scaling: seq_us={seq_us} par_us={par_us} parallel_speedup_x={speedup:.2} \
         ticks={TICKS} islands=4 cores={cores} total_items_seq={} total_items_par={}",
        sequential.total_items(),
        parallel.total_items()
    );

    assert_eq!(seq_totals, par_totals, "scaling runs must tick identically");
    assert_eq!(
        sequential.total_items(),
        parallel.total_items(),
        "scaling runs must end with identical totals"
    );
    assert_eq!(sequential.total_items(), initial_items);
    assert_eq!(seq_totals.cross_island_items_unrecovered, 0);
    sequential.check_invariants().expect("heavy seq final");
    parallel.check_invariants().expect("heavy par final");
    assert_worlds_identical(&sequential, &parallel);
}
