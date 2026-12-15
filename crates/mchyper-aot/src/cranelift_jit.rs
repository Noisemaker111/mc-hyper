//! Real Cranelift native JIT compilation: an [`IrFunc`] is lowered to
//! Cranelift IR, compiled to host machine code (x86-64 / ARM64) in
//! process, and executed directly — zero JVM. Fail-closed: anything
//! outside the proven subset is rejected, never compiled "anyway".

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{AbiParam, InstBuilder, UserFuncName, Value, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{Linkage, Module, default_libcall_names};
use mchyper_ir::{IrFunc, IrOp, IrType, IrValue};

use crate::{CompileResult, CompileUnit, Compiler};

/// Why native compilation (or a native call) refused. Fail-closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JitError {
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
    /// The requested call does not match the compiled return type.
    WrongReturnType {
        /// Return type the caller asked for.
        expected: IrType,
        /// Return type the function was compiled with.
        actual: IrType,
    },
}

impl fmt::Display for JitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyFunction(name) => write!(f, "function `{name}` has no blocks"),
            Self::UndefinedValue(v) => write!(f, "undefined SSA value {}", v.get()),
            Self::TypeMismatch(msg) => write!(f, "type mismatch: {msg}"),
            Self::MissingResult => write!(f, "defining instruction has no result value"),
            Self::MissingRet(name) => write!(f, "function `{name}` has no Ret"),
            Self::UnsupportedOp(msg) => write!(f, "unsupported operation: {msg}"),
            Self::Cranelift(msg) => write!(f, "cranelift: {msg}"),
            Self::WrongReturnType { expected, actual } => {
                write!(f, "expected {expected:?} return, compiled as {actual:?}")
            }
        }
    }
}

impl std::error::Error for JitError {}

fn module_err<E: fmt::Display>(e: E) -> JitError {
    JitError::Cranelift(e.to_string())
}

fn cranelift_type(ty: IrType) -> Result<types::Type, JitError> {
    match ty {
        IrType::I32 => Ok(types::I32),
        // Booleans cross the ABI as i8 (0/1); Cranelift's b1 is not an ABI type.
        IrType::Bool => Ok(types::I8),
        other => Err(JitError::UnsupportedOp(format!("native type {other:?}"))),
    }
}

fn lookup(
    env: &HashMap<IrValue, (IrType, Value)>,
    v: IrValue,
) -> Result<(IrType, Value), JitError> {
    env.get(&v).copied().ok_or(JitError::UndefinedValue(v))
}

/// A live, callable native function. Owning the [`JITModule`] keeps the
/// executable memory alive for exactly this struct's lifetime; dropping
/// it frees the code. `code_ptr` is only valid while `self` lives.
pub struct CompiledNativeFn {
    module: JITModule,
    /// Pointer to the finalized native machine code.
    pub code_ptr: *const u8,
    /// The function's declared return type.
    pub ret: IrType,
    /// Emitted native machine-code length in bytes (> 0 on success).
    pub machine_code_bytes: usize,
}

impl fmt::Debug for CompiledNativeFn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompiledNativeFn")
            .field("code_ptr", &self.code_ptr)
            .field("ret", &self.ret)
            .field("machine_code_bytes", &self.machine_code_bytes)
            .finish_non_exhaustive()
    }
}

impl CompiledNativeFn {
    /// The owning JIT module; it keeps the executable memory behind
    /// `code_ptr` alive for exactly this value's lifetime.
    pub const fn module(&self) -> &JITModule {
        &self.module
    }

    /// Calls the native function, which must return `I32`.
    pub fn call_i32(&self) -> Result<i32, JitError> {
        if self.ret != IrType::I32 {
            return Err(JitError::WrongReturnType {
                expected: IrType::I32,
                actual: self.ret,
            });
        }
        // SAFETY: module is alive (owned by self), code is finalized native
        // code with a SystemV i32() -> i32 signature matching the ABI.
        let f: extern "C" fn() -> i32 = unsafe { std::mem::transmute(self.code_ptr) };
        Ok(f())
    }

    /// Calls the native function, which must return `Bool` (ABI i8 != 0).
    pub fn call_bool(&self) -> Result<bool, JitError> {
        if self.ret != IrType::Bool {
            return Err(JitError::WrongReturnType {
                expected: IrType::Bool,
                actual: self.ret,
            });
        }
        // SAFETY: as call_i32; bool functions are emitted returning i8 0/1.
        let f: extern "C" fn() -> i8 = unsafe { std::mem::transmute(self.code_ptr) };
        Ok(f() != 0)
    }
}

/// Compiles [`IrFunc`]s to real native machine code via Cranelift JIT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CraneliftCompiler;

impl CraneliftCompiler {
    /// Lowers `func` to Cranelift IR, compiles it to native host code,
    /// and returns the live callable function (zero JVM).
    #[allow(unreachable_patterns)]
    pub fn compile_executable(&self, func: &IrFunc) -> Result<CompiledNativeFn, JitError> {
        let entry = func
            .blocks
            .first()
            .ok_or_else(|| JitError::EmptyFunction(func.name.clone()))?;
        let ret_ty = cranelift_type(func.ret).map_err(|_| {
            JitError::UnsupportedOp(format!(
                "return type {:?} for function `{}`",
                func.ret, func.name
            ))
        })?;

        let mut flag_builder = settings::builder();
        flag_builder
            .set("use_colocated_libcalls", "false")
            .map_err(module_err)?;
        let is_pic = if cfg!(target_arch = "x86_64") {
            "true"
        } else {
            "false"
        };
        flag_builder.set("is_pic", is_pic).map_err(module_err)?;
        let isa_builder = cranelift_native::builder().map_err(module_err)?;
        let isa = isa_builder
            .finish(settings::Flags::new(flag_builder))
            .map_err(module_err)?;
        let mut module = JITModule::new(JITBuilder::with_isa(isa, default_libcall_names()));

        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let sym = format!("mchyper_{n}");
        let mut sig = module.make_signature();
        sig.returns.push(AbiParam::new(ret_ty));
        let func_id = module
            .declare_function(&sym, Linkage::Local, &sig)
            .map_err(module_err)?;

        let mut ctx = module.make_context();
        ctx.func.signature = sig;
        ctx.func.name = UserFuncName::user(0, func_id.as_u32());
        let mut func_ctx = FunctionBuilderContext::new();
        let mut env: HashMap<IrValue, (IrType, Value)> = HashMap::new();
        let mut saw_ret = false;
        {
            let mut bcx = FunctionBuilder::new(&mut ctx.func, &mut func_ctx);
            // The lowering subset is straight-line SSA with no parameters;
            // declare one Cranelift variable per IR value is unnecessary
            // because values are consumed in definition order via env.
            let block = bcx.create_block();
            bcx.switch_to_block(block);
            for inst in &entry.insts {
                if saw_ret {
                    return Err(JitError::UnsupportedOp(format!(
                        "instructions after Ret in function `{}`",
                        func.name
                    )));
                }
                match inst.op {
                    IrOp::ConstBool(b) => {
                        if inst.ty != IrType::Bool {
                            return Err(JitError::TypeMismatch(format!(
                                "ConstBool declared {:?}",
                                inst.ty
                            )));
                        }
                        let result = inst.result.ok_or(JitError::MissingResult)?;
                        let v = bcx.ins().iconst(types::I8, i64::from(b));
                        define(&mut env, result, IrType::Bool, v)?;
                    }
                    IrOp::ConstI32(x) => {
                        if inst.ty != IrType::I32 {
                            return Err(JitError::TypeMismatch(format!(
                                "ConstI32 declared {:?}",
                                inst.ty
                            )));
                        }
                        let result = inst.result.ok_or(JitError::MissingResult)?;
                        let v = bcx.ins().iconst(types::I32, i64::from(x));
                        define(&mut env, result, IrType::I32, v)?;
                    }
                    IrOp::Add(a, b) | IrOp::Sub(a, b) | IrOp::Mul(a, b) => {
                        if inst.ty != IrType::I32 {
                            return Err(JitError::TypeMismatch(format!(
                                "{:?} declared {:?}",
                                inst.op, inst.ty
                            )));
                        }
                        let av = as_i32(&env, a)?;
                        let bv = as_i32(&env, b)?;
                        let v = match inst.op {
                            IrOp::Add(..) => bcx.ins().iadd(av, bv),
                            IrOp::Sub(..) => bcx.ins().isub(av, bv),
                            _ => bcx.ins().imul(av, bv),
                        };
                        let result = inst.result.ok_or(JitError::MissingResult)?;
                        define(&mut env, result, IrType::I32, v)?;
                    }
                    IrOp::Eq(a, b) => {
                        if inst.ty != IrType::Bool {
                            return Err(JitError::TypeMismatch(format!(
                                "Eq declared {:?}",
                                inst.ty
                            )));
                        }
                        let (ta, av) = lookup(&env, a)?;
                        let (tb, bv) = lookup(&env, b)?;
                        if ta != tb || !matches!(ta, IrType::I32 | IrType::Bool) {
                            return Err(JitError::TypeMismatch(format!(
                                "Eq operands {ta:?} and {tb:?}"
                            )));
                        }
                        let cond = bcx.ins().icmp(IntCC::Equal, av, bv);
                        let one = bcx.ins().iconst(types::I8, 1);
                        let zero = bcx.ins().iconst(types::I8, 0);
                        let v = bcx.ins().select(cond, one, zero);
                        let result = inst.result.ok_or(JitError::MissingResult)?;
                        define(&mut env, result, IrType::Bool, v)?;
                    }
                    IrOp::Ret(v) => {
                        let (ty, value) = lookup(&env, v)?;
                        if ty != func.ret {
                            return Err(JitError::TypeMismatch(format!(
                                "Ret operand {ty:?} != declared return {:?}",
                                func.ret
                            )));
                        }
                        bcx.ins().return_(&[value]);
                        saw_ret = true;
                    }
                    other => {
                        return Err(JitError::UnsupportedOp(format!("{other:?}")));
                    }
                }
            }
            if !saw_ret {
                return Err(JitError::MissingRet(func.name.clone()));
            }
            bcx.seal_all_blocks();
            bcx.finalize(module.target_config());
        }
        module
            .define_function(func_id, &mut ctx)
            .map_err(module_err)?;
        let machine_code_bytes = ctx
            .compiled_code()
            .map(|c| c.code_buffer().len())
            .filter(|n| *n > 0)
            .ok_or_else(|| JitError::Cranelift("no compiled code buffer".into()))?;
        module.clear_context(&mut ctx);
        module.finalize_definitions().map_err(module_err)?;
        let code_ptr = module.get_finalized_function(func_id);
        if code_ptr.is_null() {
            return Err(JitError::Cranelift("null finalized code pointer".into()));
        }
        Ok(CompiledNativeFn {
            module,
            code_ptr,
            ret: func.ret,
            machine_code_bytes,
        })
    }
}

fn define(
    env: &mut HashMap<IrValue, (IrType, Value)>,
    result: IrValue,
    ty: IrType,
    value: Value,
) -> Result<(), JitError> {
    if env.contains_key(&result) {
        return Err(JitError::TypeMismatch(format!(
            "SSA value {} defined more than once",
            result.get()
        )));
    }
    env.insert(result, (ty, value));
    Ok(())
}

fn as_i32(env: &HashMap<IrValue, (IrType, Value)>, v: IrValue) -> Result<Value, JitError> {
    match lookup(env, v)? {
        (IrType::I32, value) => Ok(value),
        (ty, _) => Err(JitError::TypeMismatch(format!(
            "expected I32 operand for value {}, found {ty:?}",
            v.get()
        ))),
    }
}

impl Compiler for CraneliftCompiler {
    fn compile(&self, unit: &CompileUnit) -> CompileResult {
        match self.compile_executable(&unit.func) {
            Ok(compiled) => CompileResult::Compiled {
                instruction_count: compiled.machine_code_bytes,
            },
            Err(e) => CompileResult::Rejected {
                reason: e.to_string(),
            },
        }
    }
}
