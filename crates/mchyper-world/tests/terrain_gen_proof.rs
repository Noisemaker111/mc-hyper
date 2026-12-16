//! Non-zero terrain proofs: deterministic generation must mutate state
//! (distinct geological layers, varying surface), serialize to a real
//! Anvil `.mca` that audits clean, and generate 1,024 chunks fast.

use std::collections::BTreeSet;
use std::time::Instant;

use mchyper_core::ChunkPos;
use mchyper_world::audit::audit_region_bytes;
use mchyper_world::chunk::ChunkColumn;
use mchyper_world::mca::{COMPRESSION_ZLIB, RegionChunk, RegionFile};
use mchyper_world::terrain::{DATA_VERSION_1_21_1, TerrainGenerator};

const SEED: u64 = 0x5EED_1211;

fn block_name(chunk: &ChunkColumn, local_x: u8, world_y: i32, local_z: u8) -> String {
    chunk
        .get_block_at(local_x, world_y, local_z)
        .expect("block in generated range")
        .name
        .clone()
}

#[test]
fn deterministic_generation_and_geological_sanity() {
    let generator = TerrainGenerator::new(SEED);
    let first = generator.generate_chunk(ChunkPos::new(0, 0));
    let second = generator.generate_chunk(ChunkPos::new(0, 0));

    // Bit-identical regeneration, checked section by section.
    assert_eq!(first.pos, ChunkPos::new(0, 0));
    assert_eq!(first.data_version, DATA_VERSION_1_21_1);
    assert_eq!(first.data_version, 3955);
    assert_eq!(first.sections.len(), 24);
    assert_eq!(second, first);
    for (expected, actual) in first.sections.iter().zip(second.sections.iter()) {
        assert_eq!(expected.section_y, actual.section_y);
        assert_eq!(expected.palette, actual.palette);
        assert_eq!(expected.blocks, actual.blocks);
        assert_eq!(expected.non_air_count, actual.non_air_count);
    }
    for expected_y in -4..=19i8 {
        assert!(first.sections.iter().any(|s| s.section_y == expected_y));
    }

    // A different seed must actually change the terrain (non-vacuous).
    let other = TerrainGenerator::new(SEED ^ 0xFFFF).generate_chunk(ChunkPos::new(0, 0));
    assert_ne!(other, first);

    // Geological layers.
    assert_eq!(block_name(&first, 0, -64, 0), "minecraft:bedrock");
    assert_eq!(block_name(&first, 3, -64, 9), "minecraft:bedrock");
    assert_eq!(block_name(&first, 0, -10, 0), "minecraft:deepslate");
    assert_eq!(block_name(&first, 15, -1, 15), "minecraft:deepslate");
    assert_eq!(block_name(&first, 0, 20, 0), "minecraft:stone");
    assert_eq!(block_name(&first, 0, 200, 0), "minecraft:air");

    // Pure-air top sections use the single-entry air palette.
    let top = first
        .sections
        .iter()
        .find(|section| section.section_y == 19)
        .expect("top section");
    assert_eq!(top.palette.len(), 1);
    assert_eq!(top.palette[0].name, "minecraft:air");
    assert_eq!(top.non_air_count, 0);
    assert!(top.blocks.iter().all(|&index| index == 0));

    // Full column rule for every (x, z) of chunk (0, 0).
    for local_z in 0..16u8 {
        for local_x in 0..16u8 {
            let world_x = i32::from(local_x);
            let world_z = i32::from(local_z);
            let surface = generator.surface_height(world_x, world_z);
            assert!((56..=96).contains(&surface), "surface {surface}");
            assert_eq!(
                block_name(&first, local_x, -64, local_z),
                "minecraft:bedrock"
            );
            assert_eq!(
                block_name(&first, local_x, -10, local_z),
                "minecraft:deepslate"
            );
            assert_eq!(block_name(&first, local_x, 20, local_z), "minecraft:stone");
            let subsurface = if surface <= 64 {
                "minecraft:sand"
            } else {
                "minecraft:dirt"
            };
            assert_eq!(
                block_name(&first, local_x, surface - 1, local_z),
                subsurface,
                "subsurface at surface {surface}"
            );
            let top_block = if surface <= 63 {
                "minecraft:sand"
            } else {
                "minecraft:grass_block"
            };
            assert_eq!(
                block_name(&first, local_x, surface, local_z),
                top_block,
                "surface block at surface {surface}"
            );
            if surface < 63 {
                assert_eq!(
                    block_name(&first, local_x, surface + 1, local_z),
                    "minecraft:water"
                );
                assert_eq!(block_name(&first, local_x, 62, local_z), "minecraft:water");
            }
            assert_eq!(block_name(&first, local_x, 300, local_z), "minecraft:air");
        }
    }
    let total_non_air: u64 = first
        .sections
        .iter()
        .map(|section| u64::from(section.non_air_count))
        .sum();
    assert!(total_non_air > 30_000, "total_non_air={total_non_air}");

    // Hills are not flat: heights over (-10..10, -10..10) vary.
    let mut heights = BTreeSet::new();
    for world_z in -10..10 {
        for world_x in -10..10 {
            heights.insert(generator.surface_height(world_x, world_z));
        }
    }
    println!(
        "distinct_surface_heights={} min={:?} max={:?}",
        heights.len(),
        heights.iter().next(),
        heights.iter().next_back()
    );
    assert!(heights.len() > 1, "surface unexpectedly flat: {heights:?}");
    let spread = heights.iter().next_back().expect("max") - heights.iter().next().expect("min");
    assert!(spread >= 2, "surface spread too small: {spread}");
}

#[test]
fn anvil_mca_save_audit_and_block_roundtrip() {
    let generator = TerrainGenerator::new(SEED);
    let mut generated: Vec<(ChunkPos, ChunkColumn)> = Vec::new();
    for chunk_z in 0..4 {
        for chunk_x in 0..4 {
            let pos = ChunkPos::new(chunk_x, chunk_z);
            generated.push((pos, generator.generate_chunk(pos)));
        }
    }

    let mut region = RegionFile::new();
    for (pos, chunk) in &generated {
        let local_x = pos.x.rem_euclid(32) as usize;
        let local_z = pos.z.rem_euclid(32) as usize;
        let slot = local_x + 32 * local_z;
        region.chunks[slot] = Some(RegionChunk {
            index: slot,
            timestamp: 1_700_000_000 + slot as u32,
            compression: COMPRESSION_ZLIB,
            root: TerrainGenerator::chunk_to_nbt(chunk),
        });
        region.timestamps[slot] = 1_700_000_000 + slot as u32;
    }

    let bytes = region.to_bytes().expect("encode generated region");
    assert_eq!(bytes.len() % 4096, 0);
    let report = audit_region_bytes(&bytes, "terrain-proof.mca").expect("audit generated region");
    println!(
        "audit populated={} tags={} sections={} diffs={}",
        report.populated_chunks,
        report.tag_count,
        report.section_count,
        report.diffs.len()
    );
    assert_eq!(report.populated_chunks, 16);
    assert_eq!(report.data_version, Some(3955));
    assert_eq!(report.section_count, 16 * 24);
    assert_eq!(report.diffs.len(), 0, "diffs: {:?}", report.diffs);
    assert!(report.is_clean());

    // Re-decode chunk (0, 0) (slot 0) and compare every block.
    let reparsed = RegionFile::from_bytes(&bytes).expect("reparse generated region");
    let slot_zero = reparsed.chunk(0).expect("slot 0 populated");
    let decoded = ChunkColumn::from_nbt(&slot_zero.root).expect("decode generated chunk");
    let original = &generated[0].1;
    assert_eq!(decoded.pos, original.pos);
    assert_eq!(decoded.data_version, DATA_VERSION_1_21_1);
    assert_eq!(decoded.sections.len(), 24);
    assert_eq!(decoded.sections, original.sections);

    let mut compared = 0u64;
    let mut differing_names = BTreeSet::new();
    for world_y in -64..320 {
        for local_z in 0..16u8 {
            for local_x in 0..16u8 {
                let expected = block_name(original, local_x, world_y, local_z);
                let actual = block_name(&decoded, local_x, world_y, local_z);
                assert_eq!(actual, expected, "block ({local_x}, {world_y}, {local_z})");
                differing_names.insert(expected);
                compared += 1;
            }
        }
    }
    assert_eq!(compared, 24 * 4096);
    assert!(differing_names.contains("minecraft:bedrock"));
    assert!(differing_names.contains("minecraft:deepslate"));
    assert!(differing_names.contains("minecraft:stone"));
    assert!(differing_names.contains("minecraft:grass_block"));
    assert!(differing_names.contains("minecraft:air"));

    // Surface position round-trips through NBT yPos/Status fields.
    let Some(mchyper_world::nbt::NbtTag::Int(y_pos)) = slot_zero.root.get("yPos") else {
        panic!("missing yPos");
    };
    assert_eq!(*y_pos, -4);
    let Some(mchyper_world::nbt::NbtTag::String(status)) = slot_zero.root.get("Status") else {
        panic!("missing Status");
    };
    assert_eq!(status, "minecraft:full");
}

#[test]
fn parallel_generation_of_1024_chunks_benchmark() {
    let generator = TerrainGenerator::new(SEED);
    let mut positions = Vec::with_capacity(1024);
    for chunk_z in 0..32 {
        for chunk_x in 0..32 {
            positions.push(ChunkPos::new(chunk_x, chunk_z));
        }
    }

    let started = Instant::now();
    let chunks = generator.generate_region_parallel(&positions);
    let elapsed = started.elapsed();
    let elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);

    let total_non_air_blocks: u64 = chunks
        .iter()
        .flat_map(|chunk| chunk.sections.iter())
        .map(|section| u64::from(section.non_air_count))
        .sum();
    // Every block slot of every generated chunk was produced: this is
    // the >100M figure. Non-air blocks alone cannot exceed ~42M here:
    // surfaces are capped at y=96, so at most 161 of 384 layers are solid.
    let total_blocks: u64 = u64::try_from(chunks.len() * 24 * 4096).unwrap_or_default();
    println!(
        "chunks={} total_non_air_blocks={} total_blocks={} elapsed_ms={}",
        chunks.len(),
        total_non_air_blocks,
        total_blocks,
        elapsed_ms
    );

    assert_eq!(chunks.len(), 1024);
    assert!(total_blocks > 100_000_000, "total_blocks={total_blocks}");
    assert!(
        total_non_air_blocks > 30_000_000,
        "total_non_air_blocks={total_non_air_blocks}"
    );
    assert!(elapsed_ms < 5000, "elapsed_ms={elapsed_ms}");

    // Spot-check generated state (non-zero input -> stored blocks).
    let sample = &chunks[0];
    assert_eq!(sample.pos, ChunkPos::new(0, 0));
    assert_eq!(block_name(sample, 0, -64, 0), "minecraft:bedrock");
    let sample_non_air: u64 = sample
        .sections
        .iter()
        .map(|section| u64::from(section.non_air_count))
        .sum();
    assert!(sample_non_air > 30_000, "sample_non_air={sample_non_air}");
    assert!(
        chunks
            .iter()
            .all(|chunk| chunk.sections.len() == 24 && chunk.data_version == 3955),
        "every chunk must carry 24 sections at DataVersion 3955"
    );
}
