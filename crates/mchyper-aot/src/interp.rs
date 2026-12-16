//! Pure-Rust reference interpreter for [`IrFunc`]. This is the semantic
//! oracle the Cranelift native code is differentially proven against:
//! it fails closed on every shape it does not fully understand.

use std::collections::HashMap;
use std::fmt;

use mchyper_ir::{IrFunc, IrOp, IrType, IrValue};

use crate::cranelift_jit::{
    HOOK_LIST_CONTAINS, HOOK_LIST_INDEX_OF, HOOK_LIST_LEN, HOOK_LIST_NEW, HOOK_LIST_PUSH,
    HostHookFn,
};

/// A runtime value produced while interpreting an [`IrFunc`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrRuntimeVal {
    /// A 32-bit integer.
    I32(i32),
    /// A boolean.
    Bool(bool),
    /// No value.
    Void,
    /// A 64-bit integer.
    I64(i64),
    /// An opaque reference/handle (host-assigned i32 id).
    Ref(i32),
}

impl IrRuntimeVal {
    /// The IR type of this runtime value.
    pub const fn ty(&self) -> IrType {
        match self {
            Self::I32(_) => IrType::I32,
            Self::Bool(_) => IrType::Bool,
            Self::Void => IrType::Void,
            Self::I64(_) => IrType::I64,
            Self::Ref(_) => IrType::Ref,
        }
    }

    fn as_i32_lossy(self) -> Option<i32> {
        match self {
            Self::I32(x) | Self::Ref(x) => Some(x),
            Self::I64(x) => Some(x as i32),
            Self::Bool(b) => Some(i32::from(b)),
            Self::Void => None,
        }
    }
}

/// Why interpretation refused a function. Every variant is fail-closed:
/// the caller must not guess at the intended semantics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterpError {
    /// The function has no blocks.
    EmptyFunction(String),
    /// An operand names an SSA value that was never defined.
    UndefinedValue(IrValue),
    /// An instruction's declared result type does not match its operands
    /// or its operation.
    TypeMismatch(String),
    /// A defining instruction carries no result value.
    MissingResult,
    /// The function never returns.
    MissingRet(String),
    /// The operation (or return type) is not supported by the interpreter.
    UnsupportedOp(String),
}

impl fmt::Display for InterpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyFunction(name) => write!(f, "function `{name}` has no blocks"),
            Self::UndefinedValue(v) => write!(f, "undefined SSA value {}", v.get()),
            Self::TypeMismatch(msg) => write!(f, "type mismatch: {msg}"),
            Self::MissingResult => write!(f, "defining instruction has no result value"),
            Self::MissingRet(name) => write!(f, "function `{name}` has no Ret"),
            Self::UnsupportedOp(msg) => write!(f, "unsupported operation: {msg}"),
        }
    }
}

impl std::error::Error for InterpError {}

fn lookup(env: &HashMap<IrValue, IrRuntimeVal>, v: IrValue) -> Result<IrRuntimeVal, InterpError> {
    env.get(&v).copied().ok_or(InterpError::UndefinedValue(v))
}

fn define(
    env: &mut HashMap<IrValue, IrRuntimeVal>,
    result: Option<IrValue>,
    declared: IrType,
    value: IrRuntimeVal,
) -> Result<(), InterpError> {
    if declared != value.ty() {
        return Err(InterpError::TypeMismatch(format!(
            "declared result type {declared:?} does not match value type {:?}",
            value.ty()
        )));
    }
    let result = result.ok_or(InterpError::MissingResult)?;
    // Overwrite is correct here: a loop body re-executes its static
    // definitions once per iteration, each time producing a fresh value
    // for the same SSA name.
    env.insert(result, value);
    Ok(())
}

fn define_void_or(
    env: &mut HashMap<IrValue, IrRuntimeVal>,
    result: Option<IrValue>,
    declared: IrType,
    value: IrRuntimeVal,
) -> Result<(), InterpError> {
    match result {
        Some(r) => define(env, Some(r), declared, value),
        None => Ok(()),
    }
}

fn numeric(env: &HashMap<IrValue, IrRuntimeVal>, v: IrValue) -> Result<(IrType, i64), InterpError> {
    match lookup(env, v)? {
        IrRuntimeVal::I32(x) => Ok((IrType::I32, i64::from(x))),
        IrRuntimeVal::I64(x) => Ok((IrType::I64, x)),
        IrRuntimeVal::Ref(x) => Ok((IrType::Ref, i64::from(x))),
        other => Err(InterpError::TypeMismatch(format!(
            "expected numeric operand for value {}, found {:?}",
            v.get(),
            other.ty()
        ))),
    }
}

fn as_i32(env: &HashMap<IrValue, IrRuntimeVal>, v: IrValue) -> Result<i32, InterpError> {
    lookup(env, v)?.as_i32_lossy().ok_or_else(|| {
        InterpError::TypeMismatch(format!("expected I32 operand for value {}", v.get()))
    })
}

fn as_bool(env: &HashMap<IrValue, IrRuntimeVal>, v: IrValue) -> Result<bool, InterpError> {
    match lookup(env, v)? {
        IrRuntimeVal::Bool(b) => Ok(b),
        other => Err(InterpError::TypeMismatch(format!(
            "expected Bool operand for value {}, found {:?}",
            v.get(),
            other.ty()
        ))),
    }
}

/// Merges reference-interpreter hook tables in order, keeping the
/// first registration of each hook id. Mirrors
/// [`crate::cranelift_jit::merge_host_hooks`] for the native side,
/// so the same runtime registries (`301..=334`, `402..=411`,
/// `501..=532`) drive both engines bit-identically; an id absent
/// from the merged table still fails closed at the `CallHost`.
pub fn merge_interp_hooks(groups: &[Vec<(u32, HostHookFn)>]) -> Vec<(u32, HostHookFn)> {
    let mut merged: Vec<(u32, HostHookFn)> = Vec::new();
    for group in groups {
        for &(id, func) in group {
            if !merged.iter().any(|(existing, _)| *existing == id) {
                merged.push((id, func));
            }
        }
    }
    merged
}

fn find_hook(hooks: &[(u32, HostHookFn)], hook_id: u32) -> Result<HostHookFn, InterpError> {
    hooks
        .iter()
        .find(|(id, _)| *id == hook_id)
        .map(|(_, f)| *f)
        .ok_or_else(|| InterpError::UnsupportedOp(format!("host hook {hook_id} not registered")))
}

/// Default instruction budget for [`eval_ir`] legacy calls.
pub const DEFAULT_MAX_STEPS: usize = 1_000_000;

/// Evaluates `func` with no parameters, no host context, and no hooks,
/// returning the `Ret` operand (or `Void` for `RetVoid`).
///
/// Full multi-block semantics: loops are followed block by block under
/// a step budget so infinite loops fail closed. `Div` by zero yields 0
/// and `MIN / -1` yields `MIN` (and `0` for `Rem` overflow), exactly
/// matching the native Cranelift lowering.
pub fn eval_ir(func: &IrFunc) -> Result<IrRuntimeVal, InterpError> {
    eval_ir_with_ctx(func, &[], std::ptr::null_mut(), &[], DEFAULT_MAX_STEPS)
}

/// Evaluates `func` with `i32` parameters (`Param(0..)`), a host `ctx`
/// pointer, and registered `HostHookFn`s. Guarded by `max_steps`
/// executed instructions; exceeding the budget fails closed.
pub fn eval_ir_with_ctx(
    func: &IrFunc,
    params: &[i32],
    ctx: *mut (),
    hooks: &[(u32, HostHookFn)],
    max_steps: usize,
) -> Result<IrRuntimeVal, InterpError> {
    if func.blocks.is_empty() {
        return Err(InterpError::EmptyFunction(func.name.clone()));
    }
    if matches!(func.ret, IrType::F64) {
        return Err(InterpError::UnsupportedOp(format!(
            "return type {:?} for function `{}`",
            func.ret, func.name
        )));
    }
    let mut block_index: HashMap<u32, usize> = HashMap::new();
    for (i, block) in func.blocks.iter().enumerate() {
        block_index.insert(block.id, i);
    }

    let mut env: HashMap<IrValue, IrRuntimeVal> = HashMap::new();
    let mut current = func.blocks[0].id;
    let mut steps: usize = 0;

    'run: loop {
        let &idx = block_index.get(&current).ok_or_else(|| {
            InterpError::UnsupportedOp(format!("unknown block {current} in `{}`", func.name))
        })?;
        let block = &func.blocks[idx];
        let mut next: Option<u32> = None;
        for inst in &block.insts {
            steps += 1;
            if steps > max_steps {
                return Err(InterpError::UnsupportedOp(format!(
                    "step limit {max_steps} exceeded in `{}` (possible infinite loop)",
                    func.name
                )));
            }
            match inst.op {
                IrOp::ConstBool(b) => {
                    define(&mut env, inst.result, inst.ty, IrRuntimeVal::Bool(b))?;
                }
                IrOp::ConstI32(x) => {
                    define(&mut env, inst.result, inst.ty, IrRuntimeVal::I32(x))?;
                }
                IrOp::ConstI64(x) => {
                    define(&mut env, inst.result, inst.ty, IrRuntimeVal::I64(x))?;
                }
                IrOp::Param(p) => {
                    let p = usize::try_from(p).unwrap_or(usize::MAX);
                    let x = params.get(p).copied().ok_or_else(|| {
                        InterpError::UndefinedValue(inst.result.unwrap_or_default())
                    })?;
                    let value = if inst.ty == IrType::Ref {
                        IrRuntimeVal::Ref(x)
                    } else {
                        IrRuntimeVal::I32(x)
                    };
                    define(&mut env, inst.result, inst.ty, value)?;
                }
                IrOp::Add(a, b) | IrOp::Sub(a, b) | IrOp::Mul(a, b) => {
                    let (ta, av) = numeric(&env, a)?;
                    let (tb, bv) = numeric(&env, b)?;
                    if ta != tb || ta == IrType::Ref {
                        return Err(InterpError::TypeMismatch(format!(
                            "arithmetic operands {ta:?} and {tb:?}"
                        )));
                    }
                    let value = match inst.op {
                        IrOp::Add(..) => {
                            if ta == IrType::I64 {
                                IrRuntimeVal::I64(av.wrapping_add(bv))
                            } else {
                                IrRuntimeVal::I32((av as i32).wrapping_add(bv as i32))
                            }
                        }
                        IrOp::Sub(..) => {
                            if ta == IrType::I64 {
                                IrRuntimeVal::I64(av.wrapping_sub(bv))
                            } else {
                                IrRuntimeVal::I32((av as i32).wrapping_sub(bv as i32))
                            }
                        }
                        _ => {
                            if ta == IrType::I64 {
                                IrRuntimeVal::I64(av.wrapping_mul(bv))
                            } else {
                                IrRuntimeVal::I32((av as i32).wrapping_mul(bv as i32))
                            }
                        }
                    };
                    define(&mut env, inst.result, inst.ty, value)?;
                }
                IrOp::Div(a, b) | IrOp::Rem(a, b) => {
                    let is_div = matches!(inst.op, IrOp::Div(..));
                    let (ta, av) = numeric(&env, a)?;
                    let (tb, bv) = numeric(&env, b)?;
                    if ta != tb || (ta != IrType::I32 && ta != IrType::I64) {
                        return Err(InterpError::TypeMismatch(format!(
                            "div/rem operands {ta:?} and {tb:?}"
                        )));
                    }
                    let value = if ta == IrType::I64 {
                        let r = if bv == 0 {
                            0
                        } else if is_div {
                            av.checked_div(bv).unwrap_or(i64::MIN)
                        } else {
                            av.checked_rem(bv).unwrap_or(0)
                        };
                        IrRuntimeVal::I64(r)
                    } else {
                        let (x, y) = (av as i32, bv as i32);
                        let r = if y == 0 {
                            0
                        } else if is_div {
                            x.checked_div(y).unwrap_or(i32::MIN)
                        } else {
                            x.checked_rem(y).unwrap_or(0)
                        };
                        IrRuntimeVal::I32(r)
                    };
                    define(&mut env, inst.result, inst.ty, value)?;
                }
                IrOp::Eq(a, b)
                | IrOp::Ne(a, b)
                | IrOp::Lt(a, b)
                | IrOp::Le(a, b)
                | IrOp::Gt(a, b)
                | IrOp::Ge(a, b) => {
                    let ord = match (lookup(&env, a)?, lookup(&env, b)?) {
                        (IrRuntimeVal::I32(x), IrRuntimeVal::I32(y)) => {
                            Some((i64::from(x), i64::from(y)))
                        }
                        (IrRuntimeVal::I64(x), IrRuntimeVal::I64(y)) => Some((x, y)),
                        (IrRuntimeVal::Ref(x), IrRuntimeVal::Ref(y)) => {
                            Some((i64::from(x), i64::from(y)))
                        }
                        (IrRuntimeVal::Bool(x), IrRuntimeVal::Bool(y)) => {
                            if matches!(inst.op, IrOp::Eq(..) | IrOp::Ne(..)) {
                                Some((i64::from(x), i64::from(y)))
                            } else {
                                None
                            }
                        }
                        (x, y) => {
                            return Err(InterpError::TypeMismatch(format!(
                                "comparison operands {:?} and {:?} have different types",
                                x.ty(),
                                y.ty()
                            )));
                        }
                    };
                    let Some((x, y)) = ord else {
                        return Err(InterpError::TypeMismatch(format!(
                            "ordered comparison on non-numeric operands in `{}`",
                            func.name
                        )));
                    };
                    let result = match inst.op {
                        IrOp::Eq(..) => x == y,
                        IrOp::Ne(..) => x != y,
                        IrOp::Lt(..) => x < y,
                        IrOp::Le(..) => x <= y,
                        IrOp::Gt(..) => x > y,
                        _ => x >= y,
                    };
                    define(&mut env, inst.result, inst.ty, IrRuntimeVal::Bool(result))?;
                }
                IrOp::Jump(target) => {
                    next = Some(target);
                }
                IrOp::BranchIf {
                    cond,
                    then_block,
                    else_block,
                } => {
                    next = Some(if as_bool(&env, cond)? {
                        then_block
                    } else {
                        else_block
                    });
                }
                IrOp::Ret(v) => {
                    let value = lookup(&env, v)?;
                    if value.ty() != func.ret {
                        return Err(InterpError::TypeMismatch(format!(
                            "Ret operand type {:?} does not match declared return type {:?}",
                            value.ty(),
                            func.ret
                        )));
                    }
                    return Ok(value);
                }
                IrOp::RetVoid => {
                    if func.ret != IrType::Void {
                        return Err(InterpError::TypeMismatch(format!(
                            "RetVoid in function returning {:?}",
                            func.ret
                        )));
                    }
                    return Ok(IrRuntimeVal::Void);
                }
                IrOp::ListNew => {
                    let hook = find_hook(hooks, HOOK_LIST_NEW)?;
                    let handle = hook(ctx, 0, 0);
                    define(&mut env, inst.result, inst.ty, IrRuntimeVal::Ref(handle))?;
                }
                IrOp::ListPush { list, elem } => {
                    let hook = find_hook(hooks, HOOK_LIST_PUSH)?;
                    let r = hook(ctx, as_i32(&env, list)?, as_i32(&env, elem)?);
                    if inst.result.is_some() && inst.ty != IrType::Void {
                        let value = if inst.ty == IrType::Ref {
                            IrRuntimeVal::Ref(r)
                        } else {
                            IrRuntimeVal::I32(r)
                        };
                        define_void_or(&mut env, inst.result, inst.ty, value)?;
                    }
                }
                IrOp::ListContains { list, elem } => {
                    let hook = find_hook(hooks, HOOK_LIST_CONTAINS)?;
                    let r = hook(ctx, as_i32(&env, list)?, as_i32(&env, elem)?);
                    define(&mut env, inst.result, inst.ty, IrRuntimeVal::Bool(r != 0))?;
                }
                IrOp::ListIndexOf { list, elem } => {
                    let hook = find_hook(hooks, HOOK_LIST_INDEX_OF)?;
                    let r = hook(ctx, as_i32(&env, list)?, as_i32(&env, elem)?);
                    define(&mut env, inst.result, inst.ty, IrRuntimeVal::I32(r))?;
                }
                IrOp::ListLen(list) => {
                    let hook = find_hook(hooks, HOOK_LIST_LEN)?;
                    let r = hook(ctx, as_i32(&env, list)?, 0);
                    define(&mut env, inst.result, inst.ty, IrRuntimeVal::I32(r))?;
                }
                IrOp::CallHost {
                    hook_id,
                    arg0,
                    arg1,
                } => {
                    let hook = find_hook(hooks, hook_id)?;
                    let a0 = match arg0 {
                        Some(v) => as_i32(&env, v)?,
                        None => 0,
                    };
                    let a1 = match arg1 {
                        Some(v) => as_i32(&env, v)?,
                        None => 0,
                    };
                    let r = hook(ctx, a0, a1);
                    if inst.result.is_some() {
                        let value = match inst.ty {
                            IrType::Bool => IrRuntimeVal::Bool(r != 0),
                            IrType::I64 => IrRuntimeVal::I64(i64::from(r)),
                            IrType::Ref => IrRuntimeVal::Ref(r),
                            IrType::I32 => IrRuntimeVal::I32(r),
                            other => {
                                return Err(InterpError::UnsupportedOp(format!(
                                    "CallHost result type {other:?}"
                                )));
                            }
                        };
                        define_void_or(&mut env, inst.result, inst.ty, value)?;
                    }
                }
            }
            if next.is_some() {
                break;
            }
        }
        match next {
            Some(target) => current = target,
            None => {
                return Err(InterpError::MissingRet(func.name.clone()));
            }
        }
        continue 'run;
    }
}
