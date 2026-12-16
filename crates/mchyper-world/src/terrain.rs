//! Pure-Rust deterministic procedural overworld terrain generation and
//! Anvil NBT serialization for generated chunks (Minecraft 1.21.1,
//! `DataVersion` 3955).
//!
//! Surface heights come from integer-only 3-octave value noise: an
//! integer lattice hash plus Hermite smoothstep interpolation in fixed
//! point, so a given seed yields identical terrain on every machine with
//! no floating-point drift. Uniform sections (deepslate, stone, pure
//! air) are filled directly instead of per-block palette work.

use mchyper_core::ChunkPos;

use crate::SECTION_VOLUME;
use crate::chunk::{ChunkColumn, ChunkSection, PaletteEntry};
use crate::nbt::{NbtCompound, NbtList, NbtRoot, NbtTag};
use crate::palette::{bits_per_entry_for_palette, pack_section_indices};

/// `DataVersion` written for generated 1.21.1 chunks.
pub const DATA_VERSION_1_21_1: i32 = 3955;
/// Lowest overworld section Y (blocks `-64..=-49`).
pub const MIN_SECTION_Y: i8 = -4;
/// Highest overworld section Y (blocks `304..=319`).
pub const MAX_SECTION_Y: i8 = 19;
/// Sea level: water fills up to this Y.
pub const SEA_LEVEL: i32 = 63;
/// Lowest surface height the generator can produce.
pub const MIN_SURFACE_Y: i32 = 56;
/// Highest surface height the generator can produce.
pub const MAX_SURFACE_Y: i32 = 96;

const KIND_AIR: u8 = 0;
const KIND_BEDROCK: u8 = 1;
const KIND_DEEPSLATE: u8 = 2;
const KIND_STONE: u8 = 3;
const KIND_DIRT: u8 = 4;
const KIND_SAND: u8 = 5;
const KIND_GRASS_BLOCK: u8 = 6;
const KIND_WATER: u8 = 7;
const KIND_COUNT: usize = 8;

const KIND_NAMES: [&str; KIND_COUNT] = [
    "minecraft:air",
    "minecraft:bedrock",
    "minecraft:deepslate",
    "minecraft:stone",
    "minecraft:dirt",
    "minecraft:sand",
    "minecraft:grass_block",
    "minecraft:water",
];

/// Deterministic procedural terrain generator for one world seed.
///
/// The generator is `Copy` and lock-free: chunk generation depends only
/// on the seed and the chunk position, so chunks can be generated in
/// parallel across cores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TerrainGenerator {
    /// World seed driving every hash and octave below.
    pub seed: u64,
}

impl TerrainGenerator {
    /// Creates a generator for `seed`.
    pub const fn new(seed: u64) -> Self {
        Self { seed }
    }

    /// The surface (top solid block) Y at world `(world_x, world_z)`,
    /// in `56..=96`. Deterministic integer value noise: three octaves
    /// (cell sizes 32/16/8, weights 4/2/1) of bilinearly interpolated
    /// lattice hashes with Hermite smoothstep fractions.
    pub fn surface_height(&self, world_x: i32, world_z: i32) -> i32 {
        let base = value_noise(self.seed, 0x51A7, 32, world_x, world_z);
        let mid = value_noise(self.seed, 0x9E37, 16, world_x, world_z);
        let fine = value_noise(self.seed, 0xC2B2, 8, world_x, world_z);
        let combined = (base * 4 + mid * 2 + fine) / 7;
        MIN_SURFACE_Y + combined * (MAX_SURFACE_Y - MIN_SURFACE_Y) / 255
    }

    /// Generates the full 24-section overworld chunk column at `pos`
    /// (`section_y = -4..=19`, `data_version = 3955`).
    pub fn generate_chunk(&self, pos: ChunkPos) -> ChunkColumn {
        let origin = pos.block_origin();
        let mut surfaces = [0i32; 256];
        let mut min_surface = i32::MAX;
        let mut max_surface = i32::MIN;
        for (index, slot) in surfaces.iter_mut().enumerate() {
            let local_x = (index % 16) as i32;
            let local_z = (index / 16) as i32;
            let surface = self.surface_height(
                origin.x.wrapping_add(local_x),
                origin.z.wrapping_add(local_z),
            );
            *slot = surface;
            min_surface = min_surface.min(surface);
            max_surface = max_surface.max(surface);
        }

        let mut sections = Vec::with_capacity(24);
        for section_y in MIN_SECTION_Y..=MAX_SECTION_Y {
            sections.push(generate_section(
                section_y,
                &surfaces,
                min_surface,
                max_surface,
            ));
        }
        ChunkColumn {
            pos,
            data_version: DATA_VERSION_1_21_1,
            sections,
        }
    }

    /// Converts any chunk column into a valid 1.21.1 Anvil `NbtRoot`.
    /// See the free [`chunk_to_nbt`] function.
    pub fn chunk_to_nbt(chunk: &ChunkColumn) -> NbtRoot {
        crate::terrain::chunk_to_nbt(chunk)
    }

    /// Generates `chunks` in parallel with `std::thread::scope` across
    /// the available CPU cores, preserving input order. Each worker
    /// takes a contiguous batch; generation itself needs no locks.
    pub fn generate_region_parallel(&self, chunks: &[ChunkPos]) -> Vec<ChunkColumn> {
        if chunks.is_empty() {
            return Vec::new();
        }
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZeroUsize::get)
            .min(chunks.len());
        if workers <= 1 {
            return chunks.iter().map(|&pos| self.generate_chunk(pos)).collect();
        }
        let batch = chunks.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(workers);
            for batch_chunks in chunks.chunks(batch) {
                handles.push(scope.spawn(move || {
                    batch_chunks
                        .iter()
                        .map(|&pos| self.generate_chunk(pos))
                        .collect::<Vec<ChunkColumn>>()
                }));
            }
            let mut out = Vec::with_capacity(chunks.len());
            for handle in handles {
                out.extend(handle.join().expect("terrain generation worker panicked"));
            }
            out
        })
    }
}

/// Converts any chunk column into a valid Minecraft 1.21.1 Anvil
/// `NbtRoot`: `DataVersion = 3955`, `xPos`, `zPos`, `yPos = -4`,
/// `Status = "minecraft:full"`, and a `sections` list whose entries
/// carry `Y` plus `block_states` (palette and packed `data`).
/// `ChunkColumn::from_nbt(&chunk_to_nbt(&col))` round-trips losslessly.
pub fn chunk_to_nbt(chunk: &ChunkColumn) -> NbtRoot {
    let mut section_items = Vec::with_capacity(chunk.sections.len());
    for section in &chunk.sections {
        let mut palette_items = Vec::with_capacity(section.palette.len());
        for entry in &section.palette {
            let mut palette_entries =
                vec![("Name".to_string(), NbtTag::String(entry.name.clone()))];
            if !entry.properties.is_empty() {
                let properties: Vec<(String, NbtTag)> = entry
                    .properties
                    .iter()
                    .map(|(key, value)| (key.clone(), NbtTag::String(value.clone())))
                    .collect();
                palette_entries.push((
                    "Properties".to_string(),
                    NbtTag::Compound(NbtCompound::from_entries(properties)),
                ));
            }
            palette_items.push(NbtTag::Compound(NbtCompound::from_entries(palette_entries)));
        }
        let bits_per_entry = bits_per_entry_for_palette(section.palette.len());
        let data = pack_section_indices(&section.blocks, bits_per_entry);
        let block_states = NbtCompound::from_entries(vec![
            (
                "palette".to_string(),
                NbtTag::List(NbtList::new(10, palette_items)),
            ),
            ("data".to_string(), NbtTag::LongArray(data)),
        ]);
        let section_compound = NbtCompound::from_entries(vec![
            ("Y".to_string(), NbtTag::Byte(section.section_y)),
            ("block_states".to_string(), NbtTag::Compound(block_states)),
        ]);
        section_items.push(NbtTag::Compound(section_compound));
    }

    let root = NbtCompound::from_entries(vec![
        ("DataVersion".to_string(), NbtTag::Int(DATA_VERSION_1_21_1)),
        ("xPos".to_string(), NbtTag::Int(chunk.pos.x)),
        ("zPos".to_string(), NbtTag::Int(chunk.pos.z)),
        ("yPos".to_string(), NbtTag::Int(i32::from(MIN_SECTION_Y))),
        (
            "Status".to_string(),
            NbtTag::String("minecraft:full".to_string()),
        ),
        (
            "sections".to_string(),
            NbtTag::List(NbtList::new(10, section_items)),
        ),
    ]);
    NbtRoot {
        name: String::new(),
        value: root,
    }
}

/// The block kind at world `y` in a column whose surface is `surface`.
fn block_kind(y: i32, surface: i32) -> u8 {
    if y == -64 {
        KIND_BEDROCK
    } else if y < 0 {
        KIND_DEEPSLATE
    } else if y < surface - 3 {
        KIND_STONE
    } else if y < surface {
        // surface-3 ..= surface-1: sand under near-sea shorelines.
        if surface <= SEA_LEVEL + 1 {
            KIND_SAND
        } else {
            KIND_DIRT
        }
    } else if y == surface {
        if surface <= SEA_LEVEL {
            KIND_SAND
        } else {
            KIND_GRASS_BLOCK
        }
    } else if y < SEA_LEVEL {
        KIND_WATER
    } else {
        KIND_AIR
    }
}

fn uniform_section(section_y: i8, kind: u8, non_air_count: u16) -> ChunkSection {
    ChunkSection {
        section_y,
        palette: vec![PaletteEntry::plain(KIND_NAMES[usize::from(kind)])],
        blocks: Box::new([0u16; SECTION_VOLUME]),
        non_air_count,
    }
}

fn generate_section(
    section_y: i8,
    surfaces: &[i32; 256],
    min_surface: i32,
    max_surface: i32,
) -> ChunkSection {
    let min_y = i32::from(section_y) * 16;
    let max_y = min_y + 15;

    if section_y == MIN_SECTION_Y {
        // Bedrock at local y 0 (world -64), deepslate above it.
        let mut blocks = Box::new([1u16; SECTION_VOLUME]);
        blocks[..256].fill(0);
        return ChunkSection {
            section_y,
            palette: vec![
                PaletteEntry::plain(KIND_NAMES[usize::from(KIND_BEDROCK)]),
                PaletteEntry::plain(KIND_NAMES[usize::from(KIND_DEEPSLATE)]),
            ],
            blocks,
            non_air_count: 4096,
        };
    }
    if max_y < 0 {
        return uniform_section(section_y, KIND_DEEPSLATE, 4096);
    }
    if min_y > max_surface && min_y > SEA_LEVEL {
        return uniform_section(section_y, KIND_AIR, 0);
    }
    if min_y >= 0 && max_y <= min_surface - 4 {
        return uniform_section(section_y, KIND_STONE, 4096);
    }
    generic_section(section_y, surfaces, min_y)
}

fn generic_section(section_y: i8, surfaces: &[i32; 256], min_y: i32) -> ChunkSection {
    let mut palette: Vec<PaletteEntry> = Vec::with_capacity(KIND_COUNT);
    let mut kind_to_index = [None::<u16>; KIND_COUNT];
    let mut blocks = Box::new([0u16; SECTION_VOLUME]);
    let mut non_air_count: u16 = 0;

    for local_y in 0..16usize {
        let world_y = min_y + local_y as i32;
        for (local_z, row) in surfaces.as_chunks::<16>().0.iter().enumerate() {
            for (local_x, &surface) in row.iter().enumerate() {
                let kind = block_kind(world_y, surface);
                let palette_index = match kind_to_index[usize::from(kind)] {
                    Some(existing) => existing,
                    None => {
                        let created = u16::try_from(palette.len()).unwrap_or(u16::MAX);
                        palette.push(PaletteEntry::plain(KIND_NAMES[usize::from(kind)]));
                        kind_to_index[usize::from(kind)] = Some(created);
                        created
                    }
                };
                let position = (local_y * 16 + local_z) * 16 + local_x;
                blocks[position] = palette_index;
                if kind != KIND_AIR {
                    non_air_count += 1;
                }
            }
        }
    }

    ChunkSection {
        section_y,
        palette,
        blocks,
        non_air_count,
    }
}

/// One octave of fixed-point value noise at `(world_x, world_z)`,
/// returning `0..=255`.
fn value_noise(seed: u64, salt: u64, cell: i32, world_x: i32, world_z: i32) -> i32 {
    let gx = world_x.div_euclid(cell);
    let gz = world_z.div_euclid(cell);
    let fx = u64::try_from(world_x.rem_euclid(cell)).unwrap_or_default() * 65536
        / u64::try_from(cell).unwrap_or(1);
    let fz = u64::try_from(world_z.rem_euclid(cell)).unwrap_or_default() * 65536
        / u64::try_from(cell).unwrap_or(1);
    let sx = i64::try_from(smoothstep(fx)).unwrap_or(i64::MAX);
    let sz = i64::try_from(smoothstep(fz)).unwrap_or(i64::MAX);

    let v00 = i64::from(lattice_value(seed, salt, gx, gz));
    let v10 = i64::from(lattice_value(seed, salt, gx + 1, gz));
    let v01 = i64::from(lattice_value(seed, salt, gx, gz + 1));
    let v11 = i64::from(lattice_value(seed, salt, gx + 1, gz + 1));

    let top = v00 + (v10 - v00) * sx / 65536;
    let bottom = v01 + (v11 - v01) * sx / 65536;
    i32::try_from(top + (bottom - top) * sz / 65536).unwrap_or_default()
}

/// Hermite smoothstep `3t^2 - 2t^3` in Q16 fixed point (`t` in
/// `0..=65536` maps to `0..=65536`).
fn smoothstep(t: u64) -> u64 {
    let clamped = t.min(65536);
    (clamped * clamped).saturating_mul(196_608u64.saturating_sub(2 * clamped)) >> 32
}

/// Integer lattice hash: mixes seed, octave salt and lattice
/// coordinates through a SplitMix64-style finalizer, returning the top
/// byte (`0..=255`). Pure wrapping integer arithmetic.
fn lattice_value(seed: u64, salt: u64, gx: i32, gz: i32) -> i32 {
    let mut hash = seed.wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    hash ^= u64::from(gx as u32).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    hash ^= u64::from(gz as u32).wrapping_mul(0x1656_667B_19E3_7799);
    hash = (hash ^ (hash >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash = (hash ^ (hash >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    hash ^= hash >> 31;
    i32::from((hash >> 56) as u8)
}
