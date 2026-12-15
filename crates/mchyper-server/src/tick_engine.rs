//! Deterministic 20 TPS tick engine with pure-Rust / AOT mod hooks,
//! sorted-percentile tick-latency telemetry, and golden parity trace
//! export matching `fixtures/golden/sample-tick-v1.json`
//! (`mchyper-trace-v1`, consumed by `tools/parity-diff.ts`).

use std::time::Instant;

use mchyper_core::entity::EntityTable;
use mchyper_core::{BlockPos, SplitMix64, TickId};

use crate::layouts_1_21_1;
use crate::world_store::WorldStore;

/// Default deterministic seed shared by fresh engines / servers.
pub const DEFAULT_TICK_SEED: u64 = 0x4D43_4859_5045_5201;

/// World/entity/rng view handed to a mod hook for one tick.
pub struct TickContext<'a> {
    /// World store the hook may mutate.
    pub world: &'a mut WorldStore,
    /// Entity table the hook may inspect/mutate.
    pub entities: &'a mut EntityTable,
    /// Deterministic RNG for this server.
    pub rng: &'a mut SplitMix64,
    /// Current tick (already advanced for this step).
    pub tick: TickId,
    /// Packets emitted by hooks during this tick, in emission order.
    pub emitted_packets: &'a mut Vec<String>,
}

/// A registered pure-Rust or AOT-compiled mod tick callback.
pub type ModTickHook = Box<dyn FnMut(&mut TickContext<'_>) -> Result<(), String> + Send>;

/// Sorted-percentile tick durations (never an arithmetic mean).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TickMetrics {
    /// Ticks timed by this engine.
    pub ticks_run: u64,
    /// Median tick duration in microseconds.
    pub p50_us: u64,
    /// 95th-percentile tick duration in microseconds.
    pub p95_us: u64,
    /// Slowest tick duration in microseconds.
    pub max_us: u64,
}

/// One entity as recorded in a parity trace entry.
#[derive(Debug, Clone, PartialEq)]
pub struct TracedEntity {
    /// Stable string id (`"<index>:<generation>"`).
    pub id: String,
    /// Entity kind name from the 1.21.1 registry, or the numeric tag.
    pub kind: String,
    /// World position after this tick.
    pub pos: [f64; 3],
    /// Velocity during this tick.
    pub vel: [f64; 3],
}

/// Deterministic record of one tick.
#[derive(Debug, Clone, PartialEq)]
pub struct TickTraceEntry {
    /// Tick number (`TickId::get()`).
    pub tick: u64,
    /// Cumulative block overlay after this tick, sorted by position.
    pub blocks: Vec<(BlockPos, String)>,
    /// Blocks mutated during this tick.
    pub mutated_blocks: Vec<(BlockPos, String)>,
    /// Live entities after this tick, sorted by id.
    pub entities: Vec<TracedEntity>,
    /// Packets emitted by hooks during this tick.
    pub packets: Vec<String>,
    /// Deterministic RNG draw derived from the post-tick RNG state.
    pub rng_draws: Vec<f64>,
}

fn percentile(sorted: &[u64], pct: u64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    // ceil(pct/100 * len) - 1, clamped into range.
    let rank = (pct * sorted.len() as u64).div_ceil(100);
    let index = usize::try_from(rank.saturating_sub(1)).unwrap_or(0);
    sorted[index.min(sorted.len() - 1)]
}

fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

fn fmt_vec3(value: [f64; 3]) -> String {
    format!(
        "{},{},{}",
        fmt_num(value[0]),
        fmt_num(value[1]),
        fmt_num(value[2])
    )
}

fn fmt_num(value: f64) -> String {
    if value.is_finite() {
        format!("{value}")
    } else {
        "0".to_string()
    }
}

fn block_name(state_id: i32) -> String {
    layouts_1_21_1::DEFAULT_BLOCK_STATES
        .iter()
        .find(|&&(_, id)| i32::try_from(id).ok() == Some(state_id))
        .map_or_else(
            || format!("state:{state_id}"),
            |&(name, _)| name.to_string(),
        )
}

fn entity_kind_name(kind: u16) -> String {
    layouts_1_21_1::ENTITY_REGISTRY
        .iter()
        .find(|&&(id, _)| id == i32::from(kind))
        .map_or_else(|| kind.to_string(), |&(_, name)| name.to_string())
}

fn named_blocks(entries: &[(BlockPos, i32)]) -> Vec<(BlockPos, String)> {
    entries
        .iter()
        .map(|&(pos, state)| (pos, block_name(state)))
        .collect()
}

/// Deterministic tick engine: advances entities, runs mod hooks in
/// registration order, times every tick, and records parity traces.
pub struct TickEngine {
    tick: TickId,
    rng: SplitMix64,
    hooks: Vec<(String, ModTickHook)>,
    trace: Vec<TickTraceEntry>,
    durations_us: Vec<u64>,
}

impl TickEngine {
    /// Creates an engine seeded with `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            tick: TickId::ZERO,
            rng: SplitMix64::new(seed),
            hooks: Vec::new(),
            trace: Vec::new(),
            durations_us: Vec::new(),
        }
    }

    /// Re-seeds the RNG (used before any tick has drawn from it in tests).
    pub fn reseed(&mut self, seed: u64) {
        self.rng = SplitMix64::new(seed);
    }

    /// Current tick.
    pub fn tick(&self) -> TickId {
        self.tick
    }

    /// Registered hook names in registration order.
    pub fn hook_names(&self) -> Vec<&str> {
        self.hooks.iter().map(|(name, _)| name.as_str()).collect()
    }

    /// Percentile metrics over all ticks timed so far.
    pub fn metrics(&self) -> TickMetrics {
        let mut sorted = self.durations_us.clone();
        sorted.sort_unstable();
        TickMetrics {
            ticks_run: sorted.len() as u64,
            p50_us: percentile(&sorted, 50),
            p95_us: percentile(&sorted, 95),
            max_us: sorted.last().copied().unwrap_or(0),
        }
    }

    /// The recorded parity trace entries.
    pub fn trace(&self) -> &[TickTraceEntry] {
        &self.trace
    }

    /// Registers a mod hook, run after velocity integration on every
    /// tick in registration order.
    pub fn register_hook(&mut self, name: impl Into<String>, hook: ModTickHook) {
        self.hooks.push((name.into(), hook));
    }

    /// Advances one tick: integrates entity velocity (`pos += vel` via
    /// `EntityTable::set_motion`, keeping chunk indices consistent),
    /// runs hooks, records the trace entry, and times the step.
    pub fn step_tick(
        &mut self,
        world: &mut WorldStore,
        entities: &mut EntityTable,
    ) -> Result<(), String> {
        let started = Instant::now();
        self.tick = self.tick.next();
        let current = self.tick;

        // Velocity integration for every live entity.
        let live: Vec<_> = entities
            .slots
            .iter()
            .flatten()
            .map(|record| (record.id, record.pos, record.vel))
            .collect();
        for (id, pos, vel) in live {
            let next = [pos[0] + vel[0], pos[1] + vel[1], pos[2] + vel[2]];
            entities
                .set_motion(id, next, vel)
                .map_err(|err| format!("entity integration failed: {err:?}"))?;
        }

        let before = world.block_overrides_sorted();
        let mut emitted_packets: Vec<String> = Vec::new();
        let mut hooks = std::mem::take(&mut self.hooks);
        let hook_result = {
            let mut failure: Option<String> = None;
            for (_, hook) in &mut hooks {
                let mut ctx = TickContext {
                    world,
                    entities,
                    rng: &mut self.rng,
                    tick: current,
                    emitted_packets: &mut emitted_packets,
                };
                if let Err(error) = hook(&mut ctx) {
                    failure = Some(error);
                    break;
                }
            }
            failure
        };
        self.hooks = hooks;
        if let Some(error) = hook_result {
            self.durations_us
                .push(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
            return Err(error);
        }

        let after = world.block_overrides_sorted();
        let mutated: Vec<(BlockPos, i32)> = after
            .iter()
            .filter(|(pos, state)| {
                before
                    .iter()
                    .find(|(before_pos, _)| before_pos == pos)
                    .is_none_or(|(_, before_state)| before_state != state)
            })
            .copied()
            .collect();

        // One deterministic draw from the post-tick RNG state.
        let draw = self.rng.next_u64();
        let rng_draws = vec![(draw >> 11) as f64 / (1u64 << 53) as f64];

        let mut traced_entities: Vec<TracedEntity> = entities
            .slots
            .iter()
            .flatten()
            .map(|record| TracedEntity {
                id: format!("{}:{}", record.id.index, record.id.generation),
                kind: entity_kind_name(record.kind),
                pos: record.pos,
                vel: record.vel,
            })
            .collect();
        traced_entities.sort_by(|a, b| a.id.cmp(&b.id));

        self.trace.push(TickTraceEntry {
            tick: current.get(),
            blocks: named_blocks(&after),
            mutated_blocks: named_blocks(&mutated),
            entities: traced_entities,
            packets: emitted_packets,
            rng_draws,
        });
        self.durations_us
            .push(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
        Ok(())
    }

    /// Steps `n` ticks and returns percentile metrics over all ticks
    /// timed by this engine so far.
    pub fn step_n(
        &mut self,
        n: u64,
        world: &mut WorldStore,
        entities: &mut EntityTable,
    ) -> Result<TickMetrics, String> {
        for _ in 0..n {
            self.step_tick(world, entities)?;
        }
        Ok(self.metrics())
    }

    /// Emits the recorded trace as `mchyper-trace-v1` JSON accepted by
    /// `bun tools/parity-diff.ts` (same schema/tolerance/tick shape as
    /// `fixtures/golden/sample-tick-v1.json`).
    pub fn export_parity_trace_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\"schema\":\"mchyper-trace-v1\",");
        out.push_str("\"meta\":{\"name\":\"mchyper-server-tick\",\"deterministic\":true},");
        out.push_str("\"tolerance\":{\"posEps\":1e-06,\"velEps\":1e-06},");
        out.push_str("\"ticks\":[");
        for (index, entry) in self.trace.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&format!("{{\"tick\":{},\"blocks\":{{", entry.tick));
            for (block_index, (pos, name)) in entry.blocks.iter().enumerate() {
                if block_index > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "\"{},{},{}\":\"{}\"",
                    pos.x,
                    pos.y,
                    pos.z,
                    escape_json(name)
                ));
            }
            out.push_str("},\"entities\":[");
            for (entity_index, entity) in entry.entities.iter().enumerate() {
                if entity_index > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "{{\"id\":\"{}\",\"kind\":\"{}\",\"pos\":[{}],\"vel\":[{}]}}",
                    escape_json(&entity.id),
                    escape_json(&entity.kind),
                    fmt_vec3(entity.pos),
                    fmt_vec3(entity.vel),
                ));
            }
            out.push_str("],\"packets\":[");
            for (packet_index, packet) in entry.packets.iter().enumerate() {
                if packet_index > 0 {
                    out.push(',');
                }
                out.push_str(&format!("\"{}\"", escape_json(packet)));
            }
            out.push_str("],\"rngDraws\":[");
            for (draw_index, draw) in entry.rng_draws.iter().enumerate() {
                if draw_index > 0 {
                    out.push(',');
                }
                out.push_str(&fmt_num(*draw));
            }
            out.push_str("]}");
        }
        out.push_str("]}");
        out
    }
}

impl Default for TickEngine {
    fn default() -> Self {
        Self::new(DEFAULT_TICK_SEED)
    }
}

impl std::fmt::Debug for TickEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TickEngine")
            .field("tick", &self.tick)
            .field("hook_names", &self.hook_names())
            .field("trace_len", &self.trace.len())
            .field("durations_us", &self.durations_us.len())
            .finish_non_exhaustive()
    }
}
