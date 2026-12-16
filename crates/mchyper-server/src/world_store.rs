//! Real `.mca` Anvil world store with a deterministic block-mutation
//! overlay.
//!
//! [`WorldStore::open`] scans a world directory (and its `region/`
//! subdirectory when present) for `r.<rx>.<rz>.mca` files, hydrating each
//! one through `mchyper_world::mca::RegionFile::from_bytes`. Block
//! mutations live in a sorted overlay persisted as `mchyper-blocks.bin`
//! (`[count: u32 LE, (x: i32 LE, y: i32 LE, z: i32 LE, state: i32 LE)*]`)
//! so mutations persist across save/reload even at coordinates outside
//! any pre-generated `.mca` chunk, while [`WorldStore::save`] also
//! flushes every loaded region back through `RegionFile::to_bytes`.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use mchyper_core::{BlockPos, ChunkPos};
use mchyper_world::chunk::ChunkColumn;
use mchyper_world::mca::{COMPRESSION_ZLIB, McaError, RegionChunk, RegionFile};
use mchyper_world::terrain::{TerrainGenerator, chunk_to_nbt};

use crate::layouts_1_21_1;

/// File name of the block-mutation overlay inside the world directory.
pub const OVERLAY_FILE: &str = "mchyper-blocks.bin";

/// Why opening, reading, or saving a world failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldStoreError {
    /// Filesystem I/O failed.
    Io(String),
    /// A `.mca` region failed to parse or serialise.
    Mca(McaError),
    /// The mutation overlay was truncated or malformed.
    InvalidOverlay(String),
}

impl fmt::Display for WorldStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(f, "world store I/O error: {message}"),
            Self::Mca(err) => write!(f, "world store region error: {err}"),
            Self::InvalidOverlay(message) => write!(f, "invalid block overlay: {message}"),
        }
    }
}

impl std::error::Error for WorldStoreError {}

impl From<io::Error> for WorldStoreError {
    fn from(err: io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<McaError> for WorldStoreError {
    fn from(err: McaError) -> Self {
        Self::Mca(err)
    }
}

/// Counts of what a [`WorldStore`] has loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorldStats {
    /// Loaded `.mca` region files.
    pub regions: usize,
    /// Populated chunk slots across all loaded regions.
    pub chunks: usize,
    /// Block-mutation overlay entries.
    pub overrides: usize,
}

/// Receipt returned by [`WorldStore::save`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveReceipt {
    /// Region files flushed.
    pub regions: usize,
    /// Populated chunks across the flushed regions.
    pub chunks: usize,
    /// Overlay entries written.
    pub overrides: usize,
    /// Total bytes written (regions + overlay).
    pub bytes: u64,
}

/// Real metadata for one populated `.mca` chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkSummary {
    /// World chunk position.
    pub pos: ChunkPos,
    /// Chunk `DataVersion`, when present in its NBT.
    pub data_version: Option<i32>,
    /// Number of sections in the chunk NBT.
    pub section_count: usize,
}

#[derive(Debug, Clone)]
struct RegionEntry {
    rx: i32,
    rz: i32,
    path: PathBuf,
    region: RegionFile,
}

/// A hydrated `.mca` world plus its block-mutation overlay.
#[derive(Debug, Clone)]
pub struct WorldStore {
    dir: PathBuf,
    regions: Vec<RegionEntry>,
    overrides: HashMap<BlockPos, i32>,
}

/// Parses `r.<rx>.<rz>.mca` into `(rx, rz)`, or `None` for other names.
fn parse_region_name(name: &str) -> Option<(i32, i32)> {
    let stem = name.strip_suffix(".mca")?;
    let body = stem.strip_prefix("r.")?;
    let mut parts = body.split('.');
    let rx = parts.next()?.parse::<i32>().ok()?;
    let rz = parts.next()?.parse::<i32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((rx, rz))
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map_or_else(
        || "mchyper.tmp".to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    name.push_str(".tmp");
    path.with_file_name(name)
}

/// Writes `bytes` to `path` via a sibling temp file then rename, so a
/// crash mid-save never truncates the previous good file.
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), WorldStoreError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = temp_path(path);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Minimal empty root-compound NBT used as ChunkData heightmaps:
/// the exact 2-byte anonymous empty root compound (`0x0A 0x00`).
fn minimal_root_compound_nbt() -> Vec<u8> {
    vec![0x0A, 0x00]
}

/// Real 1.21.1 default block-state id for `block_name` via binary search
/// over name-sorted `DEFAULT_BLOCK_STATES` (0 = air when unknown).
fn lookup_default_state_id(block_name: &str) -> i32 {
    match layouts_1_21_1::DEFAULT_BLOCK_STATES
        .binary_search_by(|(name, _)| (*name).cmp(block_name))
    {
        Ok(index) => i32::try_from(layouts_1_21_1::DEFAULT_BLOCK_STATES[index].1).unwrap_or(0),
        Err(_) => 0,
    }
}

/// Block name for an overlay `state_id`: registry block id first, then
/// the default-state table (whose ids are the overlay's state ids).
fn overlay_block_name(state_id: i32) -> Option<&'static str> {
    layouts_1_21_1::block_name_by_id(state_id).or_else(|| {
        layouts_1_21_1::DEFAULT_BLOCK_STATES
            .iter()
            .find(|&&(_, id)| i32::try_from(id).unwrap_or(-1) == state_id)
            .map(|&(name, _)| name)
    })
}

fn encode_overlay(overrides: &HashMap<BlockPos, i32>) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + overrides.len() * 16);
    let count = u32::try_from(overrides.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&count.to_le_bytes());
    let mut entries: Vec<(&BlockPos, &i32)> = overrides.iter().collect();
    entries.sort_by_key(|(pos, _)| (pos.x, pos.y, pos.z));
    for (pos, state) in entries {
        out.extend_from_slice(&pos.x.to_le_bytes());
        out.extend_from_slice(&pos.y.to_le_bytes());
        out.extend_from_slice(&pos.z.to_le_bytes());
        out.extend_from_slice(&(*state).to_le_bytes());
    }
    out
}

fn decode_overlay(bytes: &[u8]) -> Result<HashMap<BlockPos, i32>, WorldStoreError> {
    if bytes.len() < 4 {
        return Err(WorldStoreError::InvalidOverlay(
            "overlay shorter than its count header".to_string(),
        ));
    }
    let count = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let expected = count
        .checked_mul(16)
        .and_then(|n| n.checked_add(4))
        .ok_or_else(|| WorldStoreError::InvalidOverlay("overlay size overflow".to_string()))?;
    if bytes.len() != expected {
        return Err(WorldStoreError::InvalidOverlay(format!(
            "overlay has {} bytes for count {count} (expected {expected})",
            bytes.len()
        )));
    }
    let mut overrides = HashMap::new();
    for entry in bytes[4..].as_chunks::<16>().0 {
        let read = |offset: usize| {
            i32::from_le_bytes([
                entry[offset],
                entry[offset + 1],
                entry[offset + 2],
                entry[offset + 3],
            ])
        };
        let pos = BlockPos::new(read(0), read(4), read(8));
        overrides.insert(pos, read(12));
    }
    Ok(overrides)
}

impl WorldStore {
    /// Opens the world at `dir`, creating the directory when missing.
    ///
    /// Scans `dir` and `dir/region` (when present) for `r.<rx>.<rz>.mca`
    /// files, hydrating each via `RegionFile::from_bytes`, then loads the
    /// mutation overlay (`mchyper-blocks.bin` in `dir`, falling back to
    /// `dir/region`) when present.
    pub fn open(dir: &Path) -> Result<Self, WorldStoreError> {
        std::fs::create_dir_all(dir)?;

        // Prefer `dir/region` over `dir` itself for the same coordinates:
        // it is the canonical layout of a real world folder.
        let mut by_coord: BTreeMap<(i32, i32), PathBuf> = BTreeMap::new();
        for candidate in [dir.to_path_buf(), dir.join("region")] {
            if !candidate.is_dir() {
                continue;
            }
            for entry in std::fs::read_dir(&candidate)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some(coord) = parse_region_name(&name) {
                    by_coord.insert(coord, entry.path());
                }
            }
        }

        // Hydrate regions in parallel batches: each file still goes
        // through `RegionFile::from_bytes`, but independent region files
        // decode concurrently so a multi-region world loads in roughly
        // one region's time instead of the sum of all of them.
        let pending: Vec<((i32, i32), PathBuf)> = by_coord.into_iter().collect();
        let batch_size = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 8));
        let mut regions = Vec::with_capacity(pending.len());
        for batch in pending.chunks(batch_size) {
            let loaded: Vec<RegionEntry> =
                std::thread::scope(|scope| -> Result<Vec<RegionEntry>, WorldStoreError> {
                    let handles: Vec<_> = batch
                        .iter()
                        .map(|entry| {
                            let (rx, rz) = entry.0;
                            let path = &entry.1;
                            scope.spawn(move || {
                                let bytes = std::fs::read(path)?;
                                let region = RegionFile::from_bytes(&bytes)?;
                                Ok(RegionEntry {
                                    rx,
                                    rz,
                                    path: path.clone(),
                                    region,
                                })
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|handle| {
                            handle.join().map_err(|_| {
                                WorldStoreError::Io("region load thread panicked".to_string())
                            })?
                        })
                        .collect::<Result<Vec<_>, WorldStoreError>>()
                })?;
            regions.extend(loaded);
        }
        regions.sort_by_key(|entry| (entry.rx, entry.rz));

        let mut overrides = HashMap::new();
        for candidate in [
            dir.join(OVERLAY_FILE),
            dir.join("region").join(OVERLAY_FILE),
        ] {
            if candidate.is_file() {
                let bytes = std::fs::read(&candidate)?;
                overrides = decode_overlay(&bytes)?;
                break;
            }
        }

        Ok(Self {
            dir: dir.to_path_buf(),
            regions,
            overrides,
        })
    }

    /// Generates every Overworld chunk in `[-radius..=radius]²` around
    /// `(0, 0)` with pure-Rust parallel terrain generation for `seed`,
    /// writes them as Zlib-compressed Anvil regions under
    /// `dir/region/` (atomically, one `r.<rx>.<rz>.mca` per region), and
    /// returns the live hydrated store reopened from disk, ready for
    /// `HyperServer` streaming and save/reload.
    pub fn generate_and_save(dir: &Path, seed: u64, radius: i32) -> Result<Self, WorldStoreError> {
        if radius < 0 {
            return Err(WorldStoreError::Io(format!(
                "generation radius must be non-negative, got {radius}"
            )));
        }
        let mut positions = Vec::new();
        for cz in -radius..=radius {
            for cx in -radius..=radius {
                positions.push(ChunkPos::new(cx, cz));
            }
        }
        let generated = TerrainGenerator::new(seed).generate_region_parallel(&positions);

        let timestamp = u32::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |elapsed| elapsed.as_secs().max(1)),
        )
        .unwrap_or(u32::MAX);
        let mut by_region: BTreeMap<(i32, i32), RegionFile> = BTreeMap::new();
        for column in &generated {
            let rx = column.pos.x.div_euclid(32);
            let rz = column.pos.z.div_euclid(32);
            let local_x = column.pos.x.rem_euclid(32);
            let local_z = column.pos.z.rem_euclid(32);
            let index = usize::try_from(local_z * 32 + local_x)
                .map_err(|_| WorldStoreError::Io("chunk slot index overflow".to_string()))?;
            let region = by_region.entry((rx, rz)).or_default();
            region.chunks[index] = Some(RegionChunk {
                index,
                timestamp,
                compression: COMPRESSION_ZLIB,
                root: chunk_to_nbt(column),
            });
            region.timestamps[index] = timestamp;
        }

        let region_dir = dir.join("region");
        std::fs::create_dir_all(&region_dir)?;
        for ((rx, rz), region) in &by_region {
            let path = region_dir.join(format!("r.{rx}.{rz}.mca"));
            atomic_write(&path, &region.to_bytes()?)?;
        }

        Self::open(dir)
    }

    /// Generates and persists the spawn neighborhood when this store
    /// currently holds zero loaded chunks (a fresh empty directory), so
    /// a brand-new world is immediately streamable. Returns the number
    /// of chunks generated, or `0` when chunks were already present.
    pub fn ensure_spawn_chunks(
        &mut self,
        seed: u64,
        radius: i32,
    ) -> Result<usize, WorldStoreError> {
        if radius < 0 {
            return Err(WorldStoreError::Io(format!(
                "generation radius must be non-negative, got {radius}"
            )));
        }
        if self.stats().chunks > 0 {
            return Ok(0);
        }
        let width = usize::try_from(radius)
            .map_err(|_| WorldStoreError::Io("generation radius overflow".to_string()))?
            .checked_mul(2)
            .and_then(|width| width.checked_add(1))
            .ok_or_else(|| WorldStoreError::Io("generation radius overflow".to_string()))?;
        // Overflow guard only: the generated count is read back from disk.
        let _expected = width
            .checked_mul(width)
            .ok_or_else(|| WorldStoreError::Io("generation radius overflow".to_string()))?;
        let generated = Self::generate_and_save(&self.dir.clone(), seed, radius)?;
        let chunks = generated.stats().chunks;
        self.regions = generated.regions;
        Ok(chunks)
    }

    /// The directory this store was opened from.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Region coordinates loaded, in sorted order.
    pub fn region_coords(&self) -> Vec<(i32, i32)> {
        self.regions
            .iter()
            .map(|entry| (entry.rx, entry.rz))
            .collect()
    }

    /// The overlay state at `pos`, if this store mutated that block.
    pub fn get_block(&self, pos: BlockPos) -> Option<i32> {
        self.overrides.get(&pos).copied()
    }

    /// Records a block mutation at `pos`.
    pub fn set_block(&mut self, pos: BlockPos, state_id: i32) {
        self.overrides.insert(pos, state_id);
    }

    /// Every populated chunk position across loaded regions, sorted.
    pub fn loaded_chunk_positions(&self) -> Vec<ChunkPos> {
        let mut positions = Vec::new();
        for entry in &self.regions {
            for (index, chunk) in entry.region.chunks.iter().enumerate() {
                if chunk.is_some() {
                    let local_x = i32::try_from(index % 32).expect("slot local x < 32");
                    let local_z = i32::try_from(index / 32).expect("slot local z < 32");
                    positions.push(ChunkPos::new(
                        entry.rx.wrapping_mul(32).wrapping_add(local_x),
                        entry.rz.wrapping_mul(32).wrapping_add(local_z),
                    ));
                }
            }
        }
        positions.sort();
        positions
    }

    /// Real metadata for the chunk at `pos`, extracted from its hydrated
    /// `RegionFile` NBT, or `None` when that chunk is not loaded.
    pub fn chunk_summary(&self, pos: ChunkPos) -> Option<ChunkSummary> {
        let rx = pos.x.div_euclid(32);
        let rz = pos.z.div_euclid(32);
        let entry = self.regions.iter().find(|e| e.rx == rx && e.rz == rz)?;
        let local_x = pos.x.rem_euclid(32);
        let local_z = pos.z.rem_euclid(32);
        let index = usize::try_from(local_z.wrapping_mul(32).wrapping_add(local_x)).ok()?;
        let chunk = entry.region.chunk(index)?;
        Some(ChunkSummary {
            pos,
            data_version: chunk.data_version(),
            section_count: chunk.section_count(),
        })
    }

    /// Decodes the real `ChunkColumn` at `pos` from its `.mca` NBT,
    /// with persisted block overrides applied, or `None` when the chunk
    /// is not loaded or its NBT does not decode.
    pub fn decode_chunk(&self, pos: ChunkPos) -> Option<ChunkColumn> {
        let rx = pos.x.div_euclid(32);
        let rz = pos.z.div_euclid(32);
        let entry = self.regions.iter().find(|e| e.rx == rx && e.rz == rz)?;
        let local_x = pos.x.rem_euclid(32);
        let local_z = pos.z.rem_euclid(32);
        let index = usize::try_from(local_z.wrapping_mul(32).wrapping_add(local_x)).ok()?;
        let chunk = entry.region.chunk(index)?;
        let mut column = ChunkColumn::from_nbt(&chunk.root).ok()?;
        for (&block_pos, &state_id) in &self.overrides {
            if block_pos.chunk() != pos {
                continue;
            }
            let Some(name) = overlay_block_name(state_id) else {
                continue;
            };
            let lx = u8::try_from(block_pos.x.rem_euclid(16)).ok();
            let lz = u8::try_from(block_pos.z.rem_euclid(16)).ok();
            if let (Some(lx), Some(lz)) = (lx, lz) {
                column.set_block_at(lx, block_pos.y, lz, name);
            }
        }
        Some(column)
    }

    /// Serializes the decoded chunk at `pos` as a 1.21.1
    /// `ChunkDataPacket` (empty light masks, no block entities), or
    /// `None` when the chunk cannot be decoded.
    pub fn encode_chunk_packet(
        &self,
        pos: ChunkPos,
    ) -> Option<mchyper_proto::packets::ChunkDataPacket> {
        let column = self.decode_chunk(pos)?;
        let section_data = column.encode_all_sections_wire_1_21_1(lookup_default_state_id);
        Some(mchyper_proto::packets::ChunkDataPacket {
            chunk_x: pos.x,
            chunk_z: pos.z,
            heightmaps_nbt: minimal_root_compound_nbt(),
            section_data,
            block_entity_count: 0,
            sky_light_mask: Vec::new(),
            block_light_mask: Vec::new(),
            empty_sky_light_mask: Vec::new(),
            empty_block_light_mask: Vec::new(),
            sky_light_arrays: Vec::new(),
            block_light_arrays: Vec::new(),
        })
    }

    /// Block-mutation overlay entries sorted by position.
    pub fn block_overrides_sorted(&self) -> Vec<(BlockPos, i32)> {
        let mut entries: Vec<(BlockPos, i32)> = self
            .overrides
            .iter()
            .map(|(&pos, &state)| (pos, state))
            .collect();
        entries.sort_by_key(|(pos, _)| (pos.x, pos.y, pos.z));
        entries
    }

    /// Loaded-region and overlay counts.
    pub fn stats(&self) -> WorldStats {
        WorldStats {
            regions: self.regions.len(),
            chunks: self
                .regions
                .iter()
                .map(|entry| entry.region.populated_chunks())
                .sum(),
            overrides: self.overrides.len(),
        }
    }

    /// Flushes every loaded region (via `RegionFile::to_bytes`) and the
    /// mutation overlay, each atomically via write-temp-then-rename.
    pub fn save(&self) -> Result<SaveReceipt, WorldStoreError> {
        std::fs::create_dir_all(&self.dir)?;
        let mut total_bytes: u64 = 0;
        for entry in &self.regions {
            let bytes = entry.region.to_bytes()?;
            total_bytes += bytes.len() as u64;
            atomic_write(&entry.path, &bytes)?;
        }
        let overlay = encode_overlay(&self.overrides);
        total_bytes += overlay.len() as u64;
        atomic_write(&self.dir.join(OVERLAY_FILE), &overlay)?;
        let stats = self.stats();
        Ok(SaveReceipt {
            regions: stats.regions,
            chunks: stats.chunks,
            overrides: stats.overrides,
            bytes: total_bytes,
        })
    }
}
