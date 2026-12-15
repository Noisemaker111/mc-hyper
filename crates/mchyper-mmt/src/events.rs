//! Unified loader-agnostic event bus: Forge/NeoForge
//! `@SubscribeEvent` names and Fabric callback names both resolve to
//! the same [`EventKind`], and one pure-Rust [`EventBus`] dispatches
//! them deterministically. Matching is purely over event contract
//! names; no mod names are inspected.

use std::collections::HashMap;

use mchyper_core::BlockPos;

/// Loader-agnostic event kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EventKind {
    #[default]
    ServerTickStart,
    ServerTickEnd,
    BlockBreak,
    BlockPlace,
    EntitySpawn,
    PlayerJoin,
}

/// One event dispatched on the bus. Handlers may set `cancelled` to
/// stop subsequent non-cancelled-receiving listeners.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventPayload {
    pub kind: EventKind,
    pub tick: u64,
    pub pos: Option<BlockPos>,
    pub state_id: i32,
    pub cancelled: bool,
}

impl Default for EventPayload {
    fn default() -> Self {
        Self {
            kind: EventKind::ServerTickStart,
            tick: 0,
            pos: None,
            state_id: 0,
            cancelled: false,
        }
    }
}

impl EventPayload {
    pub fn new(kind: EventKind, tick: u64) -> Self {
        Self {
            kind,
            tick,
            ..Self::default()
        }
    }
}

/// Maps a Forge/NeoForge event name or a Fabric callback name onto the
/// unified [`EventKind`]. Longest/most-specific contracts first.
pub fn detect_loader_event_kind(annotation_or_call: &str) -> Option<EventKind> {
    let s = annotation_or_call;
    // Tick start/end (check END forms first: they contain no START, but
    // a bare `ServerTickEvent` defaults to start-of-tick).
    if s.contains("END_SERVER_TICK") {
        return Some(EventKind::ServerTickEnd);
    }
    if s.contains("START_SERVER_TICK") {
        return Some(EventKind::ServerTickStart);
    }
    if s.contains("ServerTickEvent") || s.contains("ServerTickEvents") {
        if s.contains(".Post") || s.contains("END") || s.contains(".End") {
            return Some(EventKind::ServerTickEnd);
        }
        return Some(EventKind::ServerTickStart);
    }
    if s.contains("TickEvent.Server") && (s.contains("End") || s.contains("END")) {
        return Some(EventKind::ServerTickEnd);
    }
    if s.contains("TickEvent.Server") {
        return Some(EventKind::ServerTickStart);
    }
    // Block break / place (before player/entity: names overlap there).
    if s.contains("BlockEvent.BreakEvent")
        || s.contains("PlayerBlockBreakEvents")
        || s.contains("BlockBreakEvent")
        || s.contains("BlockBreak")
    {
        return Some(EventKind::BlockBreak);
    }
    if s.contains("EntityPlaceEvent")
        || s.contains("BlockEvent.PlaceEvent")
        || s.contains("BlockPlaceEvent")
        || s.contains("PlayerBlockPlace")
        || s.contains("BlockPlace")
    {
        return Some(EventKind::BlockPlace);
    }
    // Player join (before generic entity: `PlayerLoggedIn` names).
    if s.contains("PlayerLoggedInEvent")
        || s.contains("PlayerEvent.PlayerLoggedIn")
        || s.contains("ServerPlayConnectionEvents")
        || s.contains("PlayerJoin")
    {
        return Some(EventKind::PlayerJoin);
    }
    // Entity spawn/load.
    if s.contains("EntityJoinLevelEvent")
        || s.contains("ServerEntityEvents")
        || s.contains("ENTITY_LOAD")
        || s.contains("EntitySpawn")
        || s.contains("EntityJoin")
    {
        return Some(EventKind::EntitySpawn);
    }
    None
}

struct Listener {
    kind: EventKind,
    priority: i32,
    mod_id: String,
    seq: u64,
    receive_cancelled: bool,
    handler: Box<dyn FnMut(&mut EventPayload)>,
}

/// Deterministic prioritized event bus. Lower priority values dispatch
/// first (ties: `mod_id`, then registration order). Once a handler sets
/// `payload.cancelled`, later listeners are skipped unless they
/// registered with [`EventBus::register_receiving_cancelled`].
#[derive(Default)]
pub struct EventBus {
    listeners: Vec<Listener>,
    next_seq: u64,
    dispatch_counts: HashMap<EventKind, usize>,
    total_dispatches: usize,
    handler_invocations: usize,
}

impl EventBus {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a listener that is skipped once the event is cancelled.
    pub fn register<F>(&mut self, kind: EventKind, priority: i32, mod_id: impl Into<String>, handler: F)
    where
        F: FnMut(&mut EventPayload) + 'static,
    {
        self.add(kind, priority, mod_id, false, handler);
    }

    /// Registers a listener that still runs after cancellation.
    pub fn register_receiving_cancelled<F>(
        &mut self,
        kind: EventKind,
        priority: i32,
        mod_id: impl Into<String>,
        handler: F,
    ) where
        F: FnMut(&mut EventPayload) + 'static,
    {
        self.add(kind, priority, mod_id, true, handler);
    }

    fn add<F>(
        &mut self,
        kind: EventKind,
        priority: i32,
        mod_id: impl Into<String>,
        receive_cancelled: bool,
        handler: F,
    ) where
        F: FnMut(&mut EventPayload) + 'static,
    {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.listeners.push(Listener {
            kind,
            priority,
            mod_id: mod_id.into(),
            seq,
            receive_cancelled,
            handler: Box::new(handler),
        });
    }

    pub fn len(&self) -> usize {
        self.listeners.len()
    }

    pub fn is_empty(&self) -> bool {
        self.listeners.is_empty()
    }

    /// Dispatches `payload` to matching listeners in deterministic
    /// priority order, respecting cancellation. Returns how many
    /// handlers were invoked.
    pub fn dispatch(&mut self, payload: &mut EventPayload) -> usize {
        *self.dispatch_counts.entry(payload.kind).or_insert(0) += 1;
        self.total_dispatches += 1;
        let kind = payload.kind;
        let mut order: Vec<usize> = self
            .listeners
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind == kind)
            .map(|(i, _)| i)
            .collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (&self.listeners[a], &self.listeners[b]);
            (x.priority, x.mod_id.as_str(), x.seq).cmp(&(y.priority, y.mod_id.as_str(), y.seq))
        });
        let mut invoked = 0usize;
        for idx in order {
            let listener = &mut self.listeners[idx];
            if payload.cancelled && !listener.receive_cancelled {
                continue;
            }
            (listener.handler)(payload);
            invoked += 1;
        }
        self.handler_invocations += invoked;
        invoked
    }

    /// Number of `dispatch` calls for one kind (regardless of listeners).
    pub fn dispatch_count(&self, kind: EventKind) -> usize {
        self.dispatch_counts.get(&kind).copied().unwrap_or(0)
    }

    pub fn total_dispatches(&self) -> usize {
        self.total_dispatches
    }

    pub fn handler_invocations(&self) -> usize {
        self.handler_invocations
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_both_loader_families_to_same_kind() {
        assert_eq!(
            detect_loader_event_kind("net.example.ServerTickEvent.Pre"),
            Some(EventKind::ServerTickStart)
        );
        assert_eq!(
            detect_loader_event_kind("ServerTickEvents.START_SERVER_TICK"),
            Some(EventKind::ServerTickStart)
        );
        assert_eq!(
            detect_loader_event_kind("x.ServerTickEvent.Post"),
            Some(EventKind::ServerTickEnd)
        );
        assert_eq!(
            detect_loader_event_kind("ServerTickEvents.END_SERVER_TICK"),
            Some(EventKind::ServerTickEnd)
        );
        assert_eq!(
            detect_loader_event_kind("BlockEvent.BreakEvent"),
            detect_loader_event_kind("PlayerBlockBreakEvents.BEFORE")
        );
        assert_eq!(
            detect_loader_event_kind("BlockEvent.EntityPlaceEvent"),
            Some(EventKind::BlockPlace)
        );
        assert_eq!(
            detect_loader_event_kind("EntityJoinLevelEvent"),
            detect_loader_event_kind("ServerEntityEvents.ENTITY_LOAD")
        );
        assert_eq!(
            detect_loader_event_kind("PlayerEvent.PlayerLoggedInEvent"),
            detect_loader_event_kind("ServerPlayConnectionEvents.JOIN")
        );
        assert_eq!(detect_loader_event_kind("SomethingElse"), None);
    }
}
