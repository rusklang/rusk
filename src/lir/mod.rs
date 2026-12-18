mod control_flow;
mod effects;
mod integer_output;
mod ir;
mod lower;
mod optimize;
mod reachability;
mod validate;

pub(crate) use ir::{
    BasicBlock, BinaryOp, BlockId, CallArgument, CharOperand, CheckedOp, Function, FunctionId,
    LocalId, Operand, Operation, PathStep, Program, RuntimeError, SequencePath, Terminator, Type,
};
pub(crate) use lower::lower;
