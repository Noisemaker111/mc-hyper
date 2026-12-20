//! JVMS 6.5 `idiv`/`irem`/`ldiv`/`lrem` on every native engine.
//!
//! The expected table is written from the specification, not from any
//! engine: the quotient rounds toward zero, `MIN / -1` overflows to
//! `MIN` and `MIN % -1` is `0` with no exception, and a zero divisor
//! throws `java/lang/ArithmeticException` ("/ by zero"). The reference
//! interpreter, the Cranelift JIT (scalar, ctx and ctx-less
//! signatures) and the native object (`.o`) path must all agree with it,
//! including keeping writes made before the throw and skipping the rest.

use std::collections::BTreeMap;

use mchyper_aot::cranelift_jit::{
    CraneliftCompiler, FieldRuntimeCtx, JitError, NativeThrow, RT_PUT_STATIC, rt_put_static,
    run_native,
};
use mchyper_aot::interp::{InterpError, IrRuntimeVal, eval_ir_with_ctx, eval_ir_with_values};
use mchyper_aot::object_aot::AotObjectCompiler;
use mchyper_aot::object_loader::{HookSymbolTable, LoadedObject, ObjectLoadError};
use mchyper_core::ShapeHash;
use mchyper_ir::inline_pass::{InlineConfig, optimize_module};
use mchyper_ir::{IrFunc, IrInst, IrOp, IrType, IrValue};
use mchyper_jvmrt::heap::JValue;

const THROWS: NativeThrow = NativeThrow::ARITHMETIC_DIV_ZERO;

/// `(dividend, divisor, Some((quotient, remainder)))`, or `None` when
/// JVMS 6.5 idiv/irem throw `ArithmeticException`.
const INT_CASES: &[(i32, i32, Option<(i32, i32)>)] = &[
    (7, 2, Some((3, 1))),
    (-7, 2, Some((-3, -1))),
    (7, -2, Some((-3, 1))),
    (-7, -2, Some((3, -1))),
    (0, 5, Some((0, 0))),
    (i32::MIN, -1, Some((i32::MIN, 0))),
    (i32::MIN, 1, Some((i32::MIN, 0))),
    (i32::MIN, i32::MIN, Some((1, 0))),
    (i32::MAX, -1, Some((-i32::MAX, 0))),
    (i32::MIN, 3, Some((-715_827_882, -2))),
    (5, 0, None),
    (0, 0, None),
    (i32::MIN, 0, None),
];

/// Same table for JVMS 6.5 ldiv/lrem.
const LONG_CASES: &[(i64, i64, Option<(i64, i64)>)] = &[
    (7, 2, Some((3, 1))),
    (-7, 2, Some((-3, -1))),
    (7, -2, Some((-3, 1))),
    (-7, -2, Some((3, -1))),
    (i64::MIN, -1, Some((i64::MIN, 0))),
    (i64::MIN, 1, Some((i64::MIN, 0))),
    (i64::MAX, -1, Some((-i64::MAX, 0))),
    (-5_000_000_000, 3, Some((-1_666_666_666, -2))),
    (5, 0, None),
    (i64::MIN, 0, None),
];

fn inst(func: &mut IrFunc, ty: IrType, op: IrOp) -> IrValue {
    let v = func.alloc_value();
    assert!(func.push_inst(0, IrInst::new(Some(v), ty, op)));
    v
}

/// `(p0, p1) -> p0 / p1` or `p0 % p1` in `ty`.
fn binary_func(is_div: bool, ty: IrType) -> IrFunc {
    let name = if is_div { "div" } else { "rem" };
    let mut func = IrFunc::new(name, ty, ShapeHash::new([3; 8]));
    func.add_block();
    let a = inst(&mut func, ty, IrOp::Param(0));
    let b = inst(&mut func, ty, IrOp::Param(1));
    let op = if is_div { IrOp::Div(a, b) } else { IrOp::Rem(a, b) };
    let r = inst(&mut func, ty, op);
    assert!(func.push_inst(0, IrInst::new(None, IrType::Void, IrOp::Ret(r))));
    func
}

/// `() -> a / b` on constants, compiled with the ctx-less signature.
fn constant_int_func(is_div: bool, a: i32, b: i32) -> IrFunc {
    let mut func = IrFunc::new("const_div", IrType::I32, ShapeHash::new([4; 8]));
    func.add_block();
    let a = inst(&mut func, IrType::I32, IrOp::ConstI32(a));
    let b = inst(&mut func, IrType::I32, IrOp::ConstI32(b));
    let op = if is_div { IrOp::Div(a, b) } else { IrOp::Rem(a, b) };
    let r = inst(&mut func, IrType::I32, op);
    assert!(func.push_inst(0, IrInst::new(None, IrType::Void, IrOp::Ret(r))));
    func
}

fn int_expected(case: Option<(i32, i32)>, is_div: bool) -> Result<i32, NativeThrow> {
    case.map(|(q, r)| if is_div { q } else { r }).ok_or(THROWS)
}

fn long_expected(case: Option<(i64, i64)>, is_div: bool) -> Result<i64, NativeThrow> {
    case.map(|(q, r)| if is_div { q } else { r }).ok_or(THROWS)
}

fn interp_i64(func: &IrFunc, a: i64, b: i64) -> Result<i64, NativeThrow> {
    let args = [IrRuntimeVal::I64(a), IrRuntimeVal::I64(b)];
    match eval_ir_with_values(func, &args, std::ptr::null_mut(), &[]) {
        Ok(IrRuntimeVal::I64(x)) => Ok(x),
        Err(InterpError::JavaThrow(thrown)) => Err(thrown),
        other => panic!("interp {}: unexpected {other:?}", func.name),
    }
}

fn interp_i32(func: &IrFunc, a: i32, b: i32) -> Result<i32, NativeThrow> {
    match eval_ir_with_ctx(func, &[a, b], std::ptr::null_mut(), &[]) {
        Ok(IrRuntimeVal::I32(x)) => Ok(x),
        Err(InterpError::JavaThrow(thrown)) => Err(thrown),
        other => panic!("interp {}: unexpected {other:?}", func.name),
    }
}

fn jit_result<T>(result: Result<T, JitError>) -> Result<T, NativeThrow> {
    match result {
        Ok(value) => Ok(value),
        Err(JitError::JavaThrow(thrown)) => Err(thrown),
        Err(other) => panic!("native call failed: {other}"),
    }
}

type ScalarFn = extern "C" fn(*mut (), u64, u64, u64, u64, u64) -> u64;

fn object_scalar(loaded: &LoadedObject, symbol: &str) -> ScalarFn {
    let ptr = loaded.lookup_ptr(symbol).expect("exported scalar symbol");
    // SAFETY: the symbol was emitted by compile_scalar_batch_to_object
    // with the uniform scalar ABI; the loaded pages stay alive.
    unsafe { std::mem::transmute::<*const u8, ScalarFn>(ptr) }
}

#[test]
fn int_div_rem_match_jvms_on_interpreter_jit_and_object_code() {
    let compiler = CraneliftCompiler::new();
    let mut funcs = Vec::new();
    for is_div in [true, false] {
        funcs.push((is_div, binary_func(is_div, IrType::I32)));
    }
    let batch: Vec<(&str, &IrFunc, &[IrType])> = funcs
        .iter()
        .map(|(_, f)| (f.name.as_str(), f, [IrType::I32, IrType::I32].as_slice()))
        .collect();
    let object = AotObjectCompiler::new()
        .compile_scalar_batch_to_object("jvms_idiv", &batch)
        .expect("object compiles");
    // The throw exit resolves as a built-in runtime symbol.
    let loaded = LoadedObject::from_bytes(&object, &HookSymbolTable::new()).expect("object loads");

    for (idx, (is_div, func)) in funcs.iter().enumerate() {
        let is_div = *is_div;
        let scalar = compiler.compile_scalar(func, &[IrType::I32, IrType::I32]).expect("scalar");
        let with_ctx = compiler.compile_with_ctx(func, 2).expect("ctx signature");
        let object_fn = object_scalar(&loaded, &format!("mchyper_mod_{idx}_{}", func.name));
        for &(a, b, case) in INT_CASES {
            let want = int_expected(case, is_div);
            let label = format!("{} {a} {b}", func.name);
            assert_eq!(interp_i32(func, a, b), want, "interp {label}");
            let native = jit_result(scalar.call_native_jvalues(
                std::ptr::null_mut(),
                &[JValue::I32(a), JValue::I32(b)],
            ))
            .map(|v| match v {
                Some(JValue::I32(x)) => x,
                other => panic!("scalar {label}: {other:?}"),
            });
            assert_eq!(native, want, "jit scalar {label}");
            assert_eq!(
                jit_result(with_ctx.call_ctx_2(std::ptr::null_mut(), a, b)),
                want,
                "jit ctx {label}"
            );
            let words = (u64::from(a as u32), u64::from(b as u32));
            let object = run_native(|| object_fn(std::ptr::null_mut(), words.0, words.1, 0, 0, 0))
                .map(|raw| raw as u32 as i32);
            assert_eq!(object, want, "object {label}");

            let constant = constant_int_func(is_div, a, b);
            let legacy = compiler.compile_executable(&constant).expect("ctx-less signature");
            assert!(!legacy.has_ctx, "constant function keeps the ctx-less signature");
            assert_eq!(jit_result(legacy.call_i32()), want, "jit ctx-less {label}");
        }
    }
}

#[test]
fn long_div_rem_match_jvms_on_interpreter_jit_and_object_code() {
    let compiler = CraneliftCompiler::new();
    let funcs: Vec<(bool, IrFunc)> = [true, false]
        .into_iter()
        .map(|is_div| (is_div, binary_func(is_div, IrType::I64)))
        .collect();
    let batch: Vec<(&str, &IrFunc, &[IrType])> = funcs
        .iter()
        .map(|(_, f)| (f.name.as_str(), f, [IrType::I64, IrType::I64].as_slice()))
        .collect();
    let object = AotObjectCompiler::new()
        .compile_scalar_batch_to_object("jvms_ldiv", &batch)
        .expect("object compiles");
    let loaded = LoadedObject::from_bytes(&object, &HookSymbolTable::new()).expect("object loads");

    for (idx, (is_div, func)) in funcs.iter().enumerate() {
        let is_div = *is_div;
        let scalar = compiler.compile_scalar(func, &[IrType::I64, IrType::I64]).expect("scalar");
        let object_fn = object_scalar(&loaded, &format!("mchyper_mod_{idx}_{}", func.name));
        for &(a, b, case) in LONG_CASES {
            let want = long_expected(case, is_div);
            let label = format!("{} {a} {b}", func.name);
            assert_eq!(interp_i64(func, a, b), want, "interp {label}");
            let native = jit_result(scalar.call_native_jvalues(
                std::ptr::null_mut(),
                &[JValue::I64(a), JValue::I64(b)],
            ))
            .map(|v| match v {
                Some(JValue::I64(x)) => x,
                other => panic!("scalar {label}: {other:?}"),
            });
            assert_eq!(native, want, "jit scalar {label}");
            let object =
                run_native(|| object_fn(std::ptr::null_mut(), a as u64, b as u64, 0, 0, 0))
                    .map(|raw| raw as i64);
            assert_eq!(object, want, "object {label}");
        }
    }
}

#[derive(Default)]
struct Statics(BTreeMap<i32, i64>);

extern "C" fn record_put_static(user: *mut (), _obj: i32, field_cp: i32, val: i64) -> i64 {
    // SAFETY: tests pass a live `Statics` as `user`.
    unsafe { &mut *user.cast::<Statics>() }.0.insert(field_cp, val);
    0
}

extern "C" fn unused_field(_: *mut (), _: i32, _: i32, _: i64) -> i64 {
    unreachable!("only putstatic is exercised")
}
extern "C" fn unused_cp(_: *mut (), _: i32) -> i64 {
    unreachable!("only putstatic is exercised")
}
extern "C" fn unused_len(_: *mut (), _: i32) -> i32 {
    unreachable!("only putstatic is exercised")
}
extern "C" fn unused_get(_: *mut (), _: i32, _: i32, _: i32) -> i64 {
    unreachable!("only putstatic is exercised")
}
extern "C" fn unused_set(_: *mut (), _: i32, _: i32, _: i64, _: i32) -> i32 {
    unreachable!("only putstatic is exercised")
}
extern "C" fn unused_new_array(_: *mut (), _: i32, _: i32) -> i64 {
    unreachable!("only putstatic is exercised")
}
extern "C" fn unused_invoke(_: *mut (), _: i32, _: i32, _: i32, _: i64, _: i64, _: i64) -> i64 {
    unreachable!("only putstatic is exercised")
}

fn statics_ctx(statics: &mut Statics) -> FieldRuntimeCtx {
    FieldRuntimeCtx {
        user: std::ptr::from_mut(statics).cast(),
        get_field: unused_field,
        put_field: unused_field,
        get_static: unused_field,
        put_static: record_put_static,
        const_string: unused_cp,
        new_obj: unused_cp,
        array_len: unused_len,
        array_get: unused_get,
        array_set: unused_set,
        new_array: unused_new_array,
        invoke_method: unused_invoke,
    }
}

/// `putstatic #1 = 11; q = p0 / p1; putstatic #2 = q; return q`.
fn write_divide_write() -> IrFunc {
    let mut func = IrFunc::new("write_divide_write", IrType::I32, ShapeHash::new([5; 8]));
    func.add_block();
    let a = inst(&mut func, IrType::I32, IrOp::Param(0));
    let b = inst(&mut func, IrType::I32, IrOp::Param(1));
    let eleven = inst(&mut func, IrType::I32, IrOp::ConstI32(11));
    let put = |func: &mut IrFunc, val, field_cp| {
        let op = IrOp::PutStatic { val, field_cp };
        assert!(func.push_inst(0, IrInst::new(None, IrType::Void, op)));
    };
    put(&mut func, eleven, 1);
    let q = inst(&mut func, IrType::I32, IrOp::Div(a, b));
    put(&mut func, q, 2);
    assert!(func.push_inst(0, IrInst::new(None, IrType::Void, IrOp::Ret(q))));
    func
}

#[test]
fn division_throw_keeps_prior_writes_and_skips_later_ones() {
    let func = write_divide_write();
    let compiler = CraneliftCompiler::new();
    let scalar = compiler.compile_scalar(&func, &[IrType::I32, IrType::I32]).expect("scalar");
    let object = AotObjectCompiler::new()
        .compile_scalar_batch_to_object(
            "jvms_write_divide_write",
            &[(func.name.as_str(), &func, &[IrType::I32, IrType::I32])],
        )
        .expect("object compiles");
    let mut symbols = HookSymbolTable::new();
    symbols.insert(RT_PUT_STATIC, rt_put_static as *const u8);
    let loaded = LoadedObject::from_bytes(&object, &symbols).expect("object loads");
    let object_fn = object_scalar(&loaded, "mchyper_mod_0_write_divide_write");

    for (b, want, want_statics) in [
        (2, Ok(21), vec![(1, 11), (2, 21)]),
        (0, Err(THROWS), vec![(1, 11)]),
    ] {
        let want_statics: BTreeMap<i32, i64> = want_statics.into_iter().collect();

        let mut statics = Statics::default();
        let mut ctx = statics_ctx(&mut statics);
        let interp = match eval_ir_with_ctx(&func, &[42, b], std::ptr::from_mut(&mut ctx).cast(), &[])
        {
            Ok(IrRuntimeVal::I32(x)) => Ok(x),
            Err(InterpError::JavaThrow(thrown)) => Err(thrown),
            other => panic!("interp: {other:?}"),
        };
        assert_eq!(interp, want, "interp b={b}");
        assert_eq!(statics.0, want_statics, "interp statics b={b}");

        let mut statics = Statics::default();
        let mut ctx = statics_ctx(&mut statics);
        let native = jit_result(
            scalar.call_native_jvalues(std::ptr::from_mut(&mut ctx).cast(), &[
                JValue::I32(42),
                JValue::I32(b),
            ]),
        )
        .map(|v| match v {
            Some(JValue::I32(x)) => x,
            other => panic!("jit: {other:?}"),
        });
        assert_eq!(native, want, "jit b={b}");
        assert_eq!(statics.0, want_statics, "jit statics b={b}");

        let mut statics = Statics::default();
        let mut ctx = statics_ctx(&mut statics);
        let ctx_ptr: *mut () = std::ptr::from_mut(&mut ctx).cast();
        let object = run_native(|| object_fn(ctx_ptr, 42, u64::from(b as u32), 0, 0, 0))
            .map(|raw| raw as u32 as i32);
        assert_eq!(object, want, "object b={b}");
        assert_eq!(statics.0, want_statics, "object statics b={b}");
    }
}

#[test]
fn loaded_object_call_helpers_report_the_throw() {
    let func = binary_func(true, IrType::I32);
    let object = AotObjectCompiler::new()
        .compile_batch_to_object("jvms_helpers", &[(func.name.as_str(), &func, 2)])
        .expect("object compiles");
    let loaded = LoadedObject::from_bytes(&object, &HookSymbolTable::new()).expect("object loads");
    // SAFETY: the batch compiles `div` with the ctx + two i32 signature.
    let call = |a, b| unsafe { loaded.call_ctx_i32_arg2("mchyper_mod_0_div", std::ptr::null_mut(), a, b) };
    assert_eq!(call(i32::MIN, -1), Ok(i32::MIN));
    assert_eq!(call(9, 0), Err(ObjectLoadError::JavaThrow(THROWS)));
    // The pending throw is consumed: the next call is unaffected.
    assert_eq!(call(9, 3), Ok(3));
}

#[test]
fn optimizer_keeps_an_unused_division_that_can_throw() {
    // `int unused = p0 / p1; return p0;` still throws for p1 == 0.
    let mut func = IrFunc::new("dead_div", IrType::I32, ShapeHash::new([6; 8]));
    func.add_block();
    let a = inst(&mut func, IrType::I32, IrOp::Param(0));
    let b = inst(&mut func, IrType::I32, IrOp::Param(1));
    let _unused = inst(&mut func, IrType::I32, IrOp::Div(a, b));
    assert!(func.push_inst(0, IrInst::new(None, IrType::Void, IrOp::Ret(a))));
    let (optimized, _) = optimize_module(std::slice::from_ref(&func), &InlineConfig::default());
    let optimized = &optimized[0];
    assert!(
        optimized.blocks[0].insts.iter().any(|i| matches!(i.op, IrOp::Div(..))),
        "integer division survives dead-code elimination"
    );
    assert_eq!(interp_i32(optimized, 7, 0), Err(THROWS));
    assert_eq!(interp_i32(optimized, 7, 2), Ok(7));
    let native = CraneliftCompiler::new().compile_with_ctx(optimized, 2).expect("compiles");
    assert_eq!(jit_result(native.call_ctx_2(std::ptr::null_mut(), 7, 0)), Err(THROWS));
}

#[test]
fn nested_native_calls_keep_their_own_throw_state() {
    let compiler = CraneliftCompiler::new();
    let div = compiler.compile_with_ctx(&binary_func(true, IrType::I32), 2).expect("div");
    // An inner native call that throws must not leak into an outer one
    // that completes normally, and vice versa.
    let outer = run_native(|| {
        let inner = div.call_ctx_2(std::ptr::null_mut(), 1, 0);
        assert_eq!(inner, Err(JitError::JavaThrow(THROWS)));
        5
    });
    assert_eq!(outer, Ok(5));
    assert_eq!(div.call_ctx_2(std::ptr::null_mut(), 8, 2), Ok(4));
}
