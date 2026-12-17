//! End-to-end live mod pipeline inside the pure-Rust server: `.jar` /
//! `.class` / `.java` mods are lifted to IR by `mchyper-mmt`, optimized
//! (including the structural F1 indexed-list rewrite and any matching
//! Server Map row), compiled to real native machine code by Cranelift
//! through `mchyper-aot`, and executed against the `extern "C"` host
//! runtime from `mchyper-jvmrt` — zero JVM at every step.

use std::fmt;
use std::path::Path;
use std::time::Instant;

use mchyper_aot::IrFunc;
use mchyper_aot::cranelift_jit::{CompiledNativeFn, CraneliftCompiler};
use mchyper_core::BlockPos;
use mchyper_jvmrt::host_abi::{
    HOOK_INDEXED_LIST_CONTAINS, HOOK_INDEXED_LIST_INDEX_OF, HOOK_INDEXED_LIST_LEN,
    HOOK_INDEXED_LIST_NEW, HOOK_INDEXED_LIST_PUSH, HOOK_LIST_CONTAINS, HOOK_LIST_INDEX_OF,
    HOOK_LIST_LEN, HOOK_LIST_NEW, HOOK_LIST_PUSH, HostWorld, RuntimeContext, default_host_hooks,
};
use mchyper_mmt::bundle::{SourceKind, load_mod_from_bytes, load_mod_path};
use mchyper_mmt::map_jsonl::ServerMapCorpus;

use crate::world_store::WorldStore;

/// Why loading, compiling, or calling a mod failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModRuntimeError {
    /// Filesystem I/O failed.
    Io(String),
    /// A mod artifact failed to load/lift (bundle loader).
    Bundle(String),
    /// The Server Map corpus failed to parse.
    Map(String),
    /// Native compilation failed, or a native call was refused.
    Jit(String),
    /// No compiled method matched the requested name/mod.
    NotFound(String),
    /// The linear and F1 bench executions disagreed.
    Mismatch(String),
}

impl fmt::Display for ModRuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(f, "mod runtime I/O error: {message}"),
            Self::Bundle(message) => write!(f, "mod bundle error: {message}"),
            Self::Map(message) => write!(f, "server map error: {message}"),
            Self::Jit(message) => write!(f, "native mod JIT error: {message}"),
            Self::NotFound(message) => write!(f, "compiled mod method not found: {message}"),
            Self::Mismatch(message) => write!(f, "mod bench mismatch: {message}"),
        }
    }
}

impl std::error::Error for ModRuntimeError {}

/// One lifted, F1-optimized, natively compiled mod method.
#[derive(Debug)]
pub struct CompiledModMethod {
    /// Mod id from the artifact descriptor (empty ids become `mod_<n>`).
    pub mod_id: String,
    /// Owning class name.
    pub class_name: String,
    /// Method name.
    pub method_name: String,
    /// Frontend the method was lifted from.
    pub source_kind: SourceKind,
    /// List IR ops the F1 rewrite converted to indexed host hooks.
    pub f1_ops_rewritten: usize,
    /// Emitted native machine-code length in bytes.
    pub native_bytes: usize,
    /// Number of `i32` parameters after the host `ctx` pointer.
    pub param_count: usize,
    compiled: CompiledNativeFn,
}

/// Aggregate outcome of one [`ModRuntime::load_from_path`] run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModLoadSummary {
    /// Mod artifacts loaded (`.jar` / `.class` / `.java`).
    pub mods_loaded: usize,
    /// Methods successfully compiled to native machine code.
    pub methods_compiled: usize,
    /// Compiled methods with at least one F1-rewritten op.
    pub methods_f1_optimized: usize,
    /// Total native machine-code bytes across compiled methods.
    pub total_native_bytes: usize,
    /// Server Map corpus rows loaded (0 with no map path).
    pub server_map_rows: usize,
    /// Enabled Server Map rows (`fixed`/`proven` status).
    pub server_map_enabled: usize,
}

/// Head-to-head result of the linear vs F1 native bench.
#[derive(Debug, Clone, PartialEq)]
pub struct ModBenchResult {
    /// Iteration count both runs executed.
    pub n: i32,
    /// Agreed result of both runs (equals `n` for the visited loop).
    pub result: i32,
    /// Result of the stock linear-list execution.
    pub linear_result: i32,
    /// Result of the F1 indexed-list execution.
    pub f1_result: i32,
    /// Best timed linear execution, microseconds.
    pub linear_us: u64,
    /// Best timed F1 execution, microseconds.
    pub f1_us: u64,
    /// `linear_us / f1_us`.
    pub speedup_x: f64,
    /// Native machine-code bytes of the linear build.
    pub linear_bytes: usize,
    /// Native machine-code bytes of the F1 build.
    pub f1_bytes: usize,
    /// Successful stock `contains` calls in the linear run.
    pub linear_contains_calls: u64,
    /// Successful F1 indexed `contains` calls in the F1 run.
    pub indexed_contains_calls: u64,
}

/// Per-method counters recorded by the live tick hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModMethodTickStat {
    /// Mod id of the executed method.
    pub mod_id: String,
    /// Owning class name.
    pub class_name: String,
    /// Executed method name.
    pub method_name: String,
    /// Frontend the method was lifted from.
    pub source_kind: SourceKind,
    /// Tick-hook invocations recorded.
    pub invocations: u64,
    /// Result of the most recent invocation.
    pub last_result: i32,
    /// Cumulative F1 indexed `contains` calls.
    pub indexed_contains_calls: u64,
    /// Cumulative stock linear `contains` calls.
    pub linear_contains_calls: u64,
}

/// [`HostWorld`] bridge over the server's live [`WorldStore`].
///
/// The pointer is only dereferenced synchronously inside a tick hook
/// while the store borrow is live; the owning hook creates one bridge
/// per call and drops the `RuntimeContext` before returning.
pub struct WorldStoreBridge {
    store: *mut WorldStore,
    tick: u64,
}

impl WorldStoreBridge {
    /// Bridges `store` at `tick` for the duration of one native call.
    pub const fn new(store: *mut WorldStore, tick: u64) -> Self {
        Self { store, tick }
    }
}

impl HostWorld for WorldStoreBridge {
    fn get_block(&self, pos: BlockPos) -> i32 {
        // SAFETY: the tick hook keeps the store alive and borrower-exclusive
        // for the whole native call that reaches this hook.
        unsafe { (*self.store).get_block(pos).unwrap_or(0) }
    }

    fn set_block(&mut self, pos: BlockPos, state_id: i32) -> i32 {
        // SAFETY: as `get_block`; the store outlives this call.
        unsafe {
            let previous = (*self.store).get_block(pos).unwrap_or(0);
            (*self.store).set_block(pos, state_id);
            previous
        }
    }

    fn current_tick(&self) -> u64 {
        self.tick
    }
}

fn uses_field_runtime_trampolines(ir: &IrFunc) -> bool {
    ir.blocks.iter().any(|block| {
        block.insts.iter().any(|inst| {
            matches!(
                inst.op,
                mchyper_ir::IrOp::GetField { .. }
                    | mchyper_ir::IrOp::PutField { .. }
                    | mchyper_ir::IrOp::GetStatic { .. }
                    | mchyper_ir::IrOp::PutStatic { .. }
                    | mchyper_ir::IrOp::ConstString { .. }
                    | mchyper_ir::IrOp::NewObj { .. }
                    | mchyper_ir::IrOp::ArrayLen(_)
                    | mchyper_ir::IrOp::ArrayGet { .. }
                    | mchyper_ir::IrOp::ArraySet { .. }
                    | mchyper_ir::IrOp::NewArray { .. }
                    | mchyper_ir::IrOp::InvokeMethod { .. }
            )
        })
    })
}

/// Compiles `ir` with `hooks` registered, discovering the parameter
/// count (`0..=2` accepted here) by compilation: the Cranelift backend
/// rejects `Param(idx)` uses beyond the signature arity, so the first
/// arity that compiles is exactly `max Param(idx) + 1` (0 with none).
fn compile_with_hooks(
    ir: &IrFunc,
    hooks: Vec<(u32, *const u8)>,
) -> Result<(CompiledNativeFn, usize), ModRuntimeError> {
    if uses_field_runtime_trampolines(ir) {
        return Err(ModRuntimeError::Jit(format!(
            "function `{}` requires FieldRuntimeCtx trampolines (incompatible with RuntimeContext)",
            ir.name
        )));
    }
    let compiler = CraneliftCompiler::with_host_hooks(hooks);
    let mut last_error = String::new();
    for param_count in 0..=2usize {
        match compiler.compile_with_ctx(ir, param_count) {
            Ok(compiled) => return Ok((compiled, param_count)),
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(ModRuntimeError::Jit(format!(
        "function `{}` did not compile at any arity 0..=2: {last_error}",
        ir.name
    )))
}

fn call_compiled(
    compiled: &CompiledNativeFn,
    ctx: &mut RuntimeContext,
    arg0: i32,
) -> Result<i32, ModRuntimeError> {
    let ctx_ptr = ctx as *mut RuntimeContext as *mut ();
    let result = match compiled.param_count {
        0 => compiled.call_ctx_0(ctx_ptr),
        1 => compiled.call_ctx_1(ctx_ptr, arg0),
        2 => compiled.call_ctx_2(ctx_ptr, arg0, 0),
        other => {
            return Err(ModRuntimeError::Jit(format!(
                "param_count {other} exceeds the supported 0..=2 call dispatch"
            )));
        }
    };
    result.map_err(|error| ModRuntimeError::Jit(error.to_string()))
}

/// Hook table binding the F1 indexed hook ids (101..=105) to the stock
/// linear list implementations, for the unoptimized bench build. The
/// native code is identical; only the host membership implementation
/// differs — which is precisely the F1 optimization being measured.
fn linear_bench_hooks() -> Vec<(u32, *const u8)> {
    let defaults = default_host_hooks();
    let remap = [
        (HOOK_INDEXED_LIST_NEW, HOOK_LIST_NEW),
        (HOOK_INDEXED_LIST_PUSH, HOOK_LIST_PUSH),
        (HOOK_INDEXED_LIST_CONTAINS, HOOK_LIST_CONTAINS),
        (HOOK_INDEXED_LIST_INDEX_OF, HOOK_LIST_INDEX_OF),
        (HOOK_INDEXED_LIST_LEN, HOOK_LIST_LEN),
    ];
    let remapped: Vec<(u32, *const u8)> = remap
        .iter()
        .map(|&(indexed_id, linear_id)| {
            let ptr = defaults
                .iter()
                .find(|(hook_id, _)| *hook_id == linear_id)
                .map_or(std::ptr::null(), |(_, ptr)| *ptr);
            (indexed_id, ptr)
        })
        .collect();
    defaults
        .into_iter()
        .map(|(id, ptr)| {
            remapped
                .iter()
                .find(|(indexed_id, _)| *indexed_id == id)
                .map_or((id, ptr), |(_, linear_ptr)| (id, *linear_ptr))
        })
        .collect()
}

fn timed_call(
    compiled: &CompiledNativeFn,
    arg0: i32,
) -> Result<(i32, u64, u64, u64), ModRuntimeError> {
    let mut ctx = RuntimeContext::new();
    let started = Instant::now();
    let result = call_compiled(compiled, &mut ctx, arg0)?;
    let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    Ok((
        result,
        elapsed_us,
        ctx.linear_contains_calls,
        ctx.indexed_contains_calls,
    ))
}

/// Live native mod runtime: every method compiled from the loaded mods.
#[derive(Debug)]
pub struct ModRuntime {
    methods: Vec<CompiledModMethod>,
    summary: ModLoadSummary,
    skipped_methods: usize,
}

// SAFETY: finalized Cranelift machine code is immutable and each
// native call receives its own host context pointer, so moving the
// runtime between threads cannot alias mutable state. The raw code
// pointer inside `CompiledNativeFn` (which owns the JIT module
// keeping that code alive) does not opt this type into `Send`
// automatically, hence the explicit assertion.
unsafe impl Send for ModRuntime {}

impl ModRuntime {
    /// Loads mods from `mods_path` (single `.jar`/`.class`/`.java` file
    /// or a directory scanned recursively), applying Server Map
    /// optimization against `map_path` when given, and compiles every
    /// liftable method to native machine code. Uncompilable methods
    /// are skipped cleanly and counted, never panicked on.
    pub fn load_from_path(
        mods_path: &Path,
        map_path: Option<&Path>,
    ) -> Result<Self, ModRuntimeError> {
        let corpus = match map_path {
            Some(path) => {
                let text = std::fs::read_to_string(path)
                    .map_err(|error| ModRuntimeError::Io(error.to_string()))?;
                ServerMapCorpus::from_jsonl(&text).map_err(|error| ModRuntimeError::Map(error.to_string()))?
            }
            None => ServerMapCorpus::default(),
        };
        let stats = corpus.stats();
        let mods = load_mod_path(mods_path, &corpus)
            .map_err(|error| ModRuntimeError::Bundle(error.to_string()))?;

        let mut summary = ModLoadSummary {
            mods_loaded: mods.len(),
            server_map_rows: stats.total_rows,
            server_map_enabled: stats.enabled_rows,
            ..ModLoadSummary::default()
        };
        let mut methods: Vec<CompiledModMethod> = Vec::new();
        let mut skipped_methods = 0usize;
        for (index, loaded) in mods.iter().enumerate() {
            let mod_id = if loaded.descriptor.id.is_empty() {
                format!("mod_{index}")
            } else {
                loaded.descriptor.id.clone()
            };
            for method in &loaded.methods {
                match compile_with_hooks(&method.ir, default_host_hooks()) {
                    Ok((compiled, param_count)) => {
                        summary.methods_compiled += 1;
                        if method.opt.f1_ops_rewritten > 0 {
                            summary.methods_f1_optimized += 1;
                        }
                        summary.total_native_bytes += compiled.machine_code_bytes;
                        methods.push(CompiledModMethod {
                            mod_id: mod_id.clone(),
                            class_name: method.class_name.clone(),
                            method_name: method.method_name.clone(),
                            source_kind: method.source_kind,
                            f1_ops_rewritten: method.opt.f1_ops_rewritten,
                            native_bytes: compiled.machine_code_bytes,
                            param_count,
                            compiled,
                        });
                    }
                    Err(error) => {
                        skipped_methods += 1;
                        eprintln!(
                            "mod-runtime: skipped {}.{} ({error})",
                            method.class_name, method.method_name
                        );
                    }
                }
            }
        }
        Ok(Self {
            methods,
            summary,
            skipped_methods,
        })
    }

    /// Aggregate load outcome.
    pub const fn summary(&self) -> &ModLoadSummary {
        &self.summary
    }

    /// All live natively compiled methods, in load order.
    pub fn methods(&self) -> &[CompiledModMethod] {
        &self.methods
    }

    /// Lifted methods skipped because native compilation refused them.
    pub const fn skipped_methods(&self) -> usize {
        self.skipped_methods
    }

    /// Executes one already-selected compiled method against `ctx`.
    pub fn call_method_1_compiled(
        &self,
        method: &CompiledModMethod,
        ctx: &mut RuntimeContext,
        arg0: i32,
    ) -> Result<i32, ModRuntimeError> {
        call_compiled(&method.compiled, ctx, arg0)
    }

    /// Executes the first compiled method named `method_name` (in load
    /// order) directly against `ctx` with `arg0` as its first argument.
    pub fn call_method_1(
        &self,
        method_name: &str,
        ctx: &mut RuntimeContext,
        arg0: i32,
    ) -> Result<i32, ModRuntimeError> {
        let method = self
            .methods
            .iter()
            .find(|method| method.method_name == method_name)
            .ok_or_else(|| ModRuntimeError::NotFound(method_name.to_string()))?;
        self.call_method_1_compiled(method, ctx, arg0)
    }

    /// Executes the method named `method_name` from mod `mod_id`.
    pub fn call_method_1_in_mod(
        &self,
        mod_id: &str,
        method_name: &str,
        ctx: &mut RuntimeContext,
        arg0: i32,
    ) -> Result<i32, ModRuntimeError> {
        let method = self
            .methods
            .iter()
            .find(|method| method.mod_id == mod_id && method.method_name == method_name)
            .ok_or_else(|| {
                ModRuntimeError::NotFound(format!("{mod_id}::{method_name}"))
            })?;
        self.call_method_1_compiled(method, ctx, arg0)
    }

    /// Benches the stock linear-list build against the F1 indexed build
    /// of one `.java` method: lifts `java_src` once, compiles the F1 IR
    /// twice (indexed host hooks, then the same hook ids bound to the
    /// stock linear implementations), runs both at `arg0 = n` with
    /// fresh contexts, and reports the best-of-9 timings after a
    /// warm-up run of each.
    pub fn run_bench_unoptimized_vs_f1(
        java_src: &str,
        method_name: &str,
        n: i32,
    ) -> Result<ModBenchResult, ModRuntimeError> {
        let corpus = ServerMapCorpus::default();
        let loaded = load_mod_from_bytes("bench_mod.java", java_src.as_bytes(), &corpus)
            .map_err(|error| ModRuntimeError::Bundle(error.to_string()))?;
        let method = loaded
            .methods
            .iter()
            .find(|method| method.method_name == method_name)
            .ok_or_else(|| ModRuntimeError::NotFound(method_name.to_string()))?;

        let (f1_compiled, _) = compile_with_hooks(&method.ir, default_host_hooks())?;
        let (linear_compiled, _) = compile_with_hooks(&method.ir, linear_bench_hooks())?;
        // Restore the default table on this thread for later compiles.
        CraneliftCompiler::with_host_hooks(default_host_hooks());

        // Warm-up runs (page-in, allocator, hash seeds) stay untimed.
        let _warmup_linear = timed_call(&linear_compiled, n)?;
        let _warmup_f1 = timed_call(&f1_compiled, n)?;

        let mut best_linear: Option<(i32, u64, u64, u64)> = None;
        let mut best_f1: Option<(i32, u64, u64, u64)> = None;
        for _ in 0..9 {
            let linear = timed_call(&linear_compiled, n)?;
            if best_linear.is_none_or(|(_, best_us, _, _)| linear.1 < best_us) {
                best_linear = Some(linear);
            }
            let f1 = timed_call(&f1_compiled, n)?;
            if best_f1.is_none_or(|(_, best_us, _, _)| f1.1 < best_us) {
                best_f1 = Some(f1);
            }
        }
        let (linear_result, linear_us, linear_contains_calls, _) =
            best_linear.expect("nine timed linear runs recorded");
        let (f1_result, f1_us, _, indexed_contains_calls) =
            best_f1.expect("nine timed F1 runs recorded");

        if linear_result != f1_result {
            return Err(ModRuntimeError::Mismatch(format!(
                "linear_result={linear_result} != f1_result={f1_result} for n={n}"
            )));
        }
        if linear_contains_calls == 0 || indexed_contains_calls == 0 {
            return Err(ModRuntimeError::Mismatch(format!(
                "bench must exercise both contains paths: linear_contains_calls={linear_contains_calls} indexed_contains_calls={indexed_contains_calls}"
            )));
        }
        Ok(ModBenchResult {
            n,
            result: f1_result,
            linear_result,
            f1_result,
            linear_us,
            f1_us,
            speedup_x: linear_us as f64 / f1_us.max(1) as f64,
            linear_bytes: linear_compiled.machine_code_bytes,
            f1_bytes: f1_compiled.machine_code_bytes,
            linear_contains_calls,
            indexed_contains_calls,
        })
    }
}
