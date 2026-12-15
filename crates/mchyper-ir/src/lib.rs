//! A minimal typed IR skeleton for MC Hyper: SSA-style values, basic
//! blocks, and functions keyed by the structural shape hash of the method
//! they were lifted from. This is the contract the AOT crate consumes;
//! op semantics grow wave by wave, but the types are stable from day one.

pub use mchyper_core::ShapeHash;

/// The type of an IR value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IrType {
    /// No value.
    #[default]
    Void,
    /// Boolean.
    Bool,
    /// 32-bit integer (Minecraft's workhorse coordinate/id type).
    I32,
    /// 64-bit integer.
    I64,
    /// 64-bit float.
    F64,
    /// An opaque reference/handle to a JVM-side object.
    Ref,
}

/// An SSA value identifier, unique within its function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct IrValue(u32);

impl IrValue {
    /// Creates a value id from a raw index.
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The raw index.
    pub const fn get(&self) -> u32 {
        self.0
    }
}

/// One IR operation. Variants carry their operands explicitly; an
/// instruction's result (if any) lives on [`IrInst`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrOp {
    /// A constant boolean.
    ConstBool(bool),
    /// A constant 32-bit integer.
    ConstI32(i32),
    /// `a + b` (32-bit, wrapping at the IR level).
    Add(IrValue, IrValue),
    /// `a - b` (32-bit).
    Sub(IrValue, IrValue),
    /// `a * b` (32-bit).
    Mul(IrValue, IrValue),
    /// `a == b`.
    Eq(IrValue, IrValue),
    /// Return the operand from the function.
    Ret(IrValue),
}

/// One IR instruction: an optional SSA result, its type, and its operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IrInst {
    /// The value this instruction defines, if any (`None` for `Ret`).
    pub result: Option<IrValue>,
    /// The result type (`Void` iff `result` is `None`).
    pub ty: IrType,
    /// The operation being performed.
    pub op: IrOp,
}

impl IrInst {
    /// Creates an instruction.
    pub const fn new(result: Option<IrValue>, ty: IrType, op: IrOp) -> Self {
        Self { result, ty, op }
    }
}

/// A basic block: a straight-line instruction sequence with an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrBlock {
    /// Block id, unique within its function.
    pub id: u32,
    /// Instructions in execution order.
    pub insts: Vec<IrInst>,
}

impl IrBlock {
    /// Creates an empty block.
    pub fn new(id: u32) -> Self {
        Self {
            id,
            insts: Vec::new(),
        }
    }
}

/// An IR function lifted from one structurally matched method. The
/// [`ShapeHash`] pins which original shape this function stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrFunc {
    /// Function name (diagnostics only; matching is by shape, never name).
    pub name: String,
    /// Return type.
    pub ret: IrType,
    /// Structural hash of the source method's shape.
    pub shape: ShapeHash,
    /// Basic blocks in layout order; block 0 is the entry block.
    pub blocks: Vec<IrBlock>,
    next_value: u32,
}

impl IrFunc {
    /// Creates an empty function with no blocks.
    pub fn new(name: impl Into<String>, ret: IrType, shape: ShapeHash) -> Self {
        Self {
            name: name.into(),
            ret,
            shape,
            blocks: Vec::new(),
            next_value: 0,
        }
    }

    /// Allocates the next SSA value id.
    pub fn alloc_value(&mut self) -> IrValue {
        let value = IrValue(self.next_value);
        self.next_value += 1;
        value
    }

    /// How many values have been allocated so far.
    pub const fn value_count(&self) -> u32 {
        self.next_value
    }

    /// Appends a new empty block and returns its id.
    pub fn add_block(&mut self) -> u32 {
        let id = u32::try_from(self.blocks.len()).unwrap_or(u32::MAX);
        self.blocks.push(IrBlock::new(id));
        id
    }

    /// Appends an instruction to the named block. Returns `false` (and
    /// changes nothing) when no block has that id.
    pub fn push_inst(&mut self, block_id: u32, inst: IrInst) -> bool {
        match self.blocks.iter_mut().find(|b| b.id == block_id) {
            Some(block) => {
                block.insts.push(inst);
                true
            }
            None => false,
        }
    }

    /// Total instruction count across all blocks.
    pub fn inst_count(&self) -> usize {
        self.blocks.iter().map(|b| b.insts.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_func() -> IrFunc {
        let mut func = IrFunc::new("add", IrType::I32, ShapeHash::new([9; 8]));
        let entry = func.add_block();
        let a = func.alloc_value();
        let b = func.alloc_value();
        let sum = func.alloc_value();
        assert!(func.push_inst(entry, IrInst::new(Some(a), IrType::I32, IrOp::ConstI32(2))));
        assert!(func.push_inst(entry, IrInst::new(Some(b), IrType::I32, IrOp::ConstI32(3))));
        assert!(func.push_inst(entry, IrInst::new(Some(sum), IrType::I32, IrOp::Add(a, b))));
        assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(sum))));
        func
    }

    #[test]
    fn func_allocates_monotonic_value_ids() {
        let func = sample_func();
        assert_eq!(func.value_count(), 3);
        assert_eq!(func.blocks[0].insts[2].result, Some(IrValue::new(2)));
    }

    #[test]
    fn func_counts_blocks_and_instructions() {
        let func = sample_func();
        assert_eq!(func.blocks.len(), 1);
        assert_eq!(func.blocks[0].id, 0);
        assert_eq!(func.inst_count(), 4);
        assert_eq!(func.ret, IrType::I32);
        assert_eq!(func.shape, ShapeHash::new([9; 8]));
    }

    #[test]
    fn push_inst_to_unknown_block_is_rejected_without_mutation() {
        let mut func = sample_func();
        let before = func.inst_count();
        assert!(!func.push_inst(
            99,
            IrInst::new(None, IrType::Void, IrOp::Ret(IrValue::new(0)))
        ));
        assert_eq!(func.inst_count(), before);
    }

    #[test]
    fn op_and_type_equality_is_structural() {
        assert_eq!(
            IrOp::Add(IrValue::new(1), IrValue::new(2)),
            IrOp::Add(IrValue::new(1), IrValue::new(2))
        );
        assert_ne!(IrType::I32, IrType::I64);
        assert_eq!(IrType::default(), IrType::Void);
    }
}
