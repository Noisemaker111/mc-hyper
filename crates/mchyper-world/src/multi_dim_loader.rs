//! Multi-dimension on-demand world, portal coordinate, and atomic CoW save manager.
//!
//! Unifies dimension discovery ([`discover_dimensions`]), spawn resolution
//! ([`LevelDat`]), lazy `.mca` chunk & BlockEntity window loading, portal
//! coordinate transforms, per-dimension mutation tracking, and atomic
//! multi-dimension Copy-on-Write flushes ([`flush_world_atomic`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use flate2::read::{GzDecoder, ZlibDecoder};
use mchyper_core::{BlockPos, ChunkPos};

use crate::block_entities::{
    BlockEntityRecord, BlockEntityStore, extract_block_entities_from_chunk,
};
use crate::chunk::{ChunkColumn, ChunkDecodeError, PaletteEntry, is_air_name};
use crate::chunk_save::BlockMutation;
use crate::dimension::{DimensionId, discover_dimensions};
use crate::level_dat::{LevelDat, LevelDatError};
use crate::mca::{
    COMPRESSION_GZIP, COMPRESSION_NONE, COMPRESSION_ZLIB, McaError, SECTOR_BYTES,
};
use crate::nbt::{NbtError, NbtRoot, decode_nbt};
use crate::save_coordinator::{
    DimensionSaveBatch, PlayerSaveEntry, SaveCoordinatorError, WorldSaveReport, WorldSaveRequest,
    flush_world_atomic,
};
use crate::sim::{PosKey, pos_key};
use crate::{LocalPos, SectionIdx};

/// Default Overworld spawn coordinates when `level.dat` is absent.
const DEFAULT_SPAWN_POS: BlockPos = BlockPos::new(0, 80, 0);

/// Obsidian arrival platform coordinates in `minecraft:the_end`.
const END_SPAWN_PLATFORM: BlockPos = BlockPos::new(100, 49, 0);

/// Errors produced by [`MultiDimWorld`] discovery, lazy loading, portal travel, and saving.
#[derive(Debug)]
pub enum MultiDimError {
    /// Filesystem or decoding I/O failure.
    Io(io::Error),
    /// Referenced dimension was not discovered in the opened world directory.
    UnknownDimension(DimensionId),
    /// Atomic multi-dimension save failed.
    Save(SaveCoordinatorError),
    /// Supplied world or dimension path was invalid.
    InvalidPath(String),
}

impl fmt::Display for MultiDimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "multi-dim world I/O error: {err}"),
            Self::UnknownDimension(dim) => write!(f, "unknown dimension: {dim}"),
            Self::Save(err) => write!(f, "multi-dim world save failed: {err}"),
            Self::InvalidPath(msg) => write!(f, "invalid multi-dim world path: {msg}"),
        }
    }
}

impl std::error::Error for MultiDimError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Save(err) => Some(err),
            Self::UnknownDimension(_) | Self::InvalidPath(_) => None,
        }
    }
}

impl From<io::Error> for MultiDimError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<SaveCoordinatorError> for MultiDimError {
    fn from(err: SaveCoordinatorError) -> Self {
        Self::Save(err)
    }
}

impl From<McaError> for MultiDimError {
    fn from(err: McaError) -> Self {
        Self::Io(io::Error::new(io::ErrorKind::InvalidData, err.to_string()))
    }
}

impl From<NbtError> for MultiDimError {
    fn from(err: NbtError) -> Self {
        Self::Io(io::Error::new(io::ErrorKind::InvalidData, err.to_string()))
    }
}

impl From<ChunkDecodeError> for MultiDimError {
    fn from(err: ChunkDecodeError) -> Self {
        Self::Io(io::Error::new(io::ErrorKind::InvalidData, err.to_string()))
    }
}

impl From<LevelDatError> for MultiDimError {
    fn from(err: LevelDatError) -> Self {
        match err {
            LevelDatError::Io(msg) => Self::Io(io::Error::other(msg)),
            other => Self::Io(io::Error::new(io::ErrorKind::InvalidData, other.to_string())),
        }
    }
}

/// Per-dimension lazy chunk/BlockEntity cache and pending mutation queues.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedDimensionState {
    /// Canonical dimension identifier.
    pub dimension: DimensionId,
    /// Directory containing this dimension's `.mca` region files.
    pub region_dir: PathBuf,
    /// Lazily loaded chunk columns indexed by [`ChunkPos`].
    pub chunks: BTreeMap<ChunkPos, ChunkColumn>,
    /// Hydrated block entities across loaded chunks in this dimension.
    pub block_entities: BlockEntityStore,
    /// Pending block-state mutations waiting to flush atomically.
    pub pending_block_mutations: Vec<BlockMutation>,
    /// Positions of modified block entities waiting to flush atomically.
    pub dirty_block_entities: BTreeSet<PosKey>,
}

/// Summary returned by [`MultiDimWorld::travel_portal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalTravelResult {
    /// Departure dimension.
    pub from_dim: DimensionId,
    /// Arrival dimension.
    pub to_dim: DimensionId,
    /// Computed arrival block coordinates in `to_dim`.
    pub dest_pos: BlockPos,
    /// Chunk column containing `dest_pos`.
    pub dest_chunk: ChunkPos,
    /// Newly loaded chunks hydrated during arrival window load.
    pub chunks_loaded: usize,
    /// Newly loaded block entities hydrated during arrival window load.
    pub block_entities_loaded: usize,
}

/// Multi-dimension lazy world manager with portal coordinate routing and atomic CoW saves.
#[derive(Debug, Clone, PartialEq)]
pub struct MultiDimWorld {
    world_dir: PathBuf,
    spawn_pos: BlockPos,
    dimensions: BTreeMap<DimensionId, LoadedDimensionState>,
}

impl MultiDimWorld {
    /// Opens an existing multi-dimension world directory read-only, discovering all
    /// dimensions and reading `level.dat` (when present) for Overworld spawn.
    pub fn open(world_dir: impl AsRef<Path>) -> Result<Self, MultiDimError> {
        let world_dir = world_dir.as_ref();
        if world_dir.as_os_str().is_empty() {
            return Err(MultiDimError::InvalidPath(
                "world directory path cannot be empty".to_string(),
            ));
        }
        if world_dir.exists() && !world_dir.is_dir() {
            return Err(MultiDimError::InvalidPath(format!(
                "world path is not a directory: {}",
                world_dir.display()
            )));
        }

        let descriptors = discover_dimensions(world_dir)?;
        let level_dat_path = world_dir.join("level.dat");
        let spawn_pos = if level_dat_path.is_file() {
            let level = LevelDat::read_from_file(&level_dat_path)?;
            BlockPos::new(level.spawn_x, level.spawn_y, level.spawn_z)
        } else {
            DEFAULT_SPAWN_POS
        };

        let mut dimensions = BTreeMap::new();
        for desc in descriptors {
            dimensions.insert(
                desc.id.clone(),
                LoadedDimensionState {
                    dimension: desc.id,
                    region_dir: desc.region_dir,
                    chunks: BTreeMap::new(),
                    block_entities: BlockEntityStore::new(),
                    pending_block_mutations: Vec::new(),
                    dirty_block_entities: BTreeSet::new(),
                },
            );
        }

        Ok(Self {
            world_dir: world_dir.to_path_buf(),
            spawn_pos,
            dimensions,
        })
    }

    /// Root world directory path.
    pub fn world_dir(&self) -> &Path {
        &self.world_dir
    }

    /// Discovered dimension identifiers in deterministic sorted order.
    pub fn dimension_ids(&self) -> Vec<DimensionId> {
        self.dimensions.keys().cloned().collect()
    }

    /// Overworld spawn coordinates from `level.dat`, or `(0, 80, 0)` when absent.
    pub fn spawn_pos(&self) -> BlockPos {
        self.spawn_pos
    }

    /// Read-only view of one discovered dimension's lazy state.
    pub fn dimension(&self, dim: &DimensionId) -> Option<&LoadedDimensionState> {
        self.dimensions.get(dim)
    }

    /// Mutable view of one discovered dimension's lazy state.
    pub fn dimension_mut(&mut self, dim: &DimensionId) -> Option<&mut LoadedDimensionState> {
        self.dimensions.get_mut(dim)
    }

    /// Lazily loads all existing `.mca` chunks in `[center.x - radius ..= center.x + radius] x
    /// [center.z - radius ..= center.z + radius]` for `dim`, skipping already-loaded chunks,
    /// and hydrates both `ChunkColumn` and `BlockEntityStore` entries.
    ///
    /// Returns `(newly_loaded_chunks, newly_loaded_block_entities)`.
    pub fn ensure_chunk_window(
        &mut self,
        dim: &DimensionId,
        center: ChunkPos,
        radius: i32,
    ) -> Result<(usize, usize), MultiDimError> {
        let state = self
            .dimensions
            .get_mut(dim)
            .ok_or_else(|| MultiDimError::UnknownDimension(dim.clone()))?;

        let radius = radius.max(0);
        let min_x = center.x.saturating_sub(radius);
        let max_x = center.x.saturating_add(radius);
        let min_z = center.z.saturating_sub(radius);
        let max_z = center.z.saturating_add(radius);

        let min_rx = min_x.div_euclid(32);
        let max_rx = max_x.div_euclid(32);
        let min_rz = min_z.div_euclid(32);
        let max_rz = max_z.div_euclid(32);

        let mut newly_loaded_chunks = 0usize;
        let mut newly_loaded_block_entities = 0usize;

        for rz in min_rz..=max_rz {
            for rx in min_rx..=max_rx {
                let reg_min_x = min_x.max(rx.saturating_mul(32));
                let reg_max_x = max_x.min(rx.saturating_mul(32).saturating_add(31));
                let reg_min_z = min_z.max(rz.saturating_mul(32));
                let reg_max_z = max_z.min(rz.saturating_mul(32).saturating_add(31));

                if !region_window_has_unloaded(
                    &state.chunks,
                    reg_min_x,
                    reg_max_x,
                    reg_min_z,
                    reg_max_z,
                ) {
                    continue;
                }

                let mca_path = state.region_dir.join(format!("r.{rx}.{rz}.mca"));
                if !mca_path.is_file() {
                    continue;
                }
                let bytes = std::fs::read(&mca_path)?;
                if bytes.is_empty() {
                    continue;
                }
                if bytes.len() < 2 * SECTOR_BYTES {
                    return Err(McaError::Truncated.into());
                }

                for cz in reg_min_z..=reg_max_z {
                    for cx in reg_min_x..=reg_max_x {
                        let target_pos = ChunkPos::new(cx, cz);
                        if state.chunks.contains_key(&target_pos) {
                            continue;
                        }
                        let local_x = cx.rem_euclid(32) as usize;
                        let local_z = cz.rem_euclid(32) as usize;
                        let slot_index = local_x + 32 * local_z;

                        let Some(root) = decode_slot_nbt(&bytes, slot_index)? else {
                            continue;
                        };
                        let (column, _era) = ChunkColumn::from_nbt_with_era(&root)?;
                        if !(min_x..=max_x).contains(&column.pos.x)
                            || !(min_z..=max_z).contains(&column.pos.z)
                            || state.chunks.contains_key(&column.pos)
                        {
                            continue;
                        }

                        state.chunks.insert(column.pos, column);
                        newly_loaded_chunks += 1;
                        state.block_entities.chunks_scanned += 1;

                        for record in extract_block_entities_from_chunk(&root) {
                            let key = pos_key(record.pos);
                            if !state.dirty_block_entities.contains(&key)
                                && !state.block_entities.records.contains_key(&key)
                            {
                                state.block_entities.insert(record);
                                newly_loaded_block_entities += 1;
                            }
                        }
                    }
                }
            }
        }

        Ok((newly_loaded_chunks, newly_loaded_block_entities))
    }

    /// Computes canonical portal destination coordinates between dimensions:
    /// - Overworld -> Nether: `(x.div_euclid(8), y.clamp(8, 120), z.div_euclid(8))`
    /// - Nether -> Overworld: `(x.saturating_mul(8), y.clamp(-60, 316), z.saturating_mul(8))`
    /// - Any -> End (`minecraft:the_end`): obsidian platform `(100, 49, 0)`
    /// - Other/custom dimensions: preserves `(x, y, z)` 1:1.
    pub fn portal_coord_transform(
        from: &DimensionId,
        to: &DimensionId,
        pos: BlockPos,
    ) -> BlockPos {
        let overworld = DimensionId::overworld();
        let nether = DimensionId::the_nether();
        let end = DimensionId::the_end();

        if to == &end {
            END_SPAWN_PLATFORM
        } else if from == &overworld && to == &nether {
            BlockPos::new(pos.x.div_euclid(8), pos.y.clamp(8, 120), pos.z.div_euclid(8))
        } else if from == &nether && to == &overworld {
            BlockPos::new(
                pos.x.saturating_mul(8),
                pos.y.clamp(-60, 316),
                pos.z.saturating_mul(8),
            )
        } else {
            pos
        }
    }

    /// Fails closed if `to` was not discovered, computes destination coordinates, lazily
    /// hydrates the destination chunk window around `dest_pos.chunk()`, and returns the
    /// [`PortalTravelResult`].
    pub fn travel_portal(
        &mut self,
        from: &DimensionId,
        to: &DimensionId,
        pos: BlockPos,
        window_radius: i32,
    ) -> Result<PortalTravelResult, MultiDimError> {
        if !self.dimensions.contains_key(to) {
            return Err(MultiDimError::UnknownDimension(to.clone()));
        }
        let dest_pos = Self::portal_coord_transform(from, to, pos);
        let dest_chunk = dest_pos.chunk();
        let (chunks_loaded, block_entities_loaded) =
            self.ensure_chunk_window(to, dest_chunk, window_radius)?;
        Ok(PortalTravelResult {
            from_dim: from.clone(),
            to_dim: to.clone(),
            dest_pos,
            dest_chunk,
            chunks_loaded,
            block_entities_loaded,
        })
    }

    /// Records a block-state mutation for `dim`, updating any already-loaded in-memory
    /// chunk column and queueing it for the next atomic flush.
    pub fn record_block_mutation(
        &mut self,
        dim: &DimensionId,
        mutation: BlockMutation,
    ) -> Result<(), MultiDimError> {
        let state = self
            .dimensions
            .get_mut(dim)
            .ok_or_else(|| MultiDimError::UnknownDimension(dim.clone()))?;

        if let Some(column) = state.chunks.get_mut(&mutation.pos.chunk()) {
            apply_mutation_to_loaded_chunk(column, &mutation);
        }
        state.pending_block_mutations.push(mutation);
        Ok(())
    }

    /// Records an updated block entity for `dim`, inserting it into the dimension's
    /// [`BlockEntityStore`] and marking its position dirty for atomic flush.
    pub fn record_block_entity_update(
        &mut self,
        dim: &DimensionId,
        record: BlockEntityRecord,
    ) -> Result<(), MultiDimError> {
        let state = self
            .dimensions
            .get_mut(dim)
            .ok_or_else(|| MultiDimError::UnknownDimension(dim.clone()))?;

        let key = pos_key(record.pos);
        state.block_entities.insert(record);
        state.dirty_block_entities.insert(key);
        Ok(())
    }

    /// Atomically flushes all pending block mutations, dirty block entities, and player
    /// saves across every dimension via [`flush_world_atomic`]. Clears flushed queues on
    /// `Ok` and preserves all queues intact on `Err`.
    pub fn flush_all_atomic(
        &mut self,
        players: Vec<PlayerSaveEntry>,
    ) -> Result<WorldSaveReport, MultiDimError> {
        let mut batches = Vec::new();
        for (dim, state) in &self.dimensions {
            if state.pending_block_mutations.is_empty() && state.dirty_block_entities.is_empty() {
                continue;
            }
            let block_entity_updates = state
                .dirty_block_entities
                .iter()
                .filter_map(|key| state.block_entities.records.get(key).cloned())
                .collect();
            batches.push(DimensionSaveBatch {
                dimension: dim.clone(),
                block_mutations: state.pending_block_mutations.clone(),
                block_entity_updates,
            });
        }

        let req = WorldSaveRequest {
            world_dir: self.world_dir.clone(),
            dimensions: batches,
            players,
        };
        let report = flush_world_atomic(&req)?;

        for state in self.dimensions.values_mut() {
            state.pending_block_mutations.clear();
            state.dirty_block_entities.clear();
        }
        Ok(report)
    }
}

fn region_window_has_unloaded(
    chunks: &BTreeMap<ChunkPos, ChunkColumn>,
    min_x: i32,
    max_x: i32,
    min_z: i32,
    max_z: i32,
) -> bool {
    for cz in min_z..=max_z {
        for cx in min_x..=max_x {
            if !chunks.contains_key(&ChunkPos::new(cx, cz)) {
                return true;
            }
        }
    }
    false
}

fn decode_slot_nbt(bytes: &[u8], index: usize) -> Result<Option<NbtRoot>, MultiDimError> {
    let loc = index * 4;
    let offset = (u32::from(bytes[loc]) << 16)
        | (u32::from(bytes[loc + 1]) << 8)
        | u32::from(bytes[loc + 2]);
    let sector_count = bytes[loc + 3];
    if offset == 0 && sector_count == 0 {
        return Ok(None);
    }
    if offset < 2 || sector_count == 0 {
        return Err(McaError::InvalidLocation {
            index,
            offset_sectors: offset,
            sector_count,
        }
        .into());
    }

    let start = offset as usize * SECTOR_BYTES;
    let capacity = usize::from(sector_count) * SECTOR_BYTES;
    let end = start
        .checked_add(capacity)
        .filter(|end| *end <= bytes.len())
        .ok_or(McaError::InvalidLocation {
            index,
            offset_sectors: offset,
            sector_count,
        })?;
    let slice = &bytes[start..end];
    if slice.len() < 5 {
        return Err(McaError::Truncated.into());
    }

    let length = u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize;
    if length == 0 || length + 4 > capacity {
        return Err(McaError::InvalidChunkLength {
            index,
            length: length as u32,
            capacity,
        }
        .into());
    }

    let compression = slice[4];
    let payload = &slice[5..4 + length];
    let mut raw = Vec::new();
    match compression {
        COMPRESSION_GZIP => {
            GzDecoder::new(payload)
                .read_to_end(&mut raw)
                .map_err(|err| McaError::Compression(err.to_string()))?;
        }
        COMPRESSION_ZLIB => {
            ZlibDecoder::new(payload)
                .read_to_end(&mut raw)
                .map_err(|err| McaError::Compression(err.to_string()))?;
        }
        COMPRESSION_NONE => {
            raw.extend_from_slice(payload);
        }
        other => return Err(McaError::UnsupportedCompression(other).into()),
    }

    Ok(Some(decode_nbt(&raw)?))
}

/// Apply a mutation to its loaded column without queueing a second save.
pub fn apply_mutation_to_loaded_chunk(column: &mut ChunkColumn, mutation: &BlockMutation) {
    let Ok(section_y) = i8::try_from(SectionIdx::from_block_pos(&mutation.pos).get()) else {
        return;
    };
    let Some(section) = column
        .sections
        .iter_mut()
        .find(|sec| sec.section_y == section_y)
    else {
        return;
    };

    let local = LocalPos::from_block_pos(&mutation.pos);
    let idx = local.pack();
    let mut sorted_props = mutation.properties.clone();
    sorted_props.sort();

    let old_palette_idx = usize::from(section.blocks[idx]);
    let old_is_air = section
        .palette
        .get(old_palette_idx)
        .is_none_or(PaletteEntry::is_air);

    let new_palette_idx = match section
        .palette
        .iter()
        .position(|entry| entry.name == mutation.new_block_name && entry.properties == sorted_props)
    {
        Some(existing) => existing,
        None => {
            if section.palette.len() >= usize::from(u16::MAX) {
                return;
            }
            section.palette.push(PaletteEntry {
                name: mutation.new_block_name.clone(),
                properties: sorted_props,
            });
            section.palette.len() - 1
        }
    };

    section.blocks[idx] = u16::try_from(new_palette_idx).unwrap_or(u16::MAX);
    let new_is_air = is_air_name(&mutation.new_block_name);
    let count = i32::from(section.non_air_count) + i32::from(u8::from(old_is_air))
        - i32::from(u8::from(new_is_air));
    section.non_air_count = u16::try_from(count.clamp(0, 4096)).unwrap_or_default();
}
