//! Real `level.dat` reader and spawn-centered multi-era chunk window
//! loader.
//!
//! A `level.dat` is a GZip-compressed NBT document whose root compound
//! holds a `Data` compound with the world's spawn, seed, game type,
//! time, version, and datapack state across eras 1.7.10-26.x. This
//! module reads it fail-closed and loads the `.mca` chunks around the
//! true spawn point, read-only.

use std::fmt;
use std::io::Read;
use std::path::Path;

use flate2::read::GzDecoder;
use mchyper_core::ChunkPos;

use crate::chunk::{ChunkColumn, ChunkDecodeError};
use crate::mca::{McaError, RegionFile};
use crate::nbt::{NbtError, NbtRoot, NbtTag, decode_nbt};

/// Why reading `level.dat` or a spawn chunk window failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LevelDatError {
    /// Filesystem read failed.
    Io(String),
    /// GZip decompression failed.
    Gzip(String),
    /// Bytes were neither GZip (`1f 8b`) nor a raw NBT root (`0a`).
    InvalidHeader,
    /// The `Data` compound was absent.
    MissingData,
    /// NBT decoding failed.
    Nbt(NbtError),
    /// A region file failed to parse.
    Mca(McaError),
    /// A chunk in the window failed to decode.
    ChunkDecode(ChunkDecodeError),
}

impl fmt::Display for LevelDatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "level.dat io failed: {msg}"),
            Self::Gzip(msg) => write!(f, "level.dat gzip failed: {msg}"),
            Self::InvalidHeader => {
                write!(f, "level.dat bytes are neither gzip nor raw NBT (0x0a)")
            }
            Self::MissingData => write!(f, "level.dat missing Data compound"),
            Self::Nbt(err) => write!(f, "level.dat NBT decode failed: {err}"),
            Self::Mca(err) => write!(f, "spawn window region failed: {err}"),
            Self::ChunkDecode(err) => write!(f, "spawn window chunk decode failed: {err}"),
        }
    }
}

impl std::error::Error for LevelDatError {}

impl From<NbtError> for LevelDatError {
    fn from(err: NbtError) -> Self {
        Self::Nbt(err)
    }
}

impl From<McaError> for LevelDatError {
    fn from(err: McaError) -> Self {
        Self::Mca(err)
    }
}

impl From<ChunkDecodeError> for LevelDatError {
    fn from(err: ChunkDecodeError) -> Self {
        Self::ChunkDecode(err)
    }
}

/// Parsed `level.dat` world metadata.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LevelDat {
    /// `Data.LevelName`.
    pub level_name: String,
    /// `Data.SpawnX` (0 when absent).
    pub spawn_x: i32,
    /// `Data.SpawnY` (0 when absent).
    pub spawn_y: i32,
    /// `Data.SpawnZ` (0 when absent).
    pub spawn_z: i32,
    /// Modern `Data.WorldGenSettings.seed`, else legacy
    /// `Data.RandomSeed`.
    pub seed: Option<i64>,
    /// `Data.GameType` (0 when absent).
    pub game_type: i32,
    /// `Data.Time`.
    pub time: i64,
    /// `Data.DayTime`.
    pub day_time: i64,
    /// `Data.DataVersion`.
    pub data_version: Option<i32>,
    /// `Data.Version.Name`.
    pub version_name: Option<String>,
    /// `Data.hardcore == 1`.
    pub hardcore: bool,
    /// `Data.Difficulty`.
    pub difficulty: u8,
    /// `Data.DataPacks.Enabled` strings, empty when absent.
    pub enabled_datapacks: Vec<String>,
}

fn get_int(compound: &crate::nbt::NbtCompound, name: &str) -> Option<i32> {
    match compound.get(name) {
        Some(NbtTag::Int(v)) => Some(*v),
        Some(NbtTag::Short(v)) => Some(i32::from(*v)),
        Some(NbtTag::Byte(v)) => Some(i32::from(*v)),
        Some(NbtTag::Long(v)) => i32::try_from(*v).ok(),
        _ => None,
    }
}

fn get_long(compound: &crate::nbt::NbtCompound, name: &str) -> Option<i64> {
    match compound.get(name) {
        Some(NbtTag::Long(v)) => Some(*v),
        Some(NbtTag::Int(v)) => Some(i64::from(*v)),
        Some(NbtTag::Short(v)) => Some(i64::from(*v)),
        Some(NbtTag::Byte(v)) => Some(i64::from(*v)),
        _ => None,
    }
}

fn get_is_one(compound: &crate::nbt::NbtCompound, name: &str) -> bool {
    get_int(compound, name) == Some(1)
}

fn child_compound<'a>(
    compound: &'a crate::nbt::NbtCompound,
    name: &str,
) -> Option<&'a crate::nbt::NbtCompound> {
    match compound.get(name) {
        Some(NbtTag::Compound(inner)) => Some(inner),
        _ => None,
    }
}

impl LevelDat {
    /// Reads a `level.dat` file. `path` may point at the file itself or
    /// at the level directory containing it.
    pub fn read_from_file(path: &Path) -> Result<Self, LevelDatError> {
        let file_path = if path.is_dir() {
            path.join("level.dat")
        } else {
            path.to_path_buf()
        };
        let bytes = std::fs::read(&file_path).map_err(|err| LevelDatError::Io(err.to_string()))?;
        Self::from_gzip_bytes(&bytes)
    }

    /// Parses `level.dat` bytes: GZip-compressed NBT, or raw NBT when
    /// the first byte is `0x0a`. Fails closed on any other input.
    pub fn from_gzip_bytes(bytes: &[u8]) -> Result<Self, LevelDatError> {
        if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut decoder = GzDecoder::new(bytes);
            let mut raw = Vec::new();
            decoder
                .read_to_end(&mut raw)
                .map_err(|err| LevelDatError::Gzip(err.to_string()))?;
            let root = decode_nbt(&raw)?;
            Self::from_root(&root)
        } else if bytes.first() == Some(&0x0a) {
            let root = decode_nbt(bytes)?;
            Self::from_root(&root)
        } else {
            Err(LevelDatError::InvalidHeader)
        }
    }

    fn from_root(root: &NbtRoot) -> Result<Self, LevelDatError> {
        let data = child_compound(&root.value, "Data").ok_or(LevelDatError::MissingData)?;
        let seed = child_compound(data, "WorldGenSettings")
            .and_then(|settings| get_long(settings, "seed"))
            .or_else(|| get_long(data, "RandomSeed"));
        let version_name = child_compound(data, "Version").and_then(|version| {
            match version.get("Name") {
                Some(NbtTag::String(name)) => Some(name.clone()),
                _ => None,
            }
        });
        let enabled_datapacks = child_compound(data, "DataPacks")
            .and_then(|packs| match packs.get("Enabled") {
                Some(NbtTag::List(list)) => Some(
                    list.items
                        .iter()
                        .filter_map(|item| match item {
                            NbtTag::String(name) => Some(name.clone()),
                            _ => None,
                        })
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .unwrap_or_default();
        let legacy_difficulty = child_compound(data, "difficulty_settings").and_then(|settings| {
            match settings.get("difficulty") {
                Some(NbtTag::String(name)) => match name.as_str() {
                    "peaceful" => Some(0),
                    "easy" => Some(1),
                    "normal" => Some(2),
                    "hard" => Some(3),
                    _ => None,
                },
                _ => None,
            }
        });
        let difficulty = get_int(data, "Difficulty")
            .and_then(|value| u8::try_from(value).ok())
            .or(legacy_difficulty)
            .unwrap_or_default();
        // 26.x fallback: `Data.spawn.pos` int array when SpawnX/Y/Z absent.
        let spawn_pos = match child_compound(data, "spawn").and_then(|spawn| spawn.get("pos")) {
            Some(NbtTag::IntArray(values)) if values.len() >= 3 => {
                Some((values[0], values[1], values[2]))
            }
            _ => None,
        };
        Ok(Self {
            level_name: match data.get("LevelName") {
                Some(NbtTag::String(name)) => name.clone(),
                _ => String::new(),
            },
            spawn_x: get_int(data, "SpawnX").unwrap_or(spawn_pos.map_or(0, |pos| pos.0)),
            spawn_y: get_int(data, "SpawnY").unwrap_or(spawn_pos.map_or(0, |pos| pos.1)),
            spawn_z: get_int(data, "SpawnZ").unwrap_or(spawn_pos.map_or(0, |pos| pos.2)),
            seed,
            game_type: get_int(data, "GameType").unwrap_or_default(),
            time: get_long(data, "Time").unwrap_or_default(),
            day_time: get_long(data, "DayTime").unwrap_or_default(),
            data_version: get_int(data, "DataVersion"),
            version_name,
            hardcore: get_is_one(data, "hardcore")
                || child_compound(data, "difficulty_settings")
                    .is_some_and(|settings| get_is_one(settings, "hardcore")),
            difficulty,
            enabled_datapacks,
        })
    }

    /// The chunk column containing the spawn point.
    pub fn spawn_chunk(&self) -> ChunkPos {
        ChunkPos::new(
            self.spawn_x.div_euclid(16),
            self.spawn_z.div_euclid(16),
        )
    }
}

fn region_dir_of(world_dir: &Path) -> std::path::PathBuf {
    let classic = world_dir.join("region");
    if classic.is_dir() {
        return classic;
    }
    // 26.x layout: overworld moved under dimensions/minecraft/overworld.
    let modern = world_dir
        .join("dimensions")
        .join("minecraft")
        .join("overworld")
        .join("region");
    if modern.is_dir() { modern } else { classic }
}

/// Loads every present chunk in the square window
/// `[center.x - radius ..= center.x + radius] x
/// [center.z - radius ..= center.z + radius]` from
/// `world_dir/region/*.mca` (falling back to the 26.x
/// `dimensions/minecraft/overworld/region` layout when the classic
/// directory is absent), decoding with the universal multi-era
/// decoder. Only region files intersecting the window are opened.
/// Read-only: `world_dir` is never mutated. Results are sorted by
/// `(pos.x, pos.z)`.
pub fn load_spawn_chunk_window(
    world_dir: &Path,
    center: ChunkPos,
    radius: i32,
) -> Result<Vec<ChunkColumn>, LevelDatError> {
    let radius = radius.max(0);
    let min_x = center.x.saturating_sub(radius);
    let max_x = center.x.saturating_add(radius);
    let min_z = center.z.saturating_sub(radius);
    let max_z = center.z.saturating_add(radius);
    let min_rx = min_x.div_euclid(32);
    let max_rx = max_x.div_euclid(32);
    let min_rz = min_z.div_euclid(32);
    let max_rz = max_z.div_euclid(32);
    let region_dir = region_dir_of(world_dir);
    let mut columns: Vec<ChunkColumn> = Vec::new();
    for rz in min_rz..=max_rz {
        for rx in min_rx..=max_rx {
            let path = region_dir.join(format!("r.{rx}.{rz}.mca"));
            if !path.is_file() {
                continue;
            }
            let bytes =
                std::fs::read(&path).map_err(|err| LevelDatError::Io(err.to_string()))?;
            let region = RegionFile::from_bytes(&bytes)?;
            for slot in region.chunks.iter().flatten() {
                let local_x = (slot.index % 32) as i32;
                let local_z = (slot.index / 32) as i32;
                let chunk_x = rx.wrapping_mul(32).wrapping_add(local_x);
                let chunk_z = rz.wrapping_mul(32).wrapping_add(local_z);
                if !(min_x..=max_x).contains(&chunk_x) || !(min_z..=max_z).contains(&chunk_z) {
                    continue;
                }
                let (column, _era) = ChunkColumn::from_nbt_with_era(&slot.root)?;
                if !(min_x..=max_x).contains(&column.pos.x)
                    || !(min_z..=max_z).contains(&column.pos.z)
                {
                    continue;
                }
                columns.push(column);
            }
        }
    }
    columns.sort_by_key(|column| (column.pos.x, column.pos.z));
    columns.dedup_by_key(|column| (column.pos.x, column.pos.z));
    Ok(columns)
}
