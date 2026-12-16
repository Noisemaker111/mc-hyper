//! End-to-end proofs for the parallel multi-core terrain generation and full
//! sky/block lighting pipeline (`world_pipeline.rs`).

use mchyper_core::ChunkPos;
use mchyper_world::terrain::{SEA_LEVEL, TerrainGenerator};
use mchyper_world::world_pipeline::{
    chunk_light_digest, generate_and_light_chunks_parallel, generate_and_light_chunks_sequential,
    square_chunk_grid,
};

const SEED: u64 = 12345;

#[test]
fn parallel_vs_sequential_64_chunks_bit_identical_blocks_and_light() {
    let coords = square_chunk_grid(ChunkPos::new(0, 0), 8);
    assert_eq!(coords.len(), 64);

    let (seq, seq_stats) = generate_and_light_chunks_sequential(SEED, &coords, true);
    let (par, par_stats) = generate_and_light_chunks_parallel(SEED, &coords, true, 4);

    assert_eq!(seq.len(), 64);
    assert_eq!(par.len(), 64);
    assert_eq!(seq_stats.chunks, 64);
    assert_eq!(par_stats.chunks, 64);
    assert_eq!(seq_stats.workers, 1);
    assert_eq!(par_stats.workers, 4);
    assert_eq!(seq_stats.non_air_blocks, par_stats.non_air_blocks);
    assert_eq!(seq_stats.lit_sections, par_stats.lit_sections);

    let generator = TerrainGenerator::new(SEED);
    for (idx, (seq_chunk, par_chunk)) in seq.iter().zip(par.iter()).enumerate() {
        assert_eq!(seq_chunk.pos, coords[idx], "sequential pos mismatch at {idx}");
        assert_eq!(par_chunk.pos, coords[idx], "parallel pos mismatch at {idx}");
        assert_eq!(
            chunk_light_digest(seq_chunk),
            chunk_light_digest(par_chunk),
            "digest mismatch at chunk {:?} (idx {idx})",
            coords[idx]
        );

        let origin = seq_chunk.pos.block_origin();
        for (lx, lz) in [(0usize, 0usize), (8, 8), (15, 15)] {
            let surface = generator.surface_height(origin.x + lx as i32, origin.z + lz as i32);
            let open_air_y = surface.max(SEA_LEVEL - 1) + 1;
            assert_eq!(
                seq_chunk.light.get_sky(lx, open_air_y, lz),
                15,
                "seq sky light above surface at {:?} ({lx}, {open_air_y}, {lz})",
                seq_chunk.pos
            );
            assert_eq!(
                par_chunk.light.get_sky(lx, open_air_y, lz),
                15,
                "par sky light above surface at {:?} ({lx}, {open_air_y}, {lz})",
                par_chunk.pos
            );
            assert_eq!(
                seq_chunk.light.get_sky(lx, -32, lz),
                0,
                "seq deep underground sky light at {:?}",
                seq_chunk.pos
            );
            assert_eq!(
                par_chunk.light.get_sky(lx, -32, lz),
                0,
                "par deep underground sky light at {:?}",
                par_chunk.pos
            );
        }
    }
}

#[test]
fn benchmark_1024_chunks_generate_and_full_light_parallel() {
    let coords = square_chunk_grid(ChunkPos::new(0, 0), 32);
    assert_eq!(coords.len(), 1024);

    let (chunks, stats) = generate_and_light_chunks_parallel(SEED, &coords, true, 0);

    assert_eq!(chunks.len(), 1024);
    assert_eq!(stats.chunks, 1024);
    assert!(
        stats.non_air_blocks > 30_000_000,
        "expected non_air_blocks > 30_000_000, got {}",
        stats.non_air_blocks
    );
    assert!(
        stats.lit_sections > 10_000,
        "expected lit_sections > 10_000, got {}",
        stats.lit_sections
    );
    assert!(stats.workers >= 1);

    let generator = TerrainGenerator::new(SEED);
    for sample_idx in [0, 17, 255, 512, 777, 1023] {
        let lit = &chunks[sample_idx];
        assert_eq!(lit.pos, coords[sample_idx]);
        let origin = lit.pos.block_origin();
        let surface = generator.surface_height(origin.x + 8, origin.z + 8);
        let open_air_y = surface.max(SEA_LEVEL - 1) + 1;
        assert_eq!(
            lit.light.get_sky(8, open_air_y, 8),
            15,
            "surface sky light != 15 at sample chunk {:?}",
            lit.pos
        );
        assert_eq!(
            lit.light.get_sky(8, 0, 8),
            0,
            "deep stone sky light != 0 at y=0 in sample chunk {:?}",
            lit.pos
        );
        assert_eq!(
            lit.light.get_sky(8, -32, 8),
            0,
            "deep deepslate sky light != 0 at y=-32 in sample chunk {:?}",
            lit.pos
        );
    }

    println!(
        "world_pipeline_1024: chunks={} non_air={} lit_sections={} workers={} elapsed_ms={} us_per_chunk={:.2}",
        stats.chunks,
        stats.non_air_blocks,
        stats.lit_sections,
        stats.workers,
        stats.gen_and_light_ms,
        stats.us_per_chunk
    );
}
