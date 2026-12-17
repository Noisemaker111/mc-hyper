//! Structural real-mod `.jar` native AOT proof pipeline: concrete
//! pure-compute / numeric static methods are extracted from unmodified
//! JVM bytecode, lifted to SSA IR, compiled to live host machine code
//! via Cranelift JIT AND emitted as a real native `.o` object file, then
//! differentially verified bit-for-bit against the pure-Rust IR
//! interpreter on multiple inputs — zero JVM.
//!
//! Fully structural: candidate selection is by classfile access flags
//! and integer method descriptor only, never by mod, class, or method
//! name.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::time::Instant;

use mchyper_ir::classfile::{ParsedClass, extract_jar_classes, lift_class_method, parse_class};
use mchyper_ir::{IrFunc, IrOp, IrType};

use crate::cranelift_jit::{CompiledNativeFn, CraneliftCompiler};
use crate::interp::{IrRuntimeVal, eval_ir_with_ctx};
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

/// Integer-like JVM scalar descriptor classes supported by the pure
/// compute pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntScalar {
    I32,
    I64,
    Bool,
}

impl IntScalar {
    const fn ir_type(self) -> IrType {
        match self {
            Self::I32 => IrType::I32,
            Self::I64 => IrType::I64,
            Self::Bool => IrType::Bool,
        }
    }
}

/// Parses a method descriptor that is structurally pure integer/numeric:
/// all parameters are `Z`/`B`/`C`/`S`/`I`/`J`, the return type is one of
/// those non-void scalars, and the parameter count fits the Cranelift
/// ctx signature (`<= 4`).
fn parse_pure_integer_descriptor(descriptor: &str) -> Option<(Vec<IntScalar>, IntScalar)> {
    let bytes = descriptor.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut pos = 1usize;
    let mut params = Vec::new();
    while *bytes.get(pos)? != b')' {
        let scalar = match *bytes.get(pos)? {
            b'Z' => IntScalar::Bool,
            b'B' | b'C' | b'S' | b'I' => IntScalar::I32,
            b'J' => IntScalar::I64,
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
        b'Z' => IntScalar::Bool,
        b'B' | b'C' | b'S' | b'I' => IntScalar::I32,
        b'J' => IntScalar::I64,
        _ => return None,
    };
    if pos + 1 != bytes.len() {
        return None;
    }
    Some((params, ret))
}

/// Whether a lifted function is pure integer/numeric compute with no
/// host hooks, list ops, float ops, or void returns.
fn is_pure_numeric_ir(func: &IrFunc, expected_params: usize, expected_ret: IntScalar) -> bool {
    if func.ret != expected_ret.ir_type() || func.blocks.is_empty() {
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
                IrOp::Param(idx) => {
                    let Ok(idx) = usize::try_from(idx) else {
                        return false;
                    };
                    if idx >= expected_params
                        || !matches!(inst.ty, IrType::I32 | IrType::I64 | IrType::Bool)
                    {
                        return false;
                    }
                }
                IrOp::Add(..) | IrOp::Sub(..) | IrOp::Mul(..) | IrOp::Div(..) | IrOp::Rem(..) => {
                    if !matches!(inst.ty, IrType::I32 | IrType::I64) {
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

/// Test inputs used for deterministic non-zero differential parity.
const PARITY_INPUTS: [i32; 5] = [0, 1, 7, 42, -3];

/// Step budget for the interpreter-backed parity oracle. Running the
/// interpreter first (bounded) also guarantees that a malformed or
/// non-terminating lifted loop is skipped fail-closed instead of
/// invoking native code that would spin forever.
const PARITY_MAX_STEPS: usize = 100_000;

fn parity_cases(arity: usize) -> Vec<Vec<i32>> {
    match arity {
        0 => vec![Vec::new()],
        1 => PARITY_INPUTS.iter().map(|&x| vec![x]).collect(),
        2 => {
            let mut out = Vec::with_capacity(PARITY_INPUTS.len() * PARITY_INPUTS.len());
            for &a in &PARITY_INPUTS {
                for &b in &PARITY_INPUTS {
                    out.push(vec![a, b]);
                }
            }
            out
        }
        3 => {
            let mut out =
                Vec::with_capacity(PARITY_INPUTS.len() * PARITY_INPUTS.len() * PARITY_INPUTS.len());
            for &a in &PARITY_INPUTS {
                for &b in &PARITY_INPUTS {
                    for &c in &PARITY_INPUTS {
                        out.push(vec![a, b, c]);
                    }
                }
            }
            out
        }
        _ => {
            let n = PARITY_INPUTS.len();
            let mut out = Vec::with_capacity(n * n);
            for i in 0..n {
                for j in 0..n {
                    out.push(vec![
                        PARITY_INPUTS[i],
                        PARITY_INPUTS[j],
                        PARITY_INPUTS[(i + 2) % n],
                        PARITY_INPUTS[(j + 3) % n],
                    ]);
                }
            }
            out
        }
    }
}

/// Prepares an interpreter-compatible concrete copy of `func` for one
/// input vector. The lifted IR represents `Z`/`J` parameters as
/// `Bool`/`I64` `Param` nodes, while the interpreter's `Param` loader
/// only constructs `I32`/`Ref` runtime values; substituting the
/// concrete argument constant for those typed parameter loads preserves
/// exact semantics for this input and lets the same IR run through the
/// reference interpreter. `I32` parameters remain genuine `Param`
/// nodes.
fn interpretable_for_input<'a>(
    func: &'a IrFunc,
    params: &[IntScalar],
    args: &[i32],
) -> Option<Cow<'a, IrFunc>> {
    let needs_subst = params
        .iter()
        .any(|scalar| !matches!(scalar, IntScalar::I32));
    if !needs_subst {
        return Some(Cow::Borrowed(func));
    }
    let mut copy = func.clone();
    for block in &mut copy.blocks {
        for inst in &mut block.insts {
            if let IrOp::Param(idx) = inst.op {
                let i = usize::try_from(idx).ok()?;
                let scalar = *params.get(i)?;
                let arg = *args.get(i)?;
                match scalar {
                    IntScalar::I32 => {}
                    IntScalar::I64 => inst.op = IrOp::ConstI64(i64::from(arg)),
                    IntScalar::Bool => inst.op = IrOp::ConstBool(arg != 0),
                }
            }
        }
    }
    Some(Cow::Owned(copy))
}

/// Invokes a finalized Cranelift native function directly through its
/// C ABI using the compiled signature metadata. Covers `I32`, `Bool`
/// (`i8` ABI), and `I64` returns with optional ctx pointer and `0..=4`
/// `i32` word parameters.
fn invoke_native(compiled: &CompiledNativeFn, args: &[i32]) -> Result<IrRuntimeVal, String> {
    if args.len() != compiled.param_count {
        return Err(format!(
            "native call expects {} args, got {}",
            compiled.param_count,
            args.len()
        ));
    }
    if !compiled.has_ctx && compiled.param_count != 0 {
        return Err("native function has parameters without ctx ABI".into());
    }
    macro_rules! call_i32 {
        ($sig:ty $(, $arg:expr)*) => {{
            // SAFETY: `compiled` owns the live JIT module; its finalized
            // code uses the exact extern "C" signature selected here
            // (ctx pointer when `has_ctx`, then i32 words).
            let f: $sig = unsafe { std::mem::transmute(compiled.code_ptr) };
            Ok(IrRuntimeVal::I32(f($($arg),*)))
        }};
    }
    macro_rules! call_bool {
        ($sig:ty $(, $arg:expr)*) => {{
            // SAFETY: as above; Bool returns as ABI i8 (0/1).
            let f: $sig = unsafe { std::mem::transmute(compiled.code_ptr) };
            Ok(IrRuntimeVal::Bool(f($($arg),*) != 0))
        }};
    }
    macro_rules! call_i64 {
        ($sig:ty $(, $arg:expr)*) => {{
            // SAFETY: as above; I64 returns in the ABI 64-bit result reg.
            let f: $sig = unsafe { std::mem::transmute(compiled.code_ptr) };
            Ok(IrRuntimeVal::I64(f($($arg),*)))
        }};
    }
    let null_ctx = std::ptr::null_mut::<()>();
    match compiled.ret {
        IrType::I32 => match (compiled.has_ctx, compiled.param_count) {
            (false, 0) => call_i32!(extern "C" fn() -> i32),
            (true, 0) => call_i32!(extern "C" fn(*mut ()) -> i32, null_ctx),
            (true, 1) => call_i32!(extern "C" fn(*mut (), i32) -> i32, null_ctx, args[0]),
            (true, 2) => call_i32!(
                extern "C" fn(*mut (), i32, i32) -> i32,
                null_ctx,
                args[0],
                args[1]
            ),
            (true, 3) => call_i32!(
                extern "C" fn(*mut (), i32, i32, i32) -> i32,
                null_ctx,
                args[0],
                args[1],
                args[2]
            ),
            (true, 4) => call_i32!(
                extern "C" fn(*mut (), i32, i32, i32, i32) -> i32,
                null_ctx,
                args[0],
                args[1],
                args[2],
                args[3]
            ),
            _ => Err("unsupported native I32 call signature".into()),
        },
        IrType::Bool => match (compiled.has_ctx, compiled.param_count) {
            (false, 0) => call_bool!(extern "C" fn() -> i8),
            (true, 0) => call_bool!(extern "C" fn(*mut ()) -> i8, null_ctx),
            (true, 1) => call_bool!(extern "C" fn(*mut (), i32) -> i8, null_ctx, args[0]),
            (true, 2) => call_bool!(
                extern "C" fn(*mut (), i32, i32) -> i8,
                null_ctx,
                args[0],
                args[1]
            ),
            (true, 3) => call_bool!(
                extern "C" fn(*mut (), i32, i32, i32) -> i8,
                null_ctx,
                args[0],
                args[1],
                args[2]
            ),
            (true, 4) => call_bool!(
                extern "C" fn(*mut (), i32, i32, i32, i32) -> i8,
                null_ctx,
                args[0],
                args[1],
                args[2],
                args[3]
            ),
            _ => Err("unsupported native Bool call signature".into()),
        },
        IrType::I64 => match (compiled.has_ctx, compiled.param_count) {
            (false, 0) => call_i64!(extern "C" fn() -> i64),
            (true, 0) => call_i64!(extern "C" fn(*mut ()) -> i64, null_ctx),
            (true, 1) => call_i64!(extern "C" fn(*mut (), i32) -> i64, null_ctx, args[0]),
            (true, 2) => call_i64!(
                extern "C" fn(*mut (), i32, i32) -> i64,
                null_ctx,
                args[0],
                args[1]
            ),
            (true, 3) => call_i64!(
                extern "C" fn(*mut (), i32, i32, i32) -> i64,
                null_ctx,
                args[0],
                args[1],
                args[2]
            ),
            (true, 4) => call_i64!(
                extern "C" fn(*mut (), i32, i32, i32, i32) -> i64,
                null_ctx,
                args[0],
                args[1],
                args[2],
                args[3]
            ),
            _ => Err("unsupported native I64 call signature".into()),
        },
        other => Err(format!("unsupported native return type {other:?}")),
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
    params: &[IntScalar],
    compiled: &CompiledNativeFn,
) -> ParityOutcome {
    for case in parity_cases(params.len()) {
        let Some(eval_func) = interpretable_for_input(func, params, &case) else {
            // Malformed parameter layout: fail closed.
            return ParityOutcome::Skipped;
        };
        let interp = eval_ir_with_ctx(
            &eval_func,
            &case,
            std::ptr::null_mut(),
            &[],
            PARITY_MAX_STEPS,
        );
        let Ok(interp) = interp else {
            // Interpreter refused (unsupported construct or step-limit
            // on a non-terminating lifted loop): fail closed, never call
            // native code on a shape we cannot bound.
            return ParityOutcome::Skipped;
        };
        match invoke_native(compiled, &case) {
            Ok(native) if native == interp => {}
            Ok(_) => return ParityOutcome::Mismatch,
            Err(_) => return ParityOutcome::Mismatch,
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

/// Compiles pure numeric/integer static methods from an unmodified JVM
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
                parse_pure_integer_descriptor(&concrete.method.descriptor)
            else {
                continue;
            };
            let Ok(func) = lift_class_method(&class, concrete.name) else {
                continue;
            };
            report.methods_lifted += 1;
            if !is_pure_numeric_ir(&func, param_scalars.len(), ret_scalar) {
                continue;
            }
            let param_count = param_scalars.len();
            let compiled = if param_count == 0 {
                compiler.compile_executable(&func)
            } else {
                compiler.compile_with_ctx(&func, param_count)
            };
            let Ok(compiled) = compiled else {
                continue;
            };
            if compiled.machine_code_bytes == 0
                || compiled.ret != func.ret
                || compiled.has_ctx != (param_count > 0)
                || compiled.param_count != param_count
            {
                continue;
            }
            let symbol = format!("mchyper_real_mod_{compiled_index}");
            let module_name = format!("mchyper_real_mod_aot_{compiled_index}");
            let Ok(object_bytes) = object_compiler.compile_batch_to_object(
                &module_name,
                &[(&symbol, &func, param_count)],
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
            match verify_parity(&func, &param_scalars, &compiled) {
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
