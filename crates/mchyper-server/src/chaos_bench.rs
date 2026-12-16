//! Flagship 4-Base Hooked-Up Chaos Benchmark.
//!
//! Programmatically builds massive hooked-up bases (pipes polling
//! blocked/full output chests, drawer walls with partial stacks and
//! NBT-tagged items, powered/processing machines flipping states,
//! moving entities, and cross-base Ender/Flux links) and runs the
//! exact same deterministic workload twice:
//!
//! 1. [`run_unoptimized_single_core`]: single-threaded, linear
//!    visited-list scans (F1 absent), a full network BFS re-walk on
//!    every pipe state flip (F2 absent), uncoalesced per-item neighbor
//!    notifies (F3 absent), linear slot-0..N destination scans (F4
//!    absent), and polling every blocked/empty pipe every tick (F5
//!    absent) — the Stock ATM10 single-core model.
//! 2. [`run_mchyper_optimized_parallel`]: all bases ticked in parallel
//!    via `std::thread::scope` with a deterministic cross-base barrier;
//!    `IndexedVec` O(1) visited checks (F1), dirty-only memoized
//!    subgraph reachability (F2), per-tick coalesced notifies (F3),
//!    O(1)-ish indexed `(item_id, nbt_hash)` direct slot routing (F4),
//!    and version/signature-gated wake-on-change sleep for pipes that
//!    are blocked or empty (F5).
//!
//! Both implementations apply the *same logical rules* (same
//! destination preference: first matching partial slot, else first
//! empty slot; same path/blocked/maker rules) through different data
//! structures, so final item totals, transfers, and crafts must match
//! bit-for-bit. Every decision is derived from a pure SplitMix64-based
//! hash of `(seed, base, tick, kind, index)`, so skipping a poll can
//! never change the outcome stream.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::time::Instant;

use mchyper_core::SplitMix64;
use mchyper_core::entity::{EntityId, EntityTable};
use mchyper_jvmrt::IndexedVec;

/// Ender/Flux links per base (16 total at the default 4 bases).
pub const LINKS_PER_BASE: usize = 4;
/// Stock ATM10 reference single-base p50 floor, in microseconds.
pub const STOCK_ATM10_P50_US_MIN: u64 = 207_000;
/// Stock ATM10 reference single-base p50 ceiling, in microseconds.
pub const STOCK_ATM10_P50_US_MAX: u64 = 268_000;

const KIND_SEED: u64 = 1;
const KIND_MACHINE_STATE: u64 = 2;
const KIND_MACHINE_PULL: u64 = 3;
const KIND_PIPE_BLOCKED: u64 = 4;
const KIND_PIPE_SEED: u64 = 5;
const KIND_SLOT_SEED: u64 = 6;
const KIND_ENTITY_SEED: u64 = 7;
const KIND_PATH_STEP: u64 = 8;

const MACHINE_POWERED: u8 = 0;
const MACHINE_PROCESSING: u8 = 3;
const STACK_LIMIT: u32 = 64;

/// Workload shape for the chaos benchmark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChaosConfig {
    /// Number of bases.
    pub bases: usize,
    /// Pipes per base (800 total at defaults).
    pub pipes_per_base: usize,
    /// Drawer banks per base (256 total at defaults).
    pub drawers_per_base: usize,
    /// Slots per drawer bank (8,192 total at defaults).
    pub slots_per_drawer: usize,
    /// Machines per base (64 total at defaults).
    pub machines_per_base: usize,
    /// Entities per base (160 total at defaults).
    pub entities_per_base: usize,
    /// Ticks to simulate.
    pub ticks: u64,
    /// Deterministic seed.
    pub seed: u64,
}

impl Default for ChaosConfig {
    fn default() -> Self {
        Self {
            bases: 4,
            pipes_per_base: 200,
            drawers_per_base: 64,
            slots_per_drawer: 32,
            machines_per_base: 16,
            entities_per_base: 40,
            ticks: 100,
            seed: 0x4B41_5345_1211,
        }
    }
}

impl ChaosConfig {
    const fn total_slots(&self) -> usize {
        self.drawers_per_base.saturating_mul(self.slots_per_drawer)
    }

    const fn links_per_base(&self) -> usize {
        if self.total_slots() >= 2 * LINKS_PER_BASE {
            LINKS_PER_BASE
        } else {
            0
        }
    }
}

/// Outcome of one full chaos run (either implementation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChaosRunResult {
    /// Items present before tick 0.
    pub initial_items: u64,
    /// Items present after the final tick.
    pub final_items: u64,
    /// Pipe-to-drawer item moves.
    pub items_transferred: u64,
    /// Machine input-to-output crafts (1-to-1 transforms).
    pub items_crafted: u64,
    /// Cross-base link item moves.
    pub links_transferred: u64,
    /// Ticks simulated.
    pub ticks_run: u64,
    /// Total pipes across all bases.
    pub total_pipes: usize,
    /// Total drawer slots across all bases.
    pub total_drawer_slots: usize,
    /// Total machines across all bases.
    pub total_machines: usize,
    /// Total entities (spawned) across all bases.
    pub total_entities: usize,
    /// Total cross-base links across all bases.
    pub total_links: usize,
    /// Live entities at the end of the run.
    pub live_entities: usize,
    /// Median per-tick duration, microseconds.
    pub p50_us: u64,
    /// 95th-percentile per-tick duration, microseconds.
    pub p95_us: u64,
    /// Outcome-derived work checksum (same logical work in both runs).
    pub work_checksum: u64,
}

/// Head-to-head comparison of both implementations on one config.
#[derive(Debug, Clone, PartialEq)]
pub struct ChaosComparison {
    /// Number of bases in the compared config.
    pub bases: usize,
    /// Deterministic seed of the compared config.
    pub seed: u64,
    /// Unoptimized single-core result.
    pub unopt: ChaosRunResult,
    /// MC Hyper optimized parallel result.
    pub mchyper: ChaosRunResult,
    /// Items present before tick 0 (identical for both runs).
    pub initial_items: u64,
    /// Unoptimized final item total.
    pub unopt_final_items: u64,
    /// Optimized final item total.
    pub mchyper_final_items: u64,
    /// Items conserved (`initial == final` in both runs when exact).
    pub total_items_conserved: u64,
    /// Items created beyond the initial total (0 when exact).
    pub dupes: u64,
    /// Items destroyed below the initial total (0 when exact).
    pub losses: u64,
    /// Whether both runs match exactly on items, transfers, crafts.
    pub parity_exact: bool,
    /// Unoptimized median tick time, microseconds.
    pub unopt_p50_us: u64,
    /// Unoptimized p95 tick time, microseconds.
    pub unopt_p95_us: u64,
    /// Optimized median tick time, microseconds.
    pub mchyper_p50_us: u64,
    /// Optimized p95 tick time, microseconds.
    pub mchyper_p95_us: u64,
    /// `unopt_p50_us / mchyper_p50_us`.
    pub p50_speedup_x: f64,
    /// `unopt_p95_us / mchyper_p95_us`.
    pub p95_speedup_x: f64,
}

/// Pure SplitMix64-derived deterministic value for one decision point.
fn det_u64(seed: u64, base: usize, tick: u64, kind: u64, index: usize) -> u64 {
    let mut combined = seed;
    combined ^= (base as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    combined ^= tick.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    combined ^= kind.wrapping_mul(0x1656_667B_19E3_7793);
    combined ^= (index as u64).wrapping_mul(0x27D4_EB2F_1656_667B);
    SplitMix64::new(combined).next_u64()
}

#[derive(Debug, Clone, Copy)]
struct Slot {
    item_id: u32,
    nbt_hash: u64,
    count: u32,
    locked: bool,
    version: u64,
}

#[derive(Debug, Clone, Copy)]
struct Pipe {
    item_id: u32,
    nbt_hash: u64,
    held: u32,
    blocked: bool,
    prev_blocked: bool,
    sleep_sig: Option<(bool, bool)>,
    version: u64,
}

#[derive(Debug, Clone, Copy)]
struct Machine {
    state: u8,
    input: u32,
    output: u32,
}

#[derive(Debug, Clone, Copy)]
struct OutLink {
    buffer: u32,
}

/// Optimized-only direct-routing index (F4): per-key partial slots and
/// the ordered set of empty drawer slots. Slot ranges reserved for
/// cross-base links are excluded.
#[derive(Debug, Default)]
struct OptIndex {
    partial: HashMap<(u32, u64), BTreeSet<usize>>,
    empty: BTreeSet<usize>,
}

impl OptIndex {
    fn build(slots: &[Slot], drawer_start: usize) -> Self {
        let mut index = Self::default();
        for (idx, slot) in slots.iter().enumerate().skip(drawer_start) {
            index.insert_slot(idx, slot);
        }
        index
    }

    fn insert_slot(&mut self, idx: usize, slot: &Slot) {
        if slot.locked {
            return;
        }
        if slot.count == 0 {
            self.empty.insert(idx);
        } else if slot.count < STACK_LIMIT {
            self.partial
                .entry((slot.item_id, slot.nbt_hash))
                .or_default()
                .insert(idx);
        }
    }

    fn remove_slot(&mut self, idx: usize, slot: &Slot) {
        self.empty.remove(&idx);
        if slot.count > 0
            && let Some(set) = self.partial.get_mut(&(slot.item_id, slot.nbt_hash))
        {
            set.remove(&idx);
        }
    }

    /// First slot the linear scan would pick: first matching partial
    /// stack, else first empty slot.
    fn destination(&self, item_id: u32, nbt_hash: u64) -> Option<usize> {
        self.partial
            .get(&(item_id, nbt_hash))
            .and_then(|set| set.first().copied())
            .or_else(|| self.empty.first().copied())
    }
}

#[derive(Debug)]
struct BaseState {
    slots: Vec<Slot>,
    pipes: Vec<Pipe>,
    machines: Vec<Machine>,
    entities: EntityTable,
    entity_ids: Vec<EntityId>,
    out_links: Vec<OutLink>,
    link_slots: usize,
    opt_index: Option<OptIndex>,
    items_transferred: u64,
    items_crafted: u64,
    links_transferred: u64,
    polls: u64,
    notify_work: u64,
    skipped_polls: u64,
    work_checksum: u64,
}

impl BaseState {
    fn drawer_start(&self) -> usize {
        2 * self.link_slots
    }

    fn total_items(&self) -> u64 {
        let slots: u64 = self.slots.iter().map(|slot| u64::from(slot.count)).sum();
        let pipes: u64 = self.pipes.iter().map(|pipe| u64::from(pipe.held)).sum();
        let machines: u64 = self
            .machines
            .iter()
            .map(|machine| u64::from(machine.input) + u64::from(machine.output))
            .sum();
        let links: u64 = self.out_links.iter().map(|link| u64::from(link.buffer)).sum();
        slots + pipes + machines + links
    }

    fn refresh_opt_slot(&mut self, idx: usize) {
        let Some(index) = self.opt_index.as_mut() else {
            return;
        };
        // Rebuild membership for this slot from its current state: the
        // pre-mutation key is gone, so remove by scanning sets is
        // avoided by callers removing before mutation; here we only
        // drop a stale empty entry before reinserting.
        index.empty.remove(&idx);
        let slot = self.slots[idx];
        index.insert_slot(idx, &slot);
    }

    fn opt_remove_slot(&mut self, idx: usize) {
        let slot = self.slots[idx];
        if let Some(index) = self.opt_index.as_mut() {
            index.remove_slot(idx, &slot);
        }
    }
}

/// Item key carried by a pipe/link/machine index, seeded deterministically.
fn item_key(seed: u64, base: usize, kind: u64, index: usize) -> (u32, u64) {
    let h = det_u64(seed, base, 0, kind, index);
    (1 + u32::try_from(h % 16).unwrap_or(0), 0xA00 + (h >> 16) % 4)
}

fn build_bases(cfg: &ChaosConfig, optimized: bool) -> Vec<BaseState> {
    let bases = cfg.bases.max(1);
    let total_slots = cfg.total_slots();
    let link_slots = cfg.links_per_base();
    let drawer_start = 2 * link_slots;
    let mut states = Vec::with_capacity(bases);
    for base in 0..bases {
        let mut slots = Vec::with_capacity(total_slots.max(1));
        for idx in 0..total_slots {
            let h = det_u64(cfg.seed, base, 0, KIND_SLOT_SEED, idx);
            let slot = if idx < link_slots {
                let (item_id, nbt_hash) = item_key(cfg.seed, base, KIND_SLOT_SEED, idx + 1000);
                Slot {
                    item_id,
                    nbt_hash,
                    count: 4 + u32::try_from(h % 13).unwrap_or(0),
                    locked: false,
                    version: 0,
                }
            } else if idx < drawer_start {
                let local = idx - link_slots;
                let (item_id, nbt_hash) = item_key(cfg.seed, base, KIND_SLOT_SEED, local + 2000);
                let count = u32::try_from(h % 8).unwrap_or(0);
                Slot {
                    item_id: if count == 0 { 0 } else { item_id },
                    nbt_hash: if count == 0 { 0 } else { nbt_hash },
                    count,
                    locked: false,
                    version: 0,
                }
            } else if h % 100 < 30 {
                Slot {
                    item_id: 0,
                    nbt_hash: 0,
                    count: 0,
                    locked: (h >> 40).is_multiple_of(8),
                    version: 0,
                }
            } else {
                let count = 1 + u32::try_from((h >> 8) % 64).unwrap_or(0);
                let (item_id, nbt_hash) = item_key(cfg.seed, base, KIND_SLOT_SEED, idx);
                Slot {
                    item_id,
                    nbt_hash,
                    count,
                    locked: (h >> 32).is_multiple_of(8),
                    version: 0,
                }
            };
            slots.push(slot);
        }
        if slots.len() < drawer_start.max(1) {
            slots.resize(
                drawer_start.max(1),
                Slot {
                    item_id: 0,
                    nbt_hash: 0,
                    count: 0,
                    locked: false,
                    version: 0,
                },
            );
        }
        let pipes: Vec<Pipe> = (0..cfg.pipes_per_base.max(1))
            .map(|idx| {
                let h = det_u64(cfg.seed, base, 0, KIND_PIPE_SEED, idx);
                let (item_id, nbt_hash) = item_key(cfg.seed, base, KIND_PIPE_SEED, idx);
                let blocked = h % 100 < 60;
                Pipe {
                    item_id,
                    nbt_hash,
                    held: if h.is_multiple_of(10) {
                        0
                    } else {
                        4 + u32::try_from((h >> 8) % 44).unwrap_or(0)
                    },
                    blocked,
                    prev_blocked: blocked,
                    sleep_sig: None,
                    version: 0,
                }
            })
            .collect();
        let machines: Vec<Machine> = (0..cfg.machines_per_base.max(1))
            .map(|idx| {
                let h = det_u64(cfg.seed, base, 0, KIND_SEED, idx);
                Machine {
                    state: u8::try_from(h % 5).unwrap_or(0),
                    input: u32::try_from(h % 8).unwrap_or(0),
                    output: u32::try_from((h >> 8) % 4).unwrap_or(0),
                }
            })
            .collect();
        let mut entities = EntityTable::new();
        let mut entity_ids = Vec::with_capacity(cfg.entities_per_base);
        for idx in 0..cfg.entities_per_base {
            let h = det_u64(cfg.seed, base, 0, KIND_ENTITY_SEED, idx);
            let pos = [
                f64::from(u32::try_from(base).unwrap_or(0)) * 256.0
                    + f64::from(u32::try_from(idx % 8).unwrap_or(0)) * 16.0
                    + f64::from(u32::try_from(h % 16).unwrap_or(0)),
                64.0,
                f64::from(u32::try_from(idx / 8).unwrap_or(0)) * 16.0,
            ];
            let vel = [
                f64::from(i32::try_from(h % 5).unwrap_or(0) - 2) * 0.25,
                0.0,
                f64::from(i32::try_from((h >> 8) % 5).unwrap_or(0) - 2) * 0.25,
            ];
            if let Ok(id) = entities.spawn(u16::try_from(idx % 8).unwrap_or(0) + 1, pos, vel) {
                entity_ids.push(id);
            }
        }
        let opt_index = optimized.then(|| OptIndex::build(&slots, drawer_start));
        states.push(BaseState {
            slots,
            pipes,
            machines,
            entities,
            entity_ids,
            out_links: (0..link_slots).map(|_| OutLink { buffer: 0 }).collect(),
            link_slots,
            opt_index,
            items_transferred: 0,
            items_crafted: 0,
            links_transferred: 0,
            polls: 0,
            notify_work: 0,
            skipped_polls: 0,
            work_checksum: 0,
        });
    }
    states
}

fn pipe_blocked_at(cfg: &ChaosConfig, base: usize, tick: u64, pipe: usize) -> bool {
    // Tick 0 uses the seeded blocked flag so tick-0 flips are rare.
    tick == 0
        || det_u64(cfg.seed, base, tick, KIND_PIPE_BLOCKED, pipe) % 100 < 60
}

fn pipe_path_len(cfg: &ChaosConfig, base: usize, pipe: usize) -> usize {
    12 + usize::try_from(det_u64(cfg.seed, base, 0, KIND_PATH_STEP, pipe) % 13).unwrap_or(0)
}

fn pipe_path_node(pipe_count: usize, pipe: usize, step: usize, stride: usize) -> usize {
    if pipe_count == 0 {
        return 0;
    }
    (pipe + stride.saturating_mul(step)) % pipe_count
}

fn pipe_stride(cfg: &ChaosConfig, base: usize, pipe: usize) -> usize {
    1 + usize::try_from(det_u64(cfg.seed, base, 0, KIND_PATH_STEP, pipe + 10_000) % 3).unwrap_or(0)
}

fn neighbors(node: usize, count: usize) -> [usize; 4] {
    if count <= 1 {
        return [node; 4];
    }
    [
        (node + count - 1) % count,
        (node + 1) % count,
        (node + 7) % count,
        (node + count - 7 % count) % count,
    ]
}

/// Full BFS re-walk used by the unoptimized run (F2 absent).
fn bfs_component_size(count: usize, start: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let mut visited = vec![false; count];
    let mut queue = VecDeque::new();
    visited[start % count] = true;
    queue.push_back(start % count);
    let mut size = 0usize;
    while let Some(node) = queue.pop_front() {
        size += 1;
        for next in neighbors(node, count) {
            if !visited[next] {
                visited[next] = true;
                queue.push_back(next);
            }
        }
    }
    size
}

/// Dirty-subgraph DFS used by the optimized run (F2): computes a
/// component once per tick and memoizes it for every node in it.
fn component_sizes(count: usize) -> Vec<usize> {
    let mut sizes = vec![0usize; count];
    let mut seen = vec![false; count];
    for start in 0..count {
        if seen[start] {
            continue;
        }
        let mut members = Vec::new();
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(node) = stack.pop() {
            members.push(node);
            for next in neighbors(node, count) {
                if !seen[next] {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        let size = members.len();
        for node in members {
            sizes[node] = size;
        }
    }
    sizes
}

fn run_machine_phase(base_state: &mut BaseState, cfg: &ChaosConfig, base: usize, tick: u64) {
    let drawer_start = base_state.drawer_start();
    let drawer_count = base_state.slots.len().saturating_sub(drawer_start).max(1);
    for mi in 0..base_state.machines.len() {
        let state = u8::try_from(det_u64(cfg.seed, base, tick, KIND_MACHINE_STATE, mi) % 5)
            .unwrap_or(0);
        base_state.machines[mi].state = state;
        if state == MACHINE_POWERED {
            let rel = usize::try_from(
                det_u64(cfg.seed, base, tick, KIND_MACHINE_PULL, mi) % (drawer_count as u64),
            )
            .unwrap_or(0);
            let idx = drawer_start + rel;
            if idx < base_state.slots.len() {
                let slot = base_state.slots[idx];
                if slot.count > 0 && !slot.locked {
                    base_state.opt_remove_slot(idx);
                    base_state.slots[idx].count -= 1;
                    if base_state.slots[idx].count == 0 {
                        base_state.slots[idx].item_id = 0;
                        base_state.slots[idx].nbt_hash = 0;
                    }
                    base_state.slots[idx].version += 1;
                    base_state.refresh_opt_slot(idx);
                    base_state.machines[mi].input += 1;
                }
            }
        }
        if state == MACHINE_PROCESSING
            && base_state.machines[mi].input > 0
            && base_state.machines[mi].output < STACK_LIMIT
        {
            base_state.machines[mi].input -= 1;
            base_state.machines[mi].output += 1;
            base_state.items_crafted += 1;
        }
        // Push one finished item into the local pipe buffer (conserves
        // items: machine output -> pipe held -> drawer wall).
        let pipe_idx = mi % base_state.pipes.len().max(1);
        if pipe_idx < base_state.pipes.len()
            && base_state.machines[mi].output > 0
            && base_state.pipes[pipe_idx].held < STACK_LIMIT
        {
            base_state.machines[mi].output -= 1;
            base_state.pipes[pipe_idx].held += 1;
            base_state.pipes[pipe_idx].version += 1;
        }
    }
}

fn run_entity_phase(base_state: &mut BaseState) {
    let ids = std::mem::take(&mut base_state.entity_ids);
    for id in &ids {
        if let Some(record) = base_state.entities.get(*id).copied() {
            let pos = [
                record.pos[0] + record.vel[0],
                record.pos[1] + record.vel[1],
                record.pos[2] + record.vel[2],
            ];
            if base_state.entities.set_motion(*id, pos, record.vel).is_err() {
                // Finite positions/velocities can never reject; count
                // loudly instead of swallowing if that ever changes.
                base_state.work_checksum = base_state.work_checksum.wrapping_add(1);
            }
        }
    }
    base_state.entity_ids = ids;
}

fn refresh_pipe_blocked(
    base_state: &mut BaseState,
    cfg: &ChaosConfig,
    base: usize,
    tick: u64,
) -> Vec<usize> {
    let mut flips = Vec::new();
    for (idx, pipe) in base_state.pipes.iter_mut().enumerate() {
        let blocked = if tick == 0 {
            pipe.blocked
        } else {
            pipe_blocked_at(cfg, base, tick, idx)
        };
        if blocked != pipe.prev_blocked {
            flips.push(idx);
            pipe.version += 1;
        }
        pipe.blocked = blocked;
        pipe.prev_blocked = blocked;
    }
    flips
}

#[allow(clippy::too_many_arguments)]
fn attempt_pipe_route(
    base_state: &mut BaseState,
    cfg: &ChaosConfig,
    base: usize,
    _tick: u64,
    pipe_idx: usize,
    optimized: bool,
    coalesced: &mut HashSet<usize>,
) {
    let pipe = base_state.pipes[pipe_idx];
    let count = base_state.pipes.len();
    let stride = pipe_stride(cfg, base, pipe_idx);
    let path_len = pipe_path_len(cfg, base, pipe_idx);
    let mut clear = true;
    if optimized {
        let mut visited: IndexedVec<usize> = IndexedVec::new();
        for step in 0..path_len {
            let node = pipe_path_node(count, pipe_idx, step, stride);
            if visited.contains(&node) {
                break;
            }
            visited.push(node);
            // A path node blocks routing only when it is completely
            // full; the ~60% blocked/full polling applies to the
            // source pipe itself (checked by the caller).
            if base_state.pipes[node].held >= STACK_LIMIT {
                clear = false;
                break;
            }
        }
        base_state.work_checksum =
            base_state.work_checksum.wrapping_add(visited.len() as u64);
    } else {
        let mut visited: Vec<usize> = Vec::with_capacity(path_len);
        for step in 0..path_len {
            let node = pipe_path_node(count, pipe_idx, step, stride);
            if visited.contains(&node) {
                break;
            }
            visited.push(node);
            // A path node blocks routing only when it is completely
            // full; the ~60% blocked/full polling applies to the
            // source pipe itself (checked by the caller).
            if base_state.pipes[node].held >= STACK_LIMIT {
                clear = false;
                break;
            }
        }
        base_state.work_checksum =
            base_state.work_checksum.wrapping_add(visited.len() as u64);
    }
    if !clear {
        return;
    }
    let destination = if optimized {
        base_state
            .opt_index
            .as_ref()
            .and_then(|index| index.destination(pipe.item_id, pipe.nbt_hash))
    } else {
        let start = base_state.drawer_start();
        let mut found = None;
        for idx in start..base_state.slots.len() {
            let slot = &base_state.slots[idx];
            if !slot.locked
                && slot.count > 0
                && slot.count < STACK_LIMIT
                && slot.item_id == pipe.item_id
                && slot.nbt_hash == pipe.nbt_hash
            {
                found = Some(idx);
                break;
            }
        }
        if found.is_none() {
            for idx in start..base_state.slots.len() {
                let slot = &base_state.slots[idx];
                if !slot.locked && slot.count == 0 {
                    found = Some(idx);
                    break;
                }
            }
        }
        found
    };
    let Some(idx) = destination else {
        return;
    };
    if optimized {
        base_state.opt_remove_slot(idx);
    }
    let was_empty = base_state.slots[idx].count == 0;
    if was_empty {
        base_state.slots[idx].item_id = pipe.item_id;
        base_state.slots[idx].nbt_hash = pipe.nbt_hash;
    }
    base_state.slots[idx].count += 1;
    base_state.slots[idx].version += 1;
    if optimized {
        base_state.refresh_opt_slot(idx);
    }
    base_state.pipes[pipe_idx].held -= 1;
    base_state.pipes[pipe_idx].version += 1;
    base_state.items_transferred += 1;
    base_state.work_checksum = base_state
        .work_checksum
        .wrapping_add(idx as u64 + 1);
    // Neighbor notify burst: drawer neighbors +/-1 slot and +/-1 drawer.
    let slots_per_drawer = cfg.slots_per_drawer.max(1);
    let start = base_state.drawer_start();
    let neighbors = [
        idx.wrapping_sub(2),
        idx.wrapping_sub(1),
        idx + 1,
        idx + 2,
        idx.wrapping_sub(slots_per_drawer),
        idx + slots_per_drawer,
    ];
    if optimized {
        // F3: coalesce per-tick notifies into a set.
        for n in neighbors {
            if n >= start && n < base_state.slots.len() {
                coalesced.insert(n);
            }
        }
    } else {
        // Unoptimized: uncoalesced per-item notify pushes.
        for n in neighbors {
            if n >= start && n < base_state.slots.len() {
                base_state.notify_work += 1;
                base_state.work_checksum =
                    base_state.work_checksum.wrapping_add(n as u64 + 7);
            }
        }
    }
}

fn run_pipe_phase_unoptimized(
    base_state: &mut BaseState,
    cfg: &ChaosConfig,
    base: usize,
    tick: u64,
) {
    let flips = refresh_pipe_blocked(base_state, cfg, base, tick);
    // F2 absent: a full BFS network re-walk on every state flip.
    let count = base_state.pipes.len();
    for idx in flips {
        let size = bfs_component_size(count, idx);
        base_state.work_checksum = base_state
            .work_checksum
            .wrapping_add(size as u64 * 31 + idx as u64);
    }
    let mut sink: HashSet<usize> = HashSet::new();
    for idx in 0..base_state.pipes.len() {
        base_state.polls += 1;
        let pipe = base_state.pipes[idx];
        if !pipe.blocked && pipe.held > 0 {
            attempt_pipe_route(base_state, cfg, base, tick, idx, false, &mut sink);
        }
    }
}

fn run_pipe_phase_optimized(
    base_state: &mut BaseState,
    cfg: &ChaosConfig,
    base: usize,
    tick: u64,
) {
    let flips = refresh_pipe_blocked(base_state, cfg, base, tick);
    // F2: dirty-only memoized reachability. Recompute components once
    // per tick (only when something flipped) and reuse for all flips.
    if !flips.is_empty() {
        let sizes = component_sizes(base_state.pipes.len());
        for idx in flips {
            base_state.work_checksum = base_state
                .work_checksum
                .wrapping_add(sizes[idx] as u64 * 31 + idx as u64);
        }
    }
    let mut coalesced: HashSet<usize> = HashSet::new();
    for idx in 0..base_state.pipes.len() {
        base_state.polls += 1;
        let pipe = base_state.pipes[idx];
        // F5: wake-on-change sleep. A pipe that is blocked or empty
        // with the identical signature as last tick provably cannot
        // transfer this tick (blocked/empty gates are checked before
        // any path/drawer state), so skip the poll entirely.
        let sig = (pipe.blocked, pipe.held == 0);
        if (pipe.blocked || pipe.held == 0) && pipe.sleep_sig == Some(sig) {
            base_state.skipped_polls += 1;
            continue;
        }
        base_state.pipes[idx].sleep_sig = Some(sig);
        if !pipe.blocked && pipe.held > 0 {
            attempt_pipe_route(base_state, cfg, base, tick, idx, true, &mut coalesced);
        }
    }
    base_state.notify_work += coalesced.len() as u64;
}

struct LinkIntent {
    global: usize,
    src_base: usize,
    dest_base: usize,
    local: usize,
    item_id: u32,
    nbt_hash: u64,
}

/// Local link phase: drain up to one item per outgoing link buffer.
fn link_drain_local(base_state: &mut BaseState, base: usize, bases: usize) -> Vec<LinkIntent> {
    let mut intents = Vec::with_capacity(base_state.out_links.len());
    for (local, link) in base_state.out_links.iter_mut().enumerate() {
        let src_slot = base_state.slots[local];
        if link.buffer < 8 && src_slot.count > 0 {
            base_state.slots[local].count -= 1;
            base_state.slots[local].version += 1;
            link.buffer += 1;
            intents.push(LinkIntent {
                global: base * LINKS_PER_BASE + local,
                src_base: base,
                dest_base: if bases <= 1 { base } else { (base + 1) % bases },
                local,
                item_id: src_slot.item_id,
                nbt_hash: src_slot.nbt_hash,
            });
        }
    }
    intents
}

fn link_apply_dest(bases: &mut [BaseState], intent: &LinkIntent) {
    let slot_idx = bases[intent.dest_base].link_slots + intent.local;
    let can_apply = bases[intent.src_base]
        .out_links
        .get(intent.local)
        .is_some_and(|link| link.buffer > 0)
        && bases[intent.dest_base]
            .slots
            .get(slot_idx)
            .is_some_and(|slot| slot.count < STACK_LIMIT);
    if !can_apply {
        return;
    }
    {
        let slot = &mut bases[intent.dest_base].slots[slot_idx];
        if slot.count == 0 {
            slot.item_id = intent.item_id;
            slot.nbt_hash = intent.nbt_hash;
        }
        slot.count += 1;
        slot.version += 1;
    }
    if let Some(link) = bases[intent.src_base].out_links.get_mut(intent.local) {
        link.buffer -= 1;
    }
    let dest_base = &mut bases[intent.dest_base];
    dest_base.links_transferred += 1;
    dest_base.work_checksum = dest_base
        .work_checksum
        .wrapping_add((intent.global as u64 + 1) * 17);
}

fn percentile(sorted: &[u64], pct: u64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (pct * sorted.len() as u64).div_ceil(100).max(1);
    let idx = usize::try_from(rank - 1).unwrap_or(0).min(sorted.len() - 1);
    sorted[idx]
}

fn finish_result(
    cfg: &ChaosConfig,
    bases: &[BaseState],
    initial_items: u64,
    tick_times_us: Vec<u64>,
) -> ChaosRunResult {
    let mut sorted = tick_times_us.clone();
    sorted.sort_unstable();
    ChaosRunResult {
        initial_items,
        final_items: bases.iter().map(BaseState::total_items).sum(),
        items_transferred: bases.iter().map(|b| b.items_transferred).sum(),
        items_crafted: bases.iter().map(|b| b.items_crafted).sum(),
        links_transferred: bases.iter().map(|b| b.links_transferred).sum(),
        ticks_run: cfg.ticks,
        total_pipes: cfg.bases.max(1) * cfg.pipes_per_base.max(1),
        total_drawer_slots: cfg.bases.max(1) * cfg.total_slots(),
        total_machines: cfg.bases.max(1) * cfg.machines_per_base.max(1),
        total_entities: bases.iter().map(|b| b.entity_ids.len()).sum(),
        total_links: cfg.bases.max(1) * cfg.links_per_base(),
        live_entities: bases.iter().map(|b| b.entities.live_count()).sum(),
        p50_us: percentile(&sorted, 50),
        p95_us: percentile(&sorted, 95),
        work_checksum: bases.iter().fold(0u64, |acc, b| {
            acc.wrapping_add(b.work_checksum)
                .wrapping_add(b.polls)
                .wrapping_add(b.notify_work)
        }),
    }
}

/// Runs the workload single-threaded with Stock-style linear scans.
pub fn run_unoptimized_single_core(cfg: &ChaosConfig) -> ChaosRunResult {
    let mut bases = build_bases(cfg, false);
    let initial_items: u64 = bases.iter().map(BaseState::total_items).sum();
    let base_count = bases.len();
    let mut tick_times = Vec::with_capacity(usize::try_from(cfg.ticks).unwrap_or(0));
    for tick in 0..cfg.ticks {
        let started = Instant::now();
        for (base, base_state) in bases.iter_mut().enumerate() {
            run_machine_phase(base_state, cfg, base, tick);
            run_pipe_phase_unoptimized(base_state, cfg, base, tick);
            run_entity_phase(base_state);
        }
        // Cross-base links sequentially in global link order.
        for src in 0..base_count {
            let intents = link_drain_local(&mut bases[src], src, base_count);
            for intent in &intents {
                link_apply_dest(&mut bases, intent);
            }
        }
        tick_times.push(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
    }
    finish_result(cfg, &bases, initial_items, tick_times)
}

/// Runs the workload across all bases in parallel (`std::thread::scope`)
/// with a deterministic cross-base barrier for link destinations.
pub fn run_mchyper_optimized_parallel(cfg: &ChaosConfig) -> ChaosRunResult {
    let mut bases = build_bases(cfg, true);
    let initial_items: u64 = bases.iter().map(BaseState::total_items).sum();
    let base_count = bases.len();
    let mut tick_times = Vec::with_capacity(usize::try_from(cfg.ticks).unwrap_or(0));
    for tick in 0..cfg.ticks {
        let started = Instant::now();
        let mut refs: Vec<&mut BaseState> = bases.iter_mut().collect();
        let mut intents: Vec<LinkIntent> = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(refs.len());
            for (base, state) in refs.drain(..).enumerate() {
                handles.push(scope.spawn(move || {
                    run_machine_phase(state, cfg, base, tick);
                    run_pipe_phase_optimized(state, cfg, base, tick);
                    run_entity_phase(state);
                    link_drain_local(state, base, base_count)
                }));
            }
            let mut all = Vec::new();
            for handle in handles {
                match handle.join() {
                    Ok(mut per_base) => all.append(&mut per_base),
                    Err(payload) => std::panic::resume_unwind(payload),
                }
            }
            all
        });
        // Deterministic barrier: apply link destinations in global order.
        intents.sort_by_key(|intent| intent.global);
        for intent in &intents {
            link_apply_dest(&mut bases, intent);
        }
        tick_times.push(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
    }
    finish_result(cfg, &bases, initial_items, tick_times)
}

/// Runs both implementations on `cfg` and builds the comparison.
pub fn run_chaos_comparison(cfg: &ChaosConfig) -> ChaosComparison {
    let unopt = run_unoptimized_single_core(cfg);
    let mchyper = run_mchyper_optimized_parallel(cfg);
    let parity_exact = unopt.initial_items == unopt.final_items
        && mchyper.initial_items == mchyper.final_items
        && unopt.final_items == mchyper.final_items
        && unopt.items_transferred == mchyper.items_transferred
        && unopt.items_crafted == mchyper.items_crafted
        && unopt.links_transferred == mchyper.links_transferred;
    let speedup = |num: u64, den: u64| -> f64 {
        if den == 0 {
            0.0
        } else {
            num as f64 / den as f64
        }
    };
    ChaosComparison {
        bases: cfg.bases.max(1),
        seed: cfg.seed,
        initial_items: unopt.initial_items,
        unopt_final_items: unopt.final_items,
        mchyper_final_items: mchyper.final_items,
        total_items_conserved: unopt.final_items.min(mchyper.final_items),
        dupes: unopt
            .final_items
            .saturating_sub(unopt.initial_items)
            .max(mchyper.final_items.saturating_sub(mchyper.initial_items)),
        losses: unopt
            .initial_items
            .saturating_sub(unopt.final_items)
            .max(mchyper.initial_items.saturating_sub(mchyper.final_items)),
        parity_exact,
        unopt_p50_us: unopt.p50_us,
        unopt_p95_us: unopt.p95_us,
        mchyper_p50_us: mchyper.p50_us,
        mchyper_p95_us: mchyper.p95_us,
        p50_speedup_x: speedup(unopt.p50_us, mchyper.p50_us),
        p95_speedup_x: speedup(unopt.p95_us, mchyper.p95_us),
        unopt,
        mchyper,
    }
}

/// Runs the chaos comparison at each base count in `base_counts`
/// (default workload shape scaled by `bases`), for `ticks` ticks each.
/// A single base links to itself, so `bases == 1` conserves exactly
/// like every larger sweep step.
pub fn run_scaling_sweep(base_counts: &[usize], ticks: u64) -> Vec<ChaosComparison> {
    base_counts
        .iter()
        .map(|&bases| {
            let config = ChaosConfig {
                bases: bases.max(1),
                ticks,
                ..ChaosConfig::default()
            };
            run_chaos_comparison(&config)
        })
        .collect()
}

/// Renders the crisp head-to-head showcase table.
pub fn format_showcase(comparison: &ChaosComparison) -> String {
    let u = &comparison.unopt;
    let m = &comparison.mchyper;
    format!(
        "4-Base Hooked-Up Chaos Showcase\n\
         config: bases={} pipes={} drawer_slots={} machines={} entities={} links={} ticks={} seed={:#x}\n\
         initial_items={} unopt_final_items={} mchyper_final_items={} total_items_conserved={} dupes={} losses={} parity={}\n\
         unopt:     ticks={} transferred={} crafted={} links={} p50_us={} p95_us={} live_entities={}\n\
         mchyper:   ticks={} transferred={} crafted={} links={} p50_us={} p95_us={} live_entities={}\n\
         unopt_p50_us={} unopt_p95_us={} mchyper_p50_us={} mchyper_p95_us={} p50_speedup_x={:.2} p95_speedup_x={:.2}\n\
         stock_atm10_ref_p50_us={}..{} (single-base reference)",
        comparison.bases,
        u.total_pipes,
        u.total_drawer_slots,
        u.total_machines,
        u.total_entities,
        u.total_links,
        u.ticks_run,
        comparison.seed,
        comparison.initial_items,
        comparison.unopt_final_items,
        comparison.mchyper_final_items,
        comparison.total_items_conserved,
        comparison.dupes,
        comparison.losses,
        if comparison.parity_exact {
            "EXACT"
        } else {
            "MISMATCH"
        },
        u.ticks_run,
        u.items_transferred,
        u.items_crafted,
        u.links_transferred,
        u.p50_us,
        u.p95_us,
        u.live_entities,
        m.ticks_run,
        m.items_transferred,
        m.items_crafted,
        m.links_transferred,
        m.p50_us,
        m.p95_us,
        m.live_entities,
        comparison.unopt_p50_us,
        comparison.unopt_p95_us,
        comparison.mchyper_p50_us,
        comparison.mchyper_p95_us,
        comparison.p50_speedup_x,
        comparison.p95_speedup_x,
        STOCK_ATM10_P50_US_MIN,
        STOCK_ATM10_P50_US_MAX,
    )
}
