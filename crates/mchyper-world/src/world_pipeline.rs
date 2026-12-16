//! Parallel multi-core overworld chunk generation and full sky/block lighting
//! pipeline combining [`TerrainGenerator`] and [`compute_chunk_light`].

use std::time::Instant;

use mchyper_core::ChunkPos;

use crate::chunk::ChunkColumn;
use crate::lighting::{ChunkLightData, compute_chunk_light};
use crate::terrain::TerrainGenerator;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// A generated chunk column paired with its computed sky and block light maps.
#[derive(Debug, Clone, PartialEq)]
pub struct LitChunk {
    /// Chunk grid coordinate.
    pub pos: ChunkPos,
    /// Generated 24-section block column.
    pub column: ChunkColumn,
    /// Full computed sky-light and block-light nibbles per section.
    pub light: ChunkLightData,
}

/// Aggregate throughput and structural counters for a batch of generated and
/// lit chunks.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WorldGenLightStats {
    /// Number of chunks generated and lit.
    pub chunks: usize,
    /// Total non-air blocks across every section of every generated chunk.
    pub non_air_blocks: u64,
    /// Total light sections stored across all chunks.
    pub lit_sections: usize,
    /// Worker count used for the run.
    pub workers: usize,
    /// Total wall-clock time in milliseconds.
    pub gen_and_light_ms: u64,
    /// Average wall-clock microseconds per chunk.
    pub us_per_chunk: f64,
}

/// Builds a `side × side` square grid of [`ChunkPos`] centered around `center`.
///
/// For `side == 32`, this returns exactly `1,024` unique chunk coordinates.
pub fn square_chunk_grid(center: ChunkPos, side: usize) -> Vec<ChunkPos> {
    if side == 0 {
        return Vec::new();
    }
    let half = (side / 2) as i32;
    let start_x = center.x.wrapping_sub(half);
    let start_z = center.z.wrapping_sub(half);
    let mut coords = Vec::with_capacity(side.saturating_mul(side));
    for dz in 0..side {
        let z = start_z.wrapping_add(dz as i32);
        for dx in 0..side {
            let x = start_x.wrapping_add(dx as i32);
            coords.push(ChunkPos::new(x, z));
        }
    }
    coords
}

/// Computes a fast deterministic FNV-1a 64-bit digest over a [`LitChunk`]'s
/// coordinates, block sections, and every section's sky and block light nibble
/// bytes.
pub fn chunk_light_digest(lit: &LitChunk) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    hash = fnv1a_bytes(hash, &lit.pos.x.to_le_bytes());
    hash = fnv1a_bytes(hash, &lit.pos.z.to_le_bytes());
    hash = fnv1a_bytes(hash, &lit.column.data_version.to_le_bytes());

    for section in &lit.column.sections {
        hash = fnv1a_bytes(hash, &section.section_y.to_le_bytes());
        hash = fnv1a_bytes(hash, &section.non_air_count.to_le_bytes());
        hash = fnv1a_bytes(hash, &(section.palette.len() as u64).to_le_bytes());
        for entry in &section.palette {
            hash = fnv1a_bytes(hash, &(entry.name.len() as u64).to_le_bytes());
            hash = fnv1a_bytes(hash, entry.name.as_bytes());
            hash = fnv1a_bytes(hash, &(entry.properties.len() as u64).to_le_bytes());
            for (key, value) in &entry.properties {
                hash = fnv1a_bytes(hash, &(key.len() as u64).to_le_bytes());
                hash = fnv1a_bytes(hash, key.as_bytes());
                hash = fnv1a_bytes(hash, &(value.len() as u64).to_le_bytes());
                hash = fnv1a_bytes(hash, value.as_bytes());
            }
        }
        for &block_idx in section.blocks.iter() {
            hash = fnv1a_bytes(hash, &block_idx.to_le_bytes());
        }
    }

    hash = fnv1a_bytes(hash, &(lit.light.sky.len() as u64).to_le_bytes());
    for (sec_idx, light_sec) in &lit.light.sky {
        hash = fnv1a_bytes(hash, &sec_idx.get().to_le_bytes());
        hash = fnv1a_bytes(hash, light_sec.as_bytes());
    }

    hash = fnv1a_bytes(hash, &(lit.light.block.len() as u64).to_le_bytes());
    for (sec_idx, light_sec) in &lit.light.block {
        hash = fnv1a_bytes(hash, &sec_idx.get().to_le_bytes());
        hash = fnv1a_bytes(hash, light_sec.as_bytes());
    }

    hash
}

/// Generates and lights all `coords` sequentially on the calling thread,
/// preserving input order.
pub fn generate_and_light_chunks_sequential(
    seed: u64,
    coords: &[ChunkPos],
    has_skylight: bool,
) -> (Vec<LitChunk>, WorldGenLightStats) {
    if coords.is_empty() {
        return (Vec::new(), WorldGenLightStats::default());
    }
    let started = Instant::now();
    let generator = TerrainGenerator::new(seed);
    let (out, non_air_blocks, lit_sections) =
        generate_and_light_slice(generator, coords, has_skylight);
    let stats = finalize_stats(coords.len(), non_air_blocks, lit_sections, 1, started);
    (out, stats)
}

/// Generates and lights all `coords` in parallel using `std::thread::scope`,
/// preserving deterministic input order.
///
/// When `threads == 0`, worker count is auto-detected via
/// [`std::thread::available_parallelism`].
pub fn generate_and_light_chunks_parallel(
    seed: u64,
    coords: &[ChunkPos],
    has_skylight: bool,
    threads: usize,
) -> (Vec<LitChunk>, WorldGenLightStats) {
    if coords.is_empty() {
        return (Vec::new(), WorldGenLightStats::default());
    }

    let requested = if threads == 0 {
        std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
    } else {
        threads
    };
    let workers = requested.min(coords.len()).max(1);

    let started = Instant::now();
    let generator = TerrainGenerator::new(seed);

    if workers == 1 {
        let (out, non_air_blocks, lit_sections) =
            generate_and_light_slice(generator, coords, has_skylight);
        let stats = finalize_stats(coords.len(), non_air_blocks, lit_sections, 1, started);
        return (out, stats);
    }

    let batch_size = coords.len().div_ceil(workers);
    let (out, non_air_blocks, lit_sections, actual_workers) = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for chunk_slice in coords.chunks(batch_size) {
            handles.push(
                scope.spawn(move || generate_and_light_slice(generator, chunk_slice, has_skylight)),
            );
        }
        let actual_workers = handles.len();
        let mut combined = Vec::with_capacity(coords.len());
        let mut total_non_air = 0u64;
        let mut total_lit_sections = 0usize;
        for handle in handles {
            let (batch_out, batch_non_air, batch_lit_secs) =
                handle.join().expect("world pipeline worker panicked");
            combined.extend(batch_out);
            total_non_air += batch_non_air;
            total_lit_sections += batch_lit_secs;
        }
        (combined, total_non_air, total_lit_sections, actual_workers)
    });

    let stats = finalize_stats(
        coords.len(),
        non_air_blocks,
        lit_sections,
        actual_workers,
        started,
    );
    (out, stats)
}

fn generate_and_light_slice(
    generator: TerrainGenerator,
    coords: &[ChunkPos],
    has_skylight: bool,
) -> (Vec<LitChunk>, u64, usize) {
    let mut out = Vec::with_capacity(coords.len());
    let mut non_air_blocks = 0u64;
    let mut lit_sections = 0usize;
    for &pos in coords {
        let column = generator.generate_chunk(pos);
        let light = compute_chunk_light(&column, has_skylight);
        non_air_blocks += column
            .sections
            .iter()
            .map(|sec| u64::from(sec.non_air_count))
            .sum::<u64>();
        lit_sections += light.sky.len();
        out.push(LitChunk { pos, column, light });
    }
    (out, non_air_blocks, lit_sections)
}

fn finalize_stats(
    chunks: usize,
    non_air_blocks: u64,
    lit_sections: usize,
    workers: usize,
    started: Instant,
) -> WorldGenLightStats {
    let elapsed = started.elapsed();
    let gen_and_light_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    let us_per_chunk = if chunks == 0 {
        0.0
    } else {
        elapsed.as_secs_f64() * 1_000_000.0 / (chunks as f64)
    };
    WorldGenLightStats {
        chunks,
        non_air_blocks,
        lit_sections,
        workers,
        gen_and_light_ms,
        us_per_chunk,
    }
}

#[inline]
fn fnv1a_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}
