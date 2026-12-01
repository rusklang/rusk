//! Target-specific representation selection and C++ emission from LIR.
mod checked_arithmetic;
mod compact;
mod compact_types;
mod control_flow;
mod cpp;
mod cpp_reachability;
mod cpp_spacing;
mod cpp_tokens;
mod inline_records;
mod intrinsics;
mod locations;
mod native_environments;
mod native_reachability;
mod owned_aliases;
mod program;
mod range_loops;
mod record_moves;
mod scalar_aliases;
mod storage;
mod value_returns;
pub(crate) use cpp_reachability::RuntimeResource;
pub(crate) use locations::Locations;
pub(crate) use program::{Context, emit as emit_program};
pub(crate) use range_loops::RangeOperation;

pub(crate) fn compact_cpp(source: String, optimize: bool, runtime: &[RuntimeResource]) -> String {
    let source = compact::render(source, optimize, runtime);
    cpp_spacing::compact(compact_types::alias_const_objects(source))
}
pub(crate) struct FunctionInfo {
    pub cpp: String,
    pub result: String,
    pub unit_object: bool,
    pub trusted: bool,
    pub lowering: Option<crate::native::lowering::Lowering>,
    pub captures: Vec<(usize, usize)>,
    pub native_entry: Option<String>,
    pub movable_assignment: bool,
    pub value_record_copy: bool,
    pub array_access: Option<ArrayAccess>,
    pub range_operation: Option<RangeOperation>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArrayAccess {
    Get,
    Set,
}
use cpp::emit as cpp;

/// This must agree at function signatures and at callers borrowing aliases.
/// User annotations alone and native contracts do not select a borrowed ABI.
fn borrows_parameter(function: &crate::ir::lir::ProgramFunction, index: usize) -> bool {
    use crate::analysis::effects::{Effect, SummarySource};
    let parameter = &function.effects.parameters[index];
    function.body.is_some()
        && function.effects.source == SummarySource::Inferred
        && function.effects.external_write == Effect::No
        && parameter.write == Effect::No
        && parameter.structural == Effect::No
        && parameter.escape == Effect::No
}

/// An inline scalar can lend its address for the duration of a Rusk call.
/// Writes through that address still update the caller's storage.
fn borrows_inline_argument(function: &crate::ir::lir::ProgramFunction, index: usize) -> bool {
    use crate::analysis::effects::{Effect, SummarySource};
    let parameter = &function.effects.parameters[index];
    function.body.is_some()
        && function.effects.source == SummarySource::Inferred
        && function.effects.external_write == Effect::No
        && parameter.escape == Effect::No
        && parameter.retained == Effect::No
}

#[derive(Clone, Copy)]
pub(crate) enum Emit {
    Cpp,
    Hir,
    Lir,
}
