//! MC Hyper's pure-Rust, zero-JVM Minecraft 1.21.1 server library.
//!
//! The binary in `main.rs` is a thin CLI over this library: auto-generated
//! 1.21.1 protocol/registry tables ([`layouts_1_21_1`]), a real `.mca`
//! world store ([`world_store`]), a live TCP protocol server ([`server`])
//! built on `mchyper-proto`, `mchyper-core`, and `mchyper-world`, and a
//! live native mod pipeline ([`mod_runtime`]) lifting `.jar`/`.java` mods
//! through `mchyper-mmt` to Cranelift machine code from `mchyper-aot`
//! executed on the `mchyper-jvmrt` host ABI inside the tick engine.

pub mod chaos_bench;
pub mod container_gui;
pub mod layouts_1_21_1;
pub mod mod_be_ticker;
pub mod mod_runtime;
pub mod pack_data_sync;
pub mod pack_gap_census;
pub mod pack_runner;
pub mod rcon;
pub mod runtime_inventory;
pub mod server;
pub mod tick_engine;
pub mod vanilla_session;
pub mod world_store;

pub use chaos_bench::{
    ChaosComparison, ChaosConfig, ChaosRunResult, format_showcase, run_chaos_comparison,
};
pub use mod_runtime::{
    CompiledModMethod, ModBenchResult, ModLoadSummary, ModMethodTickStat, ModRuntime,
    ModRuntimeError, WorldStoreBridge,
};
pub use pack_runner::{
    DropInProperties, DropInReport, format_dropin_report, inspect_pack_dir, start_dropin_server,
};
pub use rcon::{RconClient, RconConfig, RconPacket, RconServer};
pub use server::{HyperServer, PlayerSnapshot, ServerConfig, ServerError, ServerSnapshot};
pub use tick_engine::{
    ModTickHook, TickContext, TickEngine, TickMetrics, TickTraceEntry, TracedEntity,
};
pub use vanilla_session::VanillaSessionServer;
pub use world_store::{ChunkSummary, SaveReceipt, WorldStats, WorldStore, WorldStoreError};
