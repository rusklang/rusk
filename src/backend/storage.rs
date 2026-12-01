//! Keep values local to a C++ basic-block scope when their entire observable
//! lifetime (including explicit releases) is contained in that block.
use crate::{
    ir::hir::{Call, Place, Rvalue, ValueId},
    ir::lir::{Function, Operation, Terminator},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn operands<'a>(operation: &'a Operation, mut visit: impl FnMut(&'a ValueId)) {
    match operation {
        Operation::Object { expression, .. } => match expression {
            Rvalue::Share(v)
            | Rvalue::BoolCopy(v)
            | Rvalue::VariantTest { owner: v, .. }
            | Rvalue::VariantField { owner: v, .. }
            | Rvalue::Field { owner: v, .. } => visit(&v.id),
            Rvalue::Aggregate(fields) | Rvalue::Variant { fields, .. } => {
                for v in fields {
                    visit(&v.id);
                }
            }
        },
        Operation::Call(call) => {
            for v in &call.args {
                visit(&v.id);
            }
        }
        Operation::Declare {
            initial: Some(v), ..
        } => visit(&v.id),
        Operation::Rebind { target, value, .. } => {
            match target {
                Place::Local(id) => visit(id),
                Place::Field { owner, .. } => visit(&owner.id),
            }
            visit(&value.id);
        }
        Operation::StoreBool { target, value } => {
            visit(&target.id);
            visit(&value.id);
        }
        _ => {}
    }
}

pub(super) fn unused_units(
    function: &Function,
    functions: &[super::FunctionInfo],
) -> BTreeSet<ValueId> {
    let mut unused: BTreeSet<_> = function
        .blocks
        .iter()
        .flat_map(|block| &block.instructions)
        .filter_map(|op| match op {
            Operation::Call(call)
                if call.result.ty == "Unit" && !functions[call.function].unit_object =>
            {
                Some(call.result.id.clone())
            }
            Operation::Literal {
                result,
                value: crate::ir::hir::Literal::Unit,
            } => Some(result.id.clone()),
            _ => None,
        })
        .collect();
    if unused.is_empty() {
        return unused;
    }
    for block in &function.blocks {
        for op in &block.instructions {
            operands(op, |id| {
                unused.remove(id);
            });
        }
        if let Terminator::Return { value: Some(v), .. } = &block.terminator {
            unused.remove(&v.id);
        }
    }
    unused
}

/// Retain slots for which every emitted use is through the contained scalar.
/// Releases do not inspect that scalar or promote its storage.
pub(super) fn scalar_reads(
    function: &Function,
    mut counts: BTreeMap<ValueId, usize>,
    native_reads: impl Fn(&Call, usize) -> Option<usize>,
    value_return: bool,
) -> BTreeMap<ValueId, usize> {
    let mut record = |id: &ValueId, reads: Option<usize>| {
        if let Some(reads) = reads {
            if let Some(count) = counts.get_mut(id) {
                *count += reads;
            }
        } else {
            counts.remove(id);
        }
    };
    for block in &function.blocks {
        for op in &block.instructions {
            match op {
                Operation::Call(call) => {
                    for (index, arg) in call.args.iter().enumerate() {
                        record(&arg.id, native_reads(call, index));
                    }
                }
                Operation::Object {
                    expression: Rvalue::BoolCopy(value),
                    ..
                } => record(&value.id, Some(1)),
                Operation::StoreBool { target, value } => {
                    record(&target.id, None);
                    record(&value.id, Some(1));
                }
                _ => operands(op, |id| record(id, None)),
            }
        }
        match &block.terminator {
            Terminator::Branch { condition, .. } => record(&condition.id, Some(1)),
            Terminator::Return {
                value: Some(value), ..
            } => {
                record(&value.id, value_return.then_some(1));
            }
            _ => {}
        }
    }
    counts
}

/// Choose disjoint pairs so moving a value into one consumer cannot create a
/// growing chain of nested expressions. Releases are barriers.
pub(super) fn adjacent_call_values(
    function: &Function,
    can_inline: impl Fn(&Call, &Call) -> bool,
) -> BTreeSet<ValueId> {
    let mut values = BTreeSet::new();
    for block in &function.blocks {
        let mut previous: Option<&Call> = None;
        for op in &block.instructions {
            match op {
                Operation::Call(call) => {
                    if let Some(producer) = previous.filter(|p| can_inline(p, call)) {
                        values.insert(producer.result.id.clone());
                        previous = None;
                    } else {
                        previous = Some(call);
                    }
                }
                Operation::DescribeBinding { .. }
                | Operation::AnnotateBinding { .. }
                | Operation::AnnotateAccess { .. }
                | Operation::AnnotateEscape { .. } => {}
                _ => previous = None,
            }
        }
    }
    values
}

pub(super) fn persistent(function: &Function) -> BTreeSet<ValueId> {
    let mut uses = BTreeMap::<ValueId, BTreeSet<usize>>::new();
    for (block_id, block) in function.blocks.iter().enumerate() {
        let mut add = |id: &ValueId| {
            uses.entry(id.clone()).or_default().insert(block_id);
        };
        for op in &block.instructions {
            operands(op, &mut add);
            match op {
                Operation::Object { result, .. }
                | Operation::Literal { result, .. }
                | Operation::Declare { result, .. } => add(&result.id),
                Operation::Call(call) => add(&call.result.id),
                Operation::Release(ids) => {
                    for id in ids {
                        add(id);
                    }
                }
                _ => {}
            }
        }
        match &block.terminator {
            Terminator::Branch { condition, .. } => add(&condition.id),
            Terminator::Return { value, cleanup, .. } => {
                if let Some(v) = value {
                    add(&v.id);
                }
                for id in cleanup {
                    add(id);
                }
            }
            _ => {}
        }
    }
    uses.into_iter()
        .filter_map(|(id, blocks)| (blocks.len() > 1).then_some(id))
        .collect()
}
