mod borrowing;
mod flow;
mod ir;
mod thir;
mod types;

pub(crate) use borrowing::writes;
pub(crate) use flow::{flow, statement_flow, value_flow};
pub(crate) use ir::{
    Argument, ArmReach, Call, ComparisonOp, Cursor, ForSource, Function, FunctionId, IndexRead,
    IndexUpdate, IndexedWrite, IntegerOp, LocalId, Match, MatchArm, OutputMode, OutputValue,
    Pattern, Program, Projection, Reader, Relation, SequenceTarget, Statement, Type, Value,
};
#[cfg(test)]
pub(crate) use thir::analyze;
pub(crate) use thir::lower;

// Independent budgets keep recursive type growth bounded in each compiler pass.
// Function signatures, equality helpers and aggregate layouts have separate caches.
pub(crate) const MAX_SPECIALIZATIONS: usize = 256;
