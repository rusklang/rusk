mod borrowing;
mod flow;
mod ir;
mod lower;
mod types;

pub(crate) use borrowing::writes;
pub(crate) use flow::{flow, statement_flow, value_flow};
pub(crate) use ir::{
    Argument, Call, ComparisonOp, ComparisonResult, ForSource, Function, FunctionId, IndexUpdate,
    IntegerOp, LocalId, Match, MatchArm, OutputMode, OutputValue, Pattern, Program, Projection,
    Reader, Relation, SequenceTarget, Statement, Type, Value,
};
pub(crate) use lower::lower;

// Independent budgets keep recursive type growth bounded in each compiler pass.
// Function signatures, equality helpers and aggregate layouts have separate caches.
pub(crate) const MAX_SPECIALIZATIONS: usize = 256;
