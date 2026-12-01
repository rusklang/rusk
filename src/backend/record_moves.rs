//! Reuse the fields of a private record at its last use in a derived assignment.
use super::{FunctionInfo, intrinsics};
use crate::ir::{
    hir::{Call, Place, Rvalue, Type, ValueId},
    lir::{Operation, Program, ProgramFunction, Terminator},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) fn fresh_returns(
    program: &Program,
    functions: &[FunctionInfo],
    reachable: &[bool],
) -> BTreeSet<usize> {
    let movable_types: BTreeSet<_> = program
        .functions
        .iter()
        .filter(|f| functions[f.id].movable_assignment)
        .map(|f| f.params[0].as_str())
        .collect();
    let mut callers = BTreeMap::<usize, Vec<usize>>::new();
    let mut ready = VecDeque::new();
    let mut fresh = BTreeSet::new();
    for function in program.functions.iter().filter(|f| {
        reachable[f.id]
            && movable_types.contains(f.result.as_str())
            && intrinsics::reads_fresh_result(&f.effects)
    }) {
        if constructs_fresh_record(function, program, functions) {
            fresh.insert(function.id);
            ready.push_back(function.id);
        } else if let Some(wrapper) = intrinsics::wrapper(function) {
            callers
                .entry(wrapper.call.function)
                .or_default()
                .push(function.id);
        }
    }
    while let Some(function) = ready.pop_front() {
        for caller in callers.remove(&function).into_iter().flatten() {
            fresh.insert(caller);
            ready.push_back(caller);
        }
    }
    fresh
}

pub(super) fn constructs_fresh_record(
    function: &ProgramFunction,
    program: &Program,
    functions: &[FunctionInfo],
) -> bool {
    let Some(body) = &function.body else {
        return false;
    };
    let [block] = body.blocks.as_slice() else {
        return false;
    };
    let Terminator::Return {
        value: Some(value), ..
    } = &block.terminator
    else {
        return false;
    };
    let mut instructions = block.instructions.iter().rev().filter(|op| {
        !matches!(
            op,
            Operation::Release(_)
                | Operation::DescribeBinding { .. }
                | Operation::AnnotateBinding { .. }
                | Operation::AnnotateAccess { .. }
                | Operation::AnnotateEscape { .. }
        )
    });
    let Some(Operation::Object {
        result,
        expression: Rvalue::Aggregate(fields),
    }) = instructions.next()
    else {
        return false;
    };
    if result.id != value.id {
        return false;
    }
    let mut pending: BTreeSet<_> = fields.iter().map(|field| &field.id).collect();
    if pending.len() != fields.len() {
        return false;
    }
    for op in instructions {
        let value = match op {
            Operation::Rebind {
                target: Place::Local(id),
                ..
            } if pending.contains(id) => return false,
            Operation::Literal { result, .. } => Some(result),
            Operation::Call(call)
                if functions[call.function].trusted
                    && intrinsics::reads_fresh_result(
                        &program.functions[call.function].effects,
                    ) =>
            {
                Some(&call.result)
            }
            _ => None,
        };
        if let Some(value) = value
            && program.types.get(&value.ty).is_some_and(Type::leaf)
        {
            pending.remove(&value.id);
        }
    }
    pending.is_empty()
}

pub(super) fn assignment(
    call: &Call,
    instructions: &[Operation],
    position: usize,
    fresh_returns: &BTreeSet<usize>,
    operand: &impl Fn(&ValueId) -> String,
) -> Option<String> {
    let [target, source] = call.args.as_slice() else {
        return None;
    };
    let Some(Operation::Call(producer)) = position
        .checked_sub(1)
        .and_then(|index| instructions.get(index))
    else {
        return None;
    };
    if producer.result.id != source.id || !fresh_returns.contains(&producer.function) {
        return None;
    }
    let Some(Operation::Release(released)) = instructions.get(position + 1) else {
        return None;
    };
    released.contains(&source.id).then(|| {
        format!(
            "*{}=std::move(*{})",
            operand(&target.id),
            operand(&source.id)
        )
    })
}
