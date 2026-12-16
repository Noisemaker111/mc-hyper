use std::time::Instant;

use mchyper_core::ChunkPos;
use mchyper_world::chunk::{ChunkColumn, ChunkSection, PaletteEntry};
use mchyper_world::lighting::{
    BlockLightProps, ChunkLightData, LightSection, block_light_props_for_name,
    compute_chunk_light, update_light_on_block_change,
};
use mchyper_world::terrain::TerrainGenerator;
use mchyper_world::{SECTION_VOLUME, SectionIdx};

fn make_uniform_chunk(pos: ChunkPos, min_sec: i8, max_sec: i8, block_name: &str) -> ChunkColumn {
    let mut sections = Vec::new();
    for section_y in min_sec..=max_sec {
        sections.push(ChunkSection::new(
            section_y,
            vec![PaletteEntry::plain(block_name)],
            Box::new([0u16; SECTION_VOLUME]),
        ));
    }
    ChunkColumn {
        pos,
        data_version: 3955,
        sections,
    }
}

fn fill_y_range(chunk: &mut ChunkColumn, y_min: i32, y_max: i32, block_name: &str) {
    for y in y_min..=y_max {
        for z in 0..16u8 {
            for x in 0..16u8 {
                assert!(
                    chunk.set_block_at(x, y, z, block_name),
                    "failed to set block at ({x}, {y}, {z})"
                );
            }
        }
    }
}

fn build_skylight_shaft_chunk() -> ChunkColumn {
    let mut chunk = make_uniform_chunk(ChunkPos::new(0, 0), 3, 5, "minecraft:air");
    // Floor at y = 64, stone roof at y = 70 with a 1x1 shaft at (8, 70, 8), dark room y = 65..=69.
    fill_y_range(&mut chunk, 48, 64, "minecraft:stone");
    fill_y_range(&mut chunk, 70, 70, "minecraft:stone");
    assert!(chunk.set_block_at(8, 70, 8, "minecraft:air"));
    chunk
}

fn assert_light_bit_identical(actual: &ChunkLightData, expected: &ChunkLightData, context: &str) {
    assert_eq!(
        actual.sky.keys().collect::<Vec<_>>(),
        expected.sky.keys().collect::<Vec<_>>(),
        "{context}: sky section keys mismatch"
    );
    assert_eq!(
        actual.block.keys().collect::<Vec<_>>(),
        expected.block.keys().collect::<Vec<_>>(),
        "{context}: block section keys mismatch"
    );
    for (sec_idx, exp_sec) in &expected.sky {
        let act_sec = &actual.sky[sec_idx];
        assert_eq!(
            act_sec.as_bytes(),
            exp_sec.as_bytes(),
            "{context}: sky bytes mismatch in section {}",
            sec_idx.get()
        );
    }
    for (sec_idx, exp_sec) in &expected.block {
        let act_sec = &actual.block[sec_idx];
        assert_eq!(
            act_sec.as_bytes(),
            exp_sec.as_bytes(),
            "{context}: block bytes mismatch in section {}",
            sec_idx.get()
        );
    }
}

#[test]
fn skylight_column_and_cave_penetration_exact_attenuation() {
    let chunk = build_skylight_shaft_chunk();
    let light = compute_chunk_light(&chunk, true);

    // Direct shaft from top of chunk down to floor y = 65 must be 15.
    for y in 65..=95 {
        assert_eq!(
            light.get_sky(8, y, 8),
            15,
            "direct skylight shaft at (8, {y}, 8) must be 15"
        );
    }
    // Stone floor and roof blocks must be 0.
    assert_eq!(light.get_sky(8, 64, 8), 0);
    assert_eq!(light.get_sky(9, 70, 8), 0);

    // Immediate neighbor at (9, 65, 8) must be 14.
    assert_eq!(light.get_sky(9, 65, 8), 14);

    // Every air cell in the dark room y = 65..=69 must match 15 - Manhattan_dist(x, z; 8, 8).
    for y in 65..=69 {
        for z in 0..16usize {
            for x in 0..16usize {
                let dist = x.abs_diff(8) + z.abs_diff(8);
                let expected = 15usize.saturating_sub(dist) as u8;
                assert_eq!(
                    light.get_sky(x, y, z),
                    expected,
                    "skylight attenuation mismatch at ({x}, {y}, {z}) dist={dist}"
                );
            }
        }
    }
    assert_eq!(light.get_sky(0, 65, 0), 0);
    assert_eq!(light.get_sky(1, 65, 0), 0);
    assert_eq!(light.get_sky(1, 65, 1), 1);

    // Nibble layout roundtrip check on section 4 (y = 64..79).
    let sec4 = &light.sky[&SectionIdx::new(4)];
    assert_eq!(sec4.as_bytes().len(), 2048);
    assert_eq!(sec4.get(8, 65 - 64, 8), 15);
    assert_eq!(sec4.get(9, 65 - 64, 8), 14);
}

#[test]
fn torch_placement_and_removal_zero_ghost_light_parity() {
    // Sections 0..=4: sealed cave at y = 16..=44 under stone ceiling y = 45..=79.
    let mut chunk = make_uniform_chunk(ChunkPos::new(0, 0), 0, 4, "minecraft:stone");
    fill_y_range(&mut chunk, 16, 44, "minecraft:air");

    let mut light = compute_chunk_light(&chunk, true);
    // Verify sealed cave starts completely dark in both sky and block channels.
    for y in 16..=44 {
        for z in 0..16usize {
            for x in 0..16usize {
                assert_eq!(light.combined_light(x, y, z), 0);
            }
        }
    }

    // Place a torch (emission = 14) at (8, 30, 8).
    let air_props = block_light_props_for_name("minecraft:air");
    let torch_props = block_light_props_for_name("minecraft:torch");
    assert_eq!(torch_props, BlockLightProps::new(0, 14));
    assert!(chunk.set_block_at(8, 30, 8, "minecraft:torch"));

    let stats_place =
        update_light_on_block_change(&chunk, &mut light, 8, 30, 8, air_props, torch_props, true);
    assert!(stats_place.nodes_visited > 0);

    // Verify exact 14 - dist falloff across all 6 directions inside the cave.
    for y in 16..=44i32 {
        for z in 0..16usize {
            for x in 0..16usize {
                let dist = x.abs_diff(8) + (y.abs_diff(30) as usize) + z.abs_diff(8);
                let expected = 14usize.saturating_sub(dist) as u8;
                assert_eq!(
                    light.get_block(x, y, z),
                    expected,
                    "torch falloff mismatch at ({x}, {y}, {z}) dist={dist}"
                );
                assert_eq!(light.combined_light(x, y, z), expected);
            }
        }
    }
    // Check 6 cardinal axes explicitly.
    for d in 0..=7i32 {
        let exp = (14 - d) as u8;
        assert_eq!(light.get_block((8 + d) as usize, 30, 8), exp);
        assert_eq!(light.get_block((8 - d) as usize, 30, 8), exp);
        assert_eq!(light.get_block(8, 30 + d, 8), exp);
        assert_eq!(light.get_block(8, 30 - d, 8), exp);
        assert_eq!(light.get_block(8, 30, (8 + d) as usize), exp);
        assert_eq!(light.get_block(8, 30, (8 - d) as usize), exp);
    }

    let expected_placed = compute_chunk_light(&chunk, true);
    assert_light_bit_identical(&light, &expected_placed, "after torch placement");

    // Break the torch -> zero ghost light and bit-exact match with fresh bake.
    assert!(chunk.set_block_at(8, 30, 8, "minecraft:air"));
    let stats_break =
        update_light_on_block_change(&chunk, &mut light, 8, 30, 8, torch_props, air_props, true);
    assert!(stats_break.nodes_visited > 0);

    let sec1 = &light.block[&SectionIdx::new(1)];
    assert_eq!(sec1, &LightSection::new(), "section 1 must have zero ghost light");
    for y in 16..=44 {
        for z in 0..16usize {
            for x in 0..16usize {
                assert_eq!(
                    light.get_block(x, y, z),
                    0,
                    "ghost block light left at ({x}, {y}, {z})"
                );
            }
        }
    }

    let expected_broken = compute_chunk_light(&chunk, true);
    assert_light_bit_identical(&light, &expected_broken, "after torch removal");
}

#[test]
fn roof_plug_and_open_skylight_incremental_matches_full_bake() {
    let mut chunk = build_skylight_shaft_chunk();
    let mut light = compute_chunk_light(&chunk, true);

    let air_props = block_light_props_for_name("minecraft:air");
    let stone_props = block_light_props_for_name("minecraft:stone");
    assert_eq!(air_props, BlockLightProps::new(0, 0));
    assert_eq!(stone_props, BlockLightProps::new(15, 0));

    // Plug the skylight shaft at (8, 70, 8) with opaque stone.
    assert!(chunk.set_block_at(8, 70, 8, "minecraft:stone"));
    update_light_on_block_change(&chunk, &mut light, 8, 70, 8, air_props, stone_props, true);

    for y in 65..=70 {
        for z in 0..16usize {
            for x in 0..16usize {
                assert_eq!(
                    light.get_sky(x, y, z),
                    0,
                    "plugged cave still had skylight at ({x}, {y}, {z})"
                );
            }
        }
    }
    let expected_plugged = compute_chunk_light(&chunk, true);
    assert_light_bit_identical(&light, &expected_plugged, "after plugging skylight shaft");

    // Re-open the skylight shaft at (8, 70, 8).
    assert!(chunk.set_block_at(8, 70, 8, "minecraft:air"));
    update_light_on_block_change(&chunk, &mut light, 8, 70, 8, stone_props, air_props, true);

    let expected_reopened = compute_chunk_light(&chunk, true);
    assert_light_bit_identical(&light, &expected_reopened, "after reopening skylight shaft");
}

#[test]
fn terrain_chunk_batch_lighting_speed_proof() {
    let generator = TerrainGenerator::new(0x4D43_4859_5045_5221);
    let mut chunks = Vec::with_capacity(16);
    for cz in 0..4i32 {
        for cx in 0..4i32 {
            chunks.push(generator.generate_chunk(ChunkPos::new(cx, cz)));
        }
    }

    let start = Instant::now();
    let mut lights = Vec::with_capacity(16);
    for chunk in &chunks {
        lights.push(compute_chunk_light(chunk, true));
    }
    let elapsed = start.elapsed();
    let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
    let us_per_chunk = elapsed.as_secs_f64() * 1_000_000.0 / 16.0;
    println!(
        "lighting_bench: chunks=16 elapsed_ms={elapsed_ms:.3} us_per_chunk={us_per_chunk:.1}"
    );

    for (chunk, light) in chunks.iter().zip(lights.iter()) {
        let origin = chunk.pos.block_origin();
        for lz in 0..16usize {
            for lx in 0..16usize {
                let surface = generator.surface_height(origin.x + lx as i32, origin.z + lz as i32);
                let open_air_y = surface.max(63) + 1;
                assert_eq!(
                    light.get_sky(lx, open_air_y, lz),
                    15,
                    "above-surface air at ({lx}, {open_air_y}, {lz}) must be sky=15"
                );
                assert_eq!(
                    light.get_sky(lx, -32, lz),
                    0,
                    "deep underground at ({lx}, -32, {lz}) must be sky=0"
                );
            }
        }
    }
}

#[test]
fn overlapping_emitters_nether_and_translucent_parity() {
    // Verify Nether mode (has_skylight = false) keeps sky zeroed even in open air.
    let mut chunk = make_uniform_chunk(ChunkPos::new(1, -1), 0, 2, "minecraft:air");
    fill_y_range(&mut chunk, 0, 10, "minecraft:netherrack");
    let nether_light = compute_chunk_light(&chunk, false);
    assert_eq!(nether_light.get_sky(8, 25, 8), 0);
    assert_eq!(nether_light.get_sky(0, 47, 0), 0);

    // Place glowstone (15, 15), soul_torch (0, 10), water wall (1, 0), and remove them sequentially,
    // asserting bit-exact parity with full bake after every single mutation.
    let mut light = compute_chunk_light(&chunk, true);
    let ops: &[(usize, i32, usize, &str)] = &[
        (6, 15, 8, "minecraft:glowstone"),
        (9, 15, 8, "minecraft:soul_torch"),
        (7, 15, 8, "minecraft:water"),
        (8, 15, 8, "minecraft:oak_leaves"),
        (6, 15, 8, "minecraft:magma_block"),
        (6, 15, 8, "minecraft:air"),
        (7, 15, 8, "minecraft:stone"),
        (9, 15, 8, "minecraft:air"),
        (7, 15, 8, "minecraft:air"),
        (8, 15, 8, "minecraft:air"),
    ];
    for &(x, y, z, next_name) in ops {
        let prev_name = chunk
            .get_block_at(x as u8, y, z as u8)
            .map_or("minecraft:air", |e| e.name.as_str())
            .to_string();
        let old_props = block_light_props_for_name(&prev_name);
        let new_props = block_light_props_for_name(next_name);
        assert!(chunk.set_block_at(x as u8, y, z as u8, next_name));
        update_light_on_block_change(&chunk, &mut light, x, y, z, old_props, new_props, true);
        let full = compute_chunk_light(&chunk, true);
        assert_light_bit_identical(
            &light,
            &full,
            &format!("mutation ({x},{y},{z}) {prev_name} -> {next_name}"),
        );
    }

    // 80-step deterministic churn across roof/cavity/water/emitters verifying bit-exact parity.
    let palette_choices = [
        "minecraft:air",
        "minecraft:stone",
        "minecraft:water",
        "minecraft:oak_leaves",
        "minecraft:torch",
        "minecraft:soul_torch",
        "minecraft:glowstone",
        "minecraft:magma_block",
        "minecraft:glass",
    ];
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut churn_chunk = build_skylight_shaft_chunk();
    let mut churn_light = compute_chunk_light(&churn_chunk, true);
    for step in 0..80usize {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let x = ((rng >> 4) & 0xF) as usize;
        let z = ((rng >> 8) & 0xF) as usize;
        let y = 65 + ((rng >> 12) % 7) as i32; // spans dark room 65..=69, roof 70, open sky 71
        let next_name = palette_choices[((rng >> 20) as usize) % palette_choices.len()];
        let prev_name = churn_chunk
            .get_block_at(x as u8, y, z as u8)
            .map_or("minecraft:air", |e| e.name.as_str())
            .to_string();
        let old_props = block_light_props_for_name(&prev_name);
        let new_props = block_light_props_for_name(next_name);
        assert!(churn_chunk.set_block_at(x as u8, y, z as u8, next_name));
        update_light_on_block_change(
            &churn_chunk,
            &mut churn_light,
            x,
            y,
            z,
            old_props,
            new_props,
            true,
        );
        let full = compute_chunk_light(&churn_chunk, true);
        assert_light_bit_identical(
            &churn_light,
            &full,
            &format!("churn step {step} ({x},{y},{z}) {prev_name} -> {next_name}"),
        );
    }
}
