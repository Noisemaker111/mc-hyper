//! Persistent ahead-of-time object-file compilation: [`IrFunc`]s are
//! lowered to Cranelift IR and emitted as one real native object file
//! (ELF on Linux, COFF on Windows) via `cranelift-object`, zero JVM.
//! A content-addressed disk cache keyed by `(artifact_sha256,
//! map_sha256)` makes reboots instant cache hits; flipping either hash
//! (a new mod jar or an updated Server Map) invalidates automatically.
//!
//! Host calls (`List*` / `CallHost`) are declared as `Linkage::Import`
//! external C-ABI symbols named `mchyper_hook_<id>` in the object file,
//! to be resolved by the runtime at link time. Empty/invalid functions
//! are skipped cleanly; emitted symbols are uniquely named
//! `mchyper_mod_<idx>_<sanitized>` so two methods never collide.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{AbiParam, Block, FuncRef, InstBuilder, UserFuncName, Value, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{Linkage, Module, default_libcall_names};
use cranelift_object::{ObjectBuilder, ObjectModule};
use mchyper_ir::{IrFunc, IrOp, IrType, IrValue};

use crate::cranelift_jit::{
    HOOK_LIST_CONTAINS, HOOK_LIST_INDEX_OF, HOOK_LIST_LEN, HOOK_LIST_NEW, HOOK_LIST_PUSH,
};

/// Why native object compilation (or the disk cache) refused.
#[derive(Debug)]
pub enum AotObjectError {
    /// The function has no blocks.
    EmptyFunction(String),
    /// An operand names an SSA value that was never defined.
    UndefinedValue(IrValue),
    /// A declared result type does not match its operands / operation.
    TypeMismatch(String),
    /// A defining instruction carries no result value.
    MissingResult,
    /// The function never returns.
    MissingRet(String),
    /// The operation (or return type) is not supported natively.
    UnsupportedOp(String),
    /// The host ISA or Cranelift itself reported an error.
    Cranelift(String),
    /// No function in the batch could be emitted.
    NoFunctionsEmitted(String),
    /// Cached bytes do not start with a valid object magic.
    InvalidObject(String),
    /// A filesystem operation failed.
    Io(std::io::Error),
}

impl fmt::Display for AotObjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyFunction(name) => write!(f, "function `{name}` has no blocks"),
            Self::UndefinedValue(v) => write!(f, "undefined SSA value {}", v.get()),
            Self::TypeMismatch(msg) => write!(f, "type mismatch: {msg}"),
            Self::MissingResult => write!(f, "defining instruction has no result value"),
            Self::MissingRet(name) => write!(f, "function `{name}` has no Ret"),
            Self::UnsupportedOp(msg) => write!(f, "unsupported operation: {msg}"),
            Self::Cranelift(msg) => write!(f, "cranelift: {msg}"),
            Self::NoFunctionsEmitted(msg) => write!(f, "no functions emitted: {msg}"),
            Self::InvalidObject(msg) => write!(f, "invalid object file: {msg}"),
            Self::Io(e) => write!(f, "io: {e}"),
        }
    }
}

impl std::error::Error for AotObjectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for AotObjectError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

fn module_err<E: fmt::Display>(e: E) -> AotObjectError {
    AotObjectError::Cranelift(e.to_string())
}

fn cranelift_type(ty: IrType) -> Result<types::Type, AotObjectError> {
    match ty {
        IrType::I32 => Ok(types::I32),
        IrType::I64 => Ok(types::I64),
        IrType::F64 => Ok(types::F64),
        // Booleans cross the ABI as i8 (0/1); Cranelift's b1 is not an ABI type.
        IrType::Bool => Ok(types::I8),
        // Reference handles cross the host ABI as opaque i32 ids.
        IrType::Ref => Ok(types::I32),
        other => Err(AotObjectError::UnsupportedOp(format!(
            "native type {other:?}"
        ))),
    }
}

fn int_rank(ty: IrType) -> Option<u8> {
    match ty {
        IrType::Bool => Some(0),
        IrType::I32 | IrType::Ref => Some(1),
        IrType::I64 => Some(2),
        IrType::F64 | IrType::Void => None,
    }
}

fn wider_int_type(a: IrType, b: IrType) -> Option<IrType> {
    let (ra, rb) = (int_rank(a)?, int_rank(b)?);
    Some(match ra.max(rb) {
        2 => IrType::I64,
        _ => IrType::I32,
    })
}

fn ret_type(ty: IrType) -> Result<Option<types::Type>, AotObjectError> {
    match ty {
        IrType::Void => Ok(None),
        IrType::Bool | IrType::I32 | IrType::I64 | IrType::F64 | IrType::Ref => {
            Ok(Some(cranelift_type(ty)?))
        }
    }
}

/// Summary of one [`AotDiskCache::compile_or_load`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AotModuleSummary {
    /// Cache key `<artifact16>-<map16>` (hex prefixes of both hashes).
    pub artifact_key: String,
    /// Functions actually emitted into the object file.
    pub functions_emitted: usize,
    /// Emitted `.o` size in bytes.
    pub object_bytes: usize,
    /// True when the bytes were loaded straight from disk, uncompiled.
    pub cache_hit: bool,
    /// Wall-clock milliseconds spent (load or compile+store).
    pub elapsed_ms: u64,
}

struct Analysis {
    value_types: HashMap<IrValue, IrType>,
    max_param: Option<usize>,
    uses_host: bool,
    needed_hooks: Vec<u32>,
}

fn hook_for_op(op: &IrOp) -> Option<u32> {
    match op {
        IrOp::ListNew => Some(HOOK_LIST_NEW),
        IrOp::ListPush { .. } => Some(HOOK_LIST_PUSH),
        IrOp::ListContains { .. } => Some(HOOK_LIST_CONTAINS),
        IrOp::ListIndexOf { .. } => Some(HOOK_LIST_INDEX_OF),
        IrOp::ListLen(_) => Some(HOOK_LIST_LEN),
        IrOp::CallHost { hook_id, .. } => Some(*hook_id),
        _ => None,
    }
}

fn operands_of(op: &IrOp) -> [Option<IrValue>; 2] {
    match op {
        IrOp::Add(a, b)
        | IrOp::Sub(a, b)
        | IrOp::Mul(a, b)
        | IrOp::Div(a, b)
        | IrOp::Rem(a, b)
        | IrOp::Eq(a, b)
        | IrOp::Ne(a, b)
        | IrOp::Lt(a, b)
        | IrOp::Le(a, b)
        | IrOp::Gt(a, b)
        | IrOp::Ge(a, b) => [Some(*a), Some(*b)],
        IrOp::Ret(v) | IrOp::ListLen(v) => [Some(*v), None],
        IrOp::ListPush { list, elem }
        | IrOp::ListContains { list, elem }
        | IrOp::ListIndexOf { list, elem } => [Some(*list), Some(*elem)],
        IrOp::BranchIf { cond, .. } => [Some(*cond), None],
        IrOp::CallHost { arg0, arg1, .. } => [*arg0, *arg1],
        _ => [None, None],
    }
}

fn analyze(func: &IrFunc) -> Result<Analysis, AotObjectError> {
    if func.blocks.is_empty() {
        return Err(AotObjectError::EmptyFunction(func.name.clone()));
    }
    let mut block_ids = HashSet::new();
    for block in &func.blocks {
        if !block_ids.insert(block.id) {
            return Err(AotObjectError::TypeMismatch(format!(
                "duplicate block id {} in `{}`",
                block.id, func.name
            )));
        }
    }
    ret_type(func.ret).map_err(|_| {
        AotObjectError::UnsupportedOp(format!(
            "return type {:?} for function `{}`",
            func.ret, func.name
        ))
    })?;

    let mut analysis = Analysis {
        value_types: HashMap::new(),
        max_param: None,
        uses_host: false,
        needed_hooks: Vec::new(),
    };
    let mut saw_ret = false;
    for block in &func.blocks {
        if block.insts.is_empty() {
            return Err(AotObjectError::MissingRet(func.name.clone()));
        }
        for (idx, inst) in block.insts.iter().enumerate() {
            let is_terminator = matches!(
                inst.op,
                IrOp::Jump(_) | IrOp::BranchIf { .. } | IrOp::Ret(_) | IrOp::RetVoid
            );
            if is_terminator && idx + 1 != block.insts.len() {
                return Err(AotObjectError::UnsupportedOp(format!(
                    "instructions after terminator in block {} of `{}`",
                    block.id, func.name
                )));
            }
            if is_terminator && idx + 1 == block.insts.len() {
                match inst.op {
                    IrOp::Ret(_) | IrOp::RetVoid => saw_ret = true,
                    IrOp::Jump(target) => {
                        if !block_ids.contains(&target) {
                            return Err(AotObjectError::UnsupportedOp(format!(
                                "jump to unknown block {target} in `{}`",
                                func.name
                            )));
                        }
                    }
                    IrOp::BranchIf {
                        then_block,
                        else_block,
                        ..
                    } => {
                        for target in [then_block, else_block] {
                            if !block_ids.contains(&target) {
                                return Err(AotObjectError::UnsupportedOp(format!(
                                    "branch to unknown block {target} in `{}`",
                                    func.name
                                )));
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let IrOp::Param(p) = inst.op {
                let p = usize::try_from(p).unwrap_or(usize::MAX);
                analysis.max_param = Some(analysis.max_param.map_or(p, |m: usize| m.max(p)));
            }
            if let Some(hook) = hook_for_op(&inst.op) {
                analysis.uses_host = true;
                if !analysis.needed_hooks.contains(&hook) {
                    analysis.needed_hooks.push(hook);
                }
            }
            if let Some(result) = inst.result {
                if matches!(inst.ty, IrType::Void) {
                    return Err(AotObjectError::UnsupportedOp(format!(
                        "value type {:?} in `{}`",
                        inst.ty, func.name
                    )));
                }
                if let Some(prev) = analysis.value_types.insert(result, inst.ty)
                    && prev != inst.ty
                {
                    return Err(AotObjectError::TypeMismatch(format!(
                        "SSA value {} redefined with type {prev:?} then {:?}",
                        result.get(),
                        inst.ty
                    )));
                }
            }
        }
        let last = block.insts.last().expect("non-empty block checked");
        if !matches!(
            last.op,
            IrOp::Jump(_) | IrOp::BranchIf { .. } | IrOp::Ret(_) | IrOp::RetVoid
        ) {
            return Err(AotObjectError::MissingRet(func.name.clone()));
        }
    }
    if !saw_ret {
        return Err(AotObjectError::MissingRet(func.name.clone()));
    }
    for block in &func.blocks {
        for inst in &block.insts {
            for operand in operands_of(&inst.op).into_iter().flatten() {
                if !analysis.value_types.contains_key(&operand) {
                    return Err(AotObjectError::UndefinedValue(operand));
                }
            }
        }
    }
    Ok(analysis)
}

/// Mirrors every type/result check the lowering pass itself makes, so a
/// function that passes here lowers without error into the shared
/// object module (no half-defined function can poison the batch).
/// Functions failing here are skipped cleanly by the batch compiler.
fn precheck_lowering(func: &IrFunc, analysis: &Analysis) -> Result<(), AotObjectError> {
    let ty_of = |v: IrValue| -> Result<IrType, AotObjectError> {
        analysis
            .value_types
            .get(&v)
            .copied()
            .ok_or(AotObjectError::UndefinedValue(v))
    };
    let need_result = |inst: &mchyper_ir::IrInst| -> Result<(), AotObjectError> {
        if inst.result.is_none() {
            return Err(AotObjectError::MissingResult);
        }
        Ok(())
    };
    for block in &func.blocks {
        for inst in &block.insts {
            match inst.op {
                IrOp::ConstBool(_) => {
                    need_result(inst)?;
                    if inst.ty != IrType::Bool {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "ConstBool declared {:?}",
                            inst.ty
                        )));
                    }
                }
                IrOp::ConstI32(_) => {
                    need_result(inst)?;
                    if !matches!(inst.ty, IrType::I32 | IrType::Ref) {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "ConstI32 declared {:?}",
                            inst.ty
                        )));
                    }
                }
                IrOp::ConstI64(_) => {
                    need_result(inst)?;
                    if inst.ty != IrType::I64 {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "ConstI64 declared {:?}",
                            inst.ty
                        )));
                    }
                }
                IrOp::Param(_) => {
                    need_result(inst)?;
                    if !matches!(
                        inst.ty,
                        IrType::I32 | IrType::Ref | IrType::Bool | IrType::I64
                    ) {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "Param declared {:?}",
                            inst.ty
                        )));
                    }
                }
                IrOp::Add(a, b)
                | IrOp::Sub(a, b)
                | IrOp::Mul(a, b)
                | IrOp::Div(a, b)
                | IrOp::Rem(a, b) => {
                    need_result(inst)?;
                    let (ta, tb) = (ty_of(a)?, ty_of(b)?);
                    if ta == IrType::F64 || tb == IrType::F64 {
                        if ta != IrType::F64 || tb != IrType::F64 || inst.ty != IrType::F64 {
                            return Err(AotObjectError::TypeMismatch(format!(
                                "float arithmetic operands {ta:?}/{tb:?} result {:?}",
                                inst.ty
                            )));
                        }
                        if matches!(inst.op, IrOp::Rem(..)) {
                            return Err(AotObjectError::UnsupportedOp(
                                "Rem on F64 operands".into(),
                            ));
                        }
                    } else if wider_int_type(ta, tb).is_none() || int_rank(inst.ty).is_none() {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "arithmetic operands {ta:?}/{tb:?} result {:?}",
                            inst.ty
                        )));
                    }
                }
                IrOp::Eq(a, b)
                | IrOp::Ne(a, b)
                | IrOp::Lt(a, b)
                | IrOp::Le(a, b)
                | IrOp::Gt(a, b)
                | IrOp::Ge(a, b) => {
                    need_result(inst)?;
                    if inst.ty != IrType::Bool {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "comparison result {:?}",
                            inst.ty
                        )));
                    }
                    let (ta, tb) = (ty_of(a)?, ty_of(b)?);
                    let ok = (ta == IrType::F64 && tb == IrType::F64)
                        || wider_int_type(ta, tb).is_some();
                    if !ok {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "comparison operands {ta:?}/{tb:?}"
                        )));
                    }
                }
                IrOp::Jump(_) => {}
                IrOp::BranchIf { cond, .. } => {
                    if ty_of(cond)? != IrType::Bool {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "BranchIf condition {:?}",
                            ty_of(cond)?
                        )));
                    }
                }
                IrOp::Ret(v) => {
                    let ty = ty_of(v)?;
                    let ok =
                        ty == func.ret || (int_rank(ty).is_some() && int_rank(func.ret).is_some());
                    if !ok {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "Ret operand {ty:?} != declared return {:?}",
                            func.ret
                        )));
                    }
                }
                IrOp::RetVoid => {
                    if func.ret != IrType::Void {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "RetVoid in function returning {:?}",
                            func.ret
                        )));
                    }
                }
                IrOp::ListNew => {
                    need_result(inst)?;
                    if inst.ty != IrType::Ref {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "ListNew declared {:?}",
                            inst.ty
                        )));
                    }
                }
                IrOp::ListPush { list, elem } => {
                    let _operands = (ty_of(list)?, ty_of(elem)?);
                }
                IrOp::ListContains { list, elem } => {
                    need_result(inst)?;
                    if inst.ty != IrType::Bool {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "ListContains declared {:?}",
                            inst.ty
                        )));
                    }
                    let _operands = (ty_of(list)?, ty_of(elem)?);
                }
                IrOp::ListIndexOf { list, elem } => {
                    need_result(inst)?;
                    if inst.ty != IrType::I32 {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "ListIndexOf declared {:?}",
                            inst.ty
                        )));
                    }
                    let _operands = (ty_of(list)?, ty_of(elem)?);
                }
                IrOp::ListLen(list) => {
                    need_result(inst)?;
                    if inst.ty != IrType::I32 {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "ListLen declared {:?}",
                            inst.ty
                        )));
                    }
                    let _operand = ty_of(list)?;
                }
                IrOp::CallHost { arg0, arg1, .. } => {
                    if let Some(v) = arg0 {
                        let _operand = ty_of(v)?;
                    }
                    if let Some(v) = arg1 {
                        let _operand = ty_of(v)?;
                    }
                    if inst.ty != IrType::Void {
                        need_result(inst)?;
                    }
                }
            }
        }
    }
    Ok(())
}

struct Prepared<'a> {
    idx: usize,
    raw_name: &'a str,
    func: &'a IrFunc,
    param_hint: usize,
    analysis: Analysis,
}

impl Prepared<'_> {
    fn param_count(&self) -> usize {
        let inferred = self.analysis.max_param.map_or(0, |m| m + 1);
        self.param_hint.max(inferred)
    }

    fn has_ctx(&self) -> bool {
        self.analysis.uses_host || self.analysis.max_param.is_some() || self.param_hint > 0
    }
}

fn prepare<'a>(funcs: &'a [(&str, &IrFunc, usize)]) -> (Vec<Prepared<'a>>, Option<AotObjectError>) {
    let mut prepared = Vec::new();
    let mut first_err: Option<AotObjectError> = None;
    for (idx, (name, func, hint)) in funcs.iter().enumerate() {
        match analyze(func) {
            Ok(analysis) => match precheck_lowering(func, &analysis) {
                Ok(()) => prepared.push(Prepared {
                    idx,
                    raw_name: name,
                    func,
                    param_hint: *hint,
                    analysis,
                }),
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            },
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    (prepared, first_err)
}

fn sanitize_symbol(idx: usize, raw: &str) -> String {
    let mut sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if sanitized.is_empty() {
        sanitized.push_str("func");
    }
    format!("mchyper_mod_{idx}_{sanitized}")
}

fn hex16(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(16);
    for b in &bytes[..8] {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Whether `bytes` starts with a valid host object magic: ELF
/// (`0x7F 'E' 'L' 'F'`) or COFF (`0x64 0x86` x86-64 / `0x64 0xAA` ARM64).
pub fn is_valid_object_magic(bytes: &[u8]) -> bool {
    if bytes.len() >= 4 && bytes[..4] == [0x7f, b'E', b'L', b'F'] {
        return true;
    }
    bytes.len() >= 2 && bytes[0] == 0x64 && matches!(bytes[1], 0x86 | 0xAA)
}

/// Persistent native object-file compiler. Zero-sized value type like
/// [`crate::cranelift_jit::CraneliftCompiler`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AotObjectCompiler;

impl AotObjectCompiler {
    /// Creates a compiler.
    pub const fn new() -> Self {
        Self
    }

    /// Lowers every function in `funcs` — `(name, func, param_count)`
    /// triples, where `param_count` is a lower bound on the `i32`
    /// parameter count (the inferred `Param` maximum wins when larger)
    /// — into ONE real native ELF/COFF `.o` object file. Empty or
    /// invalid functions are skipped cleanly. Errors only when no
    /// function at all could be emitted.
    pub fn compile_batch_to_object(
        &self,
        module_name: &str,
        funcs: &[(&str, &IrFunc, usize)],
    ) -> Result<Vec<u8>, AotObjectError> {
        Ok(self.compile_batch_counted(module_name, funcs)?.0)
    }

    /// Like [`Self::compile_batch_to_object`], plus the emitted count.
    pub fn compile_batch_counted(
        &self,
        module_name: &str,
        funcs: &[(&str, &IrFunc, usize)],
    ) -> Result<(Vec<u8>, usize), AotObjectError> {
        let (prepared, first_err) = prepare(funcs);
        if prepared.is_empty() {
            return Err(first_err.unwrap_or_else(|| {
                AotObjectError::NoFunctionsEmitted(format!("module `{module_name}` batch is empty"))
            }));
        }
        let mut excluded: HashSet<usize> = HashSet::new();
        loop {
            match compile_prepared(module_name, &prepared, &excluded) {
                Ok(pair) => return Ok(pair),
                Err((idx, err)) => {
                    if idx == usize::MAX || !excluded.insert(idx) {
                        return Err(err);
                    }
                    if excluded.len() >= prepared.len() {
                        return Err(err);
                    }
                }
            }
        }
    }

    /// Compiles into (or loads from) the content-addressed disk cache;
    /// see [`AotDiskCache::compile_or_load`].
    pub fn compile_or_load(
        &self,
        cache_dir: &Path,
        artifact_sha256: &[u8; 32],
        map_sha256: &[u8; 32],
        module_name: &str,
        funcs: &[(&str, &IrFunc, usize)],
    ) -> Result<(Vec<u8>, AotModuleSummary), AotObjectError> {
        AotDiskCache::compile_or_load(cache_dir, artifact_sha256, map_sha256, module_name, funcs)
    }
}

/// Compiles `funcs` in one module, skipping `excluded` batch indices.
/// On a per-function failure returns that function's batch index so the
/// caller can exclude it and retry with a fresh module.
fn compile_prepared(
    module_name: &str,
    prepared: &[Prepared<'_>],
    excluded: &HashSet<usize>,
) -> Result<(Vec<u8>, usize), (usize, AotObjectError)> {
    let included: Vec<&Prepared<'_>> = prepared
        .iter()
        .filter(|p| !excluded.contains(&p.idx))
        .collect();
    if included.is_empty() {
        return Err((
            usize::MAX,
            AotObjectError::NoFunctionsEmitted(module_name.to_string()),
        ));
    }

    let mut flag_builder = settings::builder();
    flag_builder
        .set("use_colocated_libcalls", "false")
        .map_err(|e| (usize::MAX, module_err(e)))?;
    let is_pic = if cfg!(target_arch = "x86_64") {
        "true"
    } else {
        "false"
    };
    flag_builder
        .set("is_pic", is_pic)
        .map_err(|e| (usize::MAX, module_err(e)))?;
    let isa_builder = cranelift_native::builder().map_err(|e| (usize::MAX, module_err(e)))?;
    let isa = isa_builder
        .finish(settings::Flags::new(flag_builder))
        .map_err(|e| (usize::MAX, module_err(e)))?;
    let pointer_ty = isa.pointer_type();

    let builder = ObjectBuilder::new(isa, module_name.to_string(), default_libcall_names())
        .map_err(|e| (usize::MAX, module_err(e)))?;
    let mut module = ObjectModule::new(builder);

    // Declare every needed host hook once, as an imported C-ABI symbol.
    let mut needed_hooks: Vec<u32> = Vec::new();
    for p in &included {
        for hook in &p.analysis.needed_hooks {
            if !needed_hooks.contains(hook) {
                needed_hooks.push(*hook);
            }
        }
    }
    let mut hook_func_ids: HashMap<u32, cranelift_module::FuncId> = HashMap::new();
    for hook in &needed_hooks {
        let mut hook_sig = module.make_signature();
        hook_sig.params.push(AbiParam::new(pointer_ty));
        hook_sig.params.push(AbiParam::new(types::I32));
        hook_sig.params.push(AbiParam::new(types::I32));
        hook_sig.returns.push(AbiParam::new(types::I32));
        let hook_id = module
            .declare_function(&format!("mchyper_hook_{hook}"), Linkage::Import, &hook_sig)
            .map_err(|e| (usize::MAX, module_err(e)))?;
        hook_func_ids.insert(*hook, hook_id);
    }

    for p in &included {
        compile_one(&mut module, p, &hook_func_ids, pointer_ty).map_err(|e| (p.idx, e))?;
    }

    let bytes = module
        .finish()
        .emit()
        .map_err(|e| (usize::MAX, module_err(e)))?;
    if !is_valid_object_magic(&bytes) {
        return Err((
            usize::MAX,
            AotObjectError::InvalidObject(format!(
                "emitted object for module `{module_name}` lacks host magic"
            )),
        ));
    }
    Ok((bytes, included.len()))
}

fn compile_one(
    module: &mut ObjectModule,
    p: &Prepared<'_>,
    hook_func_ids: &HashMap<u32, cranelift_module::FuncId>,
    pointer_ty: types::Type,
) -> Result<(), AotObjectError> {
    let func = p.func;
    let param_count = p.param_count();
    let has_ctx = p.has_ctx();

    let symbol = sanitize_symbol(
        p.idx,
        if p.raw_name.is_empty() {
            &func.name
        } else {
            p.raw_name
        },
    );
    let mut sig = module.make_signature();
    if has_ctx {
        sig.params.push(AbiParam::new(pointer_ty));
        for _ in 0..param_count {
            sig.params.push(AbiParam::new(types::I32));
        }
    }
    if let Some(ret_ty) = ret_type(func.ret)? {
        sig.returns.push(AbiParam::new(ret_ty));
    }
    let func_id = module
        .declare_function(&symbol, Linkage::Export, &sig)
        .map_err(module_err)?;

    let mut ctx = module.make_context();
    ctx.func.signature = sig;
    ctx.func.name = UserFuncName::user(0, func_id.as_u32());
    let mut hook_refs: HashMap<u32, FuncRef> = HashMap::new();
    for hook in &p.analysis.needed_hooks {
        let module_id = hook_func_ids
            .get(hook)
            .copied()
            .ok_or_else(|| AotObjectError::UnsupportedOp(format!("host hook {hook} undeclared")))?;
        let fref = module.declare_func_in_func(module_id, &mut ctx.func);
        hook_refs.insert(*hook, fref);
    }

    let mut func_ctx = FunctionBuilderContext::new();
    {
        let mut bcx = FunctionBuilder::new(&mut ctx.func, &mut func_ctx);
        let mut blocks: HashMap<u32, Block> = HashMap::new();
        let mut ordered_blocks: Vec<Block> = Vec::with_capacity(func.blocks.len());
        for block in &func.blocks {
            let cb = bcx.create_block();
            blocks.insert(block.id, cb);
            ordered_blocks.push(cb);
        }
        let mut vars: HashMap<IrValue, Variable> = HashMap::new();
        for (value, ty) in &p.analysis.value_types {
            let var = bcx.declare_var(cranelift_type(*ty)?);
            vars.insert(*value, var);
        }
        let entry_block = ordered_blocks[0];
        let mut ctx_val: Option<Value> = None;
        let mut param_vals: Vec<Value> = Vec::new();
        if has_ctx {
            ctx_val = Some(bcx.append_block_param(entry_block, pointer_ty));
            for _ in 0..param_count {
                param_vals.push(bcx.append_block_param(entry_block, types::I32));
            }
        }

        {
            let mut lowerer = Lowerer {
                bcx: &mut bcx,
                types: &p.analysis.value_types,
                vars: &vars,
                blocks: &blocks,
                hook_refs: &hook_refs,
                ctx_val,
                param_vals: &param_vals,
                func_ret: func.ret,
            };
            for (block, cblock) in func.blocks.iter().zip(&ordered_blocks) {
                lowerer.bcx.switch_to_block(*cblock);
                for inst in &block.insts {
                    lowerer.lower(inst)?;
                }
            }
        }
        bcx.seal_all_blocks();
        bcx.finalize(module.target_config());
    }
    module
        .define_function(func_id, &mut ctx)
        .map_err(module_err)?;
    module.clear_context(&mut ctx);
    Ok(())
}

struct Lowerer<'a, 'b> {
    bcx: &'b mut FunctionBuilder<'a>,
    types: &'b HashMap<IrValue, IrType>,
    vars: &'b HashMap<IrValue, Variable>,
    blocks: &'b HashMap<u32, Block>,
    hook_refs: &'b HashMap<u32, FuncRef>,
    ctx_val: Option<Value>,
    param_vals: &'b [Value],
    func_ret: IrType,
}

impl Lowerer<'_, '_> {
    fn operand(&mut self, v: IrValue) -> Result<(IrType, Value), AotObjectError> {
        let ty = self
            .types
            .get(&v)
            .copied()
            .ok_or(AotObjectError::UndefinedValue(v))?;
        let var = self
            .vars
            .get(&v)
            .copied()
            .ok_or(AotObjectError::UndefinedValue(v))?;
        Ok((ty, self.bcx.use_var(var)))
    }

    fn operand_i32(&mut self, v: IrValue) -> Result<Value, AotObjectError> {
        let (ty, value) = self.operand(v)?;
        Ok(match ty {
            IrType::I32 | IrType::Ref => value,
            IrType::Bool => self.bcx.ins().uextend(types::I32, value),
            IrType::I64 => self.bcx.ins().ireduce(types::I32, value),
            IrType::F64 => self.bcx.ins().fcvt_to_sint(types::I32, value),
            other => {
                return Err(AotObjectError::TypeMismatch(format!(
                    "expected integer operand for host arg, found {other:?}"
                )));
            }
        })
    }

    fn define(&mut self, result: Option<IrValue>, value: Value) -> Result<(), AotObjectError> {
        let result = result.ok_or(AotObjectError::MissingResult)?;
        let var = self
            .vars
            .get(&result)
            .copied()
            .ok_or(AotObjectError::UndefinedValue(result))?;
        self.bcx.def_var(var, value);
        Ok(())
    }

    fn require_ty(
        &self,
        declared: IrType,
        expected: IrType,
        what: &str,
    ) -> Result<(), AotObjectError> {
        if declared != expected {
            return Err(AotObjectError::TypeMismatch(format!(
                "{what} declared {declared:?}, expected {expected:?}"
            )));
        }
        Ok(())
    }

    fn convert_host_result(&mut self, ty: IrType, raw: Value) -> Value {
        match ty {
            IrType::Bool => self.bool_from_i32(raw),
            IrType::I64 => self.bcx.ins().sextend(types::I64, raw),
            IrType::F64 => self.bcx.ins().f64const(0.0),
            _ => raw,
        }
    }

    fn widen_int(&mut self, ty: IrType, value: Value, target: IrType) -> Value {
        if ty == target || cranelift_type(ty).ok() == cranelift_type(target).ok() {
            return value;
        }
        match (ty, target) {
            (_, IrType::I64) if ty == IrType::Bool => self.bcx.ins().uextend(types::I64, value),
            (_, IrType::I64) => self.bcx.ins().sextend(types::I64, value),
            (_, IrType::I32) => self.bcx.ins().uextend(types::I32, value),
            _ => value,
        }
    }

    fn convert_int_result(&mut self, ty: IrType, value: Value, target: IrType) -> Value {
        let (Ok(from_c), Ok(to_c)) = (cranelift_type(ty), cranelift_type(target)) else {
            return value;
        };
        if from_c == to_c {
            return value;
        }
        if to_c == types::I64 {
            return self.widen_int(ty, value, target);
        }
        if to_c == types::I32 {
            return self.widen_int(ty, value, target);
        }
        self.bcx.ins().ireduce(to_c, value)
    }

    fn bool_from_i32(&mut self, value: Value) -> Value {
        let zero = self.bcx.ins().iconst(types::I32, 0);
        let cond = self.bcx.ins().icmp(IntCC::NotEqual, value, zero);
        let one = self.bcx.ins().iconst(types::I8, 1);
        let zero8 = self.bcx.ins().iconst(types::I8, 0);
        self.bcx.ins().select(cond, one, zero8)
    }

    fn cmp_to_bool(&mut self, cc: IntCC, a: Value, b: Value) -> Value {
        let cond = self.bcx.ins().icmp(cc, a, b);
        let one = self.bcx.ins().iconst(types::I8, 1);
        let zero = self.bcx.ins().iconst(types::I8, 0);
        self.bcx.ins().select(cond, one, zero)
    }

    fn host_call(
        &mut self,
        hook_id: u32,
        arg0: Value,
        arg1: Value,
    ) -> Result<Value, AotObjectError> {
        let fref = self.hook_refs.get(&hook_id).copied().ok_or_else(|| {
            AotObjectError::UnsupportedOp(format!("host hook {hook_id} not declared"))
        })?;
        let ctx = self.ctx_val.ok_or_else(|| {
            AotObjectError::UnsupportedOp("host call in a function without a ctx signature".into())
        })?;
        let call = self.bcx.ins().call(fref, &[ctx, arg0, arg1]);
        Ok(self.bcx.func.dfg.first_result(call))
    }

    fn block_of(&self, id: u32) -> Result<Block, AotObjectError> {
        self.blocks
            .get(&id)
            .copied()
            .ok_or_else(|| AotObjectError::UnsupportedOp(format!("unknown block {id}")))
    }

    fn div_rem(&mut self, is_div: bool, ty: IrType, a: Value, b: Value) -> Value {
        let (zero, one, minus_one, min) = match ty {
            IrType::I32 => (
                self.bcx.ins().iconst(types::I32, 0),
                self.bcx.ins().iconst(types::I32, 1),
                self.bcx.ins().iconst(types::I32, -1),
                self.bcx.ins().iconst(types::I32, i64::from(i32::MIN)),
            ),
            _ => (
                self.bcx.ins().iconst(types::I64, 0),
                self.bcx.ins().iconst(types::I64, 1),
                self.bcx.ins().iconst(types::I64, -1),
                self.bcx.ins().iconst(types::I64, i64::MIN),
            ),
        };
        let b_is_zero = self.bcx.ins().icmp(IntCC::Equal, b, zero);
        let safe_b = self.bcx.ins().select(b_is_zero, one, b);
        let raw = if is_div {
            self.bcx.ins().sdiv(a, safe_b)
        } else {
            self.bcx.ins().srem(a, safe_b)
        };
        let a_is_min = self.bcx.ins().icmp(IntCC::Equal, a, min);
        let b_is_minus_one = self.bcx.ins().icmp(IntCC::Equal, b, minus_one);
        let overflow_value = if is_div { min } else { zero };
        let on_overflow = self.bcx.ins().select(b_is_minus_one, overflow_value, raw);
        let guarded = self.bcx.ins().select(a_is_min, on_overflow, raw);
        self.bcx.ins().select(b_is_zero, zero, guarded)
    }

    fn lower(&mut self, inst: &mchyper_ir::IrInst) -> Result<(), AotObjectError> {
        match inst.op {
            IrOp::ConstBool(b) => {
                self.require_ty(inst.ty, IrType::Bool, "ConstBool")?;
                let v = self.bcx.ins().iconst(types::I8, i64::from(b));
                self.define(inst.result, v)?;
            }
            IrOp::ConstI32(x) => {
                if !matches!(inst.ty, IrType::I32 | IrType::Ref) {
                    return Err(AotObjectError::TypeMismatch(format!(
                        "ConstI32 declared {:?}, expected I32 or Ref",
                        inst.ty
                    )));
                }
                let v = self.bcx.ins().iconst(types::I32, i64::from(x));
                self.define(inst.result, v)?;
            }
            IrOp::ConstI64(x) => {
                self.require_ty(inst.ty, IrType::I64, "ConstI64")?;
                let v = self.bcx.ins().iconst(types::I64, x);
                self.define(inst.result, v)?;
            }
            IrOp::Param(idx) => {
                let idx = usize::try_from(idx).unwrap_or(usize::MAX);
                let value = self.param_vals.get(idx).copied().ok_or_else(|| {
                    AotObjectError::UnsupportedOp(format!(
                        "Param({idx}) has no signature parameter"
                    ))
                })?;
                let v = match inst.ty {
                    IrType::I32 | IrType::Ref => value,
                    IrType::Bool => self.bcx.ins().ireduce(types::I8, value),
                    IrType::I64 => self.bcx.ins().sextend(types::I64, value),
                    other => {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "Param declared {other:?}, expected I32-compatible"
                        )));
                    }
                };
                self.define(inst.result, v)?;
            }
            IrOp::Add(a, b) | IrOp::Sub(a, b) | IrOp::Mul(a, b) => {
                let (ta, av) = self.operand(a)?;
                let (tb, bv) = self.operand(b)?;
                if ta == IrType::F64 || tb == IrType::F64 {
                    if ta != IrType::F64 || tb != IrType::F64 {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "arithmetic operands {ta:?} and {tb:?}"
                        )));
                    }
                    self.require_ty(inst.ty, IrType::F64, "arithmetic result")?;
                    let v = match inst.op {
                        IrOp::Add(..) => self.bcx.ins().fadd(av, bv),
                        IrOp::Sub(..) => self.bcx.ins().fsub(av, bv),
                        _ => self.bcx.ins().fmul(av, bv),
                    };
                    self.define(inst.result, v)?;
                } else {
                    let Some(compute_ty) = wider_int_type(ta, tb) else {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "arithmetic operands {ta:?} and {tb:?}"
                        )));
                    };
                    if int_rank(inst.ty).is_none() {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "arithmetic result type {:?}",
                            inst.ty
                        )));
                    }
                    let av = self.widen_int(ta, av, compute_ty);
                    let bv = self.widen_int(tb, bv, compute_ty);
                    let raw = match inst.op {
                        IrOp::Add(..) => self.bcx.ins().iadd(av, bv),
                        IrOp::Sub(..) => self.bcx.ins().isub(av, bv),
                        _ => self.bcx.ins().imul(av, bv),
                    };
                    let v = self.convert_int_result(compute_ty, raw, inst.ty);
                    self.define(inst.result, v)?;
                }
            }
            IrOp::Div(a, b) | IrOp::Rem(a, b) => {
                let is_div = matches!(inst.op, IrOp::Div(..));
                let (ta, av) = self.operand(a)?;
                let (tb, bv) = self.operand(b)?;
                if ta == IrType::F64 || tb == IrType::F64 {
                    if ta != IrType::F64 || tb != IrType::F64 {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "div/rem operands {ta:?} and {tb:?}"
                        )));
                    }
                    self.require_ty(inst.ty, IrType::F64, "div/rem result")?;
                    if !is_div {
                        return Err(AotObjectError::UnsupportedOp("Rem on F64 operands".into()));
                    }
                    let v = self.bcx.ins().fdiv(av, bv);
                    self.define(inst.result, v)?;
                } else {
                    let Some(compute_ty) = wider_int_type(ta, tb) else {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "div/rem operands {ta:?} and {tb:?}"
                        )));
                    };
                    if int_rank(inst.ty).is_none() {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "div/rem result type {:?}",
                            inst.ty
                        )));
                    }
                    let av = self.widen_int(ta, av, compute_ty);
                    let bv = self.widen_int(tb, bv, compute_ty);
                    let raw = self.div_rem(is_div, compute_ty, av, bv);
                    let v = self.convert_int_result(compute_ty, raw, inst.ty);
                    self.define(inst.result, v)?;
                }
            }
            IrOp::Eq(a, b)
            | IrOp::Ne(a, b)
            | IrOp::Lt(a, b)
            | IrOp::Le(a, b)
            | IrOp::Gt(a, b)
            | IrOp::Ge(a, b) => {
                self.require_ty(inst.ty, IrType::Bool, "comparison result")?;
                let (ta, mut av) = self.operand(a)?;
                let (tb, mut bv) = self.operand(b)?;
                if ta == IrType::F64 || tb == IrType::F64 {
                    if ta != IrType::F64 || tb != IrType::F64 {
                        return Err(AotObjectError::TypeMismatch(format!(
                            "comparison operands {ta:?} and {tb:?}"
                        )));
                    }
                } else if let Some(compute_ty) = wider_int_type(ta, tb) {
                    av = self.widen_int(ta, av, compute_ty);
                    bv = self.widen_int(tb, bv, compute_ty);
                } else {
                    return Err(AotObjectError::TypeMismatch(format!(
                        "comparison operands {ta:?} and {tb:?}"
                    )));
                }
                let v = if ta == IrType::F64 {
                    let fcc = match inst.op {
                        IrOp::Eq(..) => FloatCC::Equal,
                        IrOp::Ne(..) => FloatCC::NotEqual,
                        IrOp::Lt(..) => FloatCC::LessThan,
                        IrOp::Le(..) => FloatCC::LessThanOrEqual,
                        IrOp::Gt(..) => FloatCC::GreaterThan,
                        _ => FloatCC::GreaterThanOrEqual,
                    };
                    let cond = self.bcx.ins().fcmp(fcc, av, bv);
                    let one = self.bcx.ins().iconst(types::I8, 1);
                    let zero = self.bcx.ins().iconst(types::I8, 0);
                    self.bcx.ins().select(cond, one, zero)
                } else {
                    let cc = match inst.op {
                        IrOp::Eq(..) => IntCC::Equal,
                        IrOp::Ne(..) => IntCC::NotEqual,
                        IrOp::Lt(..) => IntCC::SignedLessThan,
                        IrOp::Le(..) => IntCC::SignedLessThanOrEqual,
                        IrOp::Gt(..) => IntCC::SignedGreaterThan,
                        _ => IntCC::SignedGreaterThanOrEqual,
                    };
                    self.cmp_to_bool(cc, av, bv)
                };
                self.define(inst.result, v)?;
            }
            IrOp::Jump(target) => {
                let block = self.block_of(target)?;
                self.bcx.ins().jump(block, &[]);
            }
            IrOp::BranchIf {
                cond,
                then_block,
                else_block,
            } => {
                let (ct, cv) = self.operand(cond)?;
                if ct != IrType::Bool {
                    return Err(AotObjectError::TypeMismatch(format!(
                        "BranchIf condition type {ct:?}"
                    )));
                }
                let zero = self.bcx.ins().iconst(types::I8, 0);
                let cond_b1 = self.bcx.ins().icmp(IntCC::NotEqual, cv, zero);
                let then_b = self.block_of(then_block)?;
                let else_b = self.block_of(else_block)?;
                self.bcx.ins().brif(cond_b1, then_b, &[], else_b, &[]);
            }
            IrOp::Ret(v) => {
                let (ty, value) = self.operand(v)?;
                let out = if ty == self.func_ret {
                    value
                } else if int_rank(ty).is_some() && int_rank(self.func_ret).is_some() {
                    if self.func_ret == IrType::Bool {
                        let zero_ty = cranelift_type(ty)?;
                        let zero = self.bcx.ins().iconst(zero_ty, 0);
                        let cond = self.bcx.ins().icmp(IntCC::NotEqual, value, zero);
                        let one = self.bcx.ins().iconst(types::I8, 1);
                        let zero8 = self.bcx.ins().iconst(types::I8, 0);
                        self.bcx.ins().select(cond, one, zero8)
                    } else {
                        self.convert_int_result(ty, value, self.func_ret)
                    }
                } else {
                    return Err(AotObjectError::TypeMismatch(format!(
                        "Ret operand {ty:?} != declared return {:?}",
                        self.func_ret
                    )));
                };
                self.bcx.ins().return_(&[out]);
            }
            IrOp::RetVoid => {
                if self.func_ret != IrType::Void {
                    return Err(AotObjectError::TypeMismatch(format!(
                        "RetVoid in function returning {:?}",
                        self.func_ret
                    )));
                }
                self.bcx.ins().return_(&[]);
            }
            IrOp::ListNew => {
                self.require_ty(inst.ty, IrType::Ref, "ListNew")?;
                let zero = self.bcx.ins().iconst(types::I32, 0);
                let v = self.host_call(HOOK_LIST_NEW, zero, zero)?;
                self.define(inst.result, v)?;
            }
            IrOp::ListPush { list, elem } => {
                let list_v = self.operand_i32(list)?;
                let elem_v = self.operand_i32(elem)?;
                let raw = self.host_call(HOOK_LIST_PUSH, list_v, elem_v)?;
                if let Some(result) = inst.result {
                    let v = self.convert_host_result(inst.ty, raw);
                    self.define(Some(result), v)?;
                }
            }
            IrOp::ListContains { list, elem } => {
                self.require_ty(inst.ty, IrType::Bool, "ListContains")?;
                let list_v = self.operand_i32(list)?;
                let elem_v = self.operand_i32(elem)?;
                let raw = self.host_call(HOOK_LIST_CONTAINS, list_v, elem_v)?;
                let v = self.bool_from_i32(raw);
                self.define(inst.result, v)?;
            }
            IrOp::ListIndexOf { list, elem } => {
                self.require_ty(inst.ty, IrType::I32, "ListIndexOf")?;
                let list_v = self.operand_i32(list)?;
                let elem_v = self.operand_i32(elem)?;
                let v = self.host_call(HOOK_LIST_INDEX_OF, list_v, elem_v)?;
                self.define(inst.result, v)?;
            }
            IrOp::ListLen(list) => {
                self.require_ty(inst.ty, IrType::I32, "ListLen")?;
                let list_v = self.operand_i32(list)?;
                let zero = self.bcx.ins().iconst(types::I32, 0);
                let v = self.host_call(HOOK_LIST_LEN, list_v, zero)?;
                self.define(inst.result, v)?;
            }
            IrOp::CallHost {
                hook_id,
                arg0,
                arg1,
            } => {
                let zero = self.bcx.ins().iconst(types::I32, 0);
                let a0 = match arg0 {
                    Some(v) => self.operand_i32(v)?,
                    None => zero,
                };
                let a1 = match arg1 {
                    Some(v) => self.operand_i32(v)?,
                    None => zero,
                };
                let raw = self.host_call(hook_id, a0, a1)?;
                match inst.ty {
                    IrType::Void => {}
                    _ => {
                        let v = self.convert_host_result(inst.ty, raw);
                        self.define(inst.result, v)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Content-addressed disk cache for native object files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AotDiskCache;

impl AotDiskCache {
    /// Creates a cache handle (stateless; the directory is per-call).
    pub const fn new() -> Self {
        Self
    }

    /// Deterministic path `<hex16>-<map16>.o` inside `cache_dir`:
    /// the first 8 bytes of each SHA-256, hex-encoded.
    pub fn cache_path(
        cache_dir: &Path,
        artifact_sha256: &[u8; 32],
        map_sha256: &[u8; 32],
    ) -> PathBuf {
        cache_dir.join(format!(
            "{}-{}.o",
            hex16(artifact_sha256),
            hex16(map_sha256)
        ))
    }

    /// Loads the cached `.o` for `(artifact_sha256, map_sha256)` when a
    /// valid-magic file already exists on disk (instant, zero
    /// recompilation); otherwise compiles via
    /// [`AotObjectCompiler::compile_batch_counted`], stores the object
    /// atomically (temp file + rename), and returns it.
    pub fn compile_or_load(
        cache_dir: &Path,
        artifact_sha256: &[u8; 32],
        map_sha256: &[u8; 32],
        module_name: &str,
        funcs: &[(&str, &IrFunc, usize)],
    ) -> Result<(Vec<u8>, AotModuleSummary), AotObjectError> {
        let started = Instant::now();
        let path = Self::cache_path(cache_dir, artifact_sha256, map_sha256);
        let artifact_key = path.file_stem().map_or_else(
            || format!("{}-{}", hex16(artifact_sha256), hex16(map_sha256)),
            |s| s.to_string_lossy().into_owned(),
        );

        if let Ok(bytes) = std::fs::read(&path)
            && is_valid_object_magic(&bytes)
        {
            // Instant hit: no re-analysis. The emitted count comes from
            // the sidecar written beside the `.o` at compile time; a
            // hand-placed cache file without one falls back to the
            // batch size the caller handed in.
            let meta_path = path.with_extension("meta");
            let emitted = std::fs::read_to_string(&meta_path)
                .ok()
                .and_then(|text| text.trim().parse::<usize>().ok())
                .unwrap_or(funcs.len());
            return Ok((
                bytes.clone(),
                AotModuleSummary {
                    artifact_key,
                    functions_emitted: emitted,
                    object_bytes: bytes.len(),
                    cache_hit: true,
                    elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                },
            ));
        }

        let compiler = AotObjectCompiler::new();
        let (bytes, emitted) = compiler.compile_batch_counted(module_name, funcs)?;
        if !is_valid_object_magic(&bytes) {
            return Err(AotObjectError::InvalidObject(format!(
                "compiled object for module `{module_name}` lacks host magic"
            )));
        }
        std::fs::create_dir_all(cache_dir)?;
        write_atomically(&path, &bytes)?;
        // Best-effort sidecar so a later hit reports the true emitted
        // count without recompiling or re-analysing anything.
        let meta_path = path.with_extension("meta");
        let _meta_result = write_atomically(&meta_path, format!("{emitted}\n").as_bytes());
        Ok((
            bytes.clone(),
            AotModuleSummary {
                artifact_key,
                functions_emitted: emitted,
                object_bytes: bytes.len(),
                cache_hit: false,
                elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            },
        ))
    }
}

/// Free-function form of [`AotDiskCache::compile_or_load`].
pub fn compile_or_load(
    cache_dir: &Path,
    artifact_sha256: &[u8; 32],
    map_sha256: &[u8; 32],
    module_name: &str,
    funcs: &[(&str, &IrFunc, usize)],
) -> Result<(Vec<u8>, AotModuleSummary), AotObjectError> {
    AotDiskCache::compile_or_load(cache_dir, artifact_sha256, map_sha256, module_name, funcs)
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), AotObjectError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.tmp{}-{}",
        path.file_name().map_or_else(
            || "object".to_string(),
            |s| s.to_string_lossy().into_owned()
        ),
        std::process::id(),
        n
    );
    let tmp = path
        .parent()
        .map_or_else(|| PathBuf::from(&tmp_name), |p| p.join(&tmp_name));
    std::fs::write(&tmp, bytes)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            // e.g. Windows refuses to rename over an existing (invalid)
            // target: remove it and retry once.
            let _cleanup = std::fs::remove_file(path);
            match std::fs::rename(&tmp, path) {
                Ok(()) => Ok(()),
                Err(_) => {
                    let _cleanup = std::fs::remove_file(&tmp);
                    Err(AotObjectError::Io(e))
                }
            }
        }
    }
}
