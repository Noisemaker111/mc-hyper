//! Structural IR optimizer over [`mchyper_ir::IrFunc`]: constant
//! folding, dead-code elimination, and fail-closed Server Map binding.
//! Purely structural — no mod or class names are inspected.

use std::collections::{HashMap, HashSet};

use mchyper_ir::{IrFunc, IrOp, IrValue};

use crate::map_jsonl::ServerMapCorpus;
use crate::FixFamily;

/// Outcome counters for one [`optimize_func`] run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OptStats {
    pub constants_folded: usize,
    pub dead_insts_removed: usize,
    pub server_map_applied: Option<FixFamily>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ConstVal {
    I32(i32),
    Bool(bool),
}

fn operands(op: &IrOp) -> Vec<IrValue> {
    #[allow(unreachable_patterns)]
    match op {
        IrOp::Add(a, b) | IrOp::Sub(a, b) | IrOp::Mul(a, b) | IrOp::Eq(a, b) => vec![*a, *b],
        IrOp::Ret(a) => vec![*a],
        IrOp::ConstBool(_) | IrOp::ConstI32(_) => vec![],
        _ => vec![],
    }
}

#[allow(clippy::match_like_matches_macro)]
fn is_pure(op: &IrOp) -> bool {
    #[allow(unreachable_patterns)]
    match op {
        IrOp::ConstBool(_)
        | IrOp::ConstI32(_)
        | IrOp::Add(..)
        | IrOp::Sub(..)
        | IrOp::Mul(..)
        | IrOp::Eq(..) => true,
        _ => false,
    }
}

/// Pass 1: fold `Add`/`Sub`/`Mul`/`Eq` over known constants (wrapping
/// `i32` arithmetic, matching `IrOp` semantics), propagating constants
/// across sequential instructions in layout order.
fn fold_constants(func: &mut IrFunc) -> usize {
    let mut env: HashMap<IrValue, ConstVal> = HashMap::new();
    let mut folded = 0usize;
    for block in &mut func.blocks {
        for inst in &mut block.insts {
            #[allow(unreachable_patterns)]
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
                IrOp::Add(a, b) | IrOp::Sub(a, b) | IrOp::Mul(a, b) => {
                    let both = match (env.get(&a), env.get(&b)) {
                        (Some(ConstVal::I32(x)), Some(ConstVal::I32(y))) => Some((*x, *y)),
                        _ => None,
                    };
                    match both {
                        Some((x, y)) => {
                            let v = match inst.op {
                                IrOp::Add(..) => x.wrapping_add(y),
                                IrOp::Sub(..) => x.wrapping_sub(y),
                                _ => x.wrapping_mul(y),
                            };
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
                IrOp::Eq(a, b) => {
                    let eq = match (env.get(&a), env.get(&b)) {
                        (Some(ConstVal::I32(x)), Some(ConstVal::I32(y))) => Some(x == y),
                        (Some(ConstVal::Bool(x)), Some(ConstVal::Bool(y))) => Some(x == y),
                        _ => None,
                    };
                    match eq {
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
        for block in &func.blocks {
            for inst in &block.insts {
                if is_pure(&inst.op)
                    && let Some(r) = inst.result
                    && used.contains(&r)
                {
                    used.extend(operands(&inst.op));
                }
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

/// Runs constant folding, dead-code elimination, then fail-closed
/// Server Map binding on a clone of `func`.
pub fn optimize_func(func: &IrFunc, corpus: &ServerMapCorpus) -> (IrFunc, OptStats) {
    let mut out = func.clone();
    let constants_folded = fold_constants(&mut out);
    let dead_insts_removed = eliminate_dead(&mut out);
    let server_map_applied = corpus.lookup(&func.shape).map(|row| row.family);
    (
        out,
        OptStats {
            constants_folded,
            dead_insts_removed,
            server_map_applied,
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
}
