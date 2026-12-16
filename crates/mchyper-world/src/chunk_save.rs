//! Copy-on-Write (CoW) Anvil `.mca` block-mutation save flusher.
//!
//! Surgically updates only `sections[].block_states.{palette,data}` for
//! mutated block positions while copying untouched chunks' raw compressed
//! bytes verbatim and leaving all `block_entities`, `entities`,
//! `Heightmaps`, and custom mod NBT tags bit-identical.

use std::collections::BTreeMap;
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
};
use crate::nbt::{NbtCompound, NbtError, NbtRoot, NbtTag, decode_nbt, encode_nbt};
use crate::palette::{
    PaletteError, bits_per_entry_for_palette, pack_section_indices, unpack_section_indices,
};
use crate::{LocalPos, SECTION_VOLUME};

/// Maximum sectors allowed per chunk payload in the Anvil `.mca` format.
const MAX_CHUNK_SECTORS: usize = 255;

/// One block-state mutation to flush back to an Anvil `.mca` save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockMutation {
    /// World block coordinates to update.
    pub pos: BlockPos,
    /// Target block registry name, e.g. `"minecraft:stone"` or `"pipez:item_pipe"`.
    pub new_block_name: String,
    /// Block-state properties (`key=value` strings).
    pub properties: Vec<(String, String)>,
}

impl BlockMutation {
    /// Creates a plain block mutation with no block-state properties.
    pub fn plain(pos: BlockPos, new_block_name: impl Into<String>) -> Self {
        Self {
            pos,
            new_block_name: new_block_name.into(),
            properties: Vec::new(),
        }
    }

    /// Creates a block mutation with explicit block-state properties.
    pub fn with_properties(
        pos: BlockPos,
        new_block_name: impl Into<String>,
        properties: Vec<(String, String)>,
    ) -> Self {
        Self {
            pos,
            new_block_name: new_block_name.into(),
            properties,
        }
    }
}

/// Summary receipt returned by [`flush_mutations_cow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlushReceipt {
    /// Number of `.mca` region files atomically written.
    pub region_files_written: usize,
    /// Number of chunk slots patched and re-encoded.
    pub chunks_modified: usize,
    /// Number of populated chunk slots whose raw compressed bytes were copied verbatim.
    pub chunks_preserved_untouched: usize,
    /// Total block mutations applied across all modified chunks.
    pub blocks_mutated: usize,
    /// Wall-clock duration of the flush in milliseconds.
    pub elapsed_ms: u64,
}

/// Why surgical CoW saving failed. Fails closed without modifying the target `.mca`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChunkSaveError {
    /// Filesystem read, write, sync, or atomic rename failed.
    Io(String),
    /// Region `.mca` framing or sector layout was invalid.
    Mca(McaError),
    /// Decompressed chunk payload was not valid NBT.
    Nbt(NbtError),
    /// Section paletted container could not be unpacked or exceeded limits.
    Palette(PaletteError),
    /// Target region `.mca` file does not exist on disk.
    RegionNotFound(PathBuf),
    /// Target chunk slot is empty in the region file.
    ChunkNotFound {
        /// Chunk column coordinates that were missing.
        chunk: ChunkPos,
    },
    /// Target vertical section `Y` does not exist in the chunk's `sections` list.
    SectionNotFound {
        /// Vertical section index (`block_y.div_euclid(16)`).
        section_y: i32,
    },
    /// Required chunk or section NBT structure had an unexpected shape or type.
    InvalidNbt {
        /// Field or path that failed validation.
        field: String,
        /// Explanation of the structural mismatch.
        reason: String,
    },
    /// Section palette grew beyond the `u16::MAX` index bound.
    PaletteOverflow {
        /// Current palette length when overflow occurred.
        palette_len: usize,
    },
}

impl fmt::Display for ChunkSaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "chunk save io failed: {msg}"),
            Self::Mca(err) => write!(f, "region error during chunk save: {err}"),
            Self::Nbt(err) => write!(f, "NBT error during chunk save: {err}"),
            Self::Palette(err) => write!(f, "palette error during chunk save: {err}"),
            Self::RegionNotFound(path) => {
                write!(f, "region file does not exist: {}", path.display())
            }
            Self::ChunkNotFound { chunk } => {
                write!(f, "chunk ({}, {}) not populated in region", chunk.x, chunk.z)
            }
            Self::SectionNotFound { section_y } => {
                write!(f, "section Y={section_y} not found in chunk")
            }
            Self::InvalidNbt { field, reason } => {
                write!(f, "invalid chunk NBT at {field}: {reason}")
            }
            Self::PaletteOverflow { palette_len } => {
                write!(f, "section palette exceeded u16::MAX ({palette_len})")
            }
        }
    }
}

impl std::error::Error for ChunkSaveError {}

impl From<McaError> for ChunkSaveError {
    fn from(err: McaError) -> Self {
        Self::Mca(err)
    }
}

impl From<NbtError> for ChunkSaveError {
    fn from(err: NbtError) -> Self {
        Self::Nbt(err)
    }
}

impl From<PaletteError> for ChunkSaveError {
    fn from(err: PaletteError) -> Self {
        Self::Palette(err)
    }
}

/// Surgically mutates `sections[].block_states.{palette,data}` inside `root`
/// for each entry in `mutations`, leaving every other section, `block_entities`,
/// `entities`, `Heightmaps`, and custom mod tag untouched.
pub fn apply_block_mutations_to_chunk_nbt(
    root: &mut NbtRoot,
    mutations: &[BlockMutation],
) -> Result<usize, ChunkSaveError> {
    let refs: Vec<&BlockMutation> = mutations.iter().collect();
    apply_mutation_refs_to_chunk_nbt(root, &refs)
}

fn apply_mutation_refs_to_chunk_nbt(
    root: &mut NbtRoot,
    mutations: &[&BlockMutation],
) -> Result<usize, ChunkSaveError> {
    if mutations.is_empty() {
        return Ok(0);
    }

    let mut by_section: BTreeMap<i32, Vec<&BlockMutation>> = BTreeMap::new();
    for &mutation in mutations {
        by_section
            .entry(mutation.pos.y.div_euclid(16))
            .or_default()
            .push(mutation);
    }

    let Some(NbtTag::List(sections)) = root.value.get_mut("sections") else {
        return Err(ChunkSaveError::InvalidNbt {
            field: "sections".to_string(),
            reason: "missing or non-list modern 1.18+ sections tag".to_string(),
        });
    };

    let mut section_indices: BTreeMap<i32, usize> = BTreeMap::new();
    for (idx, item) in sections.items.iter().enumerate() {
        if let NbtTag::Compound(section) = item
            && let Some(y) = read_int_tag(section.get("Y"))
        {
            section_indices.entry(y).or_insert(idx);
        }
    }

    for (section_y, sec_mutations) in by_section {
        let Some(&item_idx) = section_indices.get(&section_y) else {
            return Err(ChunkSaveError::SectionNotFound { section_y });
        };
        let NbtTag::Compound(section) = &mut sections.items[item_idx] else {
            return Err(ChunkSaveError::InvalidNbt {
                field: format!("sections[{item_idx}]"),
                reason: "expected compound".to_string(),
            });
        };
        patch_section_block_states(section, section_y, &sec_mutations)?;
    }

    Ok(mutations.len())
}

fn patch_section_block_states(
    section: &mut NbtCompound,
    section_y: i32,
    mutations: &[&BlockMutation],
) -> Result<(), ChunkSaveError> {
    let Some(NbtTag::Compound(block_states)) = section.get_mut("block_states") else {
        return Err(ChunkSaveError::InvalidNbt {
            field: format!("sections[Y={section_y}].block_states"),
            reason: "missing or non-compound block_states".to_string(),
        });
    };

    let palette_len = match block_states.get("palette") {
        Some(NbtTag::List(list)) => list.items.len(),
        Some(_) => {
            return Err(ChunkSaveError::InvalidNbt {
                field: format!("sections[Y={section_y}].block_states.palette"),
                reason: "expected list".to_string(),
            });
        }
        None => {
            return Err(ChunkSaveError::InvalidNbt {
                field: format!("sections[Y={section_y}].block_states.palette"),
                reason: "missing palette".to_string(),
            });
        }
    };

    let mut indices = {
        let data = match block_states.get("data") {
            None => None,
            Some(NbtTag::LongArray(values)) => Some(values.as_slice()),
            Some(_) => {
                return Err(ChunkSaveError::InvalidNbt {
                    field: format!("sections[Y={section_y}].block_states.data"),
                    reason: "expected LongArray".to_string(),
                });
            }
        };
        unpack_section_indices(palette_len, data)?
    };

    let final_palette_len = {
        let Some(NbtTag::List(palette)) = block_states.get_mut("palette") else {
            return Err(ChunkSaveError::InvalidNbt {
                field: format!("sections[Y={section_y}].block_states.palette"),
                reason: "expected list".to_string(),
            });
        };
        apply_mutations_to_palette_and_indices(palette, &mut indices, mutations)?
    };

    if final_palette_len <= 1 {
        block_states.entries_mut().retain(|(key, _)| key != "data");
    } else {
        let bits = bits_per_entry_for_palette(final_palette_len);
        let packed = pack_section_indices(&indices, bits);
        block_states.insert("data", NbtTag::LongArray(packed));
    }
    Ok(())
}

fn apply_mutations_to_palette_and_indices(
    palette: &mut crate::nbt::NbtList,
    indices: &mut [u16; SECTION_VOLUME],
    mutations: &[&BlockMutation],
) -> Result<usize, ChunkSaveError> {
    for &mutation in mutations {
        let sorted_props = normalize_properties(&mutation.properties);
        let palette_index = match palette
            .items
            .iter()
            .position(|item| palette_item_matches(item, &mutation.new_block_name, &sorted_props))
        {
            Some(existing) => u16::try_from(existing).map_err(|_| ChunkSaveError::PaletteOverflow {
                palette_len: existing,
            })?,
            None => {
                if palette.items.len() >= usize::from(u16::MAX) {
                    return Err(ChunkSaveError::PaletteOverflow {
                        palette_len: palette.items.len(),
                    });
                }
                let entry = build_palette_tag(palette.element_type, &mutation.new_block_name, &sorted_props);
                if palette.element_type == 0 {
                    palette.element_type = entry.id();
                }
                palette.items.push(entry);
                u16::try_from(palette.items.len() - 1).map_err(|_| {
                    ChunkSaveError::PaletteOverflow {
                        palette_len: palette.items.len(),
                    }
                })?
            }
        };
        let slot = LocalPos::from_block_pos(&mutation.pos).pack();
        indices[slot] = palette_index;
    }
    Ok(palette.items.len())
}

fn normalize_properties(properties: &[(String, String)]) -> Vec<(String, String)> {
    let mut sorted = properties.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    sorted.dedup_by(|a, b| a.0 == b.0);
    sorted
}

fn palette_item_matches(
    item: &NbtTag,
    target_name: &str,
    sorted_props: &[(String, String)],
) -> bool {
    match item {
        NbtTag::Compound(compound) => {
            let Some(NbtTag::String(name)) = compound.get("Name") else {
                return false;
            };
            if name != target_name {
                return false;
            }
            match compound.get("Properties") {
                None => sorted_props.is_empty(),
                Some(NbtTag::Compound(props)) => {
                    if props.len() != sorted_props.len() {
                        return false;
                    }
                    sorted_props.iter().all(|(key, expected_val)| {
                        matches!(props.get(key), Some(NbtTag::String(actual)) if actual == expected_val)
                    })
                }
                Some(_) => false,
            }
        }
        NbtTag::String(text) => {
            let formatted = format_block_state_string(target_name, sorted_props);
            text == &formatted
        }
        _ => false,
    }
}

fn build_palette_tag(
    element_type: u8,
    name: &str,
    sorted_props: &[(String, String)],
) -> NbtTag {
    if element_type == 8 {
        return NbtTag::String(format_block_state_string(name, sorted_props));
    }
    let mut entry = NbtCompound::new();
    entry.insert("Name", NbtTag::String(name.to_string()));
    if !sorted_props.is_empty() {
        let mut props = NbtCompound::new();
        for (key, value) in sorted_props {
            props.insert(key, NbtTag::String(value.clone()));
        }
        entry.insert("Properties", NbtTag::Compound(props));
    }
    NbtTag::Compound(entry)
}

fn format_block_state_string(name: &str, sorted_props: &[(String, String)]) -> String {
    if sorted_props.is_empty() {
        return name.to_string();
    }
    let joined: Vec<String> = sorted_props
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    format!("{name}[{}]", joined.join(","))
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

/// Flushes block mutations to existing Anvil `.mca` files using Copy-On-Write:
/// untouched chunks copy their raw compressed bytes verbatim (zero re-compression),
/// only targeted chunks are decompressed, patched via
/// [`apply_block_mutations_to_chunk_nbt`], and recompressed, and each modified
/// `.mca` file is written atomically via `r.<rx>.<rz>.mca.tmp.<pid>` + rename.
pub fn flush_mutations_cow(
    region_dir: &Path,
    mutations: &[BlockMutation],
) -> Result<FlushReceipt, ChunkSaveError> {
    let started = Instant::now();
    if mutations.is_empty() {
        return Ok(FlushReceipt::default());
    }

    let mut by_region: BTreeMap<(i32, i32), BTreeMap<usize, Vec<&BlockMutation>>> = BTreeMap::new();
    for mutation in mutations {
        let chunk = mutation.pos.chunk();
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
            .push(mutation);
    }

    let mut receipt = FlushReceipt::default();
    for ((rx, rz), chunk_map) in by_region {
        let region_path = region_dir.join(format!("r.{rx}.{rz}.mca"));
        if !region_path.is_file() {
            return Err(ChunkSaveError::RegionNotFound(region_path));
        }
        let raw_bytes =
            std::fs::read(&region_path).map_err(|err| ChunkSaveError::Io(err.to_string()))?;

        let (encoded_region, modified, untouched, blocks) =
            patch_region_bytes_cow(&raw_bytes, rx, rz, &chunk_map)?;

        let tmp_path = region_dir.join(format!("r.{rx}.{rz}.mca.tmp.{}", std::process::id()));
        write_atomic(&tmp_path, &region_path, &encoded_region)?;

        receipt.region_files_written += 1;
        receipt.chunks_modified += modified;
        receipt.chunks_preserved_untouched += untouched;
        receipt.blocks_mutated += blocks;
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

fn patch_region_bytes_cow<'a>(
    bytes: &'a [u8],
    rx: i32,
    rz: i32,
    chunk_map: &BTreeMap<usize, Vec<&BlockMutation>>,
) -> Result<(Vec<u8>, usize, usize, usize), ChunkSaveError> {
    if bytes.is_empty() {
        let first_slot = *chunk_map.keys().next().unwrap_or(&0);
        return Err(ChunkSaveError::ChunkNotFound {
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
    let mut blocks_mutated = 0usize;

    for index in 0..CHUNK_SLOTS {
        let loc = index * 4;
        let offset = (u32::from(bytes[loc]) << 16)
            | (u32::from(bytes[loc + 1]) << 8)
            | u32::from(bytes[loc + 2]);
        let sector_count = bytes[loc + 3];
        if offset == 0 && sector_count == 0 {
            if chunk_map.contains_key(&index) {
                return Err(ChunkSaveError::ChunkNotFound {
                    chunk: slot_to_chunk_pos(rx, rz, index),
                });
            }
            slots.push(SlotPayload::Empty);
            continue;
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
        if !matches!(
            compression,
            COMPRESSION_GZIP | COMPRESSION_ZLIB | COMPRESSION_NONE
        ) {
            return Err(McaError::UnsupportedCompression(compression).into());
        }
        let compressed_payload = &slice[5..4 + length];

        if let Some(slot_mutations) = chunk_map.get(&index) {
            let decompressed = decompress_payload(compression, compressed_payload)?;
            let mut root = decode_nbt(&decompressed)?;
            let applied = apply_mutation_refs_to_chunk_nbt(&mut root, slot_mutations)?;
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
            blocks_mutated += applied;
        } else {
            slots.push(SlotPayload::Raw {
                compression,
                compressed: compressed_payload,
            });
            chunks_untouched += 1;
        }
    }

    let mut locations = vec![0u8; SECTOR_BYTES];
    let mut timestamp_bytes = vec![0u8; SECTOR_BYTES];
    for (i, ts) in timestamps.iter().enumerate() {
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
    Ok((out, chunks_modified, chunks_untouched, blocks_mutated))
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

fn write_atomic(tmp_path: &Path, target_path: &Path, bytes: &[u8]) -> Result<(), ChunkSaveError> {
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
            return Err(ChunkSaveError::Io(format!(
                "{err} (also failed to remove {}: {rm_err})",
                tmp_path.display()
            )));
        }
        return Err(ChunkSaveError::Io(err.to_string()));
    }
    if let Err(err) = std::fs::rename(tmp_path, target_path) {
        if tmp_path.exists()
            && let Err(rm_err) = std::fs::remove_file(tmp_path)
        {
            return Err(ChunkSaveError::Io(format!(
                "rename {} -> {} failed: {err} (cleanup failed: {rm_err})",
                tmp_path.display(),
                target_path.display()
            )));
        }
        return Err(ChunkSaveError::Io(format!(
            "rename {} -> {} failed: {err}",
            tmp_path.display(),
            target_path.display()
        )));
    }
    Ok(())
}
