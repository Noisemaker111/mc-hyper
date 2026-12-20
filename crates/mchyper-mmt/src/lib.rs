//! Server Map rows for MC Hyper: one row per known structural shape, the
//! fix family proven for it, and the IR result type the row claims.
//! Matching is fail-closed by construction: a disabled row, an `Unknown`
//! family, or a zero shape hash never matches anything, and a non-zero
//! row only matches a byte-identical candidate shape.

pub mod access_widener;
pub mod auto_map;
pub mod bundle;
pub mod coexist;
pub mod content_registry;
pub mod dep_graph;
pub mod events;
pub mod f2345;
pub mod f6_to_f12;
pub mod item_limits;
pub mod kubejs_recipes;
pub mod loader;
pub mod map_jsonl;
pub mod mixin;
pub mod neoforge_discovery;
pub mod network;
pub mod optimize;
pub mod pack_config;
pub mod pack_import;
pub mod pack_pipeline;
pub mod plugin_bridge;

pub use mmt_layer::sha256::sha256_hex;

/// Load the same version graph and knowledge as Horizon with server cache isolation.
pub fn load_server_layer(
    root: Option<&std::path::Path>,
) -> Result<mmt_layer::MmtSnapshot, mmt_layer::MmtError> {
    mmt_layer::MmtSnapshot::load(
        mmt_layer::MmtRoot::discover(root)?,
        mmt_layer::RuntimeSide::Server,
    )
}

use mchyper_core::ShapeHash;
pub use mchyper_ir::IrType;

/// The optimization family a Server Map row applies to one shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FixFamily {
    /// No proven fix. Matches nothing, ever.
    #[default]
    Unknown,
    /// Run the method exactly as compiled (stock bytecode).
    Stock,
    /// Replace the shape with a vectorized pure-Rust kernel.
    Vectorized,
    /// Replace the shape with a batched JNI kernel.
    BatchedJni,
    /// F1: linear list membership converted to indexed lookup.
    F1IndexedList,
    /// F2: recursive worklist converted to an explicit worklist.
    F2Worklist,
    /// F3: repeated notifications coalesced.
    F3NotifyCoalesce,
    /// F4: repeated slot scans replaced with a direct scan.
    F4SlotScan,
    /// F5: unchanged inventories/redstone sleep until a version bump.
    F5SleepOnUnchanged,
    /// F6: section-palette bitmask skip for volume scanners.
    F6SectionBitmask,
    /// F7: incremental storage-grid delta index.
    F7StorageDelta,
    /// F8: flat SoA kinetic/belt contraption ticker.
    F8SoaKinetic,
    /// F9: spatial hash grid entity query.
    F9SpatialGrid,
    /// F10: trapped-mob pathfinding backoff.
    F10PathBackoff,
    /// F11: hash-indexed recipe lookup.
    F11RecipeIndex,
    /// F12: value-type scalarization (IR identity/CSE) pass.
    F12Scalarize,
}

impl FixFamily {
    /// Whether this family carries a proven optimization. `Unknown` (and
    /// only `Unknown`) does not.
    pub const fn is_proven(&self) -> bool {
        !matches!(self, Self::Unknown)
    }
}

/// One Server Map row: the shape it covers, the fix family proven for
/// that shape, and the IR type the lifted function's result must have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerMapRow {
    /// Row id within its corpus.
    pub id: u64,
    /// Structural hash of the shape this row covers.
    pub shape: ShapeHash,
    /// The fix family proven for this shape.
    pub family: FixFamily,
    /// IR type the row's function must return.
    pub result_type: IrType,
    /// Whether the row is currently enabled. Disabled rows never match.
    pub enabled: bool,
}

impl ServerMapRow {
    /// Creates an enabled row.
    pub const fn new(id: u64, shape: ShapeHash, family: FixFamily, result_type: IrType) -> Self {
        Self {
            id,
            shape,
            family,
            result_type,
            enabled: true,
        }
    }

    /// Fail-closed shape match: the row must be enabled, its family must
    /// be proven, its stored shape must be non-zero, and the candidate
    /// must be byte-identical to the stored shape.
    pub fn matches_shape(&self, candidate: &ShapeHash) -> bool {
        self.enabled && self.family.is_proven() && !self.shape.is_zero() && &self.shape == candidate
    }
}

/// Free-function form of [`ServerMapRow::matches_shape`], for call sites
/// that hold a row and a candidate shape as plain values.
pub fn matches_shape(row: &ServerMapRow, candidate: &ShapeHash) -> bool {
    row.matches_shape(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(family: FixFamily) -> ServerMapRow {
        ServerMapRow::new(7, ShapeHash::new([3; 8]), family, IrType::I32)
    }

    #[test]
    fn exact_shape_matches_a_proven_enabled_row() {
        let candidate = ShapeHash::new([3; 8]);
        assert!(row(FixFamily::Vectorized).matches_shape(&candidate));
        assert!(matches_shape(&row(FixFamily::BatchedJni), &candidate));
        assert!(row(FixFamily::Stock).matches_shape(&candidate));
    }

    #[test]
    fn different_shape_never_matches() {
        assert!(!row(FixFamily::Vectorized).matches_shape(&ShapeHash::new([4; 8])));
    }

    #[test]
    fn unknown_family_and_disabled_rows_fail_closed() {
        let candidate = ShapeHash::new([3; 8]);
        assert!(!row(FixFamily::Unknown).matches_shape(&candidate));
        let mut disabled = row(FixFamily::Vectorized);
        disabled.enabled = false;
        assert!(!disabled.matches_shape(&candidate));
    }

    #[test]
    fn zero_shapes_never_match_even_when_equal() {
        let zero_row = ServerMapRow::new(1, ShapeHash::ZERO, FixFamily::Vectorized, IrType::Void);
        assert!(!zero_row.matches_shape(&ShapeHash::ZERO));
        assert!(!row(FixFamily::Vectorized).matches_shape(&ShapeHash::ZERO));
    }

    #[test]
    fn row_carries_id_family_and_result_type() {
        let r = row(FixFamily::Vectorized);
        assert_eq!(r.id, 7);
        assert_eq!(r.family, FixFamily::Vectorized);
        assert_eq!(r.result_type, IrType::I32);
        assert!(r.family.is_proven());
        assert!(!FixFamily::Unknown.is_proven());
    }
}
