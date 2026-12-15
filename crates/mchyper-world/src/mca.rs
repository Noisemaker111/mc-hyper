//! Anvil `.mca` region reader/writer.
//!
//! Layout: a 4096-byte location table (1024 entries of 3-byte big-endian
//! sector offset + 1-byte sector count), a 4096-byte timestamp table
//! (1024 big-endian `u32`s), then chunk payloads at 4096-byte sector
//! boundaries. Each chunk payload starts with a 4-byte big-endian length
//! (compression byte + compressed data), a 1-byte compression type
//! (`1` GZip, `2` Zlib, `3` uncompressed), then compressed NBT.
//!
//! A zero-byte input is treated as an empty region: Minecraft creates
//! such files for untouched region coordinates, and audits of real
//! world folders must not fail on them. Any other size below the two
//! header sectors is truncated input.

use std::fmt;
use std::io::Read;

use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;

use crate::nbt::{decode_nbt, encode_nbt, NbtError, NbtRoot, NbtTag};

/// Bytes per Anvil sector.
pub const SECTOR_BYTES: usize = 4096;
/// Number of chunk slots in a region.
pub const CHUNK_SLOTS: usize = 1024;
/// Compression type: GZip.
pub const COMPRESSION_GZIP: u8 = 1;
/// Compression type: Zlib.
pub const COMPRESSION_ZLIB: u8 = 2;
/// Compression type: no compression.
pub const COMPRESSION_NONE: u8 = 3;

/// Why reading or writing a region file failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McaError {
    /// Input was shorter than the structures it claims to contain.
    Truncated,
    /// A location entry pointed outside the file or into the headers.
    InvalidLocation {
        /// Slot index of the offending chunk.
        index: usize,
        /// Sector offset from the location table.
        offset_sectors: u32,
        /// Sector count from the location table.
        sector_count: u8,
    },
    /// A chunk used a compression type other than 1, 2 or 3.
    UnsupportedCompression(u8),
    /// A chunk payload's length field disagreed with its sector count.
    InvalidChunkLength {
        /// Slot index of the offending chunk.
        index: usize,
        /// Length field read from the chunk.
        length: u32,
        /// Bytes available in the allocated sectors.
        capacity: usize,
    },
    /// A chunk re-encoded larger than the 255-sector Anvil limit.
    ChunkTooLarge {
        /// Slot index of the offending chunk.
        index: usize,
        /// Encoded byte size (length prefix + payload).
        bytes: usize,
    },
    /// Decompression or compression failed.
    Compression(String),
    /// A chunk's decompressed payload was not valid NBT.
    Nbt(NbtError),
}

impl fmt::Display for McaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated .mca file"),
            Self::InvalidLocation {
                index,
                offset_sectors,
                sector_count,
            } => write!(
                f,
                "chunk {index} has invalid location offset={offset_sectors} sectors={sector_count}"
            ),
            Self::UnsupportedCompression(kind) => {
                write!(f, "unsupported chunk compression type {kind}")
            }
            Self::InvalidChunkLength {
                index,
                length,
                capacity,
            } => write!(
                f,
                "chunk {index} length {length} does not fit in {capacity} sector bytes"
            ),
            Self::ChunkTooLarge { index, bytes } => {
                write!(f, "chunk {index} encodes to {bytes} bytes, over the sector limit")
            }
            Self::Compression(message) => write!(f, "chunk compression failed: {message}"),
            Self::Nbt(err) => write!(f, "chunk NBT decode failed: {err}"),
        }
    }
}

impl std::error::Error for McaError {}

impl From<NbtError> for McaError {
    fn from(err: NbtError) -> Self {
        Self::Nbt(err)
    }
}

/// One populated chunk slot.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionChunk {
    /// Slot index `0..1024` (`local_x + 32 * local_z`).
    pub index: usize,
    /// Modification timestamp from the timestamp table.
    pub timestamp: u32,
    /// Compression type preserved from disk (1, 2 or 3).
    pub compression: u8,
    /// The decoded chunk NBT.
    pub root: NbtRoot,
}

impl RegionChunk {
    /// The chunk's `DataVersion` tag (root level, or under `Level` for
    /// pre-1.18 chunks), if present and an int.
    pub fn data_version(&self) -> Option<i32> {
        data_version_of(&self.root)
    }

    /// Number of sections in this chunk (`sections` list, root level or
    /// under `Level`), or 0 when the chunk carries none.
    pub fn section_count(&self) -> usize {
        section_count_of(&self.root)
    }
}

/// Extracts `DataVersion` from a chunk root (modern root level first,
/// then the legacy `Level` compound).
pub fn data_version_of(root: &NbtRoot) -> Option<i32> {
    if let Some(NbtTag::Int(version)) = root.get("DataVersion") {
        return Some(*version);
    }
    if let Some(NbtTag::Compound(level)) = root.get("Level")
        && let Some(NbtTag::Int(version)) = level.get("DataVersion")
    {
        return Some(*version);
    }
    None
}

/// Counts the `sections` list of a chunk root (root or legacy `Level`).
pub fn section_count_of(root: &NbtRoot) -> usize {
    if let Some(NbtTag::List(list)) = root.get("sections") {
        return list.items.len();
    }
    if let Some(NbtTag::Compound(level)) = root.get("Level")
        && let Some(NbtTag::List(list)) = level.get("sections")
    {
        return list.items.len();
    }
    0
}

fn decompress(compression: u8, payload: &[u8]) -> Result<Vec<u8>, McaError> {
    let read_all = |mut decoder: Box<dyn Read>| -> Result<Vec<u8>, McaError> {
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|err| McaError::Compression(err.to_string()))?;
        Ok(out)
    };
    match compression {
        COMPRESSION_GZIP => read_all(Box::new(GzDecoder::new(payload))),
        COMPRESSION_ZLIB => read_all(Box::new(ZlibDecoder::new(payload))),
        COMPRESSION_NONE => Ok(payload.to_vec()),
        other => Err(McaError::UnsupportedCompression(other)),
    }
}

fn compress(compression: u8, payload: &[u8]) -> Result<Vec<u8>, McaError> {
    use std::io::Write as _;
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

/// A parsed Anvil region file with all 1024 chunk slots preserved.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionFile {
    /// Chunk slots in table order; `None` for empty slots.
    pub chunks: Vec<Option<RegionChunk>>,
    /// All 1024 timestamps from the timestamp table, in slot order.
    pub timestamps: Vec<u32>,
}

impl RegionFile {
    /// An empty region (1024 empty slots, zero timestamps).
    pub fn new() -> Self {
        Self {
            chunks: (0..CHUNK_SLOTS).map(|_| None).collect(),
            timestamps: vec![0; CHUNK_SLOTS],
        }
    }

    /// The chunk in slot `index`, if populated.
    pub fn chunk(&self, index: usize) -> Option<&RegionChunk> {
        self.chunks.get(index).and_then(Option::as_ref)
    }

    /// Number of populated chunk slots.
    pub fn populated_chunks(&self) -> usize {
        self.chunks.iter().filter(|chunk| chunk.is_some()).count()
    }

    /// The `DataVersion` shared by the populated chunks: the first
    /// populated chunk's version, when present.
    pub fn data_version(&self) -> Option<i32> {
        self.chunks
            .iter()
            .flatten()
            .find_map(RegionChunk::data_version)
    }

    /// Total section count across all populated chunks.
    pub fn section_count(&self) -> usize {
        self.chunks
            .iter()
            .flatten()
            .map(RegionChunk::section_count)
            .sum()
    }

    /// Parses a region file. A zero-byte input yields an empty region.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, McaError> {
        if bytes.is_empty() {
            return Ok(Self::new());
        }
        if bytes.len() < 2 * SECTOR_BYTES {
            return Err(McaError::Truncated);
        }
        let mut timestamps = Vec::with_capacity(CHUNK_SLOTS);
        for i in 0..CHUNK_SLOTS {
            let start = SECTOR_BYTES + i * 4;
            timestamps.push(u32::from_be_bytes([
                bytes[start],
                bytes[start + 1],
                bytes[start + 2],
                bytes[start + 3],
            ]));
        }
        let mut chunks: Vec<Option<RegionChunk>> = Vec::with_capacity(CHUNK_SLOTS);
        for (index, &slot_timestamp) in timestamps.iter().enumerate().take(CHUNK_SLOTS) {
            let loc = index * 4;
            let offset = (u32::from(bytes[loc]) << 16)
                | (u32::from(bytes[loc + 1]) << 8)
                | u32::from(bytes[loc + 2]);
            let sector_count = bytes[loc + 3];
            if offset == 0 && sector_count == 0 {
                chunks.push(None);
                continue;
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
            let length = u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]);
            let length = length as usize;
            if length == 0 || length + 4 > capacity {
                return Err(McaError::InvalidChunkLength {
                    index,
                    length: length as u32,
                    capacity,
                });
            }
            let compression = slice[4];
            if compression != COMPRESSION_GZIP
                && compression != COMPRESSION_ZLIB
                && compression != COMPRESSION_NONE
            {
                return Err(McaError::UnsupportedCompression(compression));
            }
            let payload = &slice[5..4 + length];
            let raw = decompress(compression, payload)?;
            let root = decode_nbt(&raw)?;
            chunks.push(Some(RegionChunk {
                index,
                timestamp: slot_timestamp,
                compression,
                root,
            }));
        }
        Ok(Self {
            chunks,
            timestamps,
        })
    }

    /// Serialises back to a valid 4096-byte-aligned `.mca`, preserving
    /// slot positions, timestamps and per-chunk compression types.
    /// Populated chunks are laid out from sector 2 in slot order.
    pub fn to_bytes(&self) -> Result<Vec<u8>, McaError> {
        // Encode payloads first so a failure leaves no partial output.
        let mut encoded: Vec<Option<(u8, Vec<u8>)>> = Vec::with_capacity(CHUNK_SLOTS);
        for slot in self.chunks.iter().take(CHUNK_SLOTS) {
            match slot {
                None => encoded.push(None),
                Some(chunk) => {
                    let raw = encode_nbt(&chunk.root);
                    let compressed = compress(chunk.compression, &raw)?;
                    let total = 4 + 1 + compressed.len();
                    let sectors = total.div_ceil(SECTOR_BYTES);
                    if sectors > 255 {
                        return Err(McaError::ChunkTooLarge {
                            index: chunk.index,
                            bytes: total,
                        });
                    }
                    encoded.push(Some((chunk.compression, compressed)));
                }
            }
        }
        while encoded.len() < CHUNK_SLOTS {
            encoded.push(None);
        }

        let mut locations = vec![0u8; SECTOR_BYTES];
        let mut timestamps = vec![0u8; SECTOR_BYTES];
        for i in 0..CHUNK_SLOTS {
            let timestamp = self
                .chunks
                .get(i)
                .and_then(Option::as_ref)
                .map_or_else(|| self.timestamps.get(i).copied().unwrap_or(0), |chunk| chunk.timestamp);
            timestamps[i * 4..i * 4 + 4].copy_from_slice(&timestamp.to_be_bytes());
        }

        let mut body: Vec<u8> = Vec::new();
        let mut sector: u32 = 2;
        for (index, slot) in encoded.iter().enumerate() {
            let Some((compression, compressed)) = slot else {
                continue;
            };
            let total = 4 + 1 + compressed.len();
            let sectors = (total.div_ceil(SECTOR_BYTES)) as u32;
            let loc = index * 4;
            locations[loc] = (sector >> 16) as u8;
            locations[loc + 1] = (sector >> 8) as u8;
            locations[loc + 2] = sector as u8;
            locations[loc + 3] = sectors as u8;

            let length = u32::try_from(1 + compressed.len()).unwrap_or(u32::MAX);
            body.extend_from_slice(&length.to_be_bytes());
            body.push(*compression);
            body.extend_from_slice(compressed);
            let padding = (sectors as usize * SECTOR_BYTES) - total;
            body.resize(body.len() + padding, 0);
            sector += sectors;
        }

        let mut out = Vec::with_capacity(2 * SECTOR_BYTES + body.len());
        out.extend_from_slice(&locations);
        out.extend_from_slice(&timestamps);
        out.extend_from_slice(&body);
        Ok(out)
    }
}

impl Default for RegionFile {
    fn default() -> Self {
        Self::new()
    }
}
