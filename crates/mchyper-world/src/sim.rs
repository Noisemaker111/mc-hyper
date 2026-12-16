//! Block-entity ticker, item pipes/furnaces, scheduled ticks and a
//! redstone propagation net for [`WorldSim`].
//!
//! Determinism: block entities tick in sorted position order, scheduled
//! ticks fire in `(execute_tick, priority, pos)` order, and every
//! transfer conserves the exact total item count. Positions are keyed
//! by `(x, y, z)` tuples because [`BlockPos`] carries no `Ord` impl.

use std::cmp::Ordering;
use std::collections::{BTreeMap, VecDeque};

use mchyper_core::BlockPos;

/// BTreeMap key for a [`BlockPos`]: `(x, y, z)`, ordered x-major.
pub type PosKey = (i32, i32, i32);

/// Ticks a furnace needs to smelt one item.
pub const SMELT_TICKS: u16 = 10;
/// Maximum items in one stack.
pub const MAX_STACK: u16 = 64;
/// Offset added to an item id when smelted (`item_id + SMELT_OFFSET`).
pub const SMELT_OFFSET: u32 = 1000;

/// Converts a [`BlockPos`] to its [`PosKey`].
pub fn pos_key(pos: BlockPos) -> PosKey {
    (pos.x, pos.y, pos.z)
}

/// Converts a [`PosKey`] back to a [`BlockPos`].
pub fn key_pos(key: PosKey) -> BlockPos {
    BlockPos::new(key.0, key.1, key.2)
}

/// A tickable block entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockEntityKind {
    /// Item storage; each slot holds `(item_id, count)` with count `1..=64`.
    Chest {
        /// Storage slots.
        slots: Vec<Option<(u32, u16)>>,
    },
    /// Smelts one input item every [`SMELT_TICKS`] ticks while fuelled,
    /// emitting `item_id + 1000`. Input+output count is conserved.
    Furnace {
        /// Item being smelted.
        input: Option<(u32, u16)>,
        /// Remaining burning ticks.
        fuel_ticks: u16,
        /// Progress toward the next smelt (`0..10`).
        cook_progress: u16,
        /// Smelted output.
        output: Option<(u32, u16)>,
    },
    /// Moves items from an adjacent source container into `target`.
    ItemPipe {
        /// Destination container position.
        target: BlockPos,
        /// Ticks to wait before the next transfer.
        cooldown: u8,
        /// Maximum items moved per transfer.
        transfer_rate: u16,
    },
}

impl BlockEntityKind {
    /// An empty chest with `slots` slots.
    pub fn chest(slots: usize) -> Self {
        Self::Chest {
            slots: vec![None; slots],
        }
    }

    /// A chest pre-filled from `(slot, item_id, count)` triples.
    pub fn chest_with_items(
        slot_count: usize,
        items: &[(usize, u32, u16)],
    ) -> Self {
        let mut slots = vec![None; slot_count];
        for &(slot, item_id, count) in items {
            if slot < slot_count {
                slots[slot] = Some((item_id, count));
            }
        }
        Self::Chest { slots }
    }

    /// A furnace with the given input, fuel and (empty) output.
    pub fn furnace(input: Option<(u32, u16)>, fuel_ticks: u16) -> Self {
        Self::Furnace {
            input,
            fuel_ticks,
            cook_progress: 0,
            output: None,
        }
    }

    /// An item pipe targeting `target`, moving up to `transfer_rate`.
    pub fn item_pipe(target: BlockPos, transfer_rate: u16) -> Self {
        Self::ItemPipe {
            target,
            cooldown: 0,
            transfer_rate,
        }
    }

    /// Items held by this entity (pipes hold none).
    fn held_items(&self) -> u64 {
        match self {
            Self::Chest { slots } => slots
                .iter()
                .filter_map(|slot| slot.map(|(_, count)| u64::from(count)))
                .sum(),
            Self::Furnace { input, output, .. } => {
                let mut total = 0u64;
                if let Some((_, count)) = input {
                    total += u64::from(*count);
                }
                if let Some((_, count)) = output {
                    total += u64::from(*count);
                }
                total
            }
            Self::ItemPipe { .. } => 0,
        }
    }
}

/// A tick scheduled for a future world tick. Ordering is deterministic
/// by `(execute_tick, priority, pos)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledTick {
    /// World tick at which this fires.
    pub execute_tick: u64,
    /// Cell the tick applies to (its signal powers this cell).
    pub pos: BlockPos,
    /// Ordering priority within one execute tick (lower first).
    pub priority: i32,
    /// Redstone signal applied on execution (`0..=15` when valid).
    pub signal: u8,
}

impl Ord for ScheduledTick {
    fn cmp(&self, other: &Self) -> Ordering {
        self.execute_tick
            .cmp(&other.execute_tick)
            .then_with(|| self.priority.cmp(&other.priority))
            .then_with(|| pos_key(self.pos).cmp(&pos_key(other.pos)))
            .then_with(|| self.signal.cmp(&other.signal))
    }
}

impl PartialOrd for ScheduledTick {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Redstone power net: named sources BFS-propagate with `-1` per step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedstoneNet {
    /// Source cells and their emitted power (`0..=15`).
    pub sources: BTreeMap<PosKey, u8>,
    /// Propagated power per cell (`1..=15`; absent means unpowered).
    pub power: BTreeMap<PosKey, u8>,
}

impl RedstoneNet {
    /// Sets (or, at level 0, clears) a source and re-propagates.
    pub fn set_source(&mut self, pos: BlockPos, level: u8) {
        let level = level.min(15);
        if level == 0 {
            self.sources.remove(&pos_key(pos));
        } else {
            self.sources.insert(pos_key(pos), level);
        }
        self.recompute();
    }

    /// Removes a source and re-propagates.
    pub fn remove_source(&mut self, pos: BlockPos) {
        self.sources.remove(&pos_key(pos));
        self.recompute();
    }

    /// Recomputes `power` from `sources` by BFS with `-1` per step.
    pub fn recompute(&mut self) {
        self.power.clear();
        let mut queue: VecDeque<(PosKey, u8)> = VecDeque::new();
        for (&key, &level) in &self.sources {
            if self.power.get(&key).copied().unwrap_or(0) < level {
                self.power.insert(key, level);
                queue.push_back((key, level));
            }
        }
        while let Some((key, cur)) = queue.pop_front() {
            if cur <= 1 {
                continue;
            }
            for next in neighbor_keys(key) {
                let cand = cur - 1;
                if self.power.get(&next).copied().unwrap_or(0) < cand {
                    self.power.insert(next, cand);
                    queue.push_back((next, cand));
                }
            }
        }
    }

    /// Power at a cell (`0` when unpowered).
    pub fn power_at(&self, pos: BlockPos) -> u8 {
        self.power.get(&pos_key(pos)).copied().unwrap_or(0)
    }
}

fn neighbor_keys(key: PosKey) -> [PosKey; 6] {
    let (x, y, z) = key;
    [
        (x.wrapping_add(1), y, z),
        (x.wrapping_sub(1), y, z),
        (x, y.wrapping_add(1), z),
        (x, y.wrapping_sub(1), z),
        (x, y, z.wrapping_add(1)),
        (x, y, z.wrapping_sub(1)),
    ]
}

/// Outcome counters for one [`WorldSim::step_tick`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SimTickStats {
    /// Block entities ticked this step.
    pub block_entities_ticked: u64,
    /// Items moved by pipes this step.
    pub items_transferred: u64,
    /// Items smelted by furnaces this step.
    pub items_smelted: u64,
    /// Scheduled ticks executed this step.
    pub ticks_executed: u64,
}

/// The simulated world: block entities, scheduled ticks, redstone.
#[derive(Debug, Clone, Default)]
pub struct WorldSim {
    /// Current world tick.
    pub tick: u64,
    /// Block entities by position key, in sorted order.
    pub block_entities: BTreeMap<PosKey, BlockEntityKind>,
    /// Pending scheduled ticks, kept sorted by [`ScheduledTick`] order.
    pub scheduled_ticks: Vec<ScheduledTick>,
    /// Mirrored propagated redstone power (`pos -> 1..=15`).
    pub redstone_power: BTreeMap<PosKey, u8>,
    /// The redstone net backing `redstone_power`.
    pub redstone: RedstoneNet,
}

impl WorldSim {
    /// An empty world at tick 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Places (or replaces) a block entity at `pos`.
    pub fn add_block_entity(&mut self, pos: BlockPos, kind: BlockEntityKind) {
        self.block_entities.insert(pos_key(pos), kind);
    }

    /// The block entity at `pos`, if any.
    pub fn block_entity(&self, pos: BlockPos) -> Option<&BlockEntityKind> {
        self.block_entities.get(&pos_key(pos))
    }

    /// Mutable block entity at `pos`, if any.
    pub fn block_entity_mut(
        &mut self,
        pos: BlockPos,
    ) -> Option<&mut BlockEntityKind> {
        self.block_entities.get_mut(&pos_key(pos))
    }

    /// Schedules a tick, keeping the queue in deterministic order.
    pub fn schedule_tick(&mut self, tick: ScheduledTick) {
        self.scheduled_ticks.push(tick);
        self.scheduled_ticks.sort();
    }

    /// Sets a redstone source and syncs the mirrored power map.
    pub fn set_redstone_source(&mut self, pos: BlockPos, level: u8) {
        self.redstone.set_source(pos, level);
        self.redstone_power = self.redstone.power.clone();
    }

    /// Power at `pos` (`0` when unpowered).
    pub fn redstone_power_at(&self, pos: BlockPos) -> u8 {
        self.redstone_power.get(&pos_key(pos)).copied().unwrap_or(0)
    }

    /// Exact sum of every item across every chest and furnace
    /// input/output in the world.
    pub fn total_items(&self) -> u64 {
        self.block_entities
            .values()
            .map(BlockEntityKind::held_items)
            .sum()
    }

    /// Advances the world one tick: ticks every block entity in sorted
    /// position order, then drains due scheduled ticks in
    /// `(execute_tick, priority, pos)` order.
    pub fn step_tick(&mut self) -> SimTickStats {
        self.tick = self.tick.wrapping_add(1);
        let mut stats = SimTickStats::default();

        let keys: Vec<PosKey> = self.block_entities.keys().copied().collect();
        for key in keys {
            let kind = match self.block_entities.get(&key) {
                Some(kind) => kind.clone(),
                None => continue,
            };
            match kind {
                BlockEntityKind::Chest { .. } => {
                    stats.block_entities_ticked += 1;
                }
                BlockEntityKind::Furnace { .. } => {
                    stats.block_entities_ticked += 1;
                    if let Some(BlockEntityKind::Furnace {
                        input,
                        fuel_ticks,
                        cook_progress,
                        output,
                    }) = self.block_entities.get_mut(&key)
                        && tick_furnace(input, fuel_ticks, cook_progress, output)
                    {
                        stats.items_smelted += 1;
                    }
                }
                BlockEntityKind::ItemPipe {
                    target,
                    transfer_rate,
                    ..
                } => {
                    stats.block_entities_ticked += 1;
                    let moved = self.tick_pipe(key, target, transfer_rate);
                    stats.items_transferred += moved;
                }
            }
        }

        self.scheduled_ticks.sort();
        let mut due: Vec<ScheduledTick> = Vec::new();
        let mut pending: Vec<ScheduledTick> = Vec::new();
        for tick in self.scheduled_ticks.drain(..) {
            if tick.execute_tick <= self.tick {
                due.push(tick);
            } else {
                pending.push(tick);
            }
        }
        self.scheduled_ticks = pending;
        for tick in &due {
            self.redstone.set_source(tick.pos, tick.signal);
        }
        if !due.is_empty() {
            self.redstone_power = self.redstone.power.clone();
            stats.ticks_executed = due.len() as u64;
        }

        stats
    }

    fn tick_pipe(&mut self, pipe_key: PosKey, target_pos: BlockPos, rate: u16) -> u64 {
        if rate == 0 {
            return 0;
        }
        // Cooldown gate: burn one tick waiting, then act.
        let cooling = match self.block_entities.get_mut(&pipe_key) {
            Some(BlockEntityKind::ItemPipe { cooldown, .. }) => {
                if *cooldown > 0 {
                    *cooldown -= 1;
                    true
                } else {
                    false
                }
            }
            _ => return 0,
        };
        if cooling {
            return 0;
        }

        let target_key = pos_key(target_pos);
        if pipe_key == target_key {
            return 0;
        }
        // Source candidates: adjacent containers in sorted key order.
        let mut sources: Vec<PosKey> = neighbor_keys(pipe_key)
            .into_iter()
            .filter(|key| {
                *key != target_key
                    && matches!(
                    self.block_entities.get(key),
                    Some(
                        BlockEntityKind::Chest { .. }
                            | BlockEntityKind::Furnace { .. }
                    )
                )
            })
            .collect();
        sources.sort_unstable();
        sources.dedup();

        let mut moved_total: u64 = 0;
        for source_key in sources {
            if moved_total >= u64::from(rate) {
                break;
            }
            // Plan against a snapshot of the target's free capacity.
            let Some(plan) = self.plan_transfer(
                source_key,
                target_key,
                u64::from(rate) - moved_total,
            ) else {
                continue;
            };
            if plan.is_empty() {
                continue;
            }
            let planned: u64 = plan.iter().map(|&(_, count)| u64::from(count)).sum();
            self.apply_removal(source_key, &plan);
            let inserted = self.apply_insertion(target_key, &plan);
            debug_assert_eq!(inserted, planned, "planned transfer must fit");
            moved_total += inserted;
            if inserted < planned {
                // Should be unreachable given the plan; restore the
                // shortfall to the source to keep items conserved.
                let shortfall = planned - inserted;
                self.restore_to_source(source_key, &plan, shortfall);
            }
        }

        if moved_total > 0
            && let Some(BlockEntityKind::ItemPipe { cooldown, .. }) =
                self.block_entities.get_mut(&pipe_key)
        {
            *cooldown = 1;
        }
        moved_total
    }

    /// Computes `(item_id, count)` stacks the source can give the target
    /// can accept, without mutating anything.
    fn plan_transfer(
        &self,
        source_key: PosKey,
        target_key: PosKey,
        budget: u64,
    ) -> Option<Vec<(u32, u16)>> {
        if source_key == target_key {
            return None;
        }
        let source = self.block_entities.get(&source_key)?;
        let target = self.block_entities.get(&target_key)?;
        if matches!(target, BlockEntityKind::ItemPipe { .. }) {
            return None;
        }
        let mut plan: Vec<(u32, u16)> = Vec::new();
        let mut remaining = budget;
        let mut sim_target = target.clone();
        for (item_id, count) in source_stacks(source) {
            if remaining == 0 {
                break;
            }
            let take = u64::from(count).min(remaining);
            let accepted = sim_insert(&mut sim_target, item_id, take);
            if accepted > 0 {
                let accepted_u16 = u16::try_from(accepted).unwrap_or(u16::MAX);
                plan.push((item_id, accepted_u16));
                remaining -= accepted;
            }
        }
        Some(plan)
    }

    fn apply_removal(&mut self, source_key: PosKey, plan: &[(u32, u16)]) {
        let Some(source) = self.block_entities.get_mut(&source_key) else {
            return;
        };
        for &(item_id, count) in plan {
            source_take(source, item_id, u64::from(count));
        }
    }

    fn apply_insertion(&mut self, target_key: PosKey, plan: &[(u32, u16)]) -> u64 {
        let Some(target) = self.block_entities.get_mut(&target_key) else {
            return 0;
        };
        let mut inserted = 0u64;
        for &(item_id, count) in plan {
            inserted += sim_insert(target, item_id, u64::from(count));
        }
        inserted
    }

    fn restore_to_source(
        &mut self,
        source_key: PosKey,
        plan: &[(u32, u16)],
        mut shortfall: u64,
    ) {
        let Some(source) = self.block_entities.get_mut(&source_key) else {
            return;
        };
        for &(item_id, count) in plan {
            if shortfall == 0 {
                break;
            }
            let give = u64::from(count).min(shortfall);
            let restored = sim_insert(source, item_id, give);
            shortfall -= restored;
        }
    }

    /// Verifies: no zero-count or over-64 stacks anywhere, furnace
    /// progress in range, redstone power `1..=15`, and scheduled ticks
    /// in deterministic sorted order.
    pub fn check_invariants(&self) -> Result<(), String> {
        for (key, kind) in &self.block_entities {
            match kind {
                BlockEntityKind::Chest { slots } => {
                    for (_, count) in slots.iter().flatten() {
                        check_stack(*count)
                            .map_err(|e| format!("chest at {key:?}: {e}"))?;
                    }
                }
                BlockEntityKind::Furnace {
                    input,
                    output,
                    cook_progress,
                    ..
                } => {
                    if let Some((_, count)) = input {
                        check_stack(*count)
                            .map_err(|e| format!("furnace input at {key:?}: {e}"))?;
                    }
                    if let Some((_, count)) = output {
                        check_stack(*count)
                            .map_err(|e| format!("furnace output at {key:?}: {e}"))?;
                    }
                    if *cook_progress > SMELT_TICKS {
                        return Err(format!(
                            "furnace cook_progress {} at {key:?}",
                            *cook_progress
                        ));
                    }
                }
                BlockEntityKind::ItemPipe { .. } => {}
            }
        }
        for (&key, &power) in &self.redstone_power {
            if power == 0 {
                return Err(format!("zero redstone power entry at {key:?}"));
            }
            if power > 15 {
                return Err(format!("redstone power {power} > 15 at {key:?}"));
            }
        }
        for (&key, &power) in &self.redstone.power {
            if power == 0 || power > 15 {
                return Err(format!("bad redstone net power {power} at {key:?}"));
            }
        }
        for window in self.scheduled_ticks.windows(2) {
            if window[0] > window[1] {
                return Err("scheduled ticks out of deterministic order".to_string());
            }
        }
        Ok(())
    }
}

fn check_stack(count: u16) -> Result<(), String> {
    if count == 0 {
        return Err("zero-count stack".to_string());
    }
    if count > MAX_STACK {
        return Err(format!("overflow stack count {count} > {MAX_STACK}"));
    }
    Ok(())
}

/// Advances one furnace a tick. Returns true when an item smelted.
fn tick_furnace(
    input: &mut Option<(u32, u16)>,
    fuel_ticks: &mut u16,
    cook_progress: &mut u16,
    output: &mut Option<(u32, u16)>,
) -> bool {
    let Some((item_id, _)) = *input else {
        *cook_progress = 0;
        return false;
    };
    let smelted_id = item_id.wrapping_add(SMELT_OFFSET);
    let can_output = match output {
        None => true,
        Some((out_id, count)) => *out_id == smelted_id && *count < MAX_STACK,
    };
    if !can_output || *fuel_ticks == 0 {
        return false;
    }
    *fuel_ticks -= 1;
    *cook_progress += 1;
    if *cook_progress < SMELT_TICKS {
        return false;
    }
    *cook_progress = 0;
    // Consume one input item.
    match input {
        Some((_, count)) if *count > 1 => *count -= 1,
        _ => *input = None,
    }
    // Produce one smelted item; total input+output is conserved.
    match output {
        Some((_, count)) => *count += 1,
        None => *output = Some((smelted_id, 1)),
    }
    true
}

/// Item stacks a container can give away, in slot order.
fn source_stacks(kind: &BlockEntityKind) -> Vec<(u32, u16)> {
    match kind {
        BlockEntityKind::Chest { slots } => slots.iter().filter_map(|s| *s).collect(),
        // A hopper under a furnace draws smelted output first.
        BlockEntityKind::Furnace {
            input, output, ..
        } => output.iter().chain(input.iter()).copied().collect(),
        BlockEntityKind::ItemPipe { .. } => Vec::new(),
    }
}

/// Removes up to `amount` of `item_id` from a container. Returns removed.
fn source_take(kind: &mut BlockEntityKind, item_id: u32, amount: u64) -> u64 {
    let mut remaining = amount;
    let mut slots: Vec<&mut Option<(u32, u16)>> = match kind {
        BlockEntityKind::Chest { slots } => slots.iter_mut().collect(),
        BlockEntityKind::Furnace { input, output, .. } => {
            // Output first, then input (mirrors `source_stacks` order).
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
            return taken;
        }
        BlockEntityKind::ItemPipe { .. } => return 0,
    };
    let mut taken = 0u64;
    for slot in &mut slots {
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
            **slot = None;
        } else {
            *count -= take_u16;
        }
        taken += take;
        remaining -= take;
    }
    taken
}

/// Inserts up to `amount` of `item_id` into a container (chest slots or
/// furnace input), respecting the 64 stack cap. Returns inserted.
fn sim_insert(kind: &mut BlockEntityKind, item_id: u32, amount: u64) -> u64 {
    let mut remaining = amount;
    // Furnace input is a single stack.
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
    // Top up matching stacks first.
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
    // Then empty slots.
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
