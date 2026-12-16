//! Dynamic connectivity islands: Union-Find partitioning of physically
//! wired chunks, plus a parallel multi-island ticker whose cross-island
//! transfers are merged at a deterministic barrier.
//!
//! Separate bases tick simultaneously on different cores via
//! `std::thread::scope`; cross-island links (Ender Chests, Flux Networks,
//! AE2 Quantum Bridges) only extract into thread-local buffers during the
//! parallel phase and are inserted — in canonical sorted order — at the
//! barrier, with exact refunds for anything that cannot be placed. The
//! result is bit-identical to the sequential baseline and conserves the
//! exact total item count (zero dupes, zero losses).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use mchyper_core::{BlockPos, ChunkPos};

use crate::sim::{pos_key, BlockEntityKind, SimTickStats, WorldSim, MAX_STACK};

/// Stable identifier of one dynamic connectivity island.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct IslandId(pub u32);

impl IslandId {
    /// Creates an island id from a raw value.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// The raw island id value.
    pub const fn get(&self) -> u32 {
        self.0
    }
}

/// Partitions active chunks into connectivity islands via Union-Find over
/// physical wiring edges (pipes/cables crossing chunk borders).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IslandPartitioner {
    /// Active chunk columns.
    pub chunks: BTreeSet<ChunkPos>,
    /// Physical wiring edges, each normalized to `(min, max)`.
    pub edges: BTreeSet<(ChunkPos, ChunkPos)>,
}

impl IslandPartitioner {
    /// An empty partitioner.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an active chunk (idempotent).
    pub fn add_chunk(&mut self, pos: ChunkPos) {
        self.chunks.insert(pos);
    }

    /// Wires two chunks together (e.g. a cable crossing the border).
    /// Both chunks become active; self-wiring is a no-op besides that.
    pub fn connect_chunks(&mut self, a: ChunkPos, b: ChunkPos) {
        self.chunks.insert(a);
        self.chunks.insert(b);
        if a != b {
            self.edges.insert(normalize_edge(a, b));
        }
    }

    /// Cuts a physical wiring edge between two chunks.
    pub fn disconnect_chunks(&mut self, a: ChunkPos, b: ChunkPos) {
        if a != b {
            self.edges.remove(&normalize_edge(a, b));
        }
    }

    /// Computes the deterministic partition: each connected component
    /// gets a stable [`IslandId`] ordered by its minimum `(x, z)` chunk.
    pub fn partition(&self) -> BTreeMap<IslandId, Vec<ChunkPos>> {
        let mut parent: BTreeMap<ChunkPos, ChunkPos> =
            self.chunks.iter().map(|&chunk| (chunk, chunk)).collect();
        for &(a, b) in &self.edges {
            if parent.contains_key(&a) && parent.contains_key(&b) {
                let root_a = find_root(&mut parent, a);
                let root_b = find_root(&mut parent, b);
                if root_a != root_b {
                    // Attach the larger root under the smaller one so the
                    // representative is deterministic regardless of edge
                    // insertion order.
                    let (child, root) = if root_a <= root_b {
                        (root_b, root_a)
                    } else {
                        (root_a, root_b)
                    };
                    parent.insert(child, root);
                }
            }
        }
        let mut groups: BTreeMap<ChunkPos, Vec<ChunkPos>> = BTreeMap::new();
        for &chunk in &self.chunks {
            let root = find_root(&mut parent, chunk);
            groups.entry(root).or_default().push(chunk);
        }
        let mut components: Vec<Vec<ChunkPos>> = groups.into_values().collect();
        for component in &mut components {
            component.sort_unstable();
        }
        components.sort_by(|a, b| a.first().cmp(&b.first()));
        components
            .into_iter()
            .enumerate()
            .map(|(index, chunks)| {
                (IslandId(u32::try_from(index).unwrap_or(u32::MAX)), chunks)
            })
            .collect()
    }
}

fn normalize_edge(a: ChunkPos, b: ChunkPos) -> (ChunkPos, ChunkPos) {
    if a <= b { (a, b) } else { (b, a) }
}

fn find_root(parent: &mut BTreeMap<ChunkPos, ChunkPos>, start: ChunkPos) -> ChunkPos {
    let mut root = start;
    while let Some(&next) = parent.get(&root) {
        if next == root {
            break;
        }
        root = next;
    }
    // Path compression keeps later lookups direct and deterministic.
    let mut current = start;
    while let Some(&next) = parent.get(&current) {
        if next == root {
            break;
        }
        parent.insert(current, root);
        current = next;
    }
    root
}

/// A cross-island item link (Ender Chest, Flux Network, Quantum Bridge).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrossIslandLink {
    /// Source container position (inside the owning island).
    pub src_pos: BlockPos,
    /// Destination container position (possibly in another island).
    pub dst_pos: BlockPos,
    /// Maximum items extracted per tick.
    pub rate: u16,
}

/// One extracted cross-island transfer, buffered locally during a tick
/// and merged at the barrier. Ordering is canonical by
/// `(tick, src_pos, dst_pos, item_id, seq, count)` so the merge order is
/// identical regardless of which worker thread finished first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrossIslandTransfer {
    /// World tick that produced this transfer.
    pub tick: u64,
    /// Source container position.
    pub src_pos: BlockPos,
    /// Destination container position.
    pub dst_pos: BlockPos,
    /// Item id being moved.
    pub item_id: u32,
    /// Number of items in this transfer (`1..=64`).
    pub count: u16,
    /// Per-island sequence number within the tick.
    pub seq: u32,
}

impl Ord for CrossIslandTransfer {
    fn cmp(&self, other: &Self) -> Ordering {
        self.tick
            .cmp(&other.tick)
            .then_with(|| pos_key(self.src_pos).cmp(&pos_key(other.src_pos)))
            .then_with(|| pos_key(self.dst_pos).cmp(&pos_key(other.dst_pos)))
            .then_with(|| self.item_id.cmp(&other.item_id))
            .then_with(|| self.seq.cmp(&other.seq))
            .then_with(|| self.count.cmp(&other.count))
    }
}

impl PartialOrd for CrossIslandTransfer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One tickable island: its chunks, its local simulation, and the
/// cross-island links originating inside it.
#[derive(Debug, Clone)]
pub struct IslandRegion {
    /// Stable island identifier.
    pub id: IslandId,
    /// Chunks owned by this island, sorted.
    pub chunks: Vec<ChunkPos>,
    /// Local world simulation (block entities, scheduled ticks, redstone).
    pub sim: WorldSim,
    /// Cross-island links originating in this island.
    pub outbound_links: Vec<CrossIslandLink>,
}

impl IslandRegion {
    /// Creates an island region.
    pub fn new(
        id: IslandId,
        chunks: Vec<ChunkPos>,
        sim: WorldSim,
        outbound_links: Vec<CrossIslandLink>,
    ) -> Self {
        Self {
            id,
            chunks,
            sim,
            outbound_links,
        }
    }

    /// Exact sum of every item held inside this island.
    pub fn total_items(&self) -> u64 {
        self.sim.total_items()
    }
}

/// Outcome counters for one barrier merge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BarrierStats {
    /// Transfer records merged at the barrier.
    pub transfer_records: u64,
    /// Items requested by all transfers.
    pub items_requested: u64,
    /// Items actually inserted at their destination.
    pub items_applied: u64,
    /// Items refunded back to their source.
    pub items_refunded: u64,
    /// Items that could be neither placed nor refunded (must stay 0).
    pub items_unrecovered: u64,
    /// Transfers placed in full.
    pub full_transfers: u64,
    /// Transfers placed only partially (rest refunded).
    pub partial_transfers: u64,
    /// Transfers fully refunded (destination full or missing).
    pub fully_refunded_transfers: u64,
}

/// Outcome counters for one [`ParallelIslandWorld`] step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorldTickReport {
    /// World tick after this step.
    pub tick: u64,
    /// Block entities ticked across all islands.
    pub block_entities_ticked: u64,
    /// Items moved by local pipes across all islands.
    pub items_transferred: u64,
    /// Items smelted across all islands.
    pub items_smelted: u64,
    /// Scheduled ticks executed across all islands.
    pub ticks_executed: u64,
    /// Cross-island transfer records merged at the barrier.
    pub cross_island_transfers: u64,
    /// Items requested by cross-island transfers.
    pub cross_island_items_requested: u64,
    /// Cross-island items inserted at their destination.
    pub cross_island_items_applied: u64,
    /// Cross-island items refunded to their source.
    pub cross_island_items_refunded: u64,
    /// Cross-island items neither placed nor refunded (must stay 0).
    pub cross_island_items_unrecovered: u64,
}

/// A set of islands ticked either sequentially (1 thread, deterministic
/// baseline) or in parallel (one scoped worker per island), with
/// cross-island transfers merged at a deterministic barrier so both
/// executions are bit-identical.
#[derive(Debug, Clone, Default)]
pub struct ParallelIslandWorld {
    /// Current world tick (incremented once per step).
    pub tick: u64,
    /// Island regions, in stable id order.
    pub islands: Vec<IslandRegion>,
    /// Chunk position -> index into `islands`.
    pub chunk_to_island: BTreeMap<ChunkPos, usize>,
    /// Exact item total captured at construction; `check_invariants`
    /// rejects any drift (lost or duplicated items). Re-baseline with
    /// [`ParallelIslandWorld::recapture_expected_total`] after setup edits.
    pub expected_total_items: u64,
}

impl ParallelIslandWorld {
    /// Builds a world from island regions, deriving the chunk index and
    /// the expected item total from their current contents.
    pub fn new(islands: Vec<IslandRegion>) -> Self {
        let mut world = Self {
            tick: 0,
            islands,
            chunk_to_island: BTreeMap::new(),
            expected_total_items: 0,
        };
        world.rebuild_chunk_index();
        world.expected_total_items = world.total_items();
        world
    }

    /// Rebuilds `chunk_to_island` from the islands' chunk lists.
    pub fn rebuild_chunk_index(&mut self) {
        self.chunk_to_island.clear();
        for (index, region) in self.islands.iter().enumerate() {
            for &chunk in &region.chunks {
                self.chunk_to_island.insert(chunk, index);
            }
        }
    }

    /// Re-baselines the expected item total to the current contents.
    pub fn recapture_expected_total(&mut self) {
        self.expected_total_items = self.total_items();
    }

    /// Exact sum of every item across every island.
    pub fn total_items(&self) -> u64 {
        self.islands.iter().map(IslandRegion::total_items).sum()
    }

    /// Verifies every island's [`WorldSim::check_invariants`], the chunk
    /// index, and strict item conservation against the expected total.
    pub fn check_invariants(&self) -> Result<(), String> {
        for region in &self.islands {
            region
                .sim
                .check_invariants()
                .map_err(|e| format!("island {:?}: {e}", region.id))?;
        }
        for (index, region) in self.islands.iter().enumerate() {
            for &chunk in &region.chunks {
                match self.chunk_to_island.get(&chunk) {
                    Some(&mapped) if mapped == index => {}
                    other => {
                        return Err(format!(
                            "chunk {chunk:?} of island {:?} maps to {other:?}, \
                             expected island index {index}",
                            region.id
                        ));
                    }
                }
            }
        }
        let total = self.total_items();
        if total != self.expected_total_items {
            return Err(format!(
                "item conservation lost/duped: total {total} != expected {}",
                self.expected_total_items
            ));
        }
        Ok(())
    }

    /// Steps one island locally (pure, lock-free): ticks its simulation,
    /// then extracts up to each outbound link's rate from its source
    /// container into thread-local transfer records.
    pub fn step_island_local(
        tick: u64,
        region: &mut IslandRegion,
    ) -> (SimTickStats, Vec<CrossIslandTransfer>) {
        let stats = region.sim.step_tick();
        let mut transfers: Vec<CrossIslandTransfer> = Vec::new();
        let mut seq: u32 = 0;
        for link_index in 0..region.outbound_links.len() {
            let link = region.outbound_links[link_index];
            if link.rate == 0 {
                continue;
            }
            let mut budget = u64::from(link.rate);
            // Snapshot the source stacks in slot order, then take from a
            // fresh snapshot per link so earlier links in this tick are
            // already reflected.
            let stacks = match region.sim.block_entity(link.src_pos) {
                Some(kind) => source_stacks(kind),
                None => Vec::new(),
            };
            for (item_id, count) in stacks {
                if budget == 0 {
                    break;
                }
                let want = u64::from(count).min(budget);
                let Some(kind) = region.sim.block_entity_mut(link.src_pos) else {
                    break;
                };
                let removed = take_items(kind, item_id, want);
                if removed > 0 {
                    transfers.push(CrossIslandTransfer {
                        tick,
                        src_pos: link.src_pos,
                        dst_pos: link.dst_pos,
                        item_id,
                        count: u16::try_from(removed).unwrap_or(u16::MAX),
                        seq,
                    });
                    seq = seq.wrapping_add(1);
                    budget -= removed;
                }
            }
        }
        (stats, transfers)
    }

    /// Merges buffered transfers in canonical deterministic order.
    /// Items that cannot be placed at `dst_pos` (full or missing) are
    /// refunded exactly back to `src_pos`.
    pub fn apply_barrier_transfers(
        islands: &mut [IslandRegion],
        chunk_to_island: &BTreeMap<ChunkPos, usize>,
        mut transfers: Vec<CrossIslandTransfer>,
    ) -> BarrierStats {
        transfers.sort();
        let mut stats = BarrierStats {
            transfer_records: transfers.len() as u64,
            ..BarrierStats::default()
        };
        for transfer in &transfers {
            let requested = u64::from(transfer.count);
            stats.items_requested += requested;
            let inserted = insert_at_position(
                islands,
                chunk_to_island,
                transfer.dst_pos,
                transfer.item_id,
                requested,
                false,
            );
            stats.items_applied += inserted;
            let leftover = requested - inserted;
            if leftover == 0 {
                stats.full_transfers += 1;
                continue;
            }
            if inserted > 0 {
                stats.partial_transfers += 1;
            }
            let refunded = insert_at_position(
                islands,
                chunk_to_island,
                transfer.src_pos,
                transfer.item_id,
                leftover,
                true,
            );
            stats.items_refunded += refunded;
            if inserted == 0 {
                stats.fully_refunded_transfers += 1;
            }
            stats.items_unrecovered += leftover - refunded;
        }
        stats
    }

    /// One deterministic single-threaded step: islands in order, then
    /// the barrier. This is the bit-identical baseline.
    pub fn step_sequential(&mut self) -> WorldTickReport {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let mut local_stats: Vec<SimTickStats> = Vec::with_capacity(self.islands.len());
        let mut transfers: Vec<CrossIslandTransfer> = Vec::new();
        for region in &mut self.islands {
            let (stats, mut local) = Self::step_island_local(tick, region);
            local_stats.push(stats);
            transfers.append(&mut local);
        }
        let barrier = Self::apply_barrier_transfers(
            &mut self.islands,
            &self.chunk_to_island,
            transfers,
        );
        report_from(tick, &local_stats, &barrier)
    }

    /// One multi-core step: every island ticks on its own scoped worker
    /// with no shared locks, thread-local transfers are collected, and
    /// the same deterministic barrier merges them. Bit-identical to
    /// [`ParallelIslandWorld::step_sequential`].
    pub fn step_parallel(&mut self) -> WorldTickReport {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let regions: Vec<&mut IslandRegion> = self.islands.iter_mut().collect();
        let results: Vec<(SimTickStats, Vec<CrossIslandTransfer>)> =
            std::thread::scope(|scope| {
                let handles: Vec<_> = regions
                    .into_iter()
                    .map(|region| scope.spawn(move || Self::step_island_local(tick, region)))
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| handle.join().expect("island worker panicked"))
                    .collect()
            });
        let mut local_stats: Vec<SimTickStats> = Vec::with_capacity(results.len());
        let mut transfers: Vec<CrossIslandTransfer> = Vec::new();
        for (stats, mut local) in results {
            local_stats.push(stats);
            transfers.append(&mut local);
        }
        let barrier = Self::apply_barrier_transfers(
            &mut self.islands,
            &self.chunk_to_island,
            transfers,
        );
        report_from(tick, &local_stats, &barrier)
    }
}

fn report_from(
    tick: u64,
    local_stats: &[SimTickStats],
    barrier: &BarrierStats,
) -> WorldTickReport {
    let mut report = WorldTickReport {
        tick,
        cross_island_transfers: barrier.transfer_records,
        cross_island_items_requested: barrier.items_requested,
        cross_island_items_applied: barrier.items_applied,
        cross_island_items_refunded: barrier.items_refunded,
        cross_island_items_unrecovered: barrier.items_unrecovered,
        ..WorldTickReport::default()
    };
    for stats in local_stats {
        report.block_entities_ticked += stats.block_entities_ticked;
        report.items_transferred += stats.items_transferred;
        report.items_smelted += stats.items_smelted;
        report.ticks_executed += stats.ticks_executed;
    }
    report
}

/// Inserts up to `amount` of `item_id` into the container at `pos`,
/// located via the chunk index (falling back to a search across islands
/// if the index does not contain the position). With `refund = true`,
/// a furnace may also receive the items in its output stack, mirroring
/// where extracted furnace items can originate.
fn insert_at_position(
    islands: &mut [IslandRegion],
    chunk_to_island: &BTreeMap<ChunkPos, usize>,
    pos: BlockPos,
    item_id: u32,
    amount: u64,
    refund: bool,
) -> u64 {
    if amount == 0 {
        return 0;
    }
    if let Some(&index) = chunk_to_island.get(&pos.chunk())
        && let Some(region) = islands.get_mut(index)
        && region.sim.block_entity(pos).is_some()
    {
        let kind = region
            .sim
            .block_entity_mut(pos)
            .expect("entity presence checked above");
        return insert_into_kind(kind, item_id, amount, refund);
    }
    for region in islands.iter_mut() {
        if let Some(kind) = region.sim.block_entity_mut(pos) {
            return insert_into_kind(kind, item_id, amount, refund);
        }
    }
    0
}

fn insert_into_kind(
    kind: &mut BlockEntityKind,
    item_id: u32,
    amount: u64,
    refund: bool,
) -> u64 {
    let inserted = insert_items(kind, item_id, amount);
    if inserted == amount || !refund {
        return inserted;
    }
    // Refund fallback: a furnace that gave from its output stack takes
    // the refund back there when its input stack cannot accept it.
    let BlockEntityKind::Furnace { output, .. } = kind else {
        return inserted;
    };
    let remaining = amount - inserted;
    let fallback = match output {
        None => {
            *output = Some((
                item_id,
                u16::try_from(remaining.min(u64::from(MAX_STACK))).unwrap_or(MAX_STACK),
            ));
            remaining.min(u64::from(MAX_STACK))
        }
        Some((id, count)) if *id == item_id => {
            let space = u64::from(MAX_STACK - *count);
            let take = remaining.min(space);
            *count += u16::try_from(take).unwrap_or(MAX_STACK);
            take
        }
        Some(_) => 0,
    };
    inserted + fallback
}

/// Item stacks a container can give away, in slot order.
fn source_stacks(kind: &BlockEntityKind) -> Vec<(u32, u16)> {
    match kind {
        BlockEntityKind::Chest { slots } => slots.iter().filter_map(|s| *s).collect(),
        BlockEntityKind::Furnace {
            input, output, ..
        } => output.iter().chain(input.iter()).copied().collect(),
        BlockEntityKind::ItemPipe { .. } => Vec::new(),
    }
}

/// Removes up to `amount` of `item_id` from a container. Returns removed.
fn take_items(kind: &mut BlockEntityKind, item_id: u32, amount: u64) -> u64 {
    let mut remaining = amount;
    match kind {
        BlockEntityKind::Chest { slots } => {
            let mut taken = 0u64;
            for slot in slots.iter_mut() {
                if remaining == 0 {
                    break;
                }
                let Some((id, count)) = slot.as_mut() else {
                    continue;
                };
                if *id != item_id {
                    continue;
                }
                let take = u64::from(*count).min(remaining);
                let take_u16 = u16::try_from(take).unwrap_or(u16::MAX);
                if u64::from(*count) <= take {
                    *slot = None;
                } else {
                    *count -= take_u16;
                }
                taken += take;
                remaining -= take;
            }
            taken
        }
        BlockEntityKind::Furnace { input, output, .. } => {
            let mut taken = 0u64;
            for stack in [output, input] {
                if remaining == 0 {
                    break;
                }
                if let Some((id, count)) = stack
                    && *id == item_id
                {
                    let take = u64::from(*count).min(remaining);
                    let take_u16 = u16::try_from(take).unwrap_or(u16::MAX);
                    if u64::from(*count) <= take {
                        *stack = None;
                    } else {
                        *count -= take_u16;
                    }
                    taken += take;
                    remaining -= take;
                }
            }
            taken
        }
        BlockEntityKind::ItemPipe { .. } => 0,
    }
}

/// Inserts up to `amount` of `item_id` into a container (chest slots or
/// furnace input), respecting the 64 stack cap. Returns inserted.
fn insert_items(kind: &mut BlockEntityKind, item_id: u32, amount: u64) -> u64 {
    let mut remaining = amount;
    if let BlockEntityKind::Furnace { input, .. } = kind {
        if remaining == 0 {
            return 0;
        }
        return match input {
            None => {
                let take = remaining.min(u64::from(MAX_STACK));
                *input = Some((item_id, u16::try_from(take).unwrap_or(MAX_STACK)));
                take
            }
            Some((id, count)) if *id == item_id => {
                let space = u64::from(MAX_STACK - *count);
                let take = remaining.min(space);
                *count += u16::try_from(take).unwrap_or(MAX_STACK);
                take
            }
            Some(_) => 0,
        };
    }
    let BlockEntityKind::Chest { slots } = kind else {
        return 0;
    };
    for slot in slots.iter_mut() {
        if remaining == 0 {
            break;
        }
        if let Some((id, count)) = slot
            && *id == item_id
            && *count < MAX_STACK
        {
            let space = u64::from(MAX_STACK - *count);
            let take = remaining.min(space);
            *count += u16::try_from(take).unwrap_or(MAX_STACK);
            remaining -= take;
        }
    }
    for slot in slots.iter_mut() {
        if remaining == 0 {
            break;
        }
        if slot.is_none() {
            let take = remaining.min(u64::from(MAX_STACK));
            *slot = Some((item_id, u16::try_from(take).unwrap_or(MAX_STACK)));
            remaining -= take;
        }
    }
    amount - remaining
}
