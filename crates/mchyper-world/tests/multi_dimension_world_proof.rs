//! Multi-dimension proof: a synthetic 4-dimension modded world
//! (Overworld + Nether + End + a custom namespace dimension) is
//! discovered deterministically and audited cleanly across eras;
//! four populated dimensions tick 50 ticks sequentially vs in
//! parallel bit-identically with exact item conservation; and any
//! real world under `$HOME/.mmt/mc-hyper/worlds/` is audited
//! loudly (graceful skip only when absent).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use mchyper_core::{BlockPos, ChunkPos};
use mchyper_world::SECTION_VOLUME;
use mchyper_world::dimension::{
    DimensionId, ParallelDimensionTicker, audit_multi_dimension_world, discover_dimensions,
};
use mchyper_world::islands::{
    CrossIslandLink, IslandId, IslandRegion, ParallelIslandWorld,
};
use mchyper_world::mca::{RegionChunk, RegionFile, COMPRESSION_ZLIB};
use mchyper_world::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag};
use mchyper_world::palette::pack_section_indices;
use mchyper_world::sim::{BlockEntityKind, ScheduledTick, WorldSim};

fn compound(entries: Vec<(&str, NbtTag)>) -> NbtTag {
    NbtTag::Compound(NbtCompound::from_entries(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    ))
}

fn palette_entry(name: &str) -> NbtTag {
    compound(vec![("Name", NbtTag::String(name.to_string()))])
}

fn palette_list(names: &[&str]) -> NbtTag {
    NbtTag::List(NbtList::new(
        10,
        names.iter().map(|name| palette_entry(name)).collect(),
    ))
}

/// Modern (1.18+) chunk with `non_air` leading blocks of `block`.
fn modern_root(x: i32, z: i32, block: &str, non_air: usize) -> NbtRoot {
    let mut indices = [0u16; SECTION_VOLUME];
    for slot in indices.iter_mut().take(non_air) {
        *slot = 1;
    }
    let packed = pack_section_indices(&indices, 4);
    let block_states = compound(vec![
        ("palette", palette_list(&["minecraft:air", block])),
        ("data", NbtTag::LongArray(packed)),
    ]);
    let section = compound(vec![
        ("Y", NbtTag::Byte(0)),
        ("block_states", block_states),
    ]);
    NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![
            ("DataVersion".to_string(), NbtTag::Int(3953)),
            ("xPos".to_string(), NbtTag::Int(x)),
            ("zPos".to_string(), NbtTag::Int(z)),
            (
                "sections".to_string(),
                NbtTag::List(NbtList::new(10, vec![section])),
            ),
        ]),
    }
}

/// Pre-flattening (1.7.10-1.12.2) chunk with `non_air` stone blocks.
fn legacy_root(x: i32, z: i32, non_air: usize) -> NbtRoot {
    let mut blocks = vec![0i8; SECTION_VOLUME];
    for slot in blocks.iter_mut().take(non_air) {
        *slot = 1; // stone
    }
    let section = compound(vec![
        ("Y", NbtTag::Byte(0)),
        ("Blocks", NbtTag::ByteArray(blocks)),
        ("Data", NbtTag::ByteArray(vec![0i8; SECTION_VOLUME / 2])),
        ("Add", NbtTag::ByteArray(vec![0i8; SECTION_VOLUME / 2])),
    ]);
    let level = NbtCompound::from_entries(vec![
        ("xPos".to_string(), NbtTag::Int(x)),
        ("zPos".to_string(), NbtTag::Int(z)),
        (
            "Sections".to_string(),
            NbtTag::List(NbtList::new(10, vec![section])),
        ),
    ]);
    NbtRoot {
        name: String::new(),
        value: NbtCompound::from_entries(vec![
            ("DataVersion".to_string(), NbtTag::Int(169)),
            ("Level".to_string(), NbtTag::Compound(level)),
        ]),
    }
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            eprintln!("temp cleanup for {} failed: {err}", self.0.display());
        }
    }
}

fn temp_dir(tag: &str) -> TempDir {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let unique = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "mchyper-multidim-{tag}-{}-{nanos}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("create temp dir");
    TempDir(path)
}

fn write_region(region_dir: &Path, chunks: &[(usize, NbtRoot)]) -> PathBuf {
    std::fs::create_dir_all(region_dir).expect("create region dir");
    let mut region = RegionFile::new();
    for (index, root) in chunks {
        region.chunks[*index] = Some(RegionChunk {
            index: *index,
            timestamp: 1_700_000_000 + u32::try_from(*index).unwrap_or(0),
            compression: COMPRESSION_ZLIB,
            root: root.clone(),
        });
        region.timestamps[*index] = 1_700_000_000 + u32::try_from(*index).unwrap_or(0);
    }
    let path = region_dir.join("r.0.0.mca");
    std::fs::write(&path, region.to_bytes().expect("encode region")).expect("write region");
    path
}

/// Builds the synthetic 4-dimension world and returns its level dir.
/// Non-air totals: overworld 30, nether 8 (5 modern + 3 legacy),
/// end 15, custom 24; 8 chunks, 8 sections overall.
fn build_synthetic_world(root: &Path) -> PathBuf {
    let world = root.join("world");
    write_region(
        &world.join("region"),
        &[
            (0, modern_root(0, 0, "minecraft:stone", 10)),
            (1, modern_root(1, 0, "minecraft:dirt", 20)),
        ],
    );
    write_region(
        &world.join("DIM-1").join("region"),
        &[
            (0, modern_root(0, 0, "minecraft:netherrack", 5)),
            (1, legacy_root(1, 0, 3)),
        ],
    );
    write_region(
        &world.join("DIM1").join("region"),
        &[
            (0, modern_root(0, 0, "minecraft:end_stone", 7)),
            (1, modern_root(1, 0, "minecraft:end_stone", 8)),
        ],
    );
    write_region(
        &world
            .join("dimensions")
            .join("custom_ns")
            .join("mining_dim")
            .join("region"),
        &[
            (0, modern_root(0, 0, "custom_ns:mining_stone", 11)),
            (1, modern_root(1, 0, "custom_ns:mining_stone", 13)),
        ],
    );
    world
}

#[test]
fn synthetic_four_dimension_world_discovers_and_audits() {
    let tmp = temp_dir("synthetic");
    let world = build_synthetic_world(&tmp.0);
    let discovered = discover_dimensions(&world).expect("discover dimensions");
    let ids: Vec<DimensionId> = discovered.iter().map(|dim| dim.id.clone()).collect();
    assert_eq!(
        ids,
        [
            DimensionId::overworld(),
            DimensionId::the_end(),
            DimensionId::the_nether(),
            DimensionId::new("custom_ns", "mining_dim"),
        ],
        "canonical order: overworld, the_end, the_nether, then custom"
    );
    assert_eq!(
        discovered[0].region_dir,
        world.join("region"),
        "overworld region dir"
    );
    assert_eq!(
        discovered[1].region_dir,
        world.join("DIM1").join("region"),
        "end region dir"
    );
    assert_eq!(
        discovered[2].region_dir,
        world.join("DIM-1").join("region"),
        "nether region dir"
    );
    assert_eq!(
        discovered[3].region_dir,
        world
            .join("dimensions")
            .join("custom_ns")
            .join("mining_dim")
            .join("region"),
        "custom region dir"
    );
    for dim in &discovered {
        assert_eq!(dim.mca_files, 1, "{} mca count", dim.id);
        assert!(dim.total_bytes > 0, "{} total_bytes", dim.id);
    }

    let before: Vec<u8> = std::fs::read(world.join("region").join("r.0.0.mca")).expect("read");
    let report = audit_multi_dimension_world(&world, 16).expect("audit world");
    let after: Vec<u8> = std::fs::read(world.join("region").join("r.0.0.mca")).expect("read");
    assert_eq!(before, after, "audit/discovery must be read-only");

    assert_eq!(report.dimensions.len(), 4);
    assert_eq!(report.chunks_decoded, 8, "2 chunks per dimension");
    assert_eq!(report.sections, 8);
    assert_eq!(report.non_air_blocks, 77, "30 + 8 + 15 + 24");
    assert_eq!(report.failures, 0, "failures: {:?}", report.dimensions);
    assert!(report.is_clean());

    let expected_non_air = [30u64, 15, 8, 24];
    for (dim, expected) in report.dimensions.iter().zip(expected_non_air) {
        assert_eq!(dim.chunks_decoded, 2, "{}", dim.id);
        assert_eq!(dim.sections, 2, "{}", dim.id);
        assert_eq!(dim.non_air_blocks, expected, "{}", dim.id);
        assert_eq!(dim.failures, 0, "{}: {:?}", dim.id, dim.errors);
        assert!(dim.era.is_some(), "{} era detected", dim.id);
        println!(
            "synthetic dim_audit dim={} chunks={} sections={} non_air={} era={:?} failures={}",
            dim.id, dim.chunks_decoded, dim.sections, dim.non_air_blocks, dim.era, dim.failures
        );
    }
    let nether = report
        .dimension(&DimensionId::the_nether())
        .expect("nether report");
    assert_eq!(nether.eras.len(), 2, "nether mixes modern + legacy eras");

    // Per-dimension cap is honoured.
    let capped = audit_multi_dimension_world(&world, 1).expect("capped audit");
    assert_eq!(capped.chunks_decoded, 4, "one chunk per dimension");
    assert_eq!(capped.failures, 0);

    // Discovery is deterministic.
    assert_eq!(discover_dimensions(&world).expect("rediscover"), discovered);
    println!(
        "synthetic multi-dim: dimensions=4 chunks={} sections={} non_air={} failures={}",
        report.chunks_decoded, report.sections, report.non_air_blocks, report.failures
    );
}

#[test]
fn paper_sibling_dimensions_are_discovered() {
    let tmp = temp_dir("paper");
    let level = tmp.0.join("paperworld");
    write_region(
        &level.join("region"),
        &[(0, modern_root(0, 0, "minecraft:stone", 4))],
    );
    write_region(
        &tmp.0
            .join("paperworld_nether")
            .join("DIM-1")
            .join("region"),
        &[(0, modern_root(0, 0, "minecraft:netherrack", 6))],
    );
    write_region(
        &tmp.0
            .join("paperworld_the_end")
            .join("DIM1")
            .join("region"),
        &[(0, modern_root(0, 0, "minecraft:end_stone", 9))],
    );

    let discovered = discover_dimensions(&level).expect("discover paper siblings");
    let ids: Vec<DimensionId> = discovered.iter().map(|dim| dim.id.clone()).collect();
    assert_eq!(
        ids,
        [
            DimensionId::overworld(),
            DimensionId::the_end(),
            DimensionId::the_nether(),
        ]
    );
    let report = audit_multi_dimension_world(&level, 8).expect("audit paper siblings");
    assert_eq!(report.chunks_decoded, 3);
    assert_eq!(report.non_air_blocks, 19);
    assert_eq!(report.failures, 0);
}

/// Builds one populated dimension world: two islands, each with
/// chests, a pipe/furnace/pipe chain (island 0), and cross-island
/// links including a permanently-full destination (full refund).
fn build_dimension_world(dim_index: i32) -> ParallelIslandWorld {
    let base = dim_index * 320;
    let bp = |dx: i32, dz: i32| BlockPos::new(base + dx, 64, dz);
    let chunk_of = |dx: i32, dz: i32| bp(dx, dz).chunk();

    let mut sim0 = WorldSim::new();
    sim0.add_block_entity(
        bp(1, 1),
        BlockEntityKind::chest_with_items(
            4,
            &[(0, 7, 64), (1, 7, 64), (2, 7, 64), (3, 8, 32)],
        ),
    );
    sim0.add_block_entity(bp(2, 1), BlockEntityKind::item_pipe(bp(3, 1), 8));
    sim0.add_block_entity(
        bp(3, 1),
        BlockEntityKind::furnace(Some((7, 5)), 20_000),
    );
    sim0.add_block_entity(bp(4, 1), BlockEntityKind::item_pipe(bp(5, 1), 2));
    sim0.add_block_entity(bp(5, 1), BlockEntityKind::chest(6));
    sim0.add_block_entity(
        bp(7, 1),
        BlockEntityKind::chest_with_items(3, &[(0, 11, 32)]),
    );
    sim0.schedule_tick(ScheduledTick {
        execute_tick: 5,
        pos: bp(3, 1),
        priority: 0,
        signal: 10,
    });

    let mut sim1 = WorldSim::new();
    sim1.add_block_entity(bp(161, 1), BlockEntityKind::chest(6));
    sim1.add_block_entity(
        bp(162, 1),
        BlockEntityKind::chest_with_items(2, &[(0, 99, 64), (1, 99, 64)]),
    );
    sim1.add_block_entity(
        bp(163, 1),
        BlockEntityKind::chest_with_items(3, &[(0, 12, 32)]),
    );
    sim1.schedule_tick(ScheduledTick {
        execute_tick: 25,
        pos: bp(161, 1),
        priority: 1,
        signal: 5,
    });

    let island0 = IslandRegion::new(
        IslandId(0),
        vec![chunk_of(0, 0), chunk_of(20, 0)],
        sim0,
        vec![
            CrossIslandLink {
                src_pos: bp(1, 1),
                dst_pos: bp(161, 1),
                rate: 4,
            },
            CrossIslandLink {
                src_pos: bp(7, 1),
                dst_pos: bp(162, 1),
                rate: 4,
            },
        ],
    );
    let island1 = IslandRegion::new(
        IslandId(1),
        vec![chunk_of(160, 0), ChunkPos::new(chunk_of(160, 0).x + 1, 0)],
        sim1,
        vec![CrossIslandLink {
            src_pos: bp(163, 1),
            dst_pos: bp(5, 1),
            rate: 3,
        }],
    );
    ParallelIslandWorld::new(vec![island0, island1])
}

fn build_ticker() -> ParallelDimensionTicker {
    let mut dimensions = BTreeMap::new();
    for (index, id) in [
        DimensionId::overworld(),
        DimensionId::the_nether(),
        DimensionId::the_end(),
        DimensionId::new("custom_ns", "mining_dim"),
    ]
    .into_iter()
    .enumerate()
    {
        dimensions.insert(id, build_dimension_world(i32::try_from(index).expect("dim index")));
    }
    ParallelDimensionTicker::new(dimensions)
}

fn assert_tickers_identical(a: &ParallelDimensionTicker, b: &ParallelDimensionTicker) {
    assert_eq!(a.dimensions.keys().collect::<Vec<_>>(), b.dimensions.keys().collect::<Vec<_>>());
    for (id, left_world) in &a.dimensions {
        let right_world = &b.dimensions[id];
        assert_eq!(left_world.tick, right_world.tick, "{id} tick");
        assert_eq!(left_world.total_items(), right_world.total_items(), "{id} items");
        assert_eq!(left_world.islands.len(), right_world.islands.len(), "{id} islands");
        for (left, right) in left_world.islands.iter().zip(&right_world.islands) {
            assert_eq!(left.chunks, right.chunks, "{id} chunks");
            assert_eq!(left.sim.block_entities, right.sim.block_entities, "{id} entities");
            assert_eq!(left.sim.scheduled_ticks, right.sim.scheduled_ticks, "{id} scheduled");
            assert_eq!(left.sim.redstone_power, right.sim.redstone_power, "{id} power");
            assert_eq!(left.sim.redstone, right.sim.redstone, "{id} redstone");
        }
    }
}

#[test]
fn parallel_dimension_ticking_matches_sequential_bit_identically() {
    let mut sequential = build_ticker();
    let mut parallel = sequential.clone();
    let initial_items = sequential.total_items();
    assert!(initial_items > 0);
    assert_eq!(sequential.len(), 4);
    sequential.check_invariants().expect("seq initial invariants");
    parallel.check_invariants().expect("par initial invariants");
    assert_tickers_identical(&sequential, &parallel);

    const TICKS: u64 = 50;
    let seq_reports = sequential.tick_all_sequential(TICKS);
    let par_reports = parallel.tick_all_parallel(TICKS);

    assert_eq!(seq_reports.len(), 4);
    assert_eq!(seq_reports, par_reports, "per-tick reports must be bit-identical");
    for (id, reports) in &seq_reports {
        assert_eq!(reports.len(), usize::try_from(TICKS).unwrap_or(0), "{id} report count");
        for (index, report) in reports.iter().enumerate() {
            assert_eq!(report.tick, u64::try_from(index).expect("tick") + 1, "{id} tick {index}");
            assert_eq!(report.cross_island_items_unrecovered, 0, "{id} unrecovered");
        }
    }
    let totals = |reports: &BTreeMap<DimensionId, Vec<mchyper_world::dimension::IslandTickReport>>| {
        (
            reports
                .values()
                .flat_map(|v| v.iter())
                .map(|r| r.items_transferred)
                .sum::<u64>(),
            reports
                .values()
                .flat_map(|v| v.iter())
                .map(|r| r.items_smelted)
                .sum::<u64>(),
            reports
                .values()
                .flat_map(|v| v.iter())
                .map(|r| r.cross_island_items_applied)
                .sum::<u64>(),
            reports
                .values()
                .flat_map(|v| v.iter())
                .map(|r| r.cross_island_items_refunded)
                .sum::<u64>(),
            reports
                .values()
                .flat_map(|v| v.iter())
                .map(|r| r.cross_island_items_unrecovered)
                .sum::<u64>(),
        )
    };
    let (transferred, smelted, applied, refunded, unrecovered) = totals(&seq_reports);
    assert_eq!(totals(&seq_reports), totals(&par_reports));
    assert!(transferred > 0, "pipes never moved items");
    assert!(smelted > 0, "furnaces never smelted");
    assert!(applied > 0, "cross-island items never landed");
    assert!(refunded > 0, "full destination never refunded");
    assert_eq!(unrecovered, 0, "dupes/losses must be exactly zero");

    assert_eq!(sequential.total_items(), initial_items, "seq conservation");
    assert_eq!(parallel.total_items(), initial_items, "par conservation");
    sequential.check_invariants().expect("seq final invariants");
    parallel.check_invariants().expect("par final invariants");
    assert_tickers_identical(&sequential, &parallel);
    println!(
        "multi-dim tick parity: dimensions=4 ticks={TICKS} initial_items={initial_items} \
         final_items={} transferred={transferred} smelted={smelted} \
         cross_applied={applied} cross_refunded={refunded} unrecovered=0 bit_identical=true",
        sequential.total_items()
    );
}

const REAL_WORLDS_ROOT: &str = concat!(env!("HOME"), "/.mmt/mc-hyper/worlds");

#[test]
fn live_dev_box_worlds_audit_cleanly_when_present() {
    let root = Path::new(REAL_WORLDS_ROOT);
    if !root.is_dir() {
        println!("dim_audit skipped=absent root={REAL_WORLDS_ROOT}");
        return;
    }
    let mut entries: Vec<PathBuf> = match std::fs::read_dir(root) {
        Ok(entries) => entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect(),
        Err(_) => {
            println!("dim_audit skipped=unreadable root={REAL_WORLDS_ROOT}");
            return;
        }
    };
    entries.sort();
    let mut audited_worlds = 0usize;
    for entry in &entries {
        // Server folders nest the level under `world/`; a level dir
        // passed directly also works.
        let level = [entry.clone(), entry.join("world")]
            .into_iter()
            .find(|candidate| {
                discover_dimensions(candidate).is_ok_and(|dims| !dims.is_empty())
            });
        let Some(level) = level else {
            println!(
                "dim_audit world={} skipped=no-dimensions",
                entry.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            );
            continue;
        };
        audited_worlds += 1;
        let world_name = entry
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| entry.display().to_string());
        let report = audit_multi_dimension_world(&level, 256).expect("audit live world");
        for dim in &report.dimensions {
            let era = dim.era.map_or_else(|| "none".to_string(), |era| era.to_string());
            println!(
                "dim_audit world={world_name} dim={} region_dir={} mca_files={} \
                 chunks={} sections={} non_air={} era={era} failures={}",
                dim.id,
                dim.region_dir.display(),
                dim.mca_files,
                dim.chunks_decoded,
                dim.sections,
                dim.non_air_blocks,
                dim.failures
            );
        }
        assert!(
            report.chunks_decoded > 0 && report.non_air_blocks > 0 && report.failures == 0,
            "live world {} at {}: chunks={} non_air={} failures={} errors={:?}",
            world_name,
            level.display(),
            report.chunks_decoded,
            report.non_air_blocks,
            report.failures,
            report
                .dimensions
                .iter()
                .flat_map(|dim| dim.errors.iter())
                .collect::<Vec<_>>()
        );
    }
    println!("live multi-dim worlds audited={audited_worlds}");
}
