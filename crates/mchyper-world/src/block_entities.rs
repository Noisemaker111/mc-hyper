//! Universal BlockEntity NBT hydrator and surgical Copy-on-Write `.mca` persister.
//!
//! Hydrates `block_entities` (modern 1.18+) and `Level.TileEntities` (legacy
//! 1.7.10–1.17) structurally without mod-specific rules: items (`count: Int` +
//! `components` and legacy `Count: Byte` + `tag`), stored energy (`Energy` /
//! `energy`), and fluids (`FluidName`+`Amount` or `Fluid.{id|FluidName,amount|Amount}`),
//! while preserving the full `raw_compound` so surgical CoW flushes never drop
//! arbitrary custom tags.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

use flate2::Compression;
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use mchyper_core::{BlockPos, ChunkPos};

use crate::mca::{
    CHUNK_SLOTS, COMPRESSION_GZIP, COMPRESSION_NONE, COMPRESSION_ZLIB, McaError, SECTOR_BYTES,
    data_version_of,
};
use crate::nbt::{NbtCompound, NbtError, NbtList, NbtRoot, NbtTag, decode_nbt, encode_nbt};
use crate::sim::{PosKey, pos_key};

/// Maximum sectors allowed per chunk payload in the Anvil `.mca` format.
const MAX_CHUNK_SECTORS: usize = 255;

/// First `DataVersion` (1.20.5) where items switched from `Count: Byte` + `tag`
/// to `count: Int` + `components`.
const MODERN_ITEM_DATA_VERSION: i32 = 3837;

/// One item stack inside a block entity inventory (`Items`).
#[derive(Debug, Clone, PartialEq)]
pub struct BlockEntityItem {
    /// Container slot byte (`Slot`).
    pub slot: i8,
    /// Namespaced item registry id (`id`).
    pub id: String,
    /// Stack size (`count: Int` in 1.20.5+, `Count: Byte` pre-1.20.5).
    pub count: i32,
    /// Every remaining tag on the item compound (`components`, `tag`, `Damage`,
    /// etc.) preserved verbatim in original order.
    pub extra_tags: Vec<(String, NbtTag)>,
}

/// One hydrated block entity record backed by its full original NBT compound.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockEntityRecord {
    /// Block entity type id (`id`), e.g. `"minecraft:chest"` or `"ns:type"`.
    pub id: String,
    /// World block position (`x`, `y`, `z`).
    pub pos: BlockPos,
    /// Item stacks extracted structurally from `Items` if present.
    pub items: Vec<BlockEntityItem>,
    /// Stored energy extracted structurally from `Energy` or `energy` if present.
    pub energy: Option<i32>,
    /// Stored fluid `(fluid_id, amount)` extracted structurally from
    /// `FluidName`+`Amount` or `Fluid.{id|FluidName,amount|Amount}` if present.
    pub fluid: Option<(String, i32)>,
    /// Complete original NBT compound retaining every custom tag untouched.
    pub raw_compound: NbtCompound,
}

impl BlockEntityRecord {
    /// Projects a serialized block entity while keeping every custom tag.
    pub fn from_compound(compound: &NbtCompound) -> Option<Self> {
        parse_block_entity_compound(compound)
    }
}

/// Summary receipt returned by [`flush_block_entities_cow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BeFlushReceipt {
    /// Number of `.mca` region files atomically written.
    pub region_files_written: usize,
    /// Number of chunk slots patched and re-encoded.
    pub chunks_modified: usize,
    /// Number of populated chunk slots whose raw compressed bytes were copied verbatim.
    pub chunks_preserved_untouched: usize,
    /// Number of block entity entries patched across all modified chunks.
    pub block_entities_updated: usize,
    /// Wall-clock duration of the flush in milliseconds.
    pub elapsed_ms: u64,
}

/// Errors returned while loading or surgically flushing block entities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockEntityError {
    /// Filesystem read, write, sync, or atomic rename failed.
    Io(String),
    /// Region `.mca` framing or sector layout was invalid.
    Mca(McaError),
    /// Decompressed chunk payload was not valid NBT.
    Nbt(NbtError),
    /// Region directory does not exist on disk.
    RegionDirNotFound(PathBuf),
    /// Target region `.mca` file does not exist on disk.
    RegionNotFound(PathBuf),
    /// Target chunk slot is empty in the region file.
    ChunkNotFound {
        /// Chunk column coordinates that were missing.
        chunk: ChunkPos,
    },
    /// Target block entity `(x, y, z)` was not present in the chunk's list.
    BlockEntityNotFound {
        /// Missing block entity coordinates.
        pos: BlockPos,
    },
    /// Expected chunk block-entity container had an invalid NBT structure.
    InvalidNbt {
        /// Field or path that failed validation.
        field: String,
        /// Explanation of the structural mismatch.
        reason: String,
    },
}

impl fmt::Display for BlockEntityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "block entity io failed: {msg}"),
            Self::Mca(err) => write!(f, "region error in block entities: {err}"),
            Self::Nbt(err) => write!(f, "NBT error in block entities: {err}"),
            Self::RegionDirNotFound(path) => {
                write!(f, "region directory does not exist: {}", path.display())
            }
            Self::RegionNotFound(path) => {
                write!(f, "region file does not exist: {}", path.display())
            }
            Self::ChunkNotFound { chunk } => {
                write!(f, "chunk ({}, {}) not populated in region", chunk.x, chunk.z)
            }
            Self::BlockEntityNotFound { pos } => write!(
                f,
                "block entity at ({}, {}, {}) not found in chunk",
                pos.x, pos.y, pos.z
            ),
            Self::InvalidNbt { field, reason } => {
                write!(f, "invalid block entity NBT at {field}: {reason}")
            }
        }
    }
}

impl std::error::Error for BlockEntityError {}

impl From<McaError> for BlockEntityError {
    fn from(err: McaError) -> Self {
        Self::Mca(err)
    }
}

impl From<NbtError> for BlockEntityError {
    fn from(err: NbtError) -> Self {
        Self::Nbt(err)
    }
}

/// Spatial index of hydrated block entities across loaded chunks.
///
/// Keyed by `(x, y, z)` [`PosKey`] in a [`BTreeMap`] because [`BlockPos`] does
/// not implement `Ord`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockEntityStore {
    /// Block entities indexed deterministically by `(x, y, z)`.
    pub records: BTreeMap<PosKey, BlockEntityRecord>,
    /// Number of populated chunks scanned during [`Self::load_from_region_dir`].
    pub chunks_scanned: usize,
}

impl BlockEntityStore {
    /// Creates an empty block entity store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a block entity record keyed by its `pos`.
    pub fn insert(&mut self, record: BlockEntityRecord) -> Option<BlockEntityRecord> {
        self.records.insert(pos_key(record.pos), record)
    }

    /// Looks up a block entity record by block position.
    pub fn get(&self, pos: BlockPos) -> Option<&BlockEntityRecord> {
        self.records.get(&pos_key(pos))
    }

    /// Mutably looks up a block entity record by block position.
    pub fn get_mut(&mut self, pos: BlockPos) -> Option<&mut BlockEntityRecord> {
        self.records.get_mut(&pos_key(pos))
    }

    /// Removes a block entity record by block position.
    pub fn remove(&mut self, pos: BlockPos) -> Option<BlockEntityRecord> {
        self.records.remove(&pos_key(pos))
    }

    /// Total number of stored block entities.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether the store contains no block entities.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Number of populated chunks scanned to build this store.
    pub fn chunks_scanned(&self) -> usize {
        self.chunks_scanned
    }

    /// Iterates over all stored block entity records in `(x, y, z)` order.
    pub fn iter(&self) -> impl Iterator<Item = &BlockEntityRecord> {
        self.records.values()
    }

    /// Queries all block entities whose block coordinates fall within `chunk`.
    pub fn by_chunk(&self, chunk: ChunkPos) -> Vec<&BlockEntityRecord> {
        let min_x = chunk.x.saturating_mul(16);
        let max_x = min_x.saturating_add(15);
        self.records
            .range((min_x, i32::MIN, i32::MIN)..=(max_x, i32::MAX, i32::MAX))
            .filter_map(|(_, record)| (record.pos.chunk() == chunk).then_some(record))
            .collect()
    }

    /// Conservation helper: sums item counts across every stored block entity.
    pub fn total_items(&self) -> i64 {
        self.records
            .values()
            .flat_map(|record| record.items.iter())
            .map(|item| i64::from(item.count))
            .sum()
    }

    /// Conservation helper: sums stored energy across every block entity with energy.
    pub fn total_energy(&self) -> i64 {
        self.records
            .values()
            .filter_map(|record| record.energy.map(i64::from))
            .sum()
    }

    /// Counts distinct block entity type ids (`id`) in the store.
    pub fn unique_types(&self) -> usize {
        self.records
            .values()
            .map(|record| record.id.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// Read-only scan of `.mca` files under `region_dir`, hydrating block
    /// entities from up to `max_chunks` populated chunks without modifying disk.
    pub fn load_from_region_dir(
        region_dir: &Path,
        max_chunks: usize,
    ) -> Result<Self, BlockEntityError> {
        if !region_dir.is_dir() {
            return Err(BlockEntityError::RegionDirNotFound(region_dir.to_path_buf()));
        }
        let mut store = Self::new();
        if max_chunks == 0 {
            return Ok(store);
        }

        let mut mca_files = Vec::new();
        for entry in std::fs::read_dir(region_dir)
            .map_err(|err| BlockEntityError::Io(err.to_string()))?
        {
            let entry = entry.map_err(|err| BlockEntityError::Io(err.to_string()))?;
            let path = entry.path();
            if path.is_file() && path.extension().is_some_and(|ext| ext == "mca") {
                mca_files.push(path);
            }
        }
        mca_files.sort();

        for path in mca_files {
            if store.chunks_scanned >= max_chunks {
                break;
            }
            let bytes =
                std::fs::read(&path).map_err(|err| BlockEntityError::Io(err.to_string()))?;
            if bytes.is_empty() {
                continue;
            }
            if bytes.len() < 2 * SECTOR_BYTES {
                return Err(McaError::Truncated.into());
            }

            for index in 0..CHUNK_SLOTS {
                if store.chunks_scanned >= max_chunks {
                    break;
                }
                let Some((compression, compressed_payload)) =
                    read_slot_payload(&bytes, index)?
                else {
                    continue;
                };
                let decompressed = decompress_payload(compression, compressed_payload)?;
                let root = decode_nbt(&decompressed)?;
                for record in extract_block_entities_from_chunk(&root) {
                    store.insert(record);
                }
                store.chunks_scanned += 1;
            }
        }

        Ok(store)
    }
}

/// Extracts all block entities from a chunk NBT root, reading both modern
/// `block_entities` (1.18+) and legacy `Level.TileEntities` (1.7.10–1.17).
pub fn extract_block_entities_from_chunk(root: &NbtRoot) -> Vec<BlockEntityRecord> {
    let Some(list) = find_block_entity_list(root) else {
        return Vec::new();
    };
    let mut records = Vec::with_capacity(list.items.len());
    for item in &list.items {
        if let NbtTag::Compound(compound) = item
            && let Some(record) = parse_block_entity_compound(compound)
        {
            records.push(record);
        }
    }
    records
}

fn find_block_entity_list(root: &NbtRoot) -> Option<&NbtList> {
    if let Some(NbtTag::List(list)) = root.get("block_entities") {
        return Some(list);
    }
    if let Some(NbtTag::Compound(level)) = root.get("Level") {
        if let Some(NbtTag::List(list)) = level.get("TileEntities") {
            return Some(list);
        }
        if let Some(NbtTag::List(list)) = level.get("block_entities") {
            return Some(list);
        }
    }
    if let Some(NbtTag::List(list)) = root.get("TileEntities") {
        return Some(list);
    }
    None
}

fn find_block_entity_list_mut(root: &mut NbtRoot) -> Result<&mut NbtList, BlockEntityError> {
    enum ListLocation {
        Root(&'static str),
        Level(&'static str),
    }

    let location = if root.value.get("block_entities").is_some() {
        Some(ListLocation::Root("block_entities"))
    } else if let Some(NbtTag::Compound(level)) = root.value.get("Level") {
        if level.get("TileEntities").is_some() {
            Some(ListLocation::Level("TileEntities"))
        } else if level.get("block_entities").is_some() {
            Some(ListLocation::Level("block_entities"))
        } else if root.value.get("TileEntities").is_some() {
            Some(ListLocation::Root("TileEntities"))
        } else {
            None
        }
    } else if root.value.get("TileEntities").is_some() {
        Some(ListLocation::Root("TileEntities"))
    } else {
        None
    };

    match location {
        Some(ListLocation::Root(key)) => match root.value.get_mut(key) {
            Some(NbtTag::List(list)) => Ok(list),
            _ => Err(BlockEntityError::InvalidNbt {
                field: key.to_string(),
                reason: "expected List".to_string(),
            }),
        },
        Some(ListLocation::Level(key)) => {
            let Some(NbtTag::Compound(level)) = root.value.get_mut("Level") else {
                return Err(BlockEntityError::InvalidNbt {
                    field: "Level".to_string(),
                    reason: "expected Compound".to_string(),
                });
            };
            match level.get_mut(key) {
                Some(NbtTag::List(list)) => Ok(list),
                _ => Err(BlockEntityError::InvalidNbt {
                    field: format!("Level.{key}"),
                    reason: "expected List".to_string(),
                }),
            }
        }
        None => Err(BlockEntityError::InvalidNbt {
            field: "block_entities".to_string(),
            reason: "missing block_entities or Level.TileEntities list".to_string(),
        }),
    }
}

fn parse_block_entity_compound(compound: &NbtCompound) -> Option<BlockEntityRecord> {
    let id = match compound.get("id") {
        Some(NbtTag::String(s)) => s.clone(),
        _ => return None,
    };
    let pos = parse_block_pos(compound)?;
    let items = parse_items_field(compound.get("Items"));
    let energy = parse_energy_field(compound);
    let fluid = parse_fluid_field(compound);
    Some(BlockEntityRecord {
        id,
        pos,
        items,
        energy,
        fluid,
        raw_compound: compound.clone(),
    })
}

fn parse_block_pos(compound: &NbtCompound) -> Option<BlockPos> {
    let x = read_int_tag(compound.get("x"))?;
    let y = read_int_tag(compound.get("y"))?;
    let z = read_int_tag(compound.get("z"))?;
    Some(BlockPos::new(x, y, z))
}

fn items_list_from_tag(tag: Option<&NbtTag>) -> Option<&NbtList> {
    match tag {
        Some(NbtTag::List(list)) => Some(list),
        // ItemStackHandler-style wrappers nest `{ Items: [...], Size: N }`.
        Some(NbtTag::Compound(handler)) => match handler.get("Items") {
            Some(NbtTag::List(list)) => Some(list),
            _ => None,
        },
        _ => None,
    }
}

fn parse_items_field(tag: Option<&NbtTag>) -> Vec<BlockEntityItem> {
    let Some(list) = items_list_from_tag(tag) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.items.len());
    for entry in &list.items {
        let NbtTag::Compound(c) = entry else {
            continue;
        };
        let Some(NbtTag::String(id)) = c.get("id") else {
            continue;
        };
        let slot = read_int_tag(c.get("Slot"))
            .map(|v| i8::try_from(v).unwrap_or(v as i8))
            .unwrap_or(0);
        let count = read_int_tag(c.get("count"))
            .or_else(|| read_int_tag(c.get("Count")))
            .unwrap_or(1);
        let extra_tags = c
            .entries()
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "Slot" | "id" | "count" | "Count"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        out.push(BlockEntityItem {
            slot,
            id: id.clone(),
            count,
            extra_tags,
        });
    }
    out
}

fn parse_energy_field(compound: &NbtCompound) -> Option<i32> {
    read_int_tag(compound.get("Energy")).or_else(|| read_int_tag(compound.get("energy")))
}

fn parse_fluid_field(compound: &NbtCompound) -> Option<(String, i32)> {
    if let Some(NbtTag::Compound(fluid)) = compound.get("Fluid") {
        let name = match fluid.get("id").or_else(|| fluid.get("FluidName")) {
            Some(NbtTag::String(s)) => s.clone(),
            _ => return None,
        };
        let amount = read_int_tag(fluid.get("amount").or_else(|| fluid.get("Amount")))?;
        return Some((name, amount));
    }
    if let Some(NbtTag::String(name)) = compound.get("FluidName")
        && let Some(amount) = read_int_tag(compound.get("Amount"))
    {
        return Some((name.clone(), amount));
    }
    None
}

fn read_int_tag(tag: Option<&NbtTag>) -> Option<i32> {
    match tag {
        Some(NbtTag::Byte(v)) => Some(i32::from(*v)),
        Some(NbtTag::Short(v)) => Some(i32::from(*v)),
        Some(NbtTag::Int(v)) => Some(*v),
        Some(NbtTag::Long(v)) => i32::try_from(*v).ok(),
        _ => None,
    }
}

/// Surgically flushes updated block entities back to `.mca` files using
/// Copy-On-Write: untouched chunks copy their raw compressed bytes verbatim,
/// only targeted chunks are decompressed and patched at matching `(x, y, z)`
/// entries. An update preserves custom fields already on disk. A new record
/// can be inserted if its complete serialized compound matches its identity
/// and coordinates. The `.mca` files are written atomically via
/// `r.<rx>.<rz>.mca.tmp.<pid>` + `sync_all` + `fs::rename`.
pub fn flush_block_entities_cow(
    region_dir: &Path,
    updates: &[BlockEntityRecord],
) -> Result<BeFlushReceipt, BlockEntityError> {
    let started = Instant::now();
    if updates.is_empty() {
        return Ok(BeFlushReceipt::default());
    }

    let mut by_region: BTreeMap<(i32, i32), BTreeMap<usize, Vec<&BlockEntityRecord>>> =
        BTreeMap::new();
    for record in updates {
        let chunk = record.pos.chunk();
        let rx = chunk.x.div_euclid(32);
        let rz = chunk.z.div_euclid(32);
        let local_x = chunk.x.rem_euclid(32) as usize;
        let local_z = chunk.z.rem_euclid(32) as usize;
        let slot_index = local_x + 32 * local_z;
        by_region
            .entry((rx, rz))
            .or_default()
            .entry(slot_index)
            .or_default()
            .push(record);
    }

    let mut receipt = BeFlushReceipt::default();
    for ((rx, rz), chunk_map) in by_region {
        let region_path = region_dir.join(format!("r.{rx}.{rz}.mca"));
        if !region_path.is_file() {
            return Err(BlockEntityError::RegionNotFound(region_path));
        }
        let raw_bytes =
            std::fs::read(&region_path).map_err(|err| BlockEntityError::Io(err.to_string()))?;

        let (encoded_region, modified, untouched, updated_count) =
            patch_region_block_entities_cow(&raw_bytes, rx, rz, &chunk_map)?;

        let tmp_path = region_dir.join(format!("r.{rx}.{rz}.mca.tmp.{}", std::process::id()));
        write_atomic(&tmp_path, &region_path, &encoded_region)?;

        receipt.region_files_written += 1;
        receipt.chunks_modified += modified;
        receipt.chunks_preserved_untouched += untouched;
        receipt.block_entities_updated += updated_count;
    }

    receipt.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(receipt)
}

enum SlotPayload<'a> {
    Empty,
    Raw {
        compression: u8,
        compressed: &'a [u8],
    },
    Owned {
        compression: u8,
        compressed: Vec<u8>,
    },
}

impl SlotPayload<'_> {
    fn as_parts(&self) -> Option<(u8, &[u8])> {
        match self {
            Self::Empty => None,
            Self::Raw {
                compression,
                compressed,
            } => Some((*compression, compressed)),
            Self::Owned {
                compression,
                compressed,
            } => Some((*compression, compressed)),
        }
    }
}

fn patch_region_block_entities_cow<'a>(
    bytes: &'a [u8],
    rx: i32,
    rz: i32,
    chunk_map: &BTreeMap<usize, Vec<&BlockEntityRecord>>,
) -> Result<(Vec<u8>, usize, usize, usize), BlockEntityError> {
    if bytes.is_empty() {
        let first_slot = *chunk_map.keys().next().unwrap_or(&0);
        return Err(BlockEntityError::ChunkNotFound {
            chunk: slot_to_chunk_pos(rx, rz, first_slot),
        });
    }
    if bytes.len() < 2 * SECTOR_BYTES {
        return Err(McaError::Truncated.into());
    }

    let mut timestamps = vec![0u32; CHUNK_SLOTS];
    for (i, ts) in timestamps.iter_mut().enumerate() {
        let start = SECTOR_BYTES + i * 4;
        *ts = u32::from_be_bytes([
            bytes[start],
            bytes[start + 1],
            bytes[start + 2],
            bytes[start + 3],
        ]);
    }

    let mut slots: Vec<SlotPayload<'a>> = Vec::with_capacity(CHUNK_SLOTS);
    let mut chunks_modified = 0usize;
    let mut chunks_untouched = 0usize;
    let mut block_entities_updated = 0usize;

    for index in 0..CHUNK_SLOTS {
        let Some((compression, compressed_payload)) = read_slot_payload(bytes, index)? else {
            if chunk_map.contains_key(&index) {
                return Err(BlockEntityError::ChunkNotFound {
                    chunk: slot_to_chunk_pos(rx, rz, index),
                });
            }
            slots.push(SlotPayload::Empty);
            continue;
        };

        if let Some(slot_updates) = chunk_map.get(&index) {
            let decompressed = decompress_payload(compression, compressed_payload)?;
            let mut root = decode_nbt(&decompressed)?;
            let applied = apply_block_entity_updates_to_chunk_nbt(&mut root, slot_updates)?;
            let encoded = encode_nbt(&root);
            let recompressed = compress_payload(compression, &encoded)?;
            let total = 4 + 1 + recompressed.len();
            if total.div_ceil(SECTOR_BYTES) > MAX_CHUNK_SECTORS {
                return Err(McaError::ChunkTooLarge {
                    index,
                    bytes: total,
                }
                .into());
            }
            slots.push(SlotPayload::Owned {
                compression,
                compressed: recompressed,
            });
            chunks_modified += 1;
            block_entities_updated += applied;
        } else {
            slots.push(SlotPayload::Raw {
                compression,
                compressed: compressed_payload,
            });
            chunks_untouched += 1;
        }
    }

    let encoded_region = assemble_region_bytes(&timestamps, &slots)?;
    Ok((
        encoded_region,
        chunks_modified,
        chunks_untouched,
        block_entities_updated,
    ))
}

fn read_slot_payload(bytes: &[u8], index: usize) -> Result<Option<(u8, &[u8])>, McaError> {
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
        });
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
        return Err(McaError::Truncated);
    }
    let length = u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize;
    if length == 0 || length + 4 > capacity {
        return Err(McaError::InvalidChunkLength {
            index,
            length: length as u32,
            capacity,
        });
    }
    let compression = slice[4];
    if !matches!(
        compression,
        COMPRESSION_GZIP | COMPRESSION_ZLIB | COMPRESSION_NONE
    ) {
        return Err(McaError::UnsupportedCompression(compression));
    }
    Ok(Some((compression, &slice[5..4 + length])))
}

fn assemble_region_bytes(
    timestamps: &[u32],
    slots: &[SlotPayload<'_>],
) -> Result<Vec<u8>, BlockEntityError> {
    let mut locations = vec![0u8; SECTOR_BYTES];
    let mut timestamp_bytes = vec![0u8; SECTOR_BYTES];
    for (i, ts) in timestamps.iter().enumerate().take(CHUNK_SLOTS) {
        timestamp_bytes[i * 4..i * 4 + 4].copy_from_slice(&ts.to_be_bytes());
    }

    let mut body = Vec::new();
    let mut sector: u32 = 2;
    for (index, slot) in slots.iter().enumerate() {
        let Some((compression, compressed)) = slot.as_parts() else {
            continue;
        };
        let total = 4 + 1 + compressed.len();
        let sectors = total.div_ceil(SECTOR_BYTES);
        if sectors > MAX_CHUNK_SECTORS {
            return Err(McaError::ChunkTooLarge {
                index,
                bytes: total,
            }
            .into());
        }
        let sectors_u32 = sectors as u32;
        let loc = index * 4;
        locations[loc] = (sector >> 16) as u8;
        locations[loc + 1] = (sector >> 8) as u8;
        locations[loc + 2] = sector as u8;
        locations[loc + 3] = sectors_u32 as u8;

        let length = u32::try_from(1 + compressed.len()).unwrap_or(u32::MAX);
        body.extend_from_slice(&length.to_be_bytes());
        body.push(compression);
        body.extend_from_slice(compressed);
        let padding = (sectors * SECTOR_BYTES) - total;
        body.resize(body.len() + padding, 0);
        sector += sectors_u32;
    }

    let mut out = Vec::with_capacity(2 * SECTOR_BYTES + body.len());
    out.extend_from_slice(&locations);
    out.extend_from_slice(&timestamp_bytes);
    out.extend_from_slice(&body);
    Ok(out)
}

fn apply_block_entity_updates_to_chunk_nbt(
    root: &mut NbtRoot,
    updates: &[&BlockEntityRecord],
) -> Result<usize, BlockEntityError> {
    let data_version = data_version_of(root);
    let list = find_block_entity_list_mut(root)?;
    if !list.items.is_empty() && list.element_type != 10 {
        return Err(BlockEntityError::InvalidNbt {
            field: "block_entities".to_owned(), reason: "expected a list of compounds".to_owned(),
        });
    }
    for &update in updates {
        let entry = list.items.iter_mut().find_map(|item| {
            let NbtTag::Compound(compound) = item else {
                return None;
            };
            (parse_block_pos(compound) == Some(update.pos)).then_some(compound)
        });
        if let Some(entry) = entry {
            patch_block_entity_compound(entry, update, data_version);
        } else {
            if !matches!(update.raw_compound.get("id"), Some(NbtTag::String(id)) if *id == update.id)
                || parse_block_pos(&update.raw_compound) != Some(update.pos)
            {
                return Err(BlockEntityError::BlockEntityNotFound { pos: update.pos });
            }
            let mut entry = update.raw_compound.clone();
            patch_block_entity_compound(&mut entry, update, data_version);
            list.element_type = 10;
            list.items.push(NbtTag::Compound(entry));
        }
    }
    Ok(updates.len())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemCountStyle {
    ModernInt,
    LegacyByte,
}

fn patch_block_entity_compound(
    entry: &mut NbtCompound,
    update: &BlockEntityRecord,
    data_version: Option<i32>,
) {
    patch_items_in_compound(entry, &update.items, data_version);
    patch_energy_in_compound(entry, update.energy);
    patch_fluid_in_compound(entry, update.fluid.as_ref(), data_version);
}

fn infer_item_count_style(
    existing_items: Option<&NbtList>,
    new_items: &[BlockEntityItem],
    data_version: Option<i32>,
) -> ItemCountStyle {
    if let Some(list) = existing_items {
        for item in &list.items {
            if let NbtTag::Compound(c) = item {
                if c.get("count").is_some() || c.get("components").is_some() {
                    return ItemCountStyle::ModernInt;
                }
                if c.get("Count").is_some() || c.get("tag").is_some() {
                    return ItemCountStyle::LegacyByte;
                }
            }
        }
    }
    for item in new_items {
        if item.extra_tags.iter().any(|(k, _)| k == "components") {
            return ItemCountStyle::ModernInt;
        }
        if item
            .extra_tags
            .iter()
            .any(|(k, _)| k == "tag" || k == "Damage")
        {
            return ItemCountStyle::LegacyByte;
        }
    }
    if let Some(version) = data_version {
        return if version >= MODERN_ITEM_DATA_VERSION {
            ItemCountStyle::ModernInt
        } else {
            ItemCountStyle::LegacyByte
        };
    }
    ItemCountStyle::ModernInt
}

fn patch_items_in_compound(
    entry: &mut NbtCompound,
    items: &[BlockEntityItem],
    data_version: Option<i32>,
) {
    let had_items = entry.get("Items").is_some();
    if items.is_empty() && !had_items {
        return;
    }

    let existing_list = items_list_from_tag(entry.get("Items"));
    let default_style = infer_item_count_style(existing_list, items, data_version);
    let empty_elem_type = match existing_list {
        Some(list) if list.items.is_empty() => list.element_type,
        _ => 10,
    };
    let encoded_list = encode_item_list(items, empty_elem_type, default_style);

    if let Some(NbtTag::Compound(handler)) = entry.get_mut("Items")
        && handler.get("Items").is_some()
    {
        handler.insert("Items", encoded_list);
        return;
    }
    entry.insert("Items", encoded_list);
}

fn encode_item_list(
    items: &[BlockEntityItem],
    empty_elem_type: u8,
    default_style: ItemCountStyle,
) -> NbtTag {
    if items.is_empty() {
        return NbtTag::List(NbtList::empty(empty_elem_type));
    }
    let encoded = items
        .iter()
        .map(|item| encode_item_stack(item, default_style))
        .collect();
    NbtTag::List(NbtList::new(10, encoded))
}

fn encode_item_stack(item: &BlockEntityItem, default_style: ItemCountStyle) -> NbtTag {
    let style = if item.extra_tags.iter().any(|(k, _)| k == "components") {
        ItemCountStyle::ModernInt
    } else if item
        .extra_tags
        .iter()
        .any(|(k, _)| k == "tag" || k == "Damage")
    {
        ItemCountStyle::LegacyByte
    } else {
        default_style
    };

    let mut compound = NbtCompound::new();
    compound.insert("Slot", NbtTag::Byte(item.slot));
    compound.insert("id", NbtTag::String(item.id.clone()));
    match style {
        ItemCountStyle::ModernInt => {
            compound.insert("count", NbtTag::Int(item.count));
        }
        ItemCountStyle::LegacyByte => {
            if let Ok(byte_count) = i8::try_from(item.count) {
                compound.insert("Count", NbtTag::Byte(byte_count));
            } else {
                compound.insert("Count", NbtTag::Int(item.count));
            }
        }
    }
    for (key, value) in &item.extra_tags {
        if !matches!(key.as_str(), "Slot" | "id" | "count" | "Count") {
            compound.insert(key, value.clone());
        }
    }
    NbtTag::Compound(compound)
}

fn patch_energy_in_compound(entry: &mut NbtCompound, energy: Option<i32>) {
    let had_energy = parse_energy_field(entry).is_some();
    let Some(value) = energy else {
        if had_energy {
            entry
                .entries_mut()
                .retain(|(k, _)| k != "Energy" && k != "energy");
        }
        return;
    };

    let key = if entry.get("Energy").is_some() {
        "Energy"
    } else if entry.get("energy").is_some() {
        "energy"
    } else {
        "Energy"
    };
    let tag = match entry.get(key) {
        Some(NbtTag::Long(_)) => NbtTag::Long(i64::from(value)),
        Some(NbtTag::Short(_)) => i16::try_from(value)
            .map(NbtTag::Short)
            .unwrap_or(NbtTag::Int(value)),
        _ => NbtTag::Int(value),
    };
    entry.insert(key, tag);
}

fn patch_fluid_in_compound(
    entry: &mut NbtCompound,
    fluid: Option<&(String, i32)>,
    data_version: Option<i32>,
) {
    let had_fluid = parse_fluid_field(entry).is_some();
    let Some((fluid_name, amount)) = fluid else {
        if had_fluid {
            if matches!(entry.get("Fluid"), Some(NbtTag::Compound(_))) {
                entry.entries_mut().retain(|(k, _)| k != "Fluid");
            }
            if entry.get("FluidName").is_some() || entry.get("Amount").is_some() {
                entry
                    .entries_mut()
                    .retain(|(k, _)| k != "FluidName" && k != "Amount");
            }
        }
        return;
    };

    if let Some(NbtTag::Compound(fluid_comp)) = entry.get_mut("Fluid") {
        let name_key = if fluid_comp.get("id").is_some() {
            "id"
        } else if fluid_comp.get("FluidName").is_some() {
            "FluidName"
        } else if fluid_comp.get("amount").is_some() {
            "id"
        } else {
            "FluidName"
        };
        let amount_key = if fluid_comp.get("amount").is_some() {
            "amount"
        } else if fluid_comp.get("Amount").is_some() {
            "Amount"
        } else if name_key == "id" {
            "amount"
        } else {
            "Amount"
        };
        fluid_comp.insert(name_key, NbtTag::String(fluid_name.clone()));
        fluid_comp.insert(amount_key, NbtTag::Int(*amount));
        return;
    }

    if entry.get("FluidName").is_some() || entry.get("Amount").is_some() {
        entry.insert("FluidName", NbtTag::String(fluid_name.clone()));
        entry.insert("Amount", NbtTag::Int(*amount));
        return;
    }

    let mut fluid_comp = NbtCompound::new();
    let modern = data_version.is_none_or(|v| v >= MODERN_ITEM_DATA_VERSION);
    if modern {
        fluid_comp.insert("id", NbtTag::String(fluid_name.clone()));
        fluid_comp.insert("amount", NbtTag::Int(*amount));
    } else {
        fluid_comp.insert("FluidName", NbtTag::String(fluid_name.clone()));
        fluid_comp.insert("Amount", NbtTag::Int(*amount));
    }
    entry.insert("Fluid", NbtTag::Compound(fluid_comp));
}

fn slot_to_chunk_pos(rx: i32, rz: i32, slot: usize) -> ChunkPos {
    let local_x = (slot % 32) as i32;
    let local_z = (slot / 32) as i32;
    ChunkPos::new(rx.wrapping_mul(32) + local_x, rz.wrapping_mul(32) + local_z)
}

fn decompress_payload(compression: u8, payload: &[u8]) -> Result<Vec<u8>, McaError> {
    let mut out = Vec::new();
    match compression {
        COMPRESSION_GZIP => {
            GzDecoder::new(payload)
                .read_to_end(&mut out)
                .map_err(|err| McaError::Compression(err.to_string()))?;
            Ok(out)
        }
        COMPRESSION_ZLIB => {
            ZlibDecoder::new(payload)
                .read_to_end(&mut out)
                .map_err(|err| McaError::Compression(err.to_string()))?;
            Ok(out)
        }
        COMPRESSION_NONE => Ok(payload.to_vec()),
        other => Err(McaError::UnsupportedCompression(other)),
    }
}

fn compress_payload(compression: u8, payload: &[u8]) -> Result<Vec<u8>, McaError> {
    let level = Compression::default();
    match compression {
        COMPRESSION_GZIP => {
            let mut encoder = GzEncoder::new(Vec::new(), level);
            encoder
                .write_all(payload)
                .map_err(|err| McaError::Compression(err.to_string()))?;
            encoder
                .finish()
                .map_err(|err| McaError::Compression(err.to_string()))
        }
        COMPRESSION_ZLIB => {
            let mut encoder = ZlibEncoder::new(Vec::new(), level);
            encoder
                .write_all(payload)
                .map_err(|err| McaError::Compression(err.to_string()))?;
            encoder
                .finish()
                .map_err(|err| McaError::Compression(err.to_string()))
        }
        COMPRESSION_NONE => Ok(payload.to_vec()),
        other => Err(McaError::UnsupportedCompression(other)),
    }
}

fn write_atomic(
    tmp_path: &Path,
    target_path: &Path,
    bytes: &[u8],
) -> Result<(), BlockEntityError> {
    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(tmp_path)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        if tmp_path.exists()
            && let Err(rm_err) = std::fs::remove_file(tmp_path)
        {
            return Err(BlockEntityError::Io(format!(
                "{err} (also failed to remove {}: {rm_err})",
                tmp_path.display()
            )));
        }
        return Err(BlockEntityError::Io(err.to_string()));
    }
    if let Err(err) = std::fs::rename(tmp_path, target_path) {
        if tmp_path.exists()
            && let Err(rm_err) = std::fs::remove_file(tmp_path)
        {
            return Err(BlockEntityError::Io(format!(
                "rename {} -> {} failed: {err} (cleanup failed: {rm_err})",
                tmp_path.display(),
                target_path.display()
            )));
        }
        return Err(BlockEntityError::Io(format!(
            "rename {} -> {} failed: {err}",
            tmp_path.display(),
            target_path.display()
        )));
    }
    Ok(())
}
