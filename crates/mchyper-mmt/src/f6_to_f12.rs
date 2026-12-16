//! F6–F12 structural optimization engines: section-palette bitmask
//! skip, incremental storage-grid deltas, flat SoA belt ticking,
//! spatial-hash entity queries, trapped-mob pathfinding backoff,
//! hash-indexed recipe lookup, and IR scalarization. Each engine
//! ships its exact unoptimized reference model for differential
//! parity proofs. Purely structural — no mod, class, or item names.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use mchyper_ir::{IrFunc, IrInst, IrOp, IrType, IrValue};

/// Canonical F6 host hook: section-palette bitmask scan.
pub const HOOK_F6_SCAN_SECTION: u32 = 406;
/// Canonical F7 host hook: incremental storage-grid delta.
pub const HOOK_F7_GRID_DELTA: u32 = 407;
/// Canonical F8 host hook: SoA belt ticker.
pub const HOOK_F8_TICK_BELTS: u32 = 408;
/// Canonical F9 host hook: spatial-grid AABB query.
pub const HOOK_F9_QUERY_AABB: u32 = 409;
/// Canonical F10 host hook: trapped-mob path step.
pub const HOOK_F10_PATH_STEP: u32 = 410;
/// Canonical F11 host hook: indexed recipe match.
pub const HOOK_F11_MATCH_RECIPE: u32 = 411;
/// Canonical F12 host hook: IR scalarization pass.
pub const HOOK_F12_SCALARIZE: u32 = 412;

// ---------------------------------------------------------------- F6

/// 24 sections of 16×16×16 blocks, each with a `u64` palette bitmask
/// (`bit k` set iff block id `k`, `0..64`, exists in the section).
/// The mask is maintained exactly and incrementally from per-section
/// id counts, so `scan_matching_fast` can skip a 4,096-block section
/// whose mask is disjoint from the target mask in one check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionBitmaskScanner {
    blocks: Vec<u32>,
    counts: Vec<[u16; 64]>,
    masks: Vec<u64>,
    /// Blocks inspected by the most recent fast scan.
    pub blocks_examined_last_scan: usize,
    /// Blocks inspected by the most recent naive scan.
    pub naive_blocks_examined_last_scan: usize,
}

/// Number of sections held by a [`SectionBitmaskScanner`].
pub const F6_SECTIONS: usize = 24;
/// Blocks per section (16×16×16).
pub const F6_SECTION_BLOCKS: usize = 4096;

impl SectionBitmaskScanner {
    /// 24 all-air (`id 0`) sections.
    pub fn new() -> Self {
        let mut s = Self {
            blocks: vec![0; F6_SECTIONS * F6_SECTION_BLOCKS],
            counts: vec![[0u16; 64]; F6_SECTIONS],
            masks: vec![0; F6_SECTIONS],
            blocks_examined_last_scan: 0,
            naive_blocks_examined_last_scan: 0,
        };
        for sec in 0..F6_SECTIONS {
            s.counts[sec][0] = F6_SECTION_BLOCKS as u16;
            s.masks[sec] = 1;
        }
        s
    }

    /// Total blocks across all sections (98,304).
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// Section index of a global block index (None when out of range).
    pub fn section_of(index: usize) -> Option<usize> {
        (index < F6_SECTIONS * F6_SECTION_BLOCKS).then_some(index / F6_SECTION_BLOCKS)
    }

    /// Block id at a global index (None when out of range).
    pub fn get_block(&self, index: usize) -> Option<u32> {
        self.blocks.get(index).copied()
    }

    /// Palette bitmask of `section` (0 when out of range).
    pub fn section_mask(&self, section: usize) -> u64 {
        self.masks.get(section).copied().unwrap_or(0)
    }

    /// Sets the block at global `index` to `id` (`< 64`), updating the
    /// section's palette mask exactly. Returns false (no change) when
    /// out of range or `id >= 64`.
    pub fn set_block(&mut self, index: usize, id: u32) -> bool {
        if id >= 64 || index >= self.blocks.len() {
            return false;
        }
        let old = self.blocks[index];
        if old == id {
            return true;
        }
        let sec = index / F6_SECTION_BLOCKS;
        self.blocks[index] = id;
        self.counts[sec][old as usize] -= 1;
        if self.counts[sec][old as usize] == 0 {
            self.masks[sec] &= !(1u64 << old);
        }
        self.counts[sec][id as usize] += 1;
        self.masks[sec] |= 1u64 << id;
        true
    }

    /// Fast scan: skips every section with `(mask & target) == 0`
    /// without touching its blocks; returns global indices whose id
    /// bit is in `target_mask`, in index order.
    pub fn scan_matching_fast(&mut self, target_mask: u64) -> Vec<usize> {
        let mut out = Vec::new();
        let mut examined = 0usize;
        for sec in 0..F6_SECTIONS {
            if self.masks[sec] & target_mask == 0 {
                continue;
            }
            let base = sec * F6_SECTION_BLOCKS;
            for off in 0..F6_SECTION_BLOCKS {
                examined += 1;
                let id = self.blocks[base + off];
                if target_mask & (1u64 << id) != 0 {
                    out.push(base + off);
                }
            }
        }
        self.blocks_examined_last_scan = examined;
        out
    }

    /// Unoptimized reference: checks all 98,304 blocks.
    pub fn scan_matching_naive(&mut self, target_mask: u64) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, &id) in self.blocks.iter().enumerate() {
            if target_mask & (1u64 << id) != 0 {
                out.push(i);
            }
        }
        self.naive_blocks_examined_last_scan = self.blocks.len();
        out
    }

    /// Fast scan with a `&self` view (no counter update).
    pub fn scan_matching(&self, target_mask: u64) -> Vec<usize> {
        let mut out = Vec::new();
        for sec in 0..F6_SECTIONS {
            if self.masks[sec] & target_mask == 0 {
                continue;
            }
            let base = sec * F6_SECTION_BLOCKS;
            for off in 0..F6_SECTION_BLOCKS {
                let id = self.blocks[base + off];
                if target_mask & (1u64 << id) != 0 {
                    out.push(base + off);
                }
            }
        }
        out
    }
}

impl Default for SectionBitmaskScanner {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- F7

/// One storage slot: `(item_id, nbt_hash, count)` when occupied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageSlot {
    pub item_id: u32,
    pub nbt_hash: u64,
    pub count: u32,
}

/// Number of drawer banks in an [`IncrementalStorageGrid`].
pub const F7_BANKS: usize = 64;
/// Slots per bank.
pub const F7_SLOTS_PER_BANK: usize = 32;

/// Incremental O(1) `(item_id, nbt_hash) -> total_count` index over
/// 64 banks × 32 slots. Every insert/extract/attach/detach updates
/// the index by its exact delta; detached (bank,slot) data is kept
/// but excluded from totals until reattached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncrementalStorageGrid {
    slots: Vec<Vec<Option<StorageSlot>>>,
    attached: Vec<bool>,
    index: HashMap<(u32, u64), u64>,
    /// Slots probed by the most recent `total_of` query (O(1): 1).
    pub probes_last_query: usize,
}

impl IncrementalStorageGrid {
    /// 64 attached, empty banks (2,048 slots).
    pub fn new() -> Self {
        Self {
            slots: vec![vec![None; F7_SLOTS_PER_BANK]; F7_BANKS],
            attached: vec![true; F7_BANKS],
            index: HashMap::new(),
            probes_last_query: 0,
        }
    }

    /// Bank count.
    pub fn bank_count(&self) -> usize {
        self.slots.len()
    }

    /// Slot at `(bank, slot)`, if in range.
    pub fn slot(&self, bank: usize, slot: usize) -> Option<Option<StorageSlot>> {
        self.slots.get(bank).and_then(|b| b.get(slot)).copied()
    }

    /// Whether `bank` is attached.
    pub fn is_attached(&self, bank: usize) -> bool {
        self.attached.get(bank).copied().unwrap_or(false)
    }

    fn in_range(&self, bank: usize, slot: usize) -> bool {
        bank < F7_BANKS && slot < F7_SLOTS_PER_BANK
    }

    fn add_to_index(&mut self, key: (u32, u64), delta: i64) {
        let e = self.index.entry(key).or_insert(0);
        *e = (*e as i64 + delta).max(0) as u64;
        if *e == 0 {
            self.index.remove(&key);
        }
    }

    /// Attaches `bank` (re-adding its retained slots to the index).
    /// Returns false when out of range or already attached.
    pub fn attach_bank(&mut self, bank: usize) -> bool {
        if bank >= F7_BANKS || self.attached[bank] {
            return false;
        }
        self.attached[bank] = true;
        let deltas: Vec<((u32, u64), i64)> = self.slots[bank]
            .iter()
            .filter_map(|s| s.map(|st| ((st.item_id, st.nbt_hash), st.count as i64)))
            .collect();
        for (key, delta) in deltas {
            self.add_to_index(key, delta);
        }
        true
    }

    /// Detaches `bank` (subtracting its slots from the index; slot
    /// contents are retained). Returns false when out of range or
    /// already detached.
    pub fn detach_bank(&mut self, bank: usize) -> bool {
        if bank >= F7_BANKS || !self.attached[bank] {
            return false;
        }
        self.attached[bank] = false;
        let deltas: Vec<((u32, u64), i64)> = self.slots[bank]
            .iter()
            .filter_map(|s| s.map(|st| ((st.item_id, st.nbt_hash), -(st.count as i64))))
            .collect();
        for (key, delta) in deltas {
            self.add_to_index(key, delta);
        }
        true
    }

    /// Adds `count` of `(item_id, nbt_hash)` to an empty slot or a
    /// slot already holding that exact key, on an attached bank.
    /// Returns false (no change) otherwise.
    pub fn insert(
        &mut self,
        bank: usize,
        slot: usize,
        item_id: u32,
        nbt_hash: u64,
        count: u32,
    ) -> bool {
        if !self.in_range(bank, slot) || !self.attached[bank] || count == 0 {
            return false;
        }
        match self.slots[bank][slot] {
            None => {
                self.slots[bank][slot] = Some(StorageSlot {
                    item_id,
                    nbt_hash,
                    count,
                });
            }
            Some(st) if st.item_id == item_id && st.nbt_hash == nbt_hash => {
                self.slots[bank][slot] = Some(StorageSlot {
                    count: st.count + count,
                    ..st
                });
            }
            Some(_) => return false,
        }
        self.add_to_index((item_id, nbt_hash), count as i64);
        true
    }

    /// Removes up to `count` from `(bank, slot)` on an attached bank,
    /// updating the index by the exact delta. Returns amount removed.
    pub fn extract(&mut self, bank: usize, slot: usize, count: u32) -> u32 {
        if !self.in_range(bank, slot) || !self.attached[bank] {
            return 0;
        }
        let Some(st) = self.slots[bank][slot] else {
            return 0;
        };
        let take = count.min(st.count);
        if take == 0 {
            return 0;
        }
        self.slots[bank][slot] = (st.count - take > 0).then_some(StorageSlot {
            count: st.count - take,
            ..st
        });
        self.add_to_index((st.item_id, st.nbt_hash), -(take as i64));
        take
    }

    /// O(1) indexed total across attached banks.
    pub fn total_of(&mut self, item_id: u32, nbt_hash: u64) -> u64 {
        self.probes_last_query = 1;
        self.index.get(&(item_id, nbt_hash)).copied().unwrap_or(0)
    }

    /// `&self` indexed total (counter-free view).
    pub fn total_indexed(&self, item_id: u32, nbt_hash: u64) -> u64 {
        self.index.get(&(item_id, nbt_hash)).copied().unwrap_or(0)
    }

    /// Unoptimized reference: scans every slot of every attached bank.
    pub fn total_of_naive(&self, item_id: u32, nbt_hash: u64) -> u64 {
        let mut total = 0u64;
        for (b, bank) in self.slots.iter().enumerate() {
            if !self.attached[b] {
                continue;
            }
            for s in bank {
                if let Some(st) = s
                    && st.item_id == item_id
                    && st.nbt_hash == nbt_hash
                {
                    total += st.count as u64;
                }
            }
        }
        total
    }

    /// Number of distinct `(item_id, nbt_hash)` keys in the index.
    pub fn indexed_keys(&self) -> usize {
        self.index.len()
    }
}

impl Default for IncrementalStorageGrid {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- F8

/// Segments per belt lane.
pub const F8_SEGMENTS: usize = 16;

/// Flat SoA kinetic belt network: `N` lanes × 16 segments of
/// `Option<item_id>` in one contiguous array, with per-lane
/// `active_count` / `blocked_end` flags. Idle or blocked-end lanes
/// sleep in O(1); active lanes shift items one segment forward,
/// items leaving segment 15 are delivered. Bit-identical to the
/// object-graph reference stepping every lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoaBeltNetwork {
    lanes: Vec<[Option<u32>; F8_SEGMENTS]>,
    active_counts: Vec<u16>,
    blocked_end: Vec<bool>,
    delivered: u64,
    /// Segments iterated by the most recent fast step.
    pub segments_examined_last_step: usize,
    /// Cumulative segments iterated by fast steps.
    pub segments_examined_total: usize,
}

impl SoaBeltNetwork {
    /// `lane_count` empty, unblocked lanes.
    pub fn new(lane_count: usize) -> Self {
        Self {
            lanes: vec![[None; F8_SEGMENTS]; lane_count],
            active_counts: vec![0; lane_count],
            blocked_end: vec![false; lane_count],
            delivered: 0,
            segments_examined_last_step: 0,
            segments_examined_total: 0,
        }
    }

    /// Lane count.
    pub fn lane_count(&self) -> usize {
        self.lanes.len()
    }

    /// Segments of `lane`.
    pub fn lane(&self, lane: usize) -> Option<&[Option<u32>; F8_SEGMENTS]> {
        self.lanes.get(lane)
    }

    /// All lanes, in order.
    pub fn lanes(&self) -> &[[Option<u32>; F8_SEGMENTS]] {
        &self.lanes
    }

    /// Active (occupied) segment count of `lane` (0 out of range).
    pub fn active_count(&self, lane: usize) -> u16 {
        self.active_counts.get(lane).copied().unwrap_or(0)
    }

    /// Whether `lane`'s end is blocked (false out of range).
    pub fn blocked_end(&self, lane: usize) -> bool {
        self.blocked_end.get(lane).copied().unwrap_or(false)
    }

    /// Items delivered off segment 15 so far.
    pub fn delivered(&self) -> u64 {
        self.delivered
    }

    /// Whether `lane` would sleep on the next fast step.
    pub fn is_sleeping(&self, lane: usize) -> bool {
        lane < self.lane_count()
            && (self.active_counts[lane] == 0 || self.blocked_end[lane])
    }

    /// Places `item` on an empty segment, updating active_count.
    pub fn set_item(&mut self, lane: usize, seg: usize, item: Option<u32>) -> bool {
        if lane >= self.lane_count() || seg >= F8_SEGMENTS {
            return false;
        }
        let old = self.lanes[lane][seg];
        if old == item {
            return true;
        }
        self.lanes[lane][seg] = item;
        match (old, item) {
            (None, Some(_)) => self.active_counts[lane] += 1,
            (Some(_), None) => self.active_counts[lane] -= 1,
            _ => {}
        }
        true
    }

    /// Sets the blocked-end flag of `lane`.
    pub fn set_blocked_end(&mut self, lane: usize, blocked: bool) -> bool {
        if lane >= self.lane_count() {
            return false;
        }
        self.blocked_end[lane] = blocked;
        true
    }

    fn shift_lane(&mut self, lane: usize) {
        let segs = &mut self.lanes[lane];
        if segs[F8_SEGMENTS - 1].is_some() {
            self.delivered += 1;
        }
        segs.copy_within(0..F8_SEGMENTS - 1, 1);
        segs[0] = None;
        self.active_counts[lane] =
            segs.iter().filter(|s| s.is_some()).count() as u16;
    }

    /// Fast step: sleeping lanes cost O(1) with zero segment visits;
    /// active lanes shift. Returns segments examined.
    pub fn step_fast(&mut self) -> usize {
        let mut examined = 0usize;
        for lane in 0..self.lane_count() {
            if self.is_sleeping(lane) {
                continue;
            }
            examined += F8_SEGMENTS;
            self.shift_lane(lane);
        }
        self.segments_examined_last_step = examined;
        self.segments_examined_total += examined;
        examined
    }

    /// Alias for [`Self::step_fast`] (hook `HOOK_F8_TICK_BELTS`).
    pub fn tick_belts(&mut self) -> usize {
        self.step_fast()
    }

    /// Unoptimized reference: iterates every segment of every lane,
    /// shifting only active unblocked lanes (idle/blocked lanes hold
    /// their items). Identical resulting state to [`Self::step_fast`].
    pub fn step_naive_object_graph(&mut self) -> usize {
        let mut examined = 0usize;
        for lane in 0..self.lane_count() {
            for _ in 0..F8_SEGMENTS {
                examined += 1;
            }
            if self.active_counts[lane] == 0 || self.blocked_end[lane] {
                continue;
            }
            self.shift_lane(lane);
        }
        examined
    }

    /// Whether the fast index (`active_counts`) matches a full recount.
    pub fn active_counts_consistent(&self) -> bool {
        self.lanes.iter().enumerate().all(|(i, lane)| {
            lane.iter().filter(|s| s.is_some()).count() as u16 == self.active_counts[i]
        })
    }
}

// ---------------------------------------------------------------- F9

/// Cell size of the [`SpatialEntityGrid`].
pub const F9_CELL_SIZE: f64 = 16.0;

/// 2D cell-hashed spatial grid over `(entity_id, x, y, z)`. Moves
/// update exactly one cell in O(1); AABB queries visit only
/// overlapping cells and return the exact sorted ids a full scan
/// returns.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialEntityGrid {
    entities: BTreeMap<u32, [f64; 3]>,
    cells: HashMap<(i64, i64), BTreeSet<u32>>,
    /// Candidate entities inspected by the most recent fast query.
    pub candidates_examined_last_query: usize,
}

fn f9_cell(v: f64) -> i64 {
    (v / F9_CELL_SIZE).floor() as i64
}

impl SpatialEntityGrid {
    /// Empty grid.
    pub fn new() -> Self {
        Self {
            entities: BTreeMap::new(),
            cells: HashMap::new(),
            candidates_examined_last_query: 0,
        }
    }

    /// Entity count.
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Whether there are no entities.
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Position of `id`.
    pub fn position(&self, id: u32) -> Option<[f64; 3]> {
        self.entities.get(&id).copied()
    }

    /// Cell key of a position.
    pub fn cell_of(x: f64, z: f64) -> (i64, i64) {
        (f9_cell(x), f9_cell(z))
    }

    fn cell_insert(&mut self, id: u32, x: f64, z: f64) {
        self.cells.entry(Self::cell_of(x, z)).or_default().insert(id);
    }

    fn cell_remove(&mut self, id: u32, x: f64, z: f64) {
        let key = Self::cell_of(x, z);
        if let Some(set) = self.cells.get_mut(&key) {
            set.remove(&id);
            if set.is_empty() {
                self.cells.remove(&key);
            }
        }
    }

    /// Adds `id` (or moves it if already present). Returns true if
    /// the id was newly inserted.
    pub fn add_entity(&mut self, id: u32, x: f64, y: f64, z: f64) -> bool {
        let is_new = !self.entities.contains_key(&id);
        if let Some(&[ox, _, oz]) = self.entities.get(&id)
            && Self::cell_of(ox, oz) != Self::cell_of(x, z)
        {
            self.cell_remove(id, ox, oz);
            self.cell_insert(id, x, z);
        } else if is_new {
            self.cell_insert(id, x, z);
        }
        self.entities.insert(id, [x, y, z]);
        is_new
    }

    /// Moves `id` (O(1) cell update when crossing a border).
    /// Returns false when absent.
    pub fn move_entity(&mut self, id: u32, x: f64, y: f64, z: f64) -> bool {
        let Some(&[ox, _, oz]) = self.entities.get(&id) else {
            return false;
        };
        if Self::cell_of(ox, oz) != Self::cell_of(x, z) {
            self.cell_remove(id, ox, oz);
            self.cell_insert(id, x, z);
        }
        self.entities.insert(id, [x, y, z]);
        true
    }

    /// Removes `id`. Returns false when absent.
    pub fn remove_entity(&mut self, id: u32) -> bool {
        let Some([x, _, z]) = self.entities.remove(&id) else {
            return false;
        };
        self.cell_remove(id, x, z);
        true
    }

    /// Sorted ids inside the inclusive AABB, visiting only cells
    /// overlapping `[min, max]` on x/z.
    pub fn query_aabb_fast(&mut self, min: [f64; 3], max: [f64; 3]) -> Vec<u32> {
        let mut out = Vec::new();
        let mut examined = 0usize;
        let (cx0, cx1) = (f9_cell(min[0]), f9_cell(max[0]));
        let (cz0, cz1) = (f9_cell(min[2]), f9_cell(max[2]));
        for cx in cx0..=cx1 {
            for cz in cz0..=cz1 {
                if let Some(set) = self.cells.get(&(cx, cz)) {
                    for &id in set {
                        examined += 1;
                        let p = self.entities[&id];
                        if p[0] >= min[0]
                            && p[0] <= max[0]
                            && p[1] >= min[1]
                            && p[1] <= max[1]
                            && p[2] >= min[2]
                            && p[2] <= max[2]
                        {
                            out.push(id);
                        }
                    }
                }
            }
        }
        out.sort_unstable();
        self.candidates_examined_last_query = examined;
        out
    }

    /// Convenience scalar-bounds form of [`Self::query_aabb_fast`].
    pub fn query_aabb_fast_range(
        &mut self,
        xmin: f64,
        ymin: f64,
        zmin: f64,
        xmax: f64,
        ymax: f64,
        zmax: f64,
    ) -> Vec<u32> {
        self.query_aabb_fast([xmin, ymin, zmin], [xmax, ymax, zmax])
    }

    /// Unoptimized reference: scans every entity, sorted-id order.
    pub fn query_aabb_naive(&self, min: [f64; 3], max: [f64; 3]) -> Vec<u32> {
        self.entities
            .iter()
            .filter(|(_, p)| {
                p[0] >= min[0] && p[0] <= max[0] && p[1] >= min[1] && p[1] <= max[1] && p[2] >= min[2] && p[2] <= max[2]
            })
            .map(|(&id, _)| id)
            .collect()
    }
}

impl Default for SpatialEntityGrid {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- F10

/// Cache key of a failed path search: `(mob_cell, target_cell, version)`.
type FailureKey = ((i32, i32), (i32, i32), u64);

/// Grid mob with topology-version-gated pathfinding backoff. When a
/// BFS proves the target unreachable, `(mob, target, version)` is
/// cached and re-queries skip the BFS until the mob cell, target
/// cell, or `world_topology_version` changes — the exact tick a wall
/// breaks (`set_wall` bumps the version) the mob re-searches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrappedPathBackoff {
    width: i32,
    height: i32,
    walls: Vec<bool>,
    mob_cell: (i32, i32),
    target_cell: (i32, i32),
    /// Monotonic topology version; bumps on any actual wall change.
    pub world_topology_version: u64,
    failed_cache: Option<FailureKey>,
    /// BFS searches actually run by `find_path_fast`.
    pub bfs_runs: u64,
    /// `find_path_fast` calls answered from the failure cache.
    pub bfs_skips: u64,
}

impl TrappedPathBackoff {
    /// Grid with the given wall flags (row-major `y * width + x`).
    pub fn new(
        width: i32,
        height: i32,
        walls: Vec<bool>,
        mob_cell: (i32, i32),
        target_cell: (i32, i32),
    ) -> Self {
        assert_eq!(
            walls.len(),
            (width.max(0) * height.max(0)) as usize,
            "wall grid size mismatch"
        );
        Self {
            width,
            height,
            walls,
            mob_cell,
            target_cell,
            world_topology_version: 0,
            failed_cache: None,
            bfs_runs: 0,
            bfs_skips: 0,
        }
    }

    /// Open grid (no walls) of `width × height`.
    pub fn open(width: i32, height: i32, mob_cell: (i32, i32), target_cell: (i32, i32)) -> Self {
        Self::new(
            width,
            height,
            vec![false; (width.max(0) * height.max(0)) as usize],
            mob_cell,
            target_cell,
        )
    }

    /// Grid dimensions `(width, height)`.
    pub fn dimensions(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    fn idx(&self, cell: (i32, i32)) -> Option<usize> {
        let (x, y) = cell;
        (x >= 0 && y >= 0 && x < self.width && y < self.height)
            .then_some((y * self.width + x) as usize)
    }

    /// Whether `cell` is a wall (true out of bounds).
    pub fn is_wall(&self, cell: (i32, i32)) -> bool {
        self.idx(cell).is_none_or(|i| self.walls[i])
    }

    /// Sets a wall flag; bumps `world_topology_version` only on an
    /// actual change. Returns whether the topology changed.
    pub fn set_wall(&mut self, cell: (i32, i32), wall: bool) -> bool {
        let Some(i) = self.idx(cell) else { return false };
        if self.walls[i] == wall {
            return false;
        }
        self.walls[i] = wall;
        self.world_topology_version += 1;
        true
    }

    /// Breaks (clears) a wall — the wake-up tick for trapped mobs.
    pub fn break_wall(&mut self, cell: (i32, i32)) -> bool {
        self.set_wall(cell, false)
    }

    /// Mob cell.
    pub fn mob_cell(&self) -> (i32, i32) {
        self.mob_cell
    }

    /// Target cell.
    pub fn target_cell(&self) -> (i32, i32) {
        self.target_cell
    }

    /// Moves the mob (cache key changes; no topology bump).
    pub fn set_mob_cell(&mut self, cell: (i32, i32)) {
        self.mob_cell = cell;
    }

    /// Moves the target (cache key changes; no topology bump).
    pub fn set_target_cell(&mut self, cell: (i32, i32)) {
        self.target_cell = cell;
    }

    fn bfs(&self, from: (i32, i32), to: (i32, i32)) -> Option<Vec<(i32, i32)>> {
        let (Some(start), Some(goal)) = (self.idx(from), self.idx(to)) else {
            return None;
        };
        if self.walls[start] || self.walls[goal] {
            return None;
        }
        let mut prev: Vec<Option<usize>> = vec![None; self.walls.len()];
        let mut seen: HashSet<usize> = HashSet::new();
        let mut queue: VecDeque<usize> = VecDeque::new();
        seen.insert(start);
        queue.push_back(start);
        while let Some(u) = queue.pop_front() {
            if u == goal {
                break;
            }
            let (ux, uy) = ((u as i32) % self.width, (u as i32) / self.width);
            for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                let v = (ux + dx, uy + dy);
                if let Some(vi) = self.idx(v)
                    && !self.walls[vi]
                    && seen.insert(vi)
                {
                    prev[vi] = Some(u);
                    queue.push_back(vi);
                }
            }
        }
        if !seen.contains(&goal) {
            return None;
        }
        let mut path = Vec::new();
        let mut cur = Some(goal);
        while let Some(c) = cur {
            path.push(((c as i32) % self.width, (c as i32) / self.width));
            cur = prev[c];
        }
        path.reverse();
        Some(path)
    }

    /// Backoff path query: cached unreachable results skip the BFS
    /// until mob/target/version changes; reachable paths re-search
    /// (and never cache). Identical result to [`Self::find_path_naive`].
    pub fn find_path_fast(&mut self) -> Option<Vec<(i32, i32)>> {
        let key = (self.mob_cell, self.target_cell, self.world_topology_version);
        if self.failed_cache == Some(key) {
            self.bfs_skips += 1;
            return None;
        }
        self.bfs_runs += 1;
        let path = self.bfs(self.mob_cell, self.target_cell);
        if path.is_none() {
            self.failed_cache = Some(key);
        } else {
            self.failed_cache = None;
        }
        path
    }

    /// Unoptimized reference: a fresh BFS on every call.
    pub fn find_path_naive(&self) -> Option<Vec<(i32, i32)>> {
        self.bfs(self.mob_cell, self.target_cell)
    }

    /// Alias for [`Self::find_path_fast`] (hook `HOOK_F10_PATH_STEP`).
    pub fn path_step(&mut self) -> Option<Vec<(i32, i32)>> {
        self.find_path_fast()
    }

    /// Fraction of fast calls skipped so far, in percent (0..=100).
    pub fn skipped_pct(&self) -> f64 {
        let total = self.bfs_runs + self.bfs_skips;
        if total == 0 {
            0.0
        } else {
            self.bfs_skips as f64 * 100.0 / total as f64
        }
    }

    /// Whether a failed-path cache entry is currently held.
    pub fn has_failure_cache(&self) -> bool {
        self.failed_cache.is_some()
    }
}

// ---------------------------------------------------------------- F11

/// One recipe: ingredient `(item_id, nbt_hash)` pairs (NBT
/// `u64::MAX` is a wildcard), output item and count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub inputs: Vec<(u32, u64)>,
    pub output_item: u32,
    pub output_count: u16,
}

/// Wildcard NBT sentinel.
pub const F11_WILDCARD_NBT: u64 = u64::MAX;

/// Hash-indexed recipe table keyed by sorted canonical ingredient
/// signature, with a wildcard fallback bucket. `match_fast` returns
/// the exact same lowest-id match as the linear reference, including
/// exact wildcard multiset semantics.
#[derive(Debug, Clone, Default)]
pub struct IndexedRecipeTable {
    recipes: Vec<Recipe>,
    exact_index: HashMap<Vec<(u32, u64)>, Vec<usize>>,
    /// Wildcard recipes keyed by their sorted item-id multiset (NBT
    /// ignored): a query can only wildcard-match recipes whose item
    /// multiset equals its own, so only that bucket is probed.
    wildcard_by_items: HashMap<Vec<u32>, Vec<usize>>,
    /// Candidates inspected by the most recent `match_fast`.
    pub candidates_examined_last_match: usize,
}

fn f11_recipe_matches(recipe_inputs: &[(u32, u64)], query: &[(u32, u64)]) -> bool {
    if recipe_inputs.len() != query.len() {
        return false;
    }
    // Multiset match: specific NBTs must be present exactly; each
    // wildcard consumes any remaining entry with its item id.
    let mut remaining: Vec<(u32, u64)> = query.to_vec();
    for &(item, nbt) in recipe_inputs {
        if nbt == F11_WILDCARD_NBT {
            if let Some(pos) = remaining.iter().position(|&(qi, _)| qi == item) {
                remaining.remove(pos);
            } else {
                return false;
            }
        } else if let Some(pos) = remaining.iter().position(|&q| q == (item, nbt)) {
            remaining.remove(pos);
        } else {
            return false;
        }
    }
    remaining.is_empty()
}

impl IndexedRecipeTable {
    /// Empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Recipe count.
    pub fn len(&self) -> usize {
        self.recipes.len()
    }

    /// Whether there are no recipes.
    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
    }

    /// Recipe `id`, if present.
    pub fn recipe(&self, id: usize) -> Option<&Recipe> {
        self.recipes.get(id)
    }

    /// Adds a recipe; returns its id (insertion order).
    pub fn add_recipe(
        &mut self,
        inputs: Vec<(u32, u64)>,
        output_item: u32,
        output_count: u16,
    ) -> usize {
        let id = self.recipes.len();
        if inputs.iter().any(|&(_, nbt)| nbt == F11_WILDCARD_NBT) {
            let mut items: Vec<u32> = inputs.iter().map(|&(item, _)| item).collect();
            items.sort_unstable();
            self.wildcard_by_items.entry(items).or_default().push(id);
        } else {
            let mut key = inputs.clone();
            key.sort_unstable();
            self.exact_index.entry(key).or_default().push(id);
        }
        self.recipes.push(Recipe {
            inputs,
            output_item,
            output_count,
        });
        id
    }

    /// O(1)-bucket lookup: lowest-id recipe matching `query`
    /// (exact signature bucket + wildcard bucket), if any.
    pub fn match_fast(&mut self, query: &[(u32, u64)]) -> Option<usize> {
        let mut examined = 0usize;
        let mut best: Option<usize> = None;
        let mut key = query.to_vec();
        key.sort_unstable();
        if let Some(ids) = self.exact_index.get(&key) {
            examined += 1;
            // Signature equality implies a match; ids are in order.
            if let Some(&first) = ids.first() {
                best = Some(first);
            }
        }
        let mut item_key: Vec<u32> = query.iter().map(|&(item, _)| item).collect();
        item_key.sort_unstable();
        if let Some(ids) = self.wildcard_by_items.get(&item_key) {
            for &id in ids {
                examined += 1;
                if best.is_some_and(|b| id >= b) {
                    // Bucket is in id order; later ids cannot win.
                    break;
                }
                if f11_recipe_matches(&self.recipes[id].inputs, query) {
                    best = Some(id);
                    break;
                }
            }
        }
        self.candidates_examined_last_match = examined;
        best
    }

    /// Unoptimized reference: linear scan in id order.
    pub fn match_linear(&self, query: &[(u32, u64)]) -> Option<usize> {
        self.recipes
            .iter()
            .position(|r| f11_recipe_matches(&r.inputs, query))
    }
}

// ---------------------------------------------------------------- F12

fn resolve(alias: &HashMap<IrValue, IrValue>, mut v: IrValue) -> IrValue {
    while let Some(&next) = alias.get(&v) {
        v = next;
    }
    v
}

fn subst_op(op: &mut IrOp, alias: &HashMap<IrValue, IrValue>) {
    let r = |v: IrValue| resolve(alias, v);
    *op = match *op {
        IrOp::Add(a, b) => IrOp::Add(r(a), r(b)),
        IrOp::Sub(a, b) => IrOp::Sub(r(a), r(b)),
        IrOp::Mul(a, b) => IrOp::Mul(r(a), r(b)),
        IrOp::Div(a, b) => IrOp::Div(r(a), r(b)),
        IrOp::Rem(a, b) => IrOp::Rem(r(a), r(b)),
        IrOp::Eq(a, b) => IrOp::Eq(r(a), r(b)),
        IrOp::Ne(a, b) => IrOp::Ne(r(a), r(b)),
        IrOp::Lt(a, b) => IrOp::Lt(r(a), r(b)),
        IrOp::Le(a, b) => IrOp::Le(r(a), r(b)),
        IrOp::Gt(a, b) => IrOp::Gt(r(a), r(b)),
        IrOp::Ge(a, b) => IrOp::Ge(r(a), r(b)),
        IrOp::ListLen(a) => IrOp::ListLen(r(a)),
        IrOp::Ret(a) => IrOp::Ret(r(a)),
        IrOp::BranchIf {
            cond,
            then_block,
            else_block,
        } => IrOp::BranchIf {
            cond: r(cond),
            then_block,
            else_block,
        },
        IrOp::ListPush { list, elem } => IrOp::ListPush {
            list: r(list),
            elem: r(elem),
        },
        IrOp::ListContains { list, elem } => IrOp::ListContains {
            list: r(list),
            elem: r(elem),
        },
        IrOp::ListIndexOf { list, elem } => IrOp::ListIndexOf {
            list: r(list),
            elem: r(elem),
        },
        IrOp::CallHost {
            hook_id,
            arg0,
            arg1,
        } => IrOp::CallHost {
            hook_id,
            arg0: arg0.map(r),
            arg1: arg1.map(r),
        },
        other => other,
    };
}

/// F12 scalarization: within layout order, eliminates algebraic
/// identity ops (`Add(x,0)`, `Sub(x,0)`, `Mul(x,1)` in either operand
/// order) by aliasing their result to `x`, turns `Mul(x,0)` into
/// `ConstI32(0)`, and CSEs duplicate `ConstI32`/`ConstBool`
/// definitions within each basic block. All later operands are
/// rewritten through the alias map, preserving strict SSA validity
/// (`verify_func` still passes). Returns instructions removed
/// (identity + CSE duplicates; `Mul(x,0)` rewrites are not removals).
pub fn scalarize_ir_func(func: &mut IrFunc) -> usize {
    let mut removed = 0usize;
    let mut alias: HashMap<IrValue, IrValue> = HashMap::new();
    let mut const_i32: HashMap<IrValue, i32> = HashMap::new();
    for block in &mut func.blocks {
        // Per-block CSE scope for duplicate constants.
        let mut seen_i32: HashMap<i32, IrValue> = HashMap::new();
        let mut seen_bool: HashMap<bool, IrValue> = HashMap::new();
        let mut out: Vec<IrInst> = Vec::with_capacity(block.insts.len());
        for mut inst in block.insts.drain(..) {
            subst_op(&mut inst.op, &alias);
            match inst.op {
                IrOp::ConstI32(v) => {
                    if let Some(&first) = seen_i32.get(&v)
                        && let Some(result) = inst.result
                    {
                        alias.insert(result, first);
                        removed += 1;
                        continue;
                    }
                    if let Some(result) = inst.result {
                        seen_i32.insert(v, result);
                        const_i32.insert(result, v);
                    }
                }
                IrOp::ConstBool(v) => {
                    if let Some(&first) = seen_bool.get(&v)
                        && let Some(result) = inst.result
                    {
                        alias.insert(result, first);
                        removed += 1;
                        continue;
                    }
                    if let Some(result) = inst.result {
                        seen_bool.insert(v, result);
                    }
                }
                IrOp::Add(a, b) | IrOp::Sub(a, b) | IrOp::Mul(a, b) => {
                    let (ca, cb) = (const_i32.get(&a).copied(), const_i32.get(&b).copied());
                    let identity: Option<IrValue> = match inst.op {
                        IrOp::Add(..) => match (ca, cb) {
                            (Some(0), _) => Some(b),
                            (_, Some(0)) => Some(a),
                            _ => None,
                        },
                        IrOp::Sub(..) => (cb == Some(0)).then_some(a),
                        _ => match (ca, cb) {
                            (Some(1), _) => Some(b),
                            (_, Some(1)) => Some(a),
                            _ => None,
                        },
                    };
                    let zero_mul = matches!(inst.op, IrOp::Mul(..))
                        && (ca == Some(0) || cb == Some(0));
                    if let Some(src) = identity
                        && let Some(result) = inst.result
                    {
                        alias.insert(result, src);
                        removed += 1;
                        continue;
                    }
                    if zero_mul {
                        inst.op = IrOp::ConstI32(0);
                        inst.ty = IrType::I32;
                        if let Some(result) = inst.result {
                            const_i32.insert(result, 0);
                        }
                    }
                }
                _ => {}
            }
            out.push(inst);
        }
        block.insts = out;
    }
    removed
}

/// Alias for [`scalarize_ir_func`].
pub fn scalarize(func: &mut IrFunc) -> usize {
    scalarize_ir_func(func)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_are_disjoint_from_f1_to_f5_range() {
        assert_eq!(
            [
                HOOK_F6_SCAN_SECTION,
                HOOK_F7_GRID_DELTA,
                HOOK_F8_TICK_BELTS,
                HOOK_F9_QUERY_AABB,
                HOOK_F10_PATH_STEP,
                HOOK_F11_MATCH_RECIPE,
                HOOK_F12_SCALARIZE,
            ],
            [406, 407, 408, 409, 410, 411, 412]
        );
    }

    #[test]
    fn f6_mask_tracks_set_and_clear() {
        let mut s = SectionBitmaskScanner::new();
        assert_eq!(s.section_mask(0), 1);
        assert!(s.set_block(5, 7));
        assert_eq!(s.section_mask(0), 1 | (1 << 7));
        assert!(s.set_block(5, 0));
        assert_eq!(s.section_mask(0), 1);
        assert_eq!(s.scan_matching(1 << 7), Vec::<usize>::new());
    }

    #[test]
    fn f7_attach_detach_moves_totals() {
        let mut g = IncrementalStorageGrid::new();
        assert!(g.insert(3, 4, 9, 42, 10));
        assert_eq!(g.total_of(9, 42), 10);
        assert!(g.detach_bank(3));
        assert_eq!(g.total_of(9, 42), 0);
        assert_eq!(g.total_of_naive(9, 42), 0);
        assert!(g.attach_bank(3));
        assert_eq!(g.total_of(9, 42), 10);
    }

    #[test]
    fn f8_sleeping_lane_holds_items() {
        let mut n = SoaBeltNetwork::new(2);
        assert!(n.set_item(0, 15, Some(5)));
        assert!(n.set_blocked_end(0, true));
        assert!(n.set_item(1, 15, Some(6)));
        assert_eq!(n.step_fast(), 16);
        assert_eq!(n.delivered(), 1);
        assert_eq!(n.lane(0), Some(&{
            let mut l = [None; F8_SEGMENTS];
            l[15] = Some(5);
            l
        }));
    }

    #[test]
    fn f9_move_across_border_stays_findable() {
        let mut g = SpatialEntityGrid::new();
        g.add_entity(3, 15.9, 64.0, 0.0);
        assert!(g.move_entity(3, 16.1, 64.0, 0.0));
        assert_eq!(
            g.query_aabb_fast([16.0, 0.0, -1.0], [17.0, 100.0, 1.0]),
            vec![3]
        );
    }

    #[test]
    fn f10_wall_break_wakes_on_same_tick() {
        let mut w = vec![false; 9];
        w[1] = true;
        w[4] = true;
        w[7] = true;
        let mut m = TrappedPathBackoff::new(3, 3, w, (0, 1), (2, 1));
        assert_eq!(m.find_path_fast(), None);
        assert_eq!(m.find_path_fast(), None);
        assert_eq!(m.bfs_runs, 1);
        assert_eq!(m.bfs_skips, 1);
        assert!(m.break_wall((1, 1)));
        assert!(m.find_path_fast().is_some());
    }

    #[test]
    fn f11_wildcard_lowest_id_wins() {
        let mut t = IndexedRecipeTable::new();
        t.add_recipe(vec![(1, u64::MAX), (2, 5)], 9, 1);
        t.add_recipe(vec![(1, 7), (2, 5)], 10, 1);
        assert_eq!(t.match_fast(&[(2, 5), (1, 7)]), Some(0));
        assert_eq!(t.match_linear(&[(1, 7), (2, 5)]), Some(0));
        assert_eq!(t.match_fast(&[(1, 8), (2, 6)]), None);
    }
}
