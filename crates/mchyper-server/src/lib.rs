//! MC Hyper's pure-Rust, zero-JVM Minecraft 1.21.1 server library.
//!
//! The binary in `main.rs` is a thin CLI over this library: auto-generated
//! 1.21.1 protocol/registry tables ([`layouts_1_21_1`]), a real `.mca`
//! world store ([`world_store`]), and a live TCP protocol server
//! ([`server`]) built on `mchyper-proto`, `mchyper-core`, and
//! `mchyper-world`.

pub mod layouts_1_21_1;
pub mod server;
pub mod tick_engine;
pub mod world_store;

pub use server::{HyperServer, PlayerSnapshot, ServerConfig, ServerError, ServerSnapshot};
pub use tick_engine::{
    ModTickHook, TickContext, TickEngine, TickMetrics, TickTraceEntry, TracedEntity,
};
pub use world_store::{ChunkSummary, SaveReceipt, WorldStats, WorldStore, WorldStoreError};
