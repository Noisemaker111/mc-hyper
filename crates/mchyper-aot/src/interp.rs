//! Pure-Rust reference interpreter for [`IrFunc`]. This is the semantic
//! oracle the Cranelift native code is differentially proven against:
//! it fails closed on every shape it does not fully understand.

use std::collections::HashMap;
use std::fmt;

use mchyper_ir::{IrFunc, IrOp, IrType, IrValue};

/// A runtime value produced while interpreting an [`IrFunc`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrRuntimeVal {
    /// A 32-bit integer.
    I32(i32),
    /// A boolean.
    Bool(bool),
    /// No value.
    Void,
}

impl IrRuntimeVal {
    /// The IR type of this runtime value.
    pub const fn ty(&self) -> IrType {
        match self {
            Self::I32(_) => IrType::I32,
            Self::Bool(_) => IrType::Bool,
            Self::Void => IrType::Void,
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

fn as_i32(env: &HashMap<IrValue, IrRuntimeVal>, v: IrValue) -> Result<i32, InterpError> {
    match lookup(env, v)? {
        IrRuntimeVal::I32(x) => Ok(x),
        other => Err(InterpError::TypeMismatch(format!(
            "expected I32 operand for value {}, found {:?}",
            v.get(),
            other.ty()
        ))),
    }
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
    if env.contains_key(&result) {
        return Err(InterpError::TypeMismatch(format!(
            "SSA value {} defined more than once",
            result.get()
        )));
    }
    env.insert(result, value);
    Ok(())
}

/// Evaluates `func` in the entry block, returning the `Ret` operand.
///
/// Supported: `ConstBool`, `ConstI32`, wrapping `Add`/`Sub`/`Mul`, `Eq`
/// over two `I32`s or two `Bool`s, and `Ret`. Anything else — empty
/// functions, undefined values, type mismatches, missing `Ret`, or an
/// unsupported operation / return type — fails closed with
/// [`InterpError`].
#[allow(unreachable_patterns)]
pub fn eval_ir(func: &IrFunc) -> Result<IrRuntimeVal, InterpError> {
    let entry = func
        .blocks
        .first()
        .ok_or_else(|| InterpError::EmptyFunction(func.name.clone()))?;
    if !matches!(func.ret, IrType::I32 | IrType::Bool) {
        return Err(InterpError::UnsupportedOp(format!(
            "return type {:?} for function `{}`",
            func.ret, func.name
        )));
    }
    let mut env: HashMap<IrValue, IrRuntimeVal> = HashMap::new();
    for inst in &entry.insts {
        match inst.op {
            IrOp::ConstBool(b) => {
                define(&mut env, inst.result, inst.ty, IrRuntimeVal::Bool(b))?;
            }
            IrOp::ConstI32(x) => {
                define(&mut env, inst.result, inst.ty, IrRuntimeVal::I32(x))?;
            }
            IrOp::Add(a, b) => {
                let v = as_i32(&env, a)?.wrapping_add(as_i32(&env, b)?);
                define(&mut env, inst.result, inst.ty, IrRuntimeVal::I32(v))?;
            }
            IrOp::Sub(a, b) => {
                let v = as_i32(&env, a)?.wrapping_sub(as_i32(&env, b)?);
                define(&mut env, inst.result, inst.ty, IrRuntimeVal::I32(v))?;
            }
            IrOp::Mul(a, b) => {
                let v = as_i32(&env, a)?.wrapping_mul(as_i32(&env, b)?);
                define(&mut env, inst.result, inst.ty, IrRuntimeVal::I32(v))?;
            }
            IrOp::Eq(a, b) => {
                let eq = match (lookup(&env, a)?, lookup(&env, b)?) {
                    (IrRuntimeVal::I32(x), IrRuntimeVal::I32(y)) => x == y,
                    (IrRuntimeVal::Bool(x), IrRuntimeVal::Bool(y)) => x == y,
                    (x, y) => {
                        return Err(InterpError::TypeMismatch(format!(
                            "Eq operands {:?} and {:?} have different types",
                            x.ty(),
                            y.ty()
                        )));
                    }
                };
                define(&mut env, inst.result, inst.ty, IrRuntimeVal::Bool(eq))?;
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
            other => {
                return Err(InterpError::UnsupportedOp(format!("{other:?}")));
            }
        }
    }
    Err(InterpError::MissingRet(func.name.clone()))
}
