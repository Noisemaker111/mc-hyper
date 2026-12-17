//! Structural IR optimizer over [`mchyper_ir::IrFunc`]: constant
//! folding, dead-code elimination, the F1 indexed-list rewrite, the
//! F2–F5 Server Map hook rewrite, and fail-closed Server Map binding.
//! Purely structural — no mod or class names are inspected.

use std::collections::{HashMap, HashSet};

use mchyper_ir::{IrFunc, IrOp, IrValue};

use crate::f2345;
use crate::f6_to_f12;
use crate::map_jsonl::ServerMapCorpus;
use crate::FixFamily;

pub use f2345::{
    HOOK_F2_DIRTY_WALK, HOOK_F3_COALESCE_NOTIFY, HOOK_F4_ROUTE_SLOT, HOOK_F5_SHOULD_POLL,
};
pub use f6_to_f12::{
    scalarize_ir_func, HOOK_F6_SCAN_SECTION, HOOK_F7_GRID_DELTA, HOOK_F8_TICK_BELTS,
    HOOK_F9_QUERY_AABB, HOOK_F10_PATH_STEP, HOOK_F11_MATCH_RECIPE, HOOK_F12_SCALARIZE,
};

/// Canonical F1 host hook: allocate an indexed list.
pub const HOOK_INDEXED_LIST_NEW: u32 = 101;
/// Canonical F1 host hook: append to an indexed list.
pub const HOOK_INDEXED_LIST_PUSH: u32 = 102;
/// Canonical F1 host hook: O(1) membership test on an indexed list.
pub const HOOK_INDEXED_LIST_CONTAINS: u32 = 103;
/// Canonical F1 host hook: O(1) index lookup on an indexed list.
pub const HOOK_INDEXED_LIST_INDEX_OF: u32 = 104;
/// Canonical F1 host hook: length of an indexed list.
pub const HOOK_INDEXED_LIST_LEN: u32 = 105;

/// Outcome counters for one [`optimize_func`] run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OptStats {
    pub constants_folded: usize,
    pub dead_insts_removed: usize,
    pub server_map_applied: Option<FixFamily>,
    /// List IR ops rewritten to `HOOK_INDEXED_LIST_*` host calls.
    pub f1_ops_rewritten: usize,
    /// `CallHost` hooks rewritten to canonical `HOOK_F2`..`HOOK_F5` ids.
    pub f2345_ops_rewritten: usize,
    /// `CallHost` hooks rewritten to canonical `HOOK_F6`..`HOOK_F12` ids.
    pub f6_to_f12_ops_rewritten: usize,
    /// Instructions removed by the F12 scalarization pass.
    pub f12_insts_removed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ConstVal {
    I32(i32),
    Bool(bool),
}

/// Every value an operation reads. Exhaustive over `IrOp` so a future
/// variant cannot silently lose its uses (which would let DCE drop a
/// live definition).
fn operands(op: &IrOp) -> Vec<IrValue> {
    match *op {
        IrOp::ConstBool(_)
        | IrOp::ConstI32(_)
        | IrOp::ConstI64(_)
        | IrOp::ConstF64(_)
        | IrOp::Param(_)
        | IrOp::Jump(_)
        | IrOp::ListNew
        | IrOp::ConstNull
        | IrOp::ConstString { .. }
        | IrOp::NewObj { .. }
        | IrOp::GetStatic { .. }
        | IrOp::RetVoid => Vec::new(),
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
        | IrOp::Ge(a, b)
        | IrOp::BitAnd(a, b)
        | IrOp::BitOr(a, b)
        | IrOp::BitXor(a, b)
        | IrOp::Shl(a, b)
        | IrOp::Shr(a, b)
        | IrOp::Ushr(a, b)
        | IrOp::FAdd(a, b)
        | IrOp::FSub(a, b)
        | IrOp::FMul(a, b)
        | IrOp::FDiv(a, b)
        | IrOp::CmpThreeWay(a, b, _) => vec![a, b],
        IrOp::ArrayLen(a)
        | IrOp::ListLen(a)
        | IrOp::Ret(a)
        | IrOp::Neg(a)
        | IrOp::FNeg(a)
        | IrOp::CastI32ToI64(a)
        | IrOp::CastI64ToI32(a)
        | IrOp::CastI32ToF64(a)
        | IrOp::CastI64ToF64(a)
        | IrOp::CastF64ToI32(a)
        | IrOp::CastF64ToI64(a)
        | IrOp::TruncByte(a)
        | IrOp::TruncChar(a)
        | IrOp::TruncShort(a) => vec![a],
        IrOp::GetField { obj, .. } | IrOp::PutStatic { val: obj, .. } => vec![obj],
        IrOp::PutField { obj, val, .. } => vec![obj, val],
        IrOp::ArrayGet { arr, idx } => vec![arr, idx],
        IrOp::ArraySet { arr, idx, val } => vec![arr, idx, val],
        IrOp::NewArray { len, .. } => vec![len],
        IrOp::InvokeMethod { arg0, arg1, arg2, .. } => {
            let mut out = Vec::new();
            if let Some(v) = arg0 {
                out.push(v);
            }
            if let Some(v) = arg1 {
                out.push(v);
            }
            if let Some(v) = arg2 {
                out.push(v);
            }
            out
        }
        IrOp::BranchIf { cond, .. } => vec![cond],
        IrOp::ListPush { list, elem }
        | IrOp::ListContains { list, elem }
        | IrOp::ListIndexOf { list, elem } => vec![list, elem],
        IrOp::CallHost { arg0, arg1, .. } => {
            let mut out = Vec::new();
            if let Some(v) = arg0 {
                out.push(v);
            }
            if let Some(v) = arg1 {
                out.push(v);
            }
            out
        }
    }
}

/// Whether an operation has no side effects and can be dropped when
/// its result is unused. `ListPush`, `ListNew`, `CallHost`, and all
/// terminators are never pure.
fn is_pure(op: &IrOp) -> bool {
    matches!(
        op,
        IrOp::ConstBool(_)
            | IrOp::ConstI32(_)
            | IrOp::ConstI64(_)
            | IrOp::ConstF64(_)
            | IrOp::Param(_)
            | IrOp::Add(..)
            | IrOp::Sub(..)
            | IrOp::Mul(..)
            | IrOp::Div(..)
            | IrOp::Rem(..)
            | IrOp::Eq(..)
            | IrOp::Ne(..)
            | IrOp::Lt(..)
            | IrOp::Le(..)
            | IrOp::Gt(..)
            | IrOp::Ge(..)
            | IrOp::BitAnd(..)
            | IrOp::BitOr(..)
            | IrOp::BitXor(..)
            | IrOp::Shl(..)
            | IrOp::Shr(..)
            | IrOp::Ushr(..)
            | IrOp::Neg(_)
            | IrOp::FAdd(..)
            | IrOp::FSub(..)
            | IrOp::FMul(..)
            | IrOp::FDiv(..)
            | IrOp::FNeg(_)
            | IrOp::CastI32ToI64(_)
            | IrOp::CastI64ToI32(_)
            | IrOp::CastI32ToF64(_)
            | IrOp::CastI64ToF64(_)
            | IrOp::CastF64ToI32(_)
            | IrOp::CastF64ToI64(_)
            | IrOp::TruncByte(_)
            | IrOp::TruncChar(_)
            | IrOp::TruncShort(_)
            | IrOp::CmpThreeWay(..)
            | IrOp::ListContains { .. }
            | IrOp::ListIndexOf { .. }
            | IrOp::ListLen(_)
    )
}

/// Pass 1: fold arithmetic and comparisons over known constants
/// (wrapping `i32` arithmetic, matching `IrOp` semantics; division
/// and remainder by zero are never folded), propagating constants
/// across sequential instructions in layout order.
fn fold_constants(func: &mut IrFunc) -> usize {
    let mut env: HashMap<IrValue, ConstVal> = HashMap::new();
    let mut folded = 0usize;
    for block in &mut func.blocks {
        for inst in &mut block.insts {
            match inst.op {
                IrOp::ConstI32(v) => {
                    if let Some(r) = inst.result {
                        env.insert(r, ConstVal::I32(v));
                    }
                }
                IrOp::ConstBool(v) => {
                    if let Some(r) = inst.result {
                        env.insert(r, ConstVal::Bool(v));
                    }
                }
                IrOp::Add(a, b)
                | IrOp::Sub(a, b)
                | IrOp::Mul(a, b)
                | IrOp::Div(a, b)
                | IrOp::Rem(a, b) => {
                    let both = match (env.get(&a), env.get(&b)) {
                        (Some(ConstVal::I32(x)), Some(ConstVal::I32(y))) => Some((*x, *y)),
                        _ => None,
                    };
                    let value = both.and_then(|(x, y)| match inst.op {
                        IrOp::Add(..) => Some(x.wrapping_add(y)),
                        IrOp::Sub(..) => Some(x.wrapping_sub(y)),
                        IrOp::Mul(..) => Some(x.wrapping_mul(y)),
                        IrOp::Div(..) => (y != 0).then(|| x.wrapping_div(y)),
                        _ => (y != 0).then(|| x.wrapping_rem(y)),
                    });
                    match value {
                        Some(v) => {
                            inst.op = IrOp::ConstI32(v);
                            if let Some(r) = inst.result {
                                env.insert(r, ConstVal::I32(v));
                            }
                            folded += 1;
                        }
                        None => {
                            if let Some(r) = inst.result {
                                env.remove(&r);
                            }
                        }
                    }
                }
                IrOp::Eq(a, b)
                | IrOp::Ne(a, b)
                | IrOp::Lt(a, b)
                | IrOp::Le(a, b)
                | IrOp::Gt(a, b)
                | IrOp::Ge(a, b) => {
                    let value = match (env.get(&a), env.get(&b)) {
                        (Some(ConstVal::I32(x)), Some(ConstVal::I32(y))) => Some(match inst.op {
                            IrOp::Eq(..) => x == y,
                            IrOp::Ne(..) => x != y,
                            IrOp::Lt(..) => x < y,
                            IrOp::Le(..) => x <= y,
                            IrOp::Gt(..) => x > y,
                            _ => x >= y,
                        }),
                        (Some(ConstVal::Bool(x)), Some(ConstVal::Bool(y))) => match inst.op {
                            IrOp::Eq(..) => Some(x == y),
                            IrOp::Ne(..) => Some(x != y),
                            _ => None,
                        },
                        _ => None,
                    };
                    match value {
                        Some(v) => {
                            inst.op = IrOp::ConstBool(v);
                            if let Some(r) = inst.result {
                                env.insert(r, ConstVal::Bool(v));
                            }
                            folded += 1;
                        }
                        None => {
                            if let Some(r) = inst.result {
                                env.remove(&r);
                            }
                        }
                    }
                }
                _ => {
                    if let Some(r) = inst.result {
                        env.remove(&r);
                    }
                }
            }
        }
    }
    folded
}

/// Pass 2: remove unused pure value-defining instructions, iterated to
/// a fixpoint so chains of newly-dead operands cascade away.
fn eliminate_dead(func: &mut IrFunc) -> usize {
    let mut removed = 0usize;
    loop {
        let mut used: HashSet<IrValue> = HashSet::new();
        for block in &func.blocks {
            for inst in &block.insts {
                if !is_pure(&inst.op) {
                    used.extend(operands(&inst.op));
                }
            }
        }
        // Operands of surviving pure instructions are used too.
        // Propagate to a fixpoint: a single layout-order pass drops
        // the leaves of pure chains deeper than one intermediate
        // (common in loop bodies), breaking otherwise-valid IR.
        loop {
            let mut grew = false;
            for block in &func.blocks {
                for inst in &block.insts {
                    if is_pure(&inst.op)
                        && let Some(r) = inst.result
                        && used.contains(&r)
                    {
                        for operand in operands(&inst.op) {
                            if used.insert(operand) {
                                grew = true;
                            }
                        }
                    }
                }
            }
            if !grew {
                break;
            }
        }
        let mut changed = false;
        for block in &mut func.blocks {
            let before = block.insts.len();
            block.insts.retain(|inst| {
                let dead = is_pure(&inst.op)
                    && inst.result.is_some_and(|r| !used.contains(&r));
                !dead
            });
            let n = before - block.insts.len();
            if n > 0 {
                changed = true;
                removed += n;
            }
        }
        if !changed {
            break;
        }
    }
    removed
}

/// The `ListNew` handles exercised by the structural F1 pattern: a
/// back-edge (`Jump`/`BranchIf` to an earlier or self block, i.e. a
/// loop) whose region — header through back-edge latch in layout
/// order — membership-tests (`ListContains`/`ListIndexOf`) a list
/// that is also appended to (`ListPush`) somewhere in the function.
fn structural_f1_lists(func: &IrFunc) -> HashSet<IrValue> {
    let layout: HashMap<u32, usize> = func
        .blocks
        .iter()
        .enumerate()
        .map(|(idx, block)| (block.id, idx))
        .collect();
    let mut loop_blocks: HashSet<u32> = HashSet::new();
    for (idx, block) in func.blocks.iter().enumerate() {
        for inst in &block.insts {
            let mut targets: Vec<u32> = Vec::new();
            match inst.op {
                IrOp::Jump(target) => targets.push(target),
                IrOp::BranchIf {
                    then_block,
                    else_block,
                    ..
                } => targets.extend([then_block, else_block]),
                _ => {}
            }
            for target in targets {
                if target <= block.id
                    && let Some(&target_idx) = layout.get(&target)
                    && target_idx <= idx
                {
                    for region in &func.blocks[target_idx..=idx] {
                        loop_blocks.insert(region.id);
                    }
                }
            }
        }
    }
    if loop_blocks.is_empty() {
        return HashSet::new();
    }

    let mut new_lists: HashSet<IrValue> = HashSet::new();
    let mut pushed: HashSet<IrValue> = HashSet::new();
    let mut tested_in_loop: HashSet<IrValue> = HashSet::new();
    for block in &func.blocks {
        for inst in &block.insts {
            match inst.op {
                IrOp::ListNew => {
                    if let Some(r) = inst.result {
                        new_lists.insert(r);
                    }
                }
                IrOp::ListPush { list, .. } => {
                    pushed.insert(list);
                }
                IrOp::ListContains { list, .. } | IrOp::ListIndexOf { list, .. }
                    if loop_blocks.contains(&block.id) =>
                {
                    tested_in_loop.insert(list);
                }
                _ => {}
            }
        }
    }
    new_lists.intersection(&pushed).copied().collect::<HashSet<_>>()
        .intersection(&tested_in_loop)
        .copied()
        .collect()
}

/// Whether `func` exhibits the structural F1 visited-list loop: a
/// back-edge loop that membership-tests a `ListNew` list which also
/// receives `ListPush`. Purely CFG/IR-structural.
pub fn structural_f1_candidate(func: &IrFunc) -> bool {
    !structural_f1_lists(func).is_empty()
}

/// Rewrites list ops on F1 candidate lists into canonical indexed
/// host hooks (101–105), preserving each instruction's result and
/// type, so the rewritten function still verifies. Triggers when the
/// Server Map proves the function's shape as `F1IndexedList`, or
/// when the structural visited-list loop pattern matches. Returns
/// the number of ops rewritten.
pub fn rewrite_f1_indexed_lists(func: &mut IrFunc, corpus: &ServerMapCorpus) -> usize {
    let from_map = corpus
        .lookup(&func.shape)
        .is_some_and(|row| row.family == FixFamily::F1IndexedList);
    let candidates: HashSet<IrValue> = if from_map {
        func.blocks
            .iter()
            .flat_map(|block| block.insts.iter())
            .filter(|inst| inst.op == IrOp::ListNew)
            .filter_map(|inst| inst.result)
            .collect()
    } else {
        structural_f1_lists(func)
    };
    if candidates.is_empty() {
        return 0;
    }
    let mut rewritten = 0usize;
    for block in &mut func.blocks {
        for inst in &mut block.insts {
            let new_op = match inst.op {
                IrOp::ListNew
                    if inst.result.is_some_and(|r| candidates.contains(&r)) =>
                {
                    IrOp::CallHost {
                        hook_id: HOOK_INDEXED_LIST_NEW,
                        arg0: None,
                        arg1: None,
                    }
                }
                IrOp::ListPush { list, elem } if candidates.contains(&list) => IrOp::CallHost {
                    hook_id: HOOK_INDEXED_LIST_PUSH,
                    arg0: Some(list),
                    arg1: Some(elem),
                },
                IrOp::ListContains { list, elem } if candidates.contains(&list) => {
                    IrOp::CallHost {
                        hook_id: HOOK_INDEXED_LIST_CONTAINS,
                        arg0: Some(list),
                        arg1: Some(elem),
                    }
                }
                IrOp::ListIndexOf { list, elem } if candidates.contains(&list) => {
                    IrOp::CallHost {
                        hook_id: HOOK_INDEXED_LIST_INDEX_OF,
                        arg0: Some(list),
                        arg1: Some(elem),
                    }
                }
                IrOp::ListLen(list) if candidates.contains(&list) => IrOp::CallHost {
                    hook_id: HOOK_INDEXED_LIST_LEN,
                    arg0: Some(list),
                    arg1: None,
                },
                op => op,
            };
            if new_op != inst.op {
                inst.op = new_op;
                rewritten += 1;
            }
        }
    }
    rewritten
}

/// Rewrites structural `CallHost` hooks to the canonical F2–F5 hook
/// ids when the Server Map proves `func`'s shape under an enabled
/// `F2Worklist`/`F3NotifyCoalesce`/`F4SlotScan`/`F5SleepOnUnchanged`
/// row. Already-canonical F1 hooks (101–105) are left untouched.
/// Returns the number of hooks rewritten.
pub fn rewrite_f2345_server_map_hooks(func: &mut IrFunc, corpus: &ServerMapCorpus) -> usize {
    let Some(row) = corpus.lookup(&func.shape) else {
        return 0;
    };
    let hook = match row.family {
        FixFamily::F2Worklist => f2345::HOOK_F2_DIRTY_WALK,
        FixFamily::F3NotifyCoalesce => f2345::HOOK_F3_COALESCE_NOTIFY,
        FixFamily::F4SlotScan => f2345::HOOK_F4_ROUTE_SLOT,
        FixFamily::F5SleepOnUnchanged => f2345::HOOK_F5_SHOULD_POLL,
        _ => return 0,
    };
    let mut rewritten = 0usize;
    for block in &mut func.blocks {
        for inst in &mut block.insts {
            if let IrOp::CallHost {
                hook_id,
                arg0,
                arg1,
            } = inst.op
                && hook_id != hook
                && !(HOOK_INDEXED_LIST_NEW..=HOOK_INDEXED_LIST_LEN).contains(&hook_id)
            {
                inst.op = IrOp::CallHost {
                    hook_id: hook,
                    arg0,
                    arg1,
                };
                rewritten += 1;
            }
        }
    }
    rewritten
}

/// Rewrites structural `CallHost` hooks to the canonical F6–F12 hook
/// ids (406–412) when the Server Map proves `func`'s shape under an
/// enabled `F6SectionBitmask`..`F12Scalarize` row. Already-canonical
/// F1 (101–105) and F2–F5 (402–405) hooks are left untouched.
/// Returns the number of hooks rewritten.
pub fn rewrite_f6_to_f12_server_map_hooks(func: &mut IrFunc, corpus: &ServerMapCorpus) -> usize {
    let Some(row) = corpus.lookup(&func.shape) else {
        return 0;
    };
    let hook = match row.family {
        FixFamily::F6SectionBitmask => f6_to_f12::HOOK_F6_SCAN_SECTION,
        FixFamily::F7StorageDelta => f6_to_f12::HOOK_F7_GRID_DELTA,
        FixFamily::F8SoaKinetic => f6_to_f12::HOOK_F8_TICK_BELTS,
        FixFamily::F9SpatialGrid => f6_to_f12::HOOK_F9_QUERY_AABB,
        FixFamily::F10PathBackoff => f6_to_f12::HOOK_F10_PATH_STEP,
        FixFamily::F11RecipeIndex => f6_to_f12::HOOK_F11_MATCH_RECIPE,
        FixFamily::F12Scalarize => f6_to_f12::HOOK_F12_SCALARIZE,
        _ => return 0,
    };
    let mut rewritten = 0usize;
    for block in &mut func.blocks {
        for inst in &mut block.insts {
            if let IrOp::CallHost {
                hook_id,
                arg0,
                arg1,
            } = inst.op
                && hook_id != hook
                && !(HOOK_INDEXED_LIST_NEW..=HOOK_INDEXED_LIST_LEN).contains(&hook_id)
                && !(f2345::HOOK_F2_DIRTY_WALK..=f2345::HOOK_F5_SHOULD_POLL).contains(&hook_id)
                && !(HOOK_F6_SCAN_SECTION..=HOOK_F12_SCALARIZE).contains(&hook_id)
            {
                inst.op = IrOp::CallHost {
                    hook_id: hook,
                    arg0,
                    arg1,
                };
                rewritten += 1;
            }
        }
    }
    rewritten
}

/// Runs constant folding, the F1 indexed-list rewrite, the F2–F5 and
/// F6–F12 Server Map hook rewrites, dead-code elimination, and the
/// F12 scalarization pass, then fail-closed Server Map binding on a
/// clone of `func`. A structural F1 rewrite binds `F1IndexedList`
/// even with no corpus row; F12 scalarization is structural and runs
/// regardless of corpus binding.
pub fn optimize_func(func: &IrFunc, corpus: &ServerMapCorpus) -> (IrFunc, OptStats) {
    let mut out = func.clone();
    let constants_folded = fold_constants(&mut out);
    let f1_ops_rewritten = rewrite_f1_indexed_lists(&mut out, corpus);
    let f2345_ops_rewritten = rewrite_f2345_server_map_hooks(&mut out, corpus);
    let f6_to_f12_ops_rewritten = rewrite_f6_to_f12_server_map_hooks(&mut out, corpus);
    let dead_insts_removed = eliminate_dead(&mut out);
    let f12_insts_removed = scalarize_ir_func(&mut out);
    let server_map_applied = corpus
        .lookup(&func.shape)
        .map(|row| row.family)
        .or((f1_ops_rewritten > 0).then_some(FixFamily::F1IndexedList));
    (
        out,
        OptStats {
            constants_folded,
            dead_insts_removed,
            server_map_applied,
            f1_ops_rewritten,
            f2345_ops_rewritten,
            f6_to_f12_ops_rewritten,
            f12_insts_removed,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_jsonl::parse_shape_hash_hex;
    use mchyper_ir::{IrInst, IrOp, IrType, ShapeHash};

    fn build(shape: ShapeHash) -> IrFunc {
        let mut func = IrFunc::new("f", IrType::I32, shape);
        let entry = func.add_block();
        let a = func.alloc_value();
        let b = func.alloc_value();
        let prod = func.alloc_value();
        assert!(func.push_inst(entry, IrInst::new(Some(a), IrType::I32, IrOp::ConstI32(7))));
        assert!(func.push_inst(entry, IrInst::new(Some(b), IrType::I32, IrOp::ConstI32(6))));
        assert!(func.push_inst(entry, IrInst::new(Some(prod), IrType::I32, IrOp::Mul(a, b))));
        assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(prod))));
        func
    }

    #[test]
    fn folds_and_binds_only_on_matching_enabled_shape() {
        let shape = parse_shape_hash_hex("1122334455667788").expect("hex");
        let corpus = ServerMapCorpus::from_jsonl(
            "{\"status\":\"fixed\",\"finder\":\"F1\",\"where\":{\"shapeHash\":\"1122334455667788\"}}",
        )
        .expect("corpus");
        let (out, stats) = optimize_func(&build(shape), &corpus);
        assert_eq!(stats.constants_folded, 1);
        assert_eq!(stats.server_map_applied, Some(FixFamily::F1IndexedList));
        let ret = out.blocks[0].insts.last().expect("ret");
        assert!(matches!(ret.op, IrOp::Ret(_)));
        let (_, other_stats) = optimize_func(&build(ShapeHash::ZERO), &corpus);
        assert_eq!(other_stats.server_map_applied, None);
    }

    #[test]
    fn folds_div_rem_comparisons_and_skips_division_by_zero() {
        let mut func = IrFunc::new("f", IrType::I32, ShapeHash::new([5; 8]));
        let entry = func.add_block();
        let a = func.alloc_value();
        let b = func.alloc_value();
        let q = func.alloc_value();
        let r = func.alloc_value();
        let zero = func.alloc_value();
        let bad = func.alloc_value();
        let lt = func.alloc_value();
        assert!(func.push_inst(entry, IrInst::new(Some(a), IrType::I32, IrOp::ConstI32(17))));
        assert!(func.push_inst(entry, IrInst::new(Some(b), IrType::I32, IrOp::ConstI32(5))));
        assert!(func.push_inst(entry, IrInst::new(Some(q), IrType::I32, IrOp::Div(a, b))));
        assert!(func.push_inst(entry, IrInst::new(Some(r), IrType::I32, IrOp::Rem(a, b))));
        assert!(func.push_inst(entry, IrInst::new(Some(zero), IrType::I32, IrOp::ConstI32(0))));
        assert!(func.push_inst(entry, IrInst::new(Some(bad), IrType::I32, IrOp::Div(a, zero))));
        assert!(func.push_inst(entry, IrInst::new(Some(lt), IrType::Bool, IrOp::Lt(q, b))));
        assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(r))));
        let (out, stats) = optimize_func(&func, &ServerMapCorpus::default());
        assert_eq!(stats.constants_folded, 3, "div, rem, lt folded; div-by-zero kept");
        let ops: Vec<IrOp> = out.blocks[0].insts.iter().map(|i| i.op).collect();
        // The div/comparison results feed nothing live, so DCE drops
        // them after folding; the fold count above proves 17/5, 17%5,
        // and 3<5 folded while div-by-zero did not.
        assert!(ops.contains(&IrOp::ConstI32(2)), "17%5 folds and survives as return: {ops:?}");
        assert_eq!(mchyper_ir::verify_func(&out), Ok(()));
    }

    #[test]
    fn straight_line_list_ops_are_not_structural_candidates() {
        let mut func = IrFunc::new("f", IrType::Bool, ShapeHash::new([6; 8]));
        let entry = func.add_block();
        let elem = func.alloc_value();
        let list = func.alloc_value();
        let pushed = func.alloc_value();
        let found = func.alloc_value();
        assert!(func.push_inst(entry, IrInst::new(Some(elem), IrType::I32, IrOp::ConstI32(1))));
        assert!(func.push_inst(entry, IrInst::new(Some(list), IrType::Ref, IrOp::ListNew)));
        assert!(func.push_inst(
            entry,
            IrInst::new(Some(pushed), IrType::Bool, IrOp::ListPush { list, elem })
        ));
        assert!(func.push_inst(
            entry,
            IrInst::new(Some(found), IrType::Bool, IrOp::ListContains { list, elem })
        ));
        assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(found))));
        assert!(!structural_f1_candidate(&func));
        let (out, stats) = optimize_func(&func, &ServerMapCorpus::default());
        assert_eq!(stats.f1_ops_rewritten, 0);
        assert_eq!(stats.server_map_applied, None);
        assert!(out.blocks[0].insts.iter().any(|i| i.op == IrOp::ListNew));
        assert_eq!(mchyper_ir::verify_func(&out), Ok(()));
    }
}
