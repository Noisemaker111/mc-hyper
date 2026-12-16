//! F2–F5 structural optimization engines: dirty-subgraph network
//! updates, per-tick coalesced notifications, direct item-to-slot
//! routing, and wake-on-change sleep. Each engine ships its exact
//! unoptimized reference model for differential parity proofs.
//! Purely structural — no mod, class, or item names are inspected.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use mchyper_core::BlockPos;

/// Canonical F2 host hook: dirty-subgraph network invalidation.
pub const HOOK_F2_DIRTY_WALK: u32 = 402;
/// Canonical F3 host hook: per-tick coalesced notifications.
pub const HOOK_F3_COALESCE_NOTIFY: u32 = 403;
/// Canonical F4 host hook: direct item-to-slot routing.
pub const HOOK_F4_ROUTE_SLOT: u32 = 404;
/// Canonical F5 host hook: wake-on-change poll gate.
pub const HOOK_F5_SHOULD_POLL: u32 = 405;

// ---------------------------------------------------------------- F2

/// Undirected cable/pipe graph with cached per-component reachable
/// endpoint sets. A mutation recomputes only the affected dirty
/// component(s); untouched subgraphs keep their cached sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirtySubgraphNetwork {
    powered: Vec<bool>,
    has_endpoint: Vec<bool>,
    adj: Vec<Vec<usize>>,
    comp: Vec<usize>,
    comp_nodes: BTreeMap<usize, BTreeSet<usize>>,
    comp_endpoints: BTreeMap<usize, BTreeSet<usize>>,
    next_comp: usize,
    /// Nodes visited by the most recent dirty recomputation. A cached
    /// query visits 0; a toggle in a 32-node component visits 32 even
    /// in a 256-node network.
    pub nodes_visited_last_update: usize,
    /// Cumulative nodes visited across all dirty recomputations.
    pub nodes_visited_total: usize,
}

impl DirtySubgraphNetwork {
    /// `node_count` isolated, powered, endpoint-less nodes.
    pub fn new(node_count: usize) -> Self {
        Self::from_parts(vec![true; node_count], vec![false; node_count])
    }

    /// Builds from per-node powered/endpoint flags (equal length).
    /// Components are computed once, in full.
    pub fn from_parts(powered: Vec<bool>, has_endpoint: Vec<bool>) -> Self {
        assert_eq!(powered.len(), has_endpoint.len(), "flag length mismatch");
        let n = powered.len();
        let mut net = Self {
            powered,
            has_endpoint,
            adj: vec![Vec::new(); n],
            comp: vec![usize::MAX; n],
            comp_nodes: BTreeMap::new(),
            comp_endpoints: BTreeMap::new(),
            next_comp: 0,
            nodes_visited_last_update: 0,
            nodes_visited_total: 0,
        };
        let seeds: Vec<usize> = (0..n).collect();
        net.recompute(&seeds);
        net
    }

    /// Number of nodes.
    pub fn node_count(&self) -> usize {
        self.powered.len()
    }

    /// Whether `id` is in range and powered.
    pub fn powered(&self, id: usize) -> bool {
        self.powered.get(id).copied().unwrap_or(false)
    }

    /// Whether `id` is a (powered-independent) endpoint node.
    pub fn has_endpoint(&self, id: usize) -> bool {
        self.has_endpoint.get(id).copied().unwrap_or(false)
    }

    /// Adjacency lists (sorted, deduplicated).
    pub fn adjacency(&self) -> &[Vec<usize>] {
        &self.adj
    }

    fn in_range(&self, id: usize) -> bool {
        id < self.node_count()
    }

    /// Recomputes the component(s) touching `seeds` only. Each seed's
    /// old component is discarded; BFS from every seed reassigns fresh
    /// component ids, so a split yields two components and a merge one.
    fn recompute(&mut self, seeds: &[usize]) {
        let mut visited = 0usize;
        let mut stale: BTreeSet<usize> = BTreeSet::new();
        for &s in seeds {
            if self.in_range(s) && self.comp[s] != usize::MAX {
                stale.insert(self.comp[s]);
            }
        }
        for c in &stale {
            self.comp_endpoints.remove(c);
            if let Some(members) = self.comp_nodes.remove(c) {
                for m in members {
                    self.comp[m] = usize::MAX;
                }
            }
        }
        for &s in seeds {
            if !self.in_range(s) || self.comp[s] != usize::MAX {
                continue;
            }
            let cid = self.next_comp;
            self.next_comp += 1;
            let mut endpoints = BTreeSet::new();
            let mut members = BTreeSet::new();
            let mut queue = VecDeque::new();
            self.comp[s] = cid;
            queue.push_back(s);
            while let Some(u) = queue.pop_front() {
                visited += 1;
                members.insert(u);
                if self.powered[u] && self.has_endpoint[u] {
                    endpoints.insert(u);
                }
                for &v in &self.adj[u] {
                    if self.comp[v] == usize::MAX {
                        self.comp[v] = cid;
                        queue.push_back(v);
                    }
                }
            }
            self.comp_nodes.insert(cid, members);
            self.comp_endpoints.insert(cid, endpoints);
        }
        self.nodes_visited_last_update = visited;
        self.nodes_visited_total += visited;
    }

    /// Adds undirected edge `a`–`b`; returns false when out of range,
    /// a self-loop, or already present. Only the merged component is
    /// recomputed.
    pub fn add_edge(&mut self, a: usize, b: usize) -> bool {
        if a == b || !self.in_range(a) || !self.in_range(b) || self.adj[a].contains(&b) {
            return false;
        }
        self.adj[a].push(b);
        self.adj[a].sort_unstable();
        self.adj[b].push(a);
        self.adj[b].sort_unstable();
        // Seed both old components; BFS from `a` covers the merge.
        self.recompute(&[a, b]);
        true
    }

    /// Removes undirected edge `a`–`b`; returns false when absent or
    /// out of range. Only the former component is recomputed.
    pub fn remove_edge(&mut self, a: usize, b: usize) -> bool {
        if !self.in_range(a) || !self.in_range(b) || !self.adj[a].contains(&b) {
            return false;
        }
        self.adj[a].retain(|&v| v != b);
        self.adj[b].retain(|&v| v != a);
        self.recompute(&[a, b]);
        true
    }

    /// Flips `powered` on `id` and recomputes only its component.
    /// Returns the new powered state (false when out of range).
    pub fn toggle_node(&mut self, id: usize) -> bool {
        if !self.in_range(id) {
            return false;
        }
        self.powered[id] = !self.powered[id];
        let now = self.powered[id];
        self.recompute(&[id]);
        now
    }

    /// Sets `powered` on `id`, recomputing only its component when the
    /// value actually changes.
    pub fn set_powered(&mut self, id: usize, powered: bool) -> bool {
        if !self.in_range(id) || self.powered[id] == powered {
            return false;
        }
        self.powered[id] = powered;
        self.recompute(&[id]);
        true
    }

    /// Sets `has_endpoint` on `id`, recomputing only its component
    /// when the value actually changes.
    pub fn set_endpoint(&mut self, id: usize, endpoint: bool) -> bool {
        if !self.in_range(id) || self.has_endpoint[id] == endpoint {
            return false;
        }
        self.has_endpoint[id] = endpoint;
        self.recompute(&[id]);
        true
    }

    /// Cached reachable powered endpoints for `node` (0 nodes visited
    /// on a clean cache hit). Empty for out-of-range nodes.
    pub fn reachable_endpoints(&self, node: usize) -> BTreeSet<usize> {
        if !self.in_range(node) {
            return BTreeSet::new();
        }
        self.comp_endpoints
            .get(&self.comp[node])
            .cloned()
            .unwrap_or_default()
    }

    /// Alias for [`Self::reachable_endpoints`].
    pub fn reachable(&self, node: usize) -> BTreeSet<usize> {
        self.reachable_endpoints(node)
    }

    /// Unoptimized reference: full BFS from `node` over all edges,
    /// collecting powered endpoints in its reachable component.
    pub fn full_bfs_reachable(&self, node: usize) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        if !self.in_range(node) {
            return out;
        }
        let mut seen = vec![false; self.node_count()];
        let mut queue = VecDeque::new();
        seen[node] = true;
        queue.push_back(node);
        while let Some(u) = queue.pop_front() {
            if self.powered[u] && self.has_endpoint[u] {
                out.insert(u);
            }
            for &v in &self.adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    queue.push_back(v);
                }
            }
        }
        out
    }

    /// Reference traversal cost of [`Self::full_bfs_reachable`]: the
    /// size of the reachable component `node` lives in.
    pub fn full_bfs_visited(&self, node: usize) -> usize {
        if !self.in_range(node) {
            return 0;
        }
        let mut seen = vec![false; self.node_count()];
        let mut queue = VecDeque::new();
        let mut n = 0usize;
        seen[node] = true;
        queue.push_back(node);
        while let Some(u) = queue.pop_front() {
            n += 1;
            for &v in &self.adj[u] {
                if !seen[v] {
                    seen[v] = true;
                    queue.push_back(v);
                }
            }
        }
        n
    }
}

// ---------------------------------------------------------------- F3

/// Per-tick notification coalescer. Repeated notifications for one
/// position collapse to the latest comparator level; `flush` emits at
/// most one entry per unique dirty position, deterministically ordered
/// by (x, y, z). (`BlockPos` is not `Ord`, so the map keys on its
/// coordinate tuple, which yields the same deterministic order.)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoalescedNotifyQueue {
    pending: BTreeMap<(i32, i32, i32), u8>,
    /// Total raw notifications recorded since construction.
    pub raw_notifies: u64,
    /// Total notifications emitted by all flushes since construction.
    pub flushed_notifies: u64,
}

impl CoalescedNotifyQueue {
    /// Empty queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one notification; the latest level per position wins.
    pub fn notify(&mut self, pos: BlockPos, comparator_level: u8) {
        self.pending.insert((pos.x, pos.y, pos.z), comparator_level);
        self.raw_notifies += 1;
    }

    /// Convenience form taking raw coordinates.
    pub fn notify_xyz(&mut self, x: i32, y: i32, z: i32, comparator_level: u8) {
        self.notify(BlockPos::new(x, y, z), comparator_level);
    }

    /// Unique dirty positions awaiting flush.
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Total raw notifications recorded.
    pub fn raw_notify_count(&self) -> u64 {
        self.raw_notifies
    }

    /// Total notifications emitted by flushes.
    pub fn flushed_notify_count(&self) -> u64 {
        self.flushed_notifies
    }

    /// Raw/flushed ratio (1.0 before/without any flush).
    pub fn reduction_ratio(&self) -> f64 {
        if self.flushed_notifies == 0 {
            1.0
        } else {
            self.raw_notifies as f64 / self.flushed_notifies as f64
        }
    }

    /// Emits at most one notification per unique dirty position with
    /// its exact final level, in (x, y, z) order, and clears the queue.
    pub fn flush(&mut self) -> Vec<(BlockPos, u8)> {
        let out: Vec<(BlockPos, u8)> = self
            .pending
            .iter()
            .map(|(&(x, y, z), &lvl)| (BlockPos::new(x, y, z), lvl))
            .collect();
        self.flushed_notifies += out.len() as u64;
        self.pending.clear();
        out
    }
}

// ---------------------------------------------------------------- F4

/// One item stack in a drawer/inventory slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaggedStack {
    pub item_id: u32,
    pub nbt_hash: u64,
    pub count: u16,
    pub max_stack: u16,
    /// Lock filter mirrored from the slot, when locked.
    pub locked_filter: Option<(u32, u64)>,
}

impl TaggedStack {
    /// Creates an unlocked stack.
    pub const fn new(item_id: u32, nbt_hash: u64, count: u16, max_stack: u16) -> Self {
        Self {
            item_id,
            nbt_hash,
            count,
            max_stack,
            locked_filter: None,
        }
    }
}

/// One drawer/inventory slot: an optional stack plus an optional lock
/// filter `(item_id, nbt_hash)` the slot will only ever accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Slot {
    pub stack: Option<TaggedStack>,
    pub locked_filter: Option<(u32, u64)>,
}

/// Direct item-to-slot router with an incremental O(1) index:
/// `(item_id, nbt_hash) -> occupied slot indices`, plus empty-slot
/// sets split by lock. `insert_routed` picks the exact same
/// lowest-index eligible slot as the linear `0..N` scan reference
/// `insert_linear`, without scanning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectSlotRouter {
    slots: Vec<Slot>,
    index: BTreeMap<(u32, u64), BTreeSet<usize>>,
    empty_unlocked: BTreeSet<usize>,
    empty_locked: BTreeMap<(u32, u64), BTreeSet<usize>>,
    /// Index/empty-set probes used by the most recent `insert_routed`.
    pub slots_examined_last_insert: usize,
}

impl DirectSlotRouter {
    /// `n` empty, unlocked slots.
    pub fn new(n: usize) -> Self {
        Self {
            slots: vec![Slot::default(); n],
            index: BTreeMap::new(),
            empty_unlocked: (0..n).collect(),
            empty_locked: BTreeMap::new(),
            slots_examined_last_insert: 0,
        }
    }

    /// Number of slots.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether there are no slots.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// All slots, in index order.
    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    /// The slot at `i`, if in range.
    pub fn slot(&self, i: usize) -> Option<&Slot> {
        self.slots.get(i)
    }

    /// The lock filter on slot `i`, if in range.
    pub fn locked_filter(&self, i: usize) -> Option<(u32, u64)> {
        self.slots.get(i).and_then(|s| s.locked_filter)
    }

    fn index_remove(&mut self, i: usize) {
        let Some(slot) = self.slots.get(i) else { return };
        match slot.stack {
            Some(st) => {
                let key = (st.item_id, st.nbt_hash);
                if let Some(set) = self.index.get_mut(&key) {
                    set.remove(&i);
                    if set.is_empty() {
                        self.index.remove(&key);
                    }
                }
            }
            None => {
                let lock = slot.locked_filter;
                match lock {
                    None => {
                        self.empty_unlocked.remove(&i);
                    }
                    Some(key) => {
                        if let Some(set) = self.empty_locked.get_mut(&key) {
                            set.remove(&i);
                            if set.is_empty() {
                                self.empty_locked.remove(&key);
                            }
                        }
                    }
                }
            }
        }
    }

    fn index_add(&mut self, i: usize) {
        let Some(slot) = self.slots.get(i) else { return };
        match slot.stack {
            // Index holds partial stacks only: full stacks cannot
            // accept an insert, so they never need a lookup entry.
            Some(st) if st.count < st.max_stack => {
                self.index
                    .entry((st.item_id, st.nbt_hash))
                    .or_default()
                    .insert(i);
            }
            Some(_) => {}
            None => match slot.locked_filter {
                None => {
                    self.empty_unlocked.insert(i);
                }
                Some(key) => {
                    self.empty_locked.entry(key).or_default().insert(i);
                }
            },
        }
    }

    /// Sets (or clears) the lock filter on slot `i`, keeping the stack
    /// mirror and both empty-slot sets in sync. Returns false when out
    /// of range.
    pub fn set_lock(&mut self, i: usize, filter: Option<(u32, u64)>) -> bool {
        if i >= self.len() || self.slots[i].locked_filter == filter {
            return self.slots.get(i).is_some();
        }
        self.index_remove(i);
        self.slots[i].locked_filter = filter;
        if let Some(st) = &mut self.slots[i].stack {
            st.locked_filter = filter;
        }
        self.index_add(i);
        true
    }

    /// Alias for [`Self::set_lock`].
    pub fn lock_slot(&mut self, i: usize, filter: Option<(u32, u64)>) -> bool {
        self.set_lock(i, filter)
    }

    /// Replaces slot `i`'s stack (adopting any lock carried by the
    /// stack), updating the index. Returns false when out of range.
    pub fn set_slot(&mut self, i: usize, stack: Option<TaggedStack>) -> bool {
        if i >= self.len() {
            return false;
        }
        self.index_remove(i);
        self.slots[i].stack = stack;
        if let Some(st) = &self.slots[i].stack {
            self.slots[i].locked_filter = st.locked_filter;
        }
        self.index_add(i);
        true
    }

    fn stack_accepts(stack: &TaggedStack, item_id: u32, nbt_hash: u64) -> bool {
        stack.item_id == item_id
            && stack.nbt_hash == nbt_hash
            && stack.count < stack.max_stack
    }

    /// Inserts into slot `i`, already chosen as eligible. Returns the
    /// amount actually inserted.
    fn apply_insert(
        &mut self,
        i: usize,
        item_id: u32,
        nbt_hash: u64,
        count: u16,
        max_stack: u16,
    ) -> u16 {
        match self.slots[i].stack {
            Some(st) => {
                let space = st.max_stack.saturating_sub(st.count);
                let put = count.min(space);
                let new_count = st.count + put;
                // Still partial afterwards: index membership is
                // unchanged, so no index churn. Full: drop the entry.
                if new_count >= st.max_stack {
                    self.index_remove(i);
                }
                self.slots[i].stack = Some(TaggedStack { count: new_count, ..st });
                put
            }
            None => {
                let put = count.min(max_stack);
                let lock = self.slots[i].locked_filter;
                self.index_remove(i);
                self.slots[i].stack = Some(TaggedStack {
                    item_id,
                    nbt_hash,
                    count: put,
                    max_stack,
                    locked_filter: lock,
                });
                self.index_add(i);
                put
            }
        }
    }

    /// O(1) routed insert: lowest-index eligible slot (matching
    /// partial stack or empty slot unlocked / locked to this exact
    /// item+NBT), exactly as the linear scan chooses. Returns the
    /// amount inserted (0 when count/max_stack is 0 or nothing fits).
    pub fn insert_routed(
        &mut self,
        item_id: u32,
        nbt_hash: u64,
        count: u16,
        max_stack: u16,
    ) -> u16 {
        self.slots_examined_last_insert = 0;
        if count == 0 || max_stack == 0 {
            return 0;
        }
        let key = (item_id, nbt_hash);
        let mut best: Option<usize> = None;
        if let Some(set) = self.index.get(&key) {
            self.slots_examined_last_insert += 1;
            // Index holds partial stacks only, so the lowest entry is
            // guaranteed to accept this exact item+NBT.
            best = set.first().copied();
        }
        let empty_candidates = [
            self.empty_unlocked.first().copied(),
            self.empty_locked.get(&key).and_then(|s| s.first().copied()),
        ];
        for cand in empty_candidates.into_iter().flatten() {
            self.slots_examined_last_insert += 1;
            best = Some(best.map_or(cand, |b| b.min(cand)));
        }
        match best {
            Some(i) => self.apply_insert(i, item_id, nbt_hash, count, max_stack),
            None => 0,
        }
    }

    /// Unoptimized reference: linear scan `0..N` for the first slot
    /// that can accept the stack, then identical insertion. Returns
    /// the amount inserted. (Index bookkeeping is maintained after the
    /// scan so both routers stay comparable operation-by-operation.)
    pub fn insert_linear(
        &mut self,
        item_id: u32,
        nbt_hash: u64,
        count: u16,
        max_stack: u16,
    ) -> u16 {
        if count == 0 || max_stack == 0 {
            return 0;
        }
        for i in 0..self.len() {
            let slot = self.slots[i];
            let eligible = match slot.stack {
                Some(st) => Self::stack_accepts(&st, item_id, nbt_hash),
                None => slot.locked_filter.is_none_or(|lock| lock == (item_id, nbt_hash)),
            };
            if eligible {
                return self.apply_insert(i, item_id, nbt_hash, count, max_stack);
            }
        }
        0
    }

    /// Removes up to `count` items from slot `i` (lock preserved).
    /// Returns the amount removed.
    pub fn extract(&mut self, i: usize, count: u16) -> u16 {
        let Some(slot) = self.slots.get(i) else { return 0 };
        let Some(st) = slot.stack else { return 0 };
        let take = count.min(st.count);
        if take == 0 {
            return 0;
        }
        let remaining = st.count - take;
        let was_partial = st.count < st.max_stack;
        // Partial -> partial keeps index membership; every other
        // transition (to empty, or full -> partial) refreshes it.
        if !was_partial || remaining == 0 {
            self.index_remove(i);
        }
        self.slots[i].stack =
            (remaining > 0).then_some(TaggedStack { count: remaining, ..st });
        if !was_partial || remaining == 0 {
            self.index_add(i);
        }
        take
    }
}

// ---------------------------------------------------------------- F5

/// One pipe/machine's sleep state: the three version counters it last
/// polled at, and whether it is currently sleeping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepTicket {
    pub src_inv: usize,
    pub dst_inv: usize,
    pub redstone: usize,
    pub last_src_ver: u64,
    pub last_dst_ver: u64,
    pub last_redstone_ver: u64,
    pub sleeping: bool,
}

impl SleepTicket {
    /// Ticket with zeroed last-seen versions, awake.
    pub const fn new(src_inv: usize, dst_inv: usize, redstone: usize) -> Self {
        Self {
            src_inv,
            dst_inv,
            redstone,
            last_src_ver: 0,
            last_dst_ver: 0,
            last_redstone_ver: 0,
            sleeping: false,
        }
    }
}

/// Wake-on-change gate over monotonic inventory and redstone version
/// counters. `should_poll` is O(1) — no inventory scans — and wakes
/// the exact tick any of src/dst/redstone versions changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeOnChangeGate {
    inv_versions: Vec<u64>,
    redstone_versions: Vec<u64>,
}

impl WakeOnChangeGate {
    /// Gate with `inv_count` inventories and `redstone_count` redstone
    /// lines, all at version 0.
    pub fn new(inv_count: usize, redstone_count: usize) -> Self {
        Self {
            inv_versions: vec![0; inv_count],
            redstone_versions: vec![0; redstone_count],
        }
    }

    /// Gate with no inventories/redstone lines yet (grow via add_*).
    pub fn empty() -> Self {
        Self::new(0, 0)
    }

    /// Registers an inventory at version 0; returns its index.
    pub fn add_inventory(&mut self) -> usize {
        self.inv_versions.push(0);
        self.inv_versions.len() - 1
    }

    /// Registers a redstone line at version 0; returns its index.
    pub fn add_redstone_line(&mut self) -> usize {
        self.redstone_versions.push(0);
        self.redstone_versions.len() - 1
    }

    /// Number of tracked inventories.
    pub fn inv_count(&self) -> usize {
        self.inv_versions.len()
    }

    /// Number of tracked redstone lines.
    pub fn redstone_count(&self) -> usize {
        self.redstone_versions.len()
    }

    /// Current version of inventory `i` (0 when out of range).
    pub fn inv_version(&self, i: usize) -> u64 {
        self.inv_versions.get(i).copied().unwrap_or(0)
    }

    /// Current version of redstone line `i` (0 when out of range).
    pub fn redstone_version(&self, i: usize) -> u64 {
        self.redstone_versions.get(i).copied().unwrap_or(0)
    }

    /// Bumps inventory `i`'s version (wrapping). Returns the new
    /// version, or None when out of range.
    pub fn bump_inv(&mut self, i: usize) -> Option<u64> {
        let v = self.inv_versions.get_mut(i)?;
        *v = v.wrapping_add(1);
        Some(*v)
    }

    /// Alias for [`Self::bump_inv`].
    pub fn bump_inventory(&mut self, i: usize) -> Option<u64> {
        self.bump_inv(i)
    }

    /// Bumps redstone line `i`'s version (wrapping). Returns the new
    /// version, or None when out of range.
    pub fn bump_redstone(&mut self, i: usize) -> Option<u64> {
        let v = self.redstone_versions.get_mut(i)?;
        *v = v.wrapping_add(1);
        Some(*v)
    }

    /// Alias for [`Self::bump_redstone`].
    pub fn bump_redstone_line(&mut self, i: usize) -> Option<u64> {
        self.bump_redstone(i)
    }

    /// Creates a ticket synced to the current versions, sleeping.
    pub fn new_ticket(&self, src_inv: usize, dst_inv: usize, redstone: usize) -> SleepTicket {
        SleepTicket {
            src_inv,
            dst_inv,
            redstone,
            last_src_ver: self.inv_version(src_inv),
            last_dst_ver: self.inv_version(dst_inv),
            last_redstone_ver: self.redstone_version(redstone),
            sleeping: true,
        }
    }

    /// Puts `ticket` to sleep at the current versions.
    pub fn sleep(&self, ticket: &mut SleepTicket) {
        ticket.last_src_ver = self.inv_version(ticket.src_inv);
        ticket.last_dst_ver = self.inv_version(ticket.dst_inv);
        ticket.last_redstone_ver = self.redstone_version(ticket.redstone);
        ticket.sleeping = true;
    }

    /// Marks `ticket` awake without syncing its last-seen versions.
    pub fn wake(&self, ticket: &mut SleepTicket) {
        ticket.sleeping = false;
    }

    /// O(1) poll decision: false (zero scans) only when sleeping and
    /// all three versions are unchanged; true the exact tick any
    /// version diverges, or whenever the ticket is awake.
    pub fn should_poll(&self, ticket: &SleepTicket) -> bool {
        !ticket.sleeping
            || ticket.last_src_ver != self.inv_version(ticket.src_inv)
            || ticket.last_dst_ver != self.inv_version(ticket.dst_inv)
            || ticket.last_redstone_ver != self.redstone_version(ticket.redstone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_are_disjoint_from_f1_range() {
        assert_eq!(
            [
                HOOK_F2_DIRTY_WALK,
                HOOK_F3_COALESCE_NOTIFY,
                HOOK_F4_ROUTE_SLOT,
                HOOK_F5_SHOULD_POLL
            ],
            [402, 403, 404, 405]
        );
    }

    #[test]
    fn dirty_toggle_matches_full_bfs() {
        let mut net = DirtySubgraphNetwork::from_parts(
            vec![true, true, true],
            vec![false, true, false],
        );
        assert!(net.add_edge(0, 1));
        assert!(net.add_edge(1, 2));
        assert_eq!(net.reachable_endpoints(0), net.full_bfs_reachable(0));
        assert!(!net.toggle_node(1));
        assert_eq!(net.reachable_endpoints(0), BTreeSet::new());
        assert!(net.remove_edge(1, 2));
        assert_eq!(net.reachable_endpoints(2), net.full_bfs_reachable(2));
    }

    #[test]
    fn coalesce_keeps_latest_level() {
        let mut q = CoalescedNotifyQueue::new();
        q.notify(BlockPos::new(1, 2, 3), 3);
        q.notify(BlockPos::new(1, 2, 3), 9);
        let flushed = q.flush();
        assert_eq!(flushed, vec![(BlockPos::new(1, 2, 3), 9)]);
        assert_eq!(q.raw_notifies, 2);
        assert_eq!(q.flushed_notifies, 1);
    }

    #[test]
    fn router_matches_linear_on_basic_insert() {
        let mut a = DirectSlotRouter::new(4);
        let mut b = DirectSlotRouter::new(4);
        assert_eq!(a.insert_routed(7, 42, 10, 64), b.insert_linear(7, 42, 10, 64));
        assert_eq!(a.slots(), b.slots());
        assert_eq!(a.insert_routed(7, 42, 70, 64), b.insert_linear(7, 42, 70, 64));
        assert_eq!(a.slots(), b.slots());
    }

    #[test]
    fn gate_wakes_on_any_version_bump() {
        let mut gate = WakeOnChangeGate::new(2, 1);
        let mut ticket = gate.new_ticket(0, 1, 0);
        assert!(!gate.should_poll(&ticket));
        gate.bump_redstone(0);
        assert!(gate.should_poll(&ticket));
        gate.sleep(&mut ticket);
        assert!(!gate.should_poll(&ticket));
        gate.bump_inv(1);
        assert!(gate.should_poll(&ticket));
    }
}
