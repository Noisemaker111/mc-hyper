//! Transactional multi-dimension Copy-on-Write (CoW) world save coordinator.
//!
//! Unifies surgical block-state flushing ([`flush_mutations_cow`]), surgical
//! block-entity flushing ([`flush_block_entities_cow`]), and atomic playerdata
//! persistence ([`PlayerSave::save_atomic`]) across Overworld, Nether, End,
//! and custom datapack/mod dimensions under one deterministic, fail-closed API.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use mchyper_core::BlockPos;

use crate::block_entities::{BlockEntityError, BlockEntityRecord, flush_block_entities_cow};
use crate::chunk_save::{BlockMutation, ChunkSaveError, flush_mutations_cow};
use crate::dimension::DimensionId;
use crate::playerdata::{PlayerDataError, PlayerSave};

/// Pending block-state mutations and block-entity updates for one dimension.
#[derive(Debug, Clone, PartialEq)]
pub struct DimensionSaveBatch {
    /// Target dimension identity (e.g. `minecraft:overworld`, `custom_ns:mining_dim`).
    pub dimension: DimensionId,
    /// Block-state mutations to flush via [`flush_mutations_cow`].
    pub block_mutations: Vec<BlockMutation>,
    /// Block-entity records to flush via [`flush_block_entities_cow`].
    pub block_entity_updates: Vec<BlockEntityRecord>,
}

/// One player save entry keyed by its dashed UUID filename stem (`<uuid_dashed>.dat`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSaveEntry {
    /// Dashed UUID filename stem; strictly validated against path traversal.
    pub uuid_dashed: String,
    /// Player save payload to flush via [`PlayerSave::save_atomic`].
    pub save: PlayerSave,
}

/// Multi-dimension, multi-player Copy-on-Write world save request.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldSaveRequest {
    /// Root world save directory containing `region/`, `DIM-1/`, `DIM1/`, `dimensions/`, and `playerdata/`.
    pub world_dir: PathBuf,
    /// Per-dimension block mutations and block-entity updates.
    pub dimensions: Vec<DimensionSaveBatch>,
    /// Player saves to write into `world_dir/playerdata/<uuid_dashed>.dat`.
    pub players: Vec<PlayerSaveEntry>,
}

/// Aggregate receipt returned by [`flush_world_atomic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorldSaveReport {
    /// Number of distinct non-empty dimensions flushed.
    pub dimensions_flushed: usize,
    /// Total `.mca` region file atomic writes performed.
    pub region_files_written: usize,
    /// Total chunk slots patched across all flushes.
    pub chunks_modified: usize,
    /// Total block mutations applied across all dimensions.
    pub blocks_mutated: usize,
    /// Total block-entity updates applied across all dimensions.
    pub block_entities_updated: usize,
    /// Number of player `.dat` files atomically saved.
    pub players_saved: usize,
    /// Wall-clock duration of the coordinated flush in milliseconds.
    pub elapsed_ms: u64,
}

/// Why coordinated CoW world saving failed. Pre-flight validation fails closed before writing any file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveCoordinatorError {
    /// Caller supplied unsafe or malformed input (such as path traversal in `uuid_dashed` or `DimensionId`).
    InvalidInput(String),
    /// Filesystem I/O failed.
    Io(String),
    /// Target dimension's region directory does not exist on disk.
    RegionDirNotFound {
        /// Dimension whose region directory was missing.
        dimension: DimensionId,
        /// Expected region directory path.
        region_dir: PathBuf,
    },
    /// Block-mutation CoW flush failed.
    ChunkSave(ChunkSaveError),
    /// Block-entity CoW flush failed.
    BlockEntity(BlockEntityError),
    /// Playerdata atomic save failed.
    PlayerData(PlayerDataError),
}

impl fmt::Display for SaveCoordinatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "invalid world save input: {msg}"),
            Self::Io(msg) => write!(f, "world save io failed: {msg}"),
            Self::RegionDirNotFound {
                dimension,
                region_dir,
            } => write!(
                f,
                "region directory for dimension {dimension} does not exist: {}",
                region_dir.display()
            ),
            Self::ChunkSave(err) => write!(f, "{err}"),
            Self::BlockEntity(err) => write!(f, "{err}"),
            Self::PlayerData(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for SaveCoordinatorError {}

impl From<ChunkSaveError> for SaveCoordinatorError {
    fn from(err: ChunkSaveError) -> Self {
        Self::ChunkSave(err)
    }
}

impl From<BlockEntityError> for SaveCoordinatorError {
    fn from(err: BlockEntityError) -> Self {
        Self::BlockEntity(err)
    }
}

impl From<PlayerDataError> for SaveCoordinatorError {
    fn from(err: PlayerDataError) -> Self {
        Self::PlayerData(err)
    }
}

/// Stateless entry point for deterministic, fail-closed multi-dimension CoW world saves.
#[derive(Debug, Default, Clone, Copy)]
pub struct WorldSaveCoordinator;

impl WorldSaveCoordinator {
    /// Flushes every dimension batch and player save in `req` atomically in deterministic order.
    pub fn flush_world_atomic(
        req: &WorldSaveRequest,
    ) -> Result<WorldSaveReport, SaveCoordinatorError> {
        flush_world_atomic(req)
    }
}

/// Resolves a [`DimensionId`] to its `.mca` region directory under `world_dir`.
///
/// Validates both `namespace` and `path` against path traversal before joining:
/// - `minecraft:overworld` -> `world_dir/region` (or `world_dir/dimensions/minecraft/overworld/region` for 26.x)
/// - `minecraft:the_nether` -> `world_dir/DIM-1/region` (or `world_dir/dimensions/minecraft/the_nether/region`)
/// - `minecraft:the_end` -> `world_dir/DIM1/region` (or `world_dir/dimensions/minecraft/the_end/region`)
/// - `<ns>:<name>` -> `world_dir/dimensions/<ns>/<name>/region`
pub fn resolve_dimension_region_dir(
    world_dir: &Path,
    dim: &DimensionId,
) -> Result<PathBuf, SaveCoordinatorError> {
    validate_safe_segment(&dim.namespace, "dimension.namespace")?;
    validate_safe_segment(&dim.path, "dimension.path")?;

    if dim.namespace == "minecraft" {
        match dim.path.as_str() {
            "overworld" => {
                let classic = world_dir.join("region");
                if classic.is_dir() {
                    return Ok(classic);
                }
                let modern = world_dir
                    .join("dimensions")
                    .join("minecraft")
                    .join("overworld")
                    .join("region");
                if modern.is_dir() {
                    return Ok(modern);
                }
                return Ok(classic);
            }
            "the_nether" => {
                let classic = world_dir.join("DIM-1").join("region");
                if classic.is_dir() {
                    return Ok(classic);
                }
                let modern = world_dir
                    .join("dimensions")
                    .join("minecraft")
                    .join("the_nether")
                    .join("region");
                if modern.is_dir() {
                    return Ok(modern);
                }
                return Ok(classic);
            }
            "the_end" => {
                let classic = world_dir.join("DIM1").join("region");
                if classic.is_dir() {
                    return Ok(classic);
                }
                let modern = world_dir
                    .join("dimensions")
                    .join("minecraft")
                    .join("the_end")
                    .join("region");
                if modern.is_dir() {
                    return Ok(modern);
                }
                return Ok(classic);
            }
            _ => {}
        }
    }

    Ok(world_dir
        .join("dimensions")
        .join(&dim.namespace)
        .join(&dim.path)
        .join("region"))
}

/// Validates that `segment` is a single safe path component with no traversal (`..`, `/`, `\`, `:`, `\0`).
fn validate_safe_segment(segment: &str, field_name: &str) -> Result<(), SaveCoordinatorError> {
    if segment.is_empty()
        || segment == "."
        || segment.contains("..")
        || segment.contains('/')
        || segment.contains('\\')
        || segment.contains(':')
        || segment.contains('\0')
    {
        return Err(SaveCoordinatorError::InvalidInput(format!(
            "{field_name} contains unsafe or empty path segment: {segment:?}"
        )));
    }
    let mut components = Path::new(segment).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(SaveCoordinatorError::InvalidInput(format!(
            "{field_name} is not a single normal path component: {segment:?}"
        ))),
    }
}

struct PreparedDimension<'a> {
    region_dir: PathBuf,
    block_mutations: Vec<&'a BlockMutation>,
    block_entity_updates: Vec<&'a BlockEntityRecord>,
}

fn region_coords_of(pos: BlockPos) -> (i32, i32) {
    let chunk = pos.chunk();
    (chunk.x.div_euclid(32), chunk.z.div_euclid(32))
}

/// Atomically flushes block mutations, block-entity updates, and player saves across all
/// requested dimensions in deterministic sorted order.
///
/// Fails closed on any invalid input (including path traversal in `uuid_dashed` or
/// `DimensionId`), missing world/region directories, missing target `.mca` files, or
/// malformed player NBT *before* writing any file to disk.
pub fn flush_world_atomic(req: &WorldSaveRequest) -> Result<WorldSaveReport, SaveCoordinatorError> {
    let started = Instant::now();

    if !req.world_dir.is_dir() {
        return Err(SaveCoordinatorError::InvalidInput(format!(
            "world directory does not exist: {}",
            req.world_dir.display()
        )));
    }

    // 1. Pre-flight validate all players before touching disk.
    let mut sorted_players: Vec<&PlayerSaveEntry> = Vec::with_capacity(req.players.len());
    for entry in &req.players {
        validate_safe_segment(&entry.uuid_dashed, "player.uuid_dashed")?;
        entry.save.apply_to_root_and_encode_gzip()?;
        sorted_players.push(entry);
    }
    sorted_players.sort_by(|a, b| a.uuid_dashed.cmp(&b.uuid_dashed));

    let playerdata_dir = req.world_dir.join("playerdata");
    if !sorted_players.is_empty() && playerdata_dir.exists() && !playerdata_dir.is_dir() {
        return Err(SaveCoordinatorError::Io(format!(
            "playerdata path exists and is not a directory: {}",
            playerdata_dir.display()
        )));
    }

    // 2. Pre-flight validate and group dimensions in canonical DimensionId order.
    let mut grouped_dims: BTreeMap<DimensionId, PreparedDimension<'_>> = BTreeMap::new();
    for batch in &req.dimensions {
        let region_dir = resolve_dimension_region_dir(&req.world_dir, &batch.dimension)?;
        let entry = grouped_dims
            .entry(batch.dimension.clone())
            .or_insert_with(|| PreparedDimension {
                region_dir,
                block_mutations: Vec::new(),
                block_entity_updates: Vec::new(),
            });
        entry.block_mutations.extend(batch.block_mutations.iter());
        entry
            .block_entity_updates
            .extend(batch.block_entity_updates.iter());
    }

    for (dim, prep) in &grouped_dims {
        if prep.block_mutations.is_empty() && prep.block_entity_updates.is_empty() {
            continue;
        }
        if !prep.region_dir.is_dir() {
            return Err(SaveCoordinatorError::RegionDirNotFound {
                dimension: dim.clone(),
                region_dir: prep.region_dir.clone(),
            });
        }
        let mut needed_regions: BTreeSet<(i32, i32)> = BTreeSet::new();
        for m in &prep.block_mutations {
            needed_regions.insert(region_coords_of(m.pos));
        }
        for be in &prep.block_entity_updates {
            needed_regions.insert(region_coords_of(be.pos));
        }
        for (rx, rz) in needed_regions {
            let mca_path = prep.region_dir.join(format!("r.{rx}.{rz}.mca"));
            if !mca_path.is_file() {
                return Err(ChunkSaveError::RegionNotFound(mca_path).into());
            }
        }
    }

    // 3. Execute surgical CoW flushes per dimension in deterministic sorted order.
    let mut report = WorldSaveReport::default();
    for prep in grouped_dims.into_values() {
        if prep.block_mutations.is_empty() && prep.block_entity_updates.is_empty() {
            continue;
        }

        let mutations: Vec<BlockMutation> =
            prep.block_mutations.into_iter().cloned().collect();
        let block_receipt = flush_mutations_cow(&prep.region_dir, &mutations)?;

        let updates: Vec<BlockEntityRecord> =
            prep.block_entity_updates.into_iter().cloned().collect();
        let be_receipt = flush_block_entities_cow(&prep.region_dir, &updates)?;

        report.dimensions_flushed += 1;
        report.region_files_written +=
            block_receipt.region_files_written + be_receipt.region_files_written;
        report.chunks_modified += block_receipt.chunks_modified + be_receipt.chunks_modified;
        report.blocks_mutated += block_receipt.blocks_mutated;
        report.block_entities_updated += be_receipt.block_entities_updated;
    }

    // 4. Flush players atomically into world_dir/playerdata/<uuid_dashed>.dat.
    if !sorted_players.is_empty() {
        std::fs::create_dir_all(&playerdata_dir)
            .map_err(|err| SaveCoordinatorError::Io(err.to_string()))?;
        for entry in sorted_players {
            let target_path = playerdata_dir.join(format!("{}.dat", entry.uuid_dashed));
            entry.save.save_atomic(&target_path)?;
            report.players_saved += 1;
        }
    }

    report.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(report)
}
