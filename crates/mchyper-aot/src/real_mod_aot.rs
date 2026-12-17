//! Structural real-mod `.jar` native AOT proof pipeline: concrete
//! pure-compute / numeric static methods are extracted from unmodified
//! JVM bytecode, lifted to SSA IR, compiled to live host machine code
//! via Cranelift JIT AND emitted as a real native `.o` object file, then
//! differentially verified bit-for-bit against the pure-Rust IR
//! interpreter on multiple inputs — zero JVM.
//!
//! Also provides [`CraneliftClassloaderExecutor`], a native-first
//! [`NativeMethodExecutor`] that caches at most one compile/analysis per
//! `(class, method, descriptor)` and executes supported static methods
//! directly as Cranelift native machine code from `ModClassLoader`.
//!
//! Fully structural: candidate selection is by classfile access flags
//! and scalar method descriptor only, never by mod, class, or method
//! name.

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use mchyper_ir::classfile::{
    ParsedClass, extract_jar_classes, lift_class_method_with_descriptor, parse_class,
};
use mchyper_ir::{IrFunc, IrOp, IrType};
use mchyper_jvmrt::classloader::{ClassLoadError, NativeMethodExecutor};
use mchyper_jvmrt::heap::JValue;

use crate::cranelift_jit::{CompiledNativeFn, CraneliftCompiler};
use crate::interp::{IrRuntimeVal, eval_ir_with_values};
use crate::object_aot::{AotObjectCompiler, is_valid_object_magic};

/// Receipt for one real `.jar` method that was lifted, compiled to
/// native machine code via Cranelift JIT, and emitted into real `.o`
/// object bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledJarMethodReceipt {
    /// Internal class name (`a/b/C`) of the defining class.
    pub class_name: String,
    /// Method name.
    pub method_name: String,
    /// JVM method descriptor.
    pub descriptor: String,
    /// Lifted IR instruction count.
    pub ir_insts: usize,
    /// Emitted native object-file byte length (> 0).
    pub object_bytes: usize,
}

/// Aggregate report for compiling and parity-verifying one `.jar`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RealJarAotReport {
    /// `.class` entries extracted from the jar.
    pub jar_classes: usize,
    /// Concrete methods structurally inspected (capped by `max_methods`).
    pub methods_inspected: usize,
    /// Concrete numeric methods that lifted cleanly into verified IR.
    pub methods_lifted: usize,
    /// Methods compiled to both live Cranelift native code and `.o` bytes.
    pub methods_compiled_native: usize,
    /// Total emitted `.o` object bytes across compiled methods.
    pub total_object_bytes: usize,
    /// Methods whose native execution matched the IR interpreter across
    /// every test input (bit-for-bit).
    pub parity_verified: usize,
    /// Methods/input pairs where native and interpreter disagreed.
    pub parity_mismatches: usize,
    /// Per-method compilation receipts in discovery order.
    pub compiled_receipts: Vec<CompiledJarMethodReceipt>,
    /// Wall-clock elapsed milliseconds.
    pub elapsed_ms: u64,
}

/// Scalar JVM descriptor classes supported by the pure compute pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScalarKind {
    I32,
    I64,
    Bool,
    F64,
}

impl ScalarKind {
    const fn ir_type(self) -> IrType {
        match self {
            Self::I32 => IrType::I32,
            Self::I64 => IrType::I64,
            Self::Bool => IrType::Bool,
            Self::F64 => IrType::F64,
        }
    }
}

/// Parses a method descriptor that is structurally pure scalar:
/// all parameters are `Z`/`B`/`C`/`S`/`I`/`J`/`F`/`D`, the return type
/// is one of those non-void scalars, and the parameter count fits the
/// scalar ABI (`<= 4`).
fn parse_pure_scalar_descriptor(descriptor: &str) -> Option<(Vec<ScalarKind>, ScalarKind)> {
    let bytes = descriptor.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut pos = 1usize;
    let mut params = Vec::new();
    while *bytes.get(pos)? != b')' {
        let scalar = match *bytes.get(pos)? {
            b'Z' => ScalarKind::Bool,
            b'B' | b'C' | b'S' | b'I' => ScalarKind::I32,
            b'J' => ScalarKind::I64,
            b'F' | b'D' => ScalarKind::F64,
            _ => return None,
        };
        params.push(scalar);
        if params.len() > 4 {
            return None;
        }
        pos += 1;
    }
    pos += 1;
    let ret = match *bytes.get(pos)? {
        b'Z' => ScalarKind::Bool,
        b'B' | b'C' | b'S' | b'I' => ScalarKind::I32,
        b'J' => ScalarKind::I64,
        b'F' | b'D' => ScalarKind::F64,
        _ => return None,
    };
    if pos + 1 != bytes.len() {
        return None;
    }
    Some((params, ret))
}

/// Whether a lifted function is pure scalar compute using only native
/// `IrOp`s (no host hooks, list ops, or void returns).
fn is_pure_numeric_ir(func: &IrFunc, params: &[ScalarKind], ret: ScalarKind) -> bool {
    if func.ret != ret.ir_type() || func.blocks.is_empty() {
        return false;
    }
    for block in &func.blocks {
        if block.insts.is_empty() {
            return false;
        }
        for inst in &block.insts {
            match inst.op {
                IrOp::ConstBool(_) => {
                    if inst.ty != IrType::Bool {
                        return false;
                    }
                }
                IrOp::ConstI32(_) => {
                    if inst.ty != IrType::I32 {
                        return false;
                    }
                }
                IrOp::ConstI64(_) => {
                    if inst.ty != IrType::I64 {
                        return false;
                    }
                }
                IrOp::ConstF64(_) => {
                    if inst.ty != IrType::F64 {
                        return false;
                    }
                }
                IrOp::Param(idx) => {
                    let Ok(idx) = usize::try_from(idx) else {
                        return false;
                    };
                    let Some(kind) = params.get(idx).copied() else {
                        return false;
                    };
                    if inst.ty != kind.ir_type() {
                        return false;
                    }
                }
                IrOp::Add(..) | IrOp::Sub(..) | IrOp::Mul(..) | IrOp::Div(..) => {
                    if !matches!(inst.ty, IrType::I32 | IrType::I64 | IrType::F64) {
                        return false;
                    }
                }
                IrOp::Rem(..) => {
                    if !matches!(inst.ty, IrType::I32 | IrType::I64) {
                        return false;
                    }
                }
                IrOp::BitAnd(..)
                | IrOp::BitOr(..)
                | IrOp::BitXor(..)
                | IrOp::Shl(..)
                | IrOp::Shr(..)
                | IrOp::Ushr(..)
                | IrOp::Neg(..) => {
                    if !matches!(inst.ty, IrType::I32 | IrType::I64) {
                        return false;
                    }
                }
                IrOp::FAdd(..)
                | IrOp::FSub(..)
                | IrOp::FMul(..)
                | IrOp::FDiv(..)
                | IrOp::FNeg(..) => {
                    if inst.ty != IrType::F64 {
                        return false;
                    }
                }
                IrOp::CastI32ToI64(_) => {
                    if inst.ty != IrType::I64 {
                        return false;
                    }
                }
                IrOp::CastI64ToI32(_) => {
                    if inst.ty != IrType::I32 {
                        return false;
                    }
                }
                IrOp::CastI32ToF64(_) | IrOp::CastI64ToF64(_) => {
                    if inst.ty != IrType::F64 {
                        return false;
                    }
                }
                IrOp::CastF64ToI32(_) => {
                    if inst.ty != IrType::I32 {
                        return false;
                    }
                }
                IrOp::CastF64ToI64(_) => {
                    if inst.ty != IrType::I64 {
                        return false;
                    }
                }
                IrOp::TruncByte(_) | IrOp::TruncChar(_) | IrOp::TruncShort(_) => {
                    if inst.ty != IrType::I32 {
                        return false;
                    }
                }
                IrOp::CmpThreeWay(..) => {
                    if inst.ty != IrType::I32 {
                        return false;
                    }
                }
                IrOp::Eq(..)
                | IrOp::Ne(..)
                | IrOp::Lt(..)
                | IrOp::Le(..)
                | IrOp::Gt(..)
                | IrOp::Ge(..) => {
                    if inst.ty != IrType::Bool {
                        return false;
                    }
                }
                IrOp::Jump(_) | IrOp::BranchIf { .. } | IrOp::Ret(_) => {}
                IrOp::RetVoid
                | IrOp::ListNew
                | IrOp::ListPush { .. }
                | IrOp::ListContains { .. }
                | IrOp::ListIndexOf { .. }
                | IrOp::ListLen(_)
                | IrOp::CallHost { .. } => return false,
            }
        }
    }
    true
}

/// Step budget for the interpreter-backed parity oracle. Running the
/// interpreter first (bounded) also guarantees that a malformed or
/// non-terminating lifted loop is skipped fail-closed instead of
/// invoking native code that would spin forever.
const PARITY_MAX_STEPS: usize = 100_000;

fn sample_values(kind: ScalarKind) -> Vec<IrRuntimeVal> {
    match kind {
        ScalarKind::I32 => vec![
            IrRuntimeVal::I32(0),
            IrRuntimeVal::I32(1),
            IrRuntimeVal::I32(7),
            IrRuntimeVal::I32(-3),
            IrRuntimeVal::I32(42),
        ],
        ScalarKind::I64 => vec![
            IrRuntimeVal::I64(0),
            IrRuntimeVal::I64(1),
            IrRuntimeVal::I64(5_000_000_000),
            IrRuntimeVal::I64(-5_000_000_000),
            IrRuntimeVal::I64(42),
        ],
        ScalarKind::Bool => vec![IrRuntimeVal::Bool(false), IrRuntimeVal::Bool(true)],
        ScalarKind::F64 => vec![
            IrRuntimeVal::F64(0.0),
            IrRuntimeVal::F64(-1.5),
            IrRuntimeVal::F64(7.25),
            IrRuntimeVal::F64(42.5),
            IrRuntimeVal::F64(1.0),
        ],
    }
}

fn parity_cases(params: &[ScalarKind]) -> Vec<Vec<IrRuntimeVal>> {
    match params.len() {
        0 => vec![Vec::new()],
        1 => sample_values(params[0])
            .into_iter()
            .map(|v| vec![v])
            .collect(),
        2 | 3 => {
            let lists: Vec<Vec<IrRuntimeVal>> =
                params.iter().copied().map(sample_values).collect();
            let mut out = Vec::new();
            let mut current = Vec::with_capacity(params.len());
            fn build(
                idx: usize,
                lists: &[Vec<IrRuntimeVal>],
                current: &mut Vec<IrRuntimeVal>,
                out: &mut Vec<Vec<IrRuntimeVal>>,
            ) {
                if idx == lists.len() {
                    out.push(current.clone());
                    return;
                }
                for &value in &lists[idx] {
                    current.push(value);
                    build(idx + 1, lists, current, out);
                    current.pop();
                }
            }
            build(0, &lists, &mut current, &mut out);
            out
        }
        _ => {
            let lists: Vec<Vec<IrRuntimeVal>> =
                params.iter().copied().map(sample_values).collect();
            let mut out = Vec::with_capacity(25);
            for i in 0..5usize {
                for j in 0..5usize {
                    let mut row = Vec::with_capacity(lists.len());
                    for (p, list) in lists.iter().enumerate() {
                        let idx = (i * (p + 1) + j * (p + 2)) % list.len();
                        row.push(list[idx]);
                    }
                    out.push(row);
                }
            }
            out
        }
    }
}

fn runtime_to_jvalue(value: IrRuntimeVal) -> JValue {
    match value {
        IrRuntimeVal::I32(x) | IrRuntimeVal::Ref(x) => JValue::I32(x),
        IrRuntimeVal::Bool(b) => JValue::I32(i32::from(b)),
        IrRuntimeVal::I64(x) => JValue::I64(x),
        IrRuntimeVal::F64(x) => JValue::F64(x),
        IrRuntimeVal::Void => JValue::Null,
    }
}

fn native_result_to_runtime(
    value: Option<JValue>,
    ret: ScalarKind,
) -> Result<IrRuntimeVal, String> {
    match (ret, value) {
        (ScalarKind::Bool, Some(JValue::I32(x))) => Ok(IrRuntimeVal::Bool(x != 0)),
        (ScalarKind::Bool, Some(JValue::I64(x))) => Ok(IrRuntimeVal::Bool(x != 0)),
        (ScalarKind::I32, Some(JValue::I32(x))) => Ok(IrRuntimeVal::I32(x)),
        (ScalarKind::I64, Some(JValue::I64(x))) => Ok(IrRuntimeVal::I64(x)),
        (ScalarKind::I64, Some(JValue::I32(x))) => Ok(IrRuntimeVal::I64(i64::from(x))),
        (ScalarKind::F64, Some(JValue::F64(x))) => Ok(IrRuntimeVal::F64(x)),
        (kind, other) => Err(format!("unexpected native result {other:?} for {kind:?}")),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParityOutcome {
    Verified,
    Skipped,
    Mismatch,
}

fn verify_parity(
    func: &IrFunc,
    params: &[ScalarKind],
    ret: ScalarKind,
    compiled: &CompiledNativeFn,
) -> ParityOutcome {
    for case in parity_cases(params) {
        let Ok(interp) = eval_ir_with_values(
            func,
            &case,
            std::ptr::null_mut(),
            &[],
            PARITY_MAX_STEPS,
        ) else {
            // Interpreter refused (unsupported construct or step-limit
            // on a non-terminating lifted loop): fail closed, never call
            // native code on a shape we cannot bound.
            return ParityOutcome::Skipped;
        };
        let jargs: Vec<JValue> = case.iter().map(|v| runtime_to_jvalue(*v)).collect();
        let Ok(raw) = compiled.call_native_jvalues(std::ptr::null_mut(), &jargs) else {
            return ParityOutcome::Mismatch;
        };
        let Ok(native) = native_result_to_runtime(raw, ret) else {
            return ParityOutcome::Mismatch;
        };
        if native != interp {
            return ParityOutcome::Mismatch;
        }
    }
    ParityOutcome::Verified
}

/// One concrete method name in a class, paired with the first coded
/// overload (matching [`lift_class_method`]'s name-only lookup).
struct ConcreteMethod<'a> {
    name: &'a str,
    method: &'a mchyper_ir::classfile::ParsedMethod,
}

fn concrete_methods(class: &ParsedClass) -> Vec<ConcreteMethod<'_>> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for method in &class.methods {
        if method.code.is_none() {
            continue;
        }
        if seen.insert(method.name.as_str()) {
            out.push(ConcreteMethod {
                name: method.name.as_str(),
                method,
            });
        }
    }
    out
}

/// Compiles pure numeric/scalar static methods from an unmodified JVM
/// `.jar` to live Cranelift native code plus real `.o` object bytes and
/// verifies bit-for-bit parity against the `mchyper-ir` interpreter with
/// zero JVM. `max_methods` caps concrete methods inspected.
pub fn compile_and_verify_jar_aot(
    jar_bytes: &[u8],
    max_methods: usize,
) -> Result<RealJarAotReport, String> {
    let started = Instant::now();
    let classes = extract_jar_classes(jar_bytes).map_err(|error| error.to_string())?;
    let mut report = RealJarAotReport {
        jar_classes: classes.len(),
        ..RealJarAotReport::default()
    };
    let compiler = CraneliftCompiler::new();
    let object_compiler = AotObjectCompiler::new();
    let mut compiled_index = 0usize;

    'classes: for (entry_name, class_bytes) in &classes {
        if report.methods_inspected >= max_methods {
            break;
        }
        let Ok(class) = parse_class(class_bytes) else {
            continue;
        };
        let class_name = if class.name.is_empty() {
            entry_name
                .strip_suffix(".class")
                .unwrap_or(entry_name)
                .to_string()
        } else {
            class.name.clone()
        };
        for concrete in concrete_methods(&class) {
            if report.methods_inspected >= max_methods {
                break 'classes;
            }
            report.methods_inspected += 1;
            let is_static = concrete.method.access & 0x0008 != 0;
            if !is_static || concrete.name == "<init>" || concrete.name == "<clinit>" {
                continue;
            }
            let Some((param_scalars, ret_scalar)) =
                parse_pure_scalar_descriptor(&concrete.method.descriptor)
            else {
                continue;
            };
            let Ok(func) = lift_class_method_with_descriptor(
                &class,
                concrete.name,
                &concrete.method.descriptor,
            ) else {
                continue;
            };
            report.methods_lifted += 1;
            if !is_pure_numeric_ir(&func, &param_scalars, ret_scalar) {
                continue;
            }
            let param_types: Vec<IrType> = param_scalars
                .iter()
                .map(|kind| kind.ir_type())
                .collect();
            let param_count = param_types.len();
            let Ok(compiled) = compiler.compile_scalar(&func, &param_types) else {
                continue;
            };
            if compiled.machine_code_bytes == 0
                || compiled.ret != func.ret
                || !compiled.scalar_abi
                || compiled.param_count != param_count
            {
                continue;
            }
            let symbol = format!("mchyper_real_mod_{compiled_index}");
            let module_name = format!("mchyper_real_mod_aot_{compiled_index}");
            let Ok(object_bytes) = object_compiler.compile_scalar_batch_to_object(
                &module_name,
                &[(&symbol, &func, &param_types)],
            ) else {
                continue;
            };
            if object_bytes.is_empty() || !is_valid_object_magic(&object_bytes) {
                continue;
            }
            report.methods_compiled_native += 1;
            report.total_object_bytes += object_bytes.len();
            report.compiled_receipts.push(CompiledJarMethodReceipt {
                class_name: class_name.clone(),
                method_name: concrete.name.to_string(),
                descriptor: concrete.method.descriptor.clone(),
                ir_insts: func.inst_count(),
                object_bytes: object_bytes.len(),
            });
            match verify_parity(&func, &param_scalars, ret_scalar, &compiled) {
                ParityOutcome::Verified => report.parity_verified += 1,
                ParityOutcome::Skipped => {}
                ParityOutcome::Mismatch => report.parity_mismatches += 1,
            }
            compiled_index += 1;
        }
    }
    report.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(report)
}

enum CachedMethod {
    Compiled(Box<CompiledNativeFn>),
    Unsupported,
}

/// Native-first [`NativeMethodExecutor`] backed by the Cranelift JIT.
/// Every `(class_name, method_name, descriptor)` is analyzed/compiled
/// at most once and cached as either `Compiled` or `Unsupported`.
pub struct CraneliftClassloaderExecutor {
    cache: HashMap<(String, String, String), CachedMethod>,
    compiler: CraneliftCompiler,
    compiled_methods: u64,
    native_hits: u64,
    fallback_misses: u64,
}

impl Default for CraneliftClassloaderExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl CraneliftClassloaderExecutor {
    /// Creates an empty native executor.
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            compiler: CraneliftCompiler::new(),
            compiled_methods: 0,
            native_hits: 0,
            fallback_misses: 0,
        }
    }

    /// Number of entries currently cached (compiled or unsupported).
    pub fn cached_method_count(&self) -> usize {
        self.cache.len()
    }

    fn compile_for(
        &self,
        class_bytes: &[u8],
        method_name: &str,
        descriptor: &str,
    ) -> Option<CompiledNativeFn> {
        let class = parse_class(class_bytes).ok()?;
        let method = class
            .methods
            .iter()
            .find(|m| m.name == method_name && m.descriptor == descriptor)?;
        if method.access & 0x0008 == 0 || method.code.is_none() {
            return None;
        }
        let (param_scalars, ret_scalar) = parse_pure_scalar_descriptor(descriptor)?;
        let func = lift_class_method_with_descriptor(&class, method_name, descriptor).ok()?;
        if !is_pure_numeric_ir(&func, &param_scalars, ret_scalar) {
            return None;
        }
        let param_types: Vec<IrType> = param_scalars
            .iter()
            .map(|kind| kind.ir_type())
            .collect();
        let compiled = self.compiler.compile_scalar(&func, &param_types).ok()?;
        if compiled.machine_code_bytes == 0
            || compiled.ret != func.ret
            || !compiled.scalar_abi
            || compiled.param_count != param_types.len()
        {
            return None;
        }
        Some(compiled)
    }
}

impl NativeMethodExecutor for CraneliftClassloaderExecutor {
    fn try_execute_static(
        &mut self,
        class_name: &str,
        class_bytes: &[u8],
        method_name: &str,
        descriptor: &str,
        args: &[JValue],
    ) -> Option<Result<Option<JValue>, ClassLoadError>> {
        let key = (
            class_name.to_owned(),
            method_name.to_owned(),
            descriptor.to_owned(),
        );
        if !self.cache.contains_key(&key) {
            match self.compile_for(class_bytes, method_name, descriptor) {
                Some(compiled) => {
                    self.compiled_methods += 1;
                    self.cache
                        .insert(key.clone(), CachedMethod::Compiled(Box::new(compiled)));
                }
                None => {
                    self.cache.insert(key.clone(), CachedMethod::Unsupported);
                }
            }
        }
        let outcome = match self.cache.get(&key) {
            Some(CachedMethod::Compiled(compiled)) => {
                Some(compiled.call_native_jvalues(std::ptr::null_mut(), args))
            }
            _ => None,
        };
        match outcome {
            Some(Ok(value)) => {
                self.native_hits += 1;
                Some(Ok(value))
            }
            Some(Err(err)) => Some(Err(ClassLoadError::NativeBridgeError(err.to_string()))),
            None => {
                self.fallback_misses += 1;
                None
            }
        }
    }

    fn stats(&self) -> (u64, u64, u64) {
        (
            self.compiled_methods,
            self.native_hits,
            self.fallback_misses,
        )
    }
}
