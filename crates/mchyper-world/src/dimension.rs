//! Multi-dimension world discovery, audit, and parallel ticking.
//!
//! A modded server level is not one chunk set: it is an Overworld
//! (`region/`), a Nether (`DIM-1/region`, or a Paper sibling
//! `<level>_nether/DIM-1/region`), an End (`DIM1/region`, or
//! `<level>_the_end/DIM1/region`), and arbitrary mod/datapack
//! dimensions under `dimensions/<namespace>/<name>/region/`.
//! Discovery here is purely structural: any `<ns>:<name>` found on
//! disk becomes a dimension, with zero hardcoded mod names.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::chunk::{ChunkColumn, ChunkStorageEra};
use crate::islands::{ParallelIslandWorld, WorldTickReport};
use crate::mca::RegionFile;

/// One dimension's island world (the existing parallel island ticker).
pub type IslandWorld = ParallelIslandWorld;
/// One tick report for a dimension's island world.
pub type IslandTickReport = WorldTickReport;

/// Canonical dimension identifier `<namespace>:<path>`, e.g.
/// `minecraft:overworld` or any custom `<ns>:<name>` found on disk.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DimensionId {
    /// Resource-key namespace, e.g. `minecraft`.
    pub namespace: String,
    /// Resource-key path, e.g. `the_nether`.
    pub path: String,
}

impl DimensionId {
    /// Creates an id from a namespace and path.
    pub fn new(namespace: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            path: path.into(),
        }
    }

    /// Parses a canonical `namespace:path` id. Returns `None` when
    /// there is no colon or either side is empty.
    pub fn parse(text: &str) -> Option<Self> {
        let (namespace, path) = text.split_once(':')?;
        if namespace.is_empty() || path.is_empty() {
            return None;
        }
        Some(Self::new(namespace, path))
    }

    /// The `minecraft:overworld` id.
    pub fn overworld() -> Self {
        Self::new("minecraft", "overworld")
    }

    /// The `minecraft:the_nether` id.
    pub fn the_nether() -> Self {
        Self::new("minecraft", "the_nether")
    }

    /// The `minecraft:the_end` id.
    pub fn the_end() -> Self {
        Self::new("minecraft", "the_end")
    }

    /// The namespace part of this id.
    pub fn namespace_str(&self) -> &str {
        &self.namespace
    }

    /// The path part of this id.
    pub fn path_str(&self) -> &str {
        &self.path
    }

    /// The canonical `namespace:path` text.
    pub fn as_canonical(&self) -> String {
        format!("{}:{}", self.namespace, self.path)
    }

    fn rank(&self) -> u8 {
        // Canonical vanilla order first (overworld, the_end,
        // the_nether), then every custom dimension.
        if self.namespace == "minecraft" {
            match self.path.as_str() {
                "overworld" => 0,
                "the_end" => 1,
                "the_nether" => 2,
                _ => 3,
            }
        } else {
            3
        }
    }
}

impl fmt::Display for DimensionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.namespace, self.path)
    }
}

impl Ord for DimensionId {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank()
            .cmp(&other.rank())
            .then_with(|| self.namespace.cmp(&other.namespace))
            .then_with(|| self.path.cmp(&other.path))
    }
}

impl PartialOrd for DimensionId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Default for DimensionId {
    fn default() -> Self {
        Self::overworld()
    }
}

impl TryFrom<&str> for DimensionId {
    type Error = io::Error;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        Self::parse(text).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid dimension id {text:?}, expected <namespace>:<path>"),
            )
        })
    }
}

/// One discovered dimension: its id, region directory, and the
/// `.mca` census of that directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DimensionDescriptor {
    /// Canonical dimension identity.
    pub id: DimensionId,
    /// Directory holding this dimension's `.mca` region files.
    pub region_dir: PathBuf,
    /// Number of `.mca` files in `region_dir`.
    pub mca_files: usize,
    /// Total bytes of those `.mca` files.
    pub total_bytes: u64,
}

fn census_region_dir(region_dir: &Path) -> io::Result<(usize, u64)> {
    let mut files = 0usize;
    let mut bytes = 0u64;
    for entry in std::fs::read_dir(region_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "mca") && path.is_file() {
            files += 1;
            if let Ok(metadata) = entry.metadata() {
                bytes = bytes.saturating_add(metadata.len());
            }
        }
    }
    Ok((files, bytes))
}

fn descriptor(id: DimensionId, region_dir: PathBuf) -> Option<DimensionDescriptor> {
    if !region_dir.is_dir() {
        return None;
    }
    let (mca_files, total_bytes) = census_region_dir(&region_dir).ok()?;
    Some(DimensionDescriptor {
        id,
        region_dir,
        mca_files,
        total_bytes,
    })
}

fn sorted_dir_names(dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir()
            && let Some(name) = entry.file_name().to_str().map(ToString::to_string)
        {
            names.push((name, path));
        }
    }
    names.sort();
    Ok(names)
}

fn add_candidate(
    out: &mut Vec<DimensionDescriptor>,
    seen: &mut BTreeSet<DimensionId>,
    id: DimensionId,
    region_dir: PathBuf,
) {
    if seen.contains(&id) {
        return;
    }
    if let Some(found) = descriptor(id.clone(), region_dir) {
        seen.insert(id);
        out.push(found);
    }
}

/// Discovers every dimension of the level rooted at `world_dir`:
/// Overworld (`region/`), Nether (`DIM-1/region` plus an optional
/// Paper sibling `<level>_nether/DIM-1/region`), End (`DIM1/region`
/// plus `<level>_the_end/DIM1/region`), and all custom dimensions
/// under `dimensions/<ns>/<dim>/region`.
///
/// The result is in canonical order: `minecraft:overworld`,
/// `minecraft:the_end`, `minecraft:the_nether`, then custom
/// dimensions sorted by `namespace:path`. Read-only: this never
/// creates or modifies anything inside `world_dir`.
pub fn discover_dimensions(world_dir: &Path) -> io::Result<Vec<DimensionDescriptor>> {
    if !world_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("world directory {} does not exist", world_dir.display()),
        ));
    }
    let mut out: Vec<DimensionDescriptor> = Vec::new();
    let mut seen: BTreeSet<DimensionId> = BTreeSet::new();

    add_candidate(
        &mut out,
        &mut seen,
        DimensionId::overworld(),
        world_dir.join("region"),
    );
    add_candidate(
        &mut out,
        &mut seen,
        DimensionId::the_nether(),
        world_dir.join("DIM-1").join("region"),
    );
    add_candidate(
        &mut out,
        &mut seen,
        DimensionId::the_end(),
        world_dir.join("DIM1").join("region"),
    );

    // Paper-style siblings of the level directory itself:
    // `<level>_nether/DIM-1/region` and `<level>_the_end/DIM1/region`
    // next to `world_dir`, plus the `<level>_nether/region` shape
    // used when each dimension is its own level directory.
    if let (Some(parent), Some(level)) = (
        world_dir.parent(),
        world_dir.file_name().and_then(|name| name.to_str()),
    ) {
        let nether_level = parent.join(format!("{level}_nether"));
        add_candidate(
            &mut out,
            &mut seen,
            DimensionId::the_nether(),
            nether_level.join("DIM-1").join("region"),
        );
        add_candidate(
            &mut out,
            &mut seen,
            DimensionId::the_nether(),
            nether_level.join("region"),
        );
        let end_level = parent.join(format!("{level}_the_end"));
        add_candidate(
            &mut out,
            &mut seen,
            DimensionId::the_end(),
            end_level.join("DIM1").join("region"),
        );
        add_candidate(
            &mut out,
            &mut seen,
            DimensionId::the_end(),
            end_level.join("region"),
        );
    }

    // Sibling-shaped directories nested inside the level directory.
    for (name, path) in sorted_dir_names(world_dir)? {
        if name.ends_with("_nether") {
            add_candidate(
                &mut out,
                &mut seen,
                DimensionId::the_nether(),
                path.join("DIM-1").join("region"),
            );
            add_candidate(
                &mut out,
                &mut seen,
                DimensionId::the_nether(),
                path.join("region"),
            );
        } else if name.ends_with("_the_end") {
            add_candidate(
                &mut out,
                &mut seen,
                DimensionId::the_end(),
                path.join("DIM1").join("region"),
            );
            add_candidate(
                &mut out,
                &mut seen,
                DimensionId::the_end(),
                path.join("region"),
            );
        }
    }

    // Every custom mod/datapack dimension on disk.
    for (namespace, namespace_dir) in sorted_dir_names(&world_dir.join("dimensions"))? {
        for (dim, dim_dir) in sorted_dir_names(&namespace_dir)? {
            add_candidate(
                &mut out,
                &mut seen,
                DimensionId::new(namespace.clone(), dim),
                dim_dir.join("region"),
            );
        }
    }

    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// Audit outcome for one dimension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DimensionAuditReport {
    /// Canonical dimension identity.
    pub id: DimensionId,
    /// Region directory audited.
    pub region_dir: PathBuf,
    /// `.mca` files in the region directory.
    pub mca_files: usize,
    /// Total `.mca` bytes in the region directory.
    pub total_bytes: u64,
    /// Chunks decoded through the universal multi-era decoder.
    pub chunks_decoded: usize,
    /// Total sections across decoded chunks.
    pub sections: usize,
    /// Total non-air blocks across decoded sections.
    pub non_air_blocks: u64,
    /// First detected storage era (1.7.10-26.3), if any chunk decoded.
    pub era: Option<ChunkStorageEra>,
    /// Every distinct era detected in this dimension, sorted.
    pub eras: Vec<ChunkStorageEra>,
    /// Non-empty chunks (or region files) that failed to decode.
    pub failures: usize,
    /// Failure messages, one per failure.
    pub errors: Vec<String>,
}

impl DimensionAuditReport {
    /// Whether this dimension decoded with zero failures.
    pub fn is_clean(&self) -> bool {
        self.failures == 0
    }
}

/// Audit outcome for a whole multi-dimension world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiDimAuditReport {
    /// Level directory audited.
    pub world_dir: PathBuf,
    /// Per-dimension reports, in canonical dimension order.
    pub dimensions: Vec<DimensionAuditReport>,
    /// Total chunks decoded across all dimensions.
    pub chunks_decoded: usize,
    /// Total sections across all dimensions.
    pub sections: usize,
    /// Total non-air blocks across all dimensions.
    pub non_air_blocks: u64,
    /// Total decode failures across all dimensions.
    pub failures: usize,
}

/// Alias spelling of [`MultiDimAuditReport`].
pub type MultiDimensionAuditReport = MultiDimAuditReport;

impl MultiDimAuditReport {
    /// Total chunks decoded across all dimensions.
    pub fn total_chunks_decoded(&self) -> usize {
        self.chunks_decoded
    }

    /// Whether every dimension decoded with zero failures.
    pub fn is_clean(&self) -> bool {
        self.failures == 0
    }

    /// The report for one dimension, if it was discovered.
    pub fn dimension(&self, id: &DimensionId) -> Option<&DimensionAuditReport> {
        self.dimensions.iter().find(|dim| &dim.id == id)
    }
}

fn sorted_mca_files(region_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(region_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "mca") && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Audits every discovered dimension of `world_dir`: opens each
/// dimension's `.mca` regions with [`RegionFile`] and decodes up to
/// `max_chunks_per_dim` chunks per dimension through the universal
/// multi-era [`ChunkColumn::from_nbt_with_era`] (1.7.10-26.3).
/// The per-dimension budget is spread across that dimension's
/// region files so an alphabetically-first file of distant all-air
/// chunks cannot starve the generated regions near spawn. Any
/// non-empty chunk that fails to decode counts as a failure —
/// callers must treat `failures > 0` as a hard audit failure.
pub fn audit_multi_dimension_world(
    world_dir: &Path,
    max_chunks_per_dim: usize,
) -> io::Result<MultiDimAuditReport> {
    let descriptors = discover_dimensions(world_dir)?;
    let mut dimensions = Vec::with_capacity(descriptors.len());
    let mut total = MultiDimAuditReport {
        world_dir: world_dir.to_path_buf(),
        dimensions: Vec::new(),
        chunks_decoded: 0,
        sections: 0,
        non_air_blocks: 0,
        failures: 0,
    };

    for descriptor in &descriptors {
        let mut report = DimensionAuditReport {
            id: descriptor.id.clone(),
            region_dir: descriptor.region_dir.clone(),
            mca_files: descriptor.mca_files,
            total_bytes: descriptor.total_bytes,
            chunks_decoded: 0,
            sections: 0,
            non_air_blocks: 0,
            era: None,
            eras: Vec::new(),
            failures: 0,
            errors: Vec::new(),
        };
        let mut seen_eras: BTreeSet<&'static str> = BTreeSet::new();
        let mca_paths = sorted_mca_files(&descriptor.region_dir)?;
        let per_file_cap = max_chunks_per_dim.div_ceil(mca_paths.len().max(1));
        'files: for path in &mca_paths {
            let mut file_chunks = 0usize;
            let bytes = match std::fs::read(path) {
                Ok(bytes) => bytes,
                Err(err) => {
                    report.failures += 1;
                    report
                        .errors
                        .push(format!("{}: read failed: {err}", path.display()));
                    continue;
                }
            };
            let region = match RegionFile::from_bytes(&bytes) {
                Ok(region) => region,
                Err(err) => {
                    report.failures += 1;
                    report
                        .errors
                        .push(format!("{}: region parse failed: {err}", path.display()));
                    continue;
                }
            };
            for chunk in region.chunks.iter().flatten() {
                if report.chunks_decoded >= max_chunks_per_dim {
                    break 'files;
                }
                if file_chunks >= per_file_cap {
                    break;
                }
                match ChunkColumn::from_nbt_with_era(&chunk.root) {
                    Ok((column, era)) => {
                        if report.era.is_none() {
                            report.era = Some(era);
                        }
                        if seen_eras.insert(era.as_str()) {
                            report.eras.push(era);
                        }
                        report.chunks_decoded += 1;
                        file_chunks += 1;
                        report.sections += column.sections.len();
                        report.non_air_blocks += u64::from(
                            column
                                .sections
                                .iter()
                                .map(|section| u32::from(section.non_air_count))
                                .sum::<u32>(),
                        );
                    }
                    Err(err) => {
                        report.failures += 1;
                        report.errors.push(format!(
                            "{} chunk {}: decode failed: {err}",
                            path.display(),
                            chunk.index
                        ));
                    }
                }
                if report.chunks_decoded >= max_chunks_per_dim {
                    break 'files;
                }
            }
        }
        report.eras.sort_by_key(|era| era.as_str());
        total.chunks_decoded += report.chunks_decoded;
        total.sections += report.sections;
        total.non_air_blocks += report.non_air_blocks;
        total.failures += report.failures;
        dimensions.push(report);
    }
    total.dimensions = dimensions;
    Ok(total)
}

/// Cross-dimension ticker: one [`IslandWorld`] per dimension, ticked
/// sequentially or concurrently across dimensions. Dimensions never
/// share locks or state, so parallel ticking is bit-identical to
/// sequential ticking of the same starting worlds.
#[derive(Debug, Clone, Default)]
pub struct ParallelDimensionTicker {
    /// Dimension worlds by canonical id, in canonical order.
    pub dimensions: BTreeMap<DimensionId, IslandWorld>,
}

impl ParallelDimensionTicker {
    /// Builds a ticker from dimension worlds.
    pub fn new(dimensions: BTreeMap<DimensionId, IslandWorld>) -> Self {
        Self { dimensions }
    }

    /// An empty ticker.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Registers (or replaces) one dimension's world.
    pub fn add_dimension(&mut self, id: DimensionId, world: IslandWorld) {
        self.dimensions.insert(id, world);
    }

    /// Registers (or replaces) one dimension's world.
    pub fn insert(&mut self, id: DimensionId, world: IslandWorld) -> Option<IslandWorld> {
        self.dimensions.insert(id, world)
    }

    /// The world of one dimension, if registered.
    pub fn get(&self, id: &DimensionId) -> Option<&IslandWorld> {
        self.dimensions.get(id)
    }

    /// The mutable world of one dimension, if registered.
    pub fn get_mut(&mut self, id: &DimensionId) -> Option<&mut IslandWorld> {
        self.dimensions.get_mut(id)
    }

    /// Number of registered dimensions.
    pub fn len(&self) -> usize {
        self.dimensions.len()
    }

    /// Whether no dimension is registered.
    pub fn is_empty(&self) -> bool {
        self.dimensions.is_empty()
    }

    /// Exact total item count across every dimension.
    pub fn total_items(&self) -> u64 {
        self.dimensions.values().map(IslandWorld::total_items).sum()
    }

    /// Verifies every dimension's island invariants and conservation.
    pub fn check_invariants(&self) -> Result<(), String> {
        for (id, world) in &self.dimensions {
            world
                .check_invariants()
                .map_err(|e| format!("dimension {id}: {e}"))?;
        }
        Ok(())
    }

    /// Ticks every dimension `ticks` times on the calling thread, in
    /// canonical dimension order. Returns the per-tick reports.
    pub fn tick_all_sequential(
        &mut self,
        ticks: u64,
    ) -> BTreeMap<DimensionId, Vec<IslandTickReport>> {
        let mut out = BTreeMap::new();
        for (id, world) in &mut self.dimensions {
            let mut reports = Vec::with_capacity(usize::try_from(ticks).unwrap_or(usize::MAX));
            for _ in 0..ticks {
                reports.push(world.step_sequential());
            }
            out.insert(id.clone(), reports);
        }
        out
    }

    /// Ticks every dimension `ticks` times concurrently across
    /// `std::thread::scope`, with zero locks between dimensions.
    /// Bit-identical reports and final state to
    /// [`ParallelDimensionTicker::tick_all_sequential`].
    pub fn tick_all_parallel(
        &mut self,
        ticks: u64,
    ) -> BTreeMap<DimensionId, Vec<IslandTickReport>> {
        let entries: Vec<(&DimensionId, &mut IslandWorld)> =
            self.dimensions.iter_mut().collect();
        let results: Vec<(DimensionId, Vec<IslandTickReport>)> =
            std::thread::scope(|scope| {
                let handles: Vec<_> = entries
                    .into_iter()
                    .map(|(id, world)| {
                        scope.spawn(move || {
                            let mut reports =
                                Vec::with_capacity(usize::try_from(ticks).unwrap_or(usize::MAX));
                            for _ in 0..ticks {
                                reports.push(IslandWorld::step_parallel(world));
                            }
                            (id.clone(), reports)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| handle.join().expect("dimension worker panicked"))
                    .collect()
            });
        results.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimension_id_canonical_order_and_parse() {
        let mut ids = [
            DimensionId::new("custom_ns", "mining_dim"),
            DimensionId::the_nether(),
            DimensionId::overworld(),
            DimensionId::the_end(),
            DimensionId::new("aaa", "alpha"),
        ];
        ids.sort();
        let text: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        assert_eq!(
            text,
            [
                "minecraft:overworld",
                "minecraft:the_end",
                "minecraft:the_nether",
                "aaa:alpha",
                "custom_ns:mining_dim",
            ]
        );
        assert_eq!(
            DimensionId::parse("custom_ns:mining_dim"),
            Some(DimensionId::new("custom_ns", "mining_dim"))
        );
        assert_eq!(DimensionId::parse("nocolon"), None);
        assert_eq!(DimensionId::parse(":path"), None);
        assert_eq!(DimensionId::parse("ns:"), None);
        assert_eq!(
            DimensionId::try_from("minecraft:the_end").expect("parse"),
            DimensionId::the_end()
        );
    }

}
