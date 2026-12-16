//! Pure-Rust, event-driven dirty-wake (`F5` sleep) Redstone signal and
//! repeater engine.
//!
//! Combinational wires (`Wire`) and lamps (`Lamp`) settle immediately when
//! blocks or levers change using a two-phase local decay-and-reseed BFS that
//! eliminates ghost power without scanning unrelated circuits. Sequential
//! elements (`Torch` with 1-tick delay, `Repeater` with `1..=4` tick delay)
//! schedule edges in a deterministic `(execute_tick, PosKey)` queue; when no
//! edge is due on `tick()`, the engine sleeps in O(1) with `wires_evaluated == 0`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use mchyper_core::BlockPos;

use crate::sim::{PosKey, key_pos, pos_key};

/// Maximum Redstone signal strength.
pub const MAX_POWER: u8 = 15;

/// Cardinal horizontal facing for directional Redstone components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Facing {
    /// Negative Z (`0, 0, -1`).
    North,
    /// Positive Z (`0, 0, 1`).
    South,
    /// Positive X (`1, 0, 0`).
    East,
    /// Negative X (`-1, 0, 0`).
    West,
}

impl Facing {
    /// Unit coordinate delta in the direction this facing points.
    pub const fn step(self) -> (i32, i32, i32) {
        match self {
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::East => (1, 0, 0),
            Self::West => (-1, 0, 0),
        }
    }

    /// Opposite cardinal direction.
    pub const fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::South => Self::North,
            Self::East => Self::West,
            Self::West => Self::East,
        }
    }

    /// Key adjacent to `key` in this direction.
    pub const fn offset_key(self, key: PosKey) -> PosKey {
        let (dx, dy, dz) = self.step();
        (
            key.0.wrapping_add(dx),
            key.1.wrapping_add(dy),
            key.2.wrapping_add(dz),
        )
    }
}

/// Supported Redstone block kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RedstoneKind {
    /// Conductive wire attenuating `-1` per step from `15` down to `0`.
    Wire,
    /// Toggleable constant power source emitting `15` when `on == true`.
    Lever {
        /// Whether the lever is currently switched ON.
        on: bool,
    },
    /// Always-on power source emitting `15` to all six neighbors.
    RedstoneBlock,
    /// Inverting 1-tick emitter: outputs `15` when its back input is `0`,
    /// otherwise `0`. Input comes from `pos + facing.opposite()`.
    Torch {
        /// Direction the torch faces away from its input block.
        facing: Facing,
    },
    /// Directional `1..=4` tick delay repeater regenerating signal to `15`.
    /// Input comes from `pos + facing.opposite()`; output drives `pos + facing`.
    Repeater {
        /// Output direction of the repeater.
        facing: Facing,
        /// Delay in ticks (clamped to `1..=4`).
        delay_ticks: u8,
    },
    /// Observable receiver lit whenever adjacent incoming power is `> 0`.
    Lamp,
}

/// Telemetry returned by [`RedstoneNetwork::tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RedstoneTickReport {
    /// Monotonic world tick after advancing.
    pub tick: u64,
    /// Non-wire components evaluated or fired during this tick.
    pub active_components: usize,
    /// Local wire nodes visited during dirty-wake propagation (`0` when asleep).
    pub wires_evaluated: usize,
    /// Scheduled repeater/torch edges that fired on this tick.
    pub scheduled_fired: usize,
    /// `true` when no work was due and the engine skipped all scans in O(1).
    pub slept_f5: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingEdge {
    execute_tick: u64,
    target_state: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeState {
    Wire {
        power: u8,
    },
    Lever {
        on: bool,
    },
    RedstoneBlock,
    Torch {
        facing: Facing,
        lit: bool,
        pending: Option<PendingEdge>,
    },
    Repeater {
        facing: Facing,
        delay_ticks: u8,
        powered: bool,
        pending: Option<PendingEdge>,
    },
    Lamp {
        lit: bool,
    },
}

/// Pure-Rust event-driven Redstone network with O(1) idle `F5` sleep.
#[derive(Debug, Clone, Default)]
pub struct RedstoneNetwork {
    tick: u64,
    nodes: BTreeMap<PosKey, NodeState>,
    scheduled: BTreeMap<u64, BTreeSet<PosKey>>,
}

impl RedstoneNetwork {
    /// Creates an empty Redstone network at tick `0`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Current monotonic tick counter.
    pub const fn current_tick(&self) -> u64 {
        self.tick
    }

    /// Places (or replaces) a Redstone component at `pos` and settles local wires.
    pub fn place(&mut self, pos: BlockPos, kind: RedstoneKind) {
        let key = pos_key(pos);
        if self.nodes.contains_key(&key) {
            self.remove_key(key);
        }

        let state = match kind {
            RedstoneKind::Wire => NodeState::Wire { power: 0 },
            RedstoneKind::Lever { on } => NodeState::Lever { on },
            RedstoneKind::RedstoneBlock => NodeState::RedstoneBlock,
            RedstoneKind::Torch { facing } => NodeState::Torch {
                facing,
                lit: true,
                pending: None,
            },
            RedstoneKind::Repeater {
                facing,
                delay_ticks,
            } => NodeState::Repeater {
                facing,
                delay_ticks: delay_ticks.clamp(1, 4),
                powered: false,
                pending: None,
            },
            RedstoneKind::Lamp => NodeState::Lamp { lit: false },
        };
        self.nodes.insert(key, state);

        let mut remove_queue = VecDeque::new();
        let mut reseed_queue = VecDeque::new();
        let mut dirty_components = BTreeSet::new();

        match state {
            NodeState::Wire { .. } => {
                let direct = self.max_direct_wire_input(key);
                if direct > 0 {
                    if let Some(NodeState::Wire { power }) = self.nodes.get_mut(&key) {
                        *power = direct;
                    }
                    reseed_queue.push_back((key, direct));
                }
            }
            NodeState::Lever { on: true }
            | NodeState::RedstoneBlock
            | NodeState::Torch { lit: true, .. } => {
                self.seed_emitter_increase(key, state, &mut reseed_queue, &mut dirty_components);
            }
            NodeState::Lever { on: false }
            | NodeState::Torch { lit: false, .. }
            | NodeState::Repeater { .. }
            | NodeState::Lamp { .. } => {}
        }

        if matches!(
            state,
            NodeState::Torch { .. } | NodeState::Repeater { .. } | NodeState::Lamp { .. }
        ) {
            dirty_components.insert(key);
        }
        for n in neighbor_keys(key) {
            if self.is_reactive_component(n) {
                dirty_components.insert(n);
            }
        }

        self.propagate_dirty_wires(&mut remove_queue, &mut reseed_queue, &mut dirty_components);
        self.evaluate_components(&dirty_components);
    }

    /// Removes any Redstone component at `pos` and cleanly decays affected wires.
    pub fn remove(&mut self, pos: BlockPos) {
        self.remove_key(pos_key(pos));
    }

    /// Sets an existing [`RedstoneKind::Lever`] at `pos` ON or OFF.
    pub fn set_lever(&mut self, pos: BlockPos, on: bool) {
        let key = pos_key(pos);
        let Some(NodeState::Lever { on: current_on }) = self.nodes.get_mut(&key) else {
            return;
        };
        if *current_on == on {
            return;
        }
        *current_on = on;

        let mut remove_queue = VecDeque::new();
        let mut reseed_queue = VecDeque::new();
        let mut dirty_components = BTreeSet::new();

        if on {
            self.seed_emitter_increase(
                key,
                NodeState::Lever { on: true },
                &mut reseed_queue,
                &mut dirty_components,
            );
        } else {
            self.seed_emitter_decrease(
                key,
                NodeState::Lever { on: true },
                &mut remove_queue,
                &mut dirty_components,
            );
        }

        self.propagate_dirty_wires(&mut remove_queue, &mut reseed_queue, &mut dirty_components);
        self.evaluate_components(&dirty_components);
    }

    /// Current Redstone power level (`0..=15`) observed at `pos`.
    pub fn power_at(&self, pos: BlockPos) -> u8 {
        let key = pos_key(pos);
        match self.nodes.get(&key) {
            Some(NodeState::Wire { power }) => *power,
            Some(NodeState::Lever { on }) => {
                if *on {
                    MAX_POWER
                } else {
                    0
                }
            }
            Some(NodeState::RedstoneBlock) => MAX_POWER,
            Some(NodeState::Torch { lit, .. }) => {
                if *lit {
                    MAX_POWER
                } else {
                    0
                }
            }
            Some(NodeState::Repeater { powered, .. }) => {
                if *powered {
                    MAX_POWER
                } else {
                    0
                }
            }
            Some(NodeState::Lamp { .. }) => self.incoming_power_to(key),
            None => 0,
        }
    }

    /// Returns `true` if `pos` holds a [`RedstoneKind::Lamp`] that is currently lit.
    pub fn is_lamp_lit(&self, pos: BlockPos) -> bool {
        matches!(
            self.nodes.get(&pos_key(pos)),
            Some(NodeState::Lamp { lit: true })
        )
    }

    /// Advances the simulation by 1 tick.
    ///
    /// Executes in O(1) with `slept_f5 == true` and `wires_evaluated == 0`
    /// whenever no scheduled repeater or torch edge is due on this tick.
    pub fn tick(&mut self) -> RedstoneTickReport {
        self.tick += 1;
        let due_now = self
            .scheduled
            .keys()
            .next()
            .is_some_and(|&next_tick| next_tick <= self.tick);

        if !due_now {
            return RedstoneTickReport {
                tick: self.tick,
                active_components: 0,
                wires_evaluated: 0,
                scheduled_fired: 0,
                slept_f5: true,
            };
        }

        let due_keys = self.pop_due_keys(self.tick);
        let mut remove_queue = VecDeque::new();
        let mut reseed_queue = VecDeque::new();
        let mut dirty_components = BTreeSet::new();
        let mut scheduled_fired = 0usize;

        for key in due_keys {
            let Some(prev_state) = self.nodes.get(&key).copied() else {
                continue;
            };
            match prev_state {
                NodeState::Torch {
                    facing,
                    lit,
                    pending: Some(edge),
                } if edge.execute_tick <= self.tick => {
                    scheduled_fired += 1;
                    let next_lit = edge.target_state;
                    self.nodes.insert(
                        key,
                        NodeState::Torch {
                            facing,
                            lit: next_lit,
                            pending: None,
                        },
                    );
                    if next_lit != lit {
                        if next_lit {
                            self.seed_emitter_increase(
                                key,
                                NodeState::Torch {
                                    facing,
                                    lit: true,
                                    pending: None,
                                },
                                &mut reseed_queue,
                                &mut dirty_components,
                            );
                        } else {
                            self.seed_emitter_decrease(
                                key,
                                prev_state,
                                &mut remove_queue,
                                &mut dirty_components,
                            );
                        }
                    }
                    dirty_components.insert(key);
                }
                NodeState::Repeater {
                    facing,
                    delay_ticks,
                    powered,
                    pending: Some(edge),
                } if edge.execute_tick <= self.tick => {
                    scheduled_fired += 1;
                    let next_powered = edge.target_state;
                    self.nodes.insert(
                        key,
                        NodeState::Repeater {
                            facing,
                            delay_ticks,
                            powered: next_powered,
                            pending: None,
                        },
                    );
                    if next_powered != powered {
                        if next_powered {
                            self.seed_emitter_increase(
                                key,
                                NodeState::Repeater {
                                    facing,
                                    delay_ticks,
                                    powered: true,
                                    pending: None,
                                },
                                &mut reseed_queue,
                                &mut dirty_components,
                            );
                        } else {
                            self.seed_emitter_decrease(
                                key,
                                prev_state,
                                &mut remove_queue,
                                &mut dirty_components,
                            );
                        }
                    }
                    dirty_components.insert(key);
                }
                _ => {}
            }
        }

        let wires_evaluated =
            self.propagate_dirty_wires(&mut remove_queue, &mut reseed_queue, &mut dirty_components);
        let active_components = self.evaluate_components(&dirty_components) + scheduled_fired;

        RedstoneTickReport {
            tick: self.tick,
            active_components,
            wires_evaluated,
            scheduled_fired,
            slept_f5: false,
        }
    }

    /// Snapshot of every placed wire position (`PosKey`) and its live power (`0..=15`).
    pub fn wire_power_map(&self) -> BTreeMap<PosKey, u8> {
        let mut out = BTreeMap::new();
        for (&key, &state) in &self.nodes {
            if let NodeState::Wire { power } = state {
                out.insert(key, power);
            }
        }
        out
    }

    /// Full-scratch reference oracle recomputing every placed wire's power from
    /// active emitters by global BFS. Used to verify zero ghost power.
    ///
    /// Keys are [`PosKey`] (`(i32, i32, i32)`) matching `sim.rs` and
    /// `block_entities.rs` because [`BlockPos`] carries no `Ord` impl.
    pub fn recompute_wire_power_from_scratch(&self) -> BTreeMap<PosKey, u8> {
        let mut out = BTreeMap::new();
        let mut queue = VecDeque::new();

        for (&key, &state) in &self.nodes {
            if matches!(state, NodeState::Wire { .. }) {
                let direct = self.external_emitter_power_to_wire(key);
                out.insert(key, direct);
                if direct > 1 {
                    queue.push_back((key, direct));
                }
            }
        }

        while let Some((key, power)) = queue.pop_front() {
            if power <= 1 {
                continue;
            }
            let cand = power - 1;
            for next in neighbor_keys(key) {
                if let Some(entry) = out.get_mut(&next)
                    && *entry < cand
                {
                    *entry = cand;
                    if cand > 1 {
                        queue.push_back((next, cand));
                    }
                }
            }
        }

        out
    }

    /// Convenience helper returning the [`BlockPos`] for a [`PosKey`].
    pub fn block_pos(key: PosKey) -> BlockPos {
        key_pos(key)
    }

    fn remove_key(&mut self, key: PosKey) {
        let Some(prev) = self.nodes.remove(&key) else {
            return;
        };

        if let Some(edge) = pending_edge_of(prev) {
            self.unschedule_key(edge.execute_tick, key);
        }

        let mut remove_queue = VecDeque::new();
        let mut reseed_queue = VecDeque::new();
        let mut dirty_components = BTreeSet::new();

        match prev {
            NodeState::Wire { power } if power > 0 => {
                remove_queue.push_back((key, power));
            }
            NodeState::Lever { on: true }
            | NodeState::RedstoneBlock
            | NodeState::Torch { lit: true, .. }
            | NodeState::Repeater { powered: true, .. } => {
                self.seed_emitter_decrease(key, prev, &mut remove_queue, &mut dirty_components);
            }
            _ => {}
        }

        for n in neighbor_keys(key) {
            if self.is_reactive_component(n) {
                dirty_components.insert(n);
            }
        }

        self.propagate_dirty_wires(&mut remove_queue, &mut reseed_queue, &mut dirty_components);
        self.evaluate_components(&dirty_components);
    }

    fn pop_due_keys(&mut self, up_to_tick: u64) -> Vec<PosKey> {
        let mut out = Vec::new();
        while let Some(&first_tick) = self.scheduled.keys().next() {
            if first_tick > up_to_tick {
                break;
            }
            if let Some(keys) = self.scheduled.remove(&first_tick) {
                out.extend(keys);
            }
        }
        out
    }

    fn unschedule_key(&mut self, tick: u64, key: PosKey) {
        let remove_bucket = if let Some(bucket) = self.scheduled.get_mut(&tick) {
            bucket.remove(&key);
            bucket.is_empty()
        } else {
            false
        };
        if remove_bucket {
            self.scheduled.remove(&tick);
        }
    }

    fn seed_emitter_increase(
        &self,
        emitter_key: PosKey,
        emitter_state: NodeState,
        reseed_queue: &mut VecDeque<(PosKey, u8)>,
        dirty_components: &mut BTreeSet<PosKey>,
    ) {
        for target in emitter_output_keys(emitter_key, emitter_state) {
            match self.nodes.get(&target) {
                Some(NodeState::Wire { .. }) => {
                    reseed_queue.push_back((target, MAX_POWER));
                }
                Some(s) if is_reactive_state(*s) => {
                    dirty_components.insert(target);
                }
                _ => {}
            }
        }
    }

    fn seed_emitter_decrease(
        &mut self,
        emitter_key: PosKey,
        prev_emitter_state: NodeState,
        remove_queue: &mut VecDeque<(PosKey, u8)>,
        dirty_components: &mut BTreeSet<PosKey>,
    ) {
        for target in emitter_output_keys(emitter_key, prev_emitter_state) {
            match self.nodes.get_mut(&target) {
                Some(NodeState::Wire { power }) if *power > 0 => {
                    let old_p = *power;
                    *power = 0;
                    remove_queue.push_back((target, old_p));
                }
                Some(s) if is_reactive_state(*s) => {
                    dirty_components.insert(target);
                }
                _ => {}
            }
        }
    }

    fn propagate_dirty_wires(
        &mut self,
        remove_queue: &mut VecDeque<(PosKey, u8)>,
        reseed_queue: &mut VecDeque<(PosKey, u8)>,
        dirty_components: &mut BTreeSet<PosKey>,
    ) -> usize {
        let mut wires_evaluated = 0usize;

        while let Some((key, old_power)) = remove_queue.pop_front() {
            if matches!(self.nodes.get(&key), Some(NodeState::Wire { .. })) {
                wires_evaluated += 1;
                let direct = self.external_emitter_power_to_wire(key);
                if direct > 0 {
                    reseed_queue.push_back((key, direct));
                }
            }

            for n in neighbor_keys(key) {
                match self.nodes.get_mut(&n) {
                    Some(NodeState::Wire { power }) if *power > 0 => {
                        if *power < old_power {
                            let child_old = *power;
                            *power = 0;
                            remove_queue.push_back((n, child_old));
                        } else {
                            reseed_queue.push_back((n, *power));
                        }
                    }
                    Some(s) if is_reactive_state(*s) => {
                        dirty_components.insert(n);
                    }
                    _ => {}
                }
            }
        }

        while let Some((key, cand_power)) = reseed_queue.pop_front() {
            let Some(NodeState::Wire { power }) = self.nodes.get_mut(&key) else {
                continue;
            };
            wires_evaluated += 1;
            let current = *power;
            let effective = if cand_power > current {
                *power = cand_power;
                cand_power
            } else {
                current
            };
            if effective == 0 {
                continue;
            }
            for n in neighbor_keys(key) {
                match self.nodes.get(&n) {
                    Some(NodeState::Wire { power: np }) => {
                        if effective > 1 && *np < effective - 1 {
                            reseed_queue.push_back((n, effective - 1));
                        }
                    }
                    Some(s) if is_reactive_state(*s) => {
                        dirty_components.insert(n);
                    }
                    _ => {}
                }
            }
        }

        wires_evaluated
    }

    fn evaluate_components(&mut self, dirty: &BTreeSet<PosKey>) -> usize {
        let mut updated = 0usize;
        for &key in dirty {
            let Some(state) = self.nodes.get(&key).copied() else {
                continue;
            };
            match state {
                NodeState::Lamp { lit } => {
                    let should_lit = self.incoming_power_to(key) > 0;
                    if should_lit != lit {
                        self.nodes.insert(key, NodeState::Lamp { lit: should_lit });
                        updated += 1;
                    }
                }
                NodeState::Torch {
                    facing,
                    lit,
                    pending: None,
                } => {
                    let input_key = facing.opposite().offset_key(key);
                    let input_powered = self.signal_from_neighbor_to(input_key, key) > 0;
                    let desired_lit = !input_powered;
                    if desired_lit != lit {
                        let execute_tick = self.tick + 1;
                        self.nodes.insert(
                            key,
                            NodeState::Torch {
                                facing,
                                lit,
                                pending: Some(PendingEdge {
                                    execute_tick,
                                    target_state: desired_lit,
                                }),
                            },
                        );
                        self.scheduled.entry(execute_tick).or_default().insert(key);
                        updated += 1;
                    }
                }
                NodeState::Repeater {
                    facing,
                    delay_ticks,
                    powered,
                    pending: None,
                } => {
                    let input_key = facing.opposite().offset_key(key);
                    let input_powered = self.signal_from_neighbor_to(input_key, key) > 0;
                    if input_powered != powered {
                        let execute_tick = self.tick + u64::from(delay_ticks);
                        self.nodes.insert(
                            key,
                            NodeState::Repeater {
                                facing,
                                delay_ticks,
                                powered,
                                pending: Some(PendingEdge {
                                    execute_tick,
                                    target_state: input_powered,
                                }),
                            },
                        );
                        self.scheduled.entry(execute_tick).or_default().insert(key);
                        updated += 1;
                    }
                }
                _ => {}
            }
        }
        updated
    }

    fn max_direct_wire_input(&self, wire_key: PosKey) -> u8 {
        let mut best = self.external_emitter_power_to_wire(wire_key);
        for n in neighbor_keys(wire_key) {
            if let Some(NodeState::Wire { power }) = self.nodes.get(&n)
                && *power > 1
            {
                best = best.max(*power - 1);
            }
        }
        best
    }

    fn external_emitter_power_to_wire(&self, wire_key: PosKey) -> u8 {
        for n in neighbor_keys(wire_key) {
            if self.emitter_powers_target(n, wire_key) {
                return MAX_POWER;
            }
        }
        0
    }

    fn incoming_power_to(&self, target_key: PosKey) -> u8 {
        let mut best = 0u8;
        for n in neighbor_keys(target_key) {
            best = best.max(self.signal_from_neighbor_to(n, target_key));
        }
        best
    }

    fn signal_from_neighbor_to(&self, source_key: PosKey, target_key: PosKey) -> u8 {
        match self.nodes.get(&source_key) {
            Some(NodeState::Wire { power }) => *power,
            Some(state) if emitter_powers_target_state(source_key, *state, target_key) => {
                MAX_POWER
            }
            _ => 0,
        }
    }

    fn emitter_powers_target(&self, emitter_key: PosKey, target_key: PosKey) -> bool {
        self.nodes
            .get(&emitter_key)
            .is_some_and(|state| emitter_powers_target_state(emitter_key, *state, target_key))
    }

    fn is_reactive_component(&self, key: PosKey) -> bool {
        self.nodes
            .get(&key)
            .is_some_and(|state| is_reactive_state(*state))
    }
}

const fn is_reactive_state(state: NodeState) -> bool {
    matches!(
        state,
        NodeState::Lamp { .. } | NodeState::Torch { .. } | NodeState::Repeater { .. }
    )
}

const fn pending_edge_of(state: NodeState) -> Option<PendingEdge> {
    match state {
        NodeState::Torch { pending, .. } | NodeState::Repeater { pending, .. } => pending,
        _ => None,
    }
}

fn emitter_powers_target_state(
    emitter_key: PosKey,
    state: NodeState,
    target_key: PosKey,
) -> bool {
    match state {
        NodeState::Lever { on: true } | NodeState::RedstoneBlock => true,
        NodeState::Torch {
            facing, lit: true, ..
        } => target_key != facing.opposite().offset_key(emitter_key),
        NodeState::Repeater {
            facing,
            powered: true,
            ..
        } => target_key == facing.offset_key(emitter_key),
        _ => false,
    }
}

fn emitter_output_keys(emitter_key: PosKey, state: NodeState) -> Vec<PosKey> {
    match state {
        NodeState::Lever { .. } | NodeState::RedstoneBlock => neighbor_keys(emitter_key).to_vec(),
        NodeState::Torch { facing, .. } => {
            let input_key = facing.opposite().offset_key(emitter_key);
            neighbor_keys(emitter_key)
                .into_iter()
                .filter(|&k| k != input_key)
                .collect()
        }
        NodeState::Repeater { facing, .. } => vec![facing.offset_key(emitter_key)],
        _ => Vec::new(),
    }
}

const fn neighbor_keys(key: PosKey) -> [PosKey; 6] {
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
