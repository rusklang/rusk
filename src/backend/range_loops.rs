//! Replace private, guarded forward-range iterators with a scalar cursor and end.
use super::{FunctionInfo, storage};
use crate::ir::{
    hir::{Call, ValueId},
    lir::{Function, Operation, Terminator},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RangeOperation {
    Create,
    Iterate,
    HasNext,
    Next,
}

#[derive(Default)]
pub(super) struct Plan<'a> {
    pub initializers: BTreeMap<&'a ValueId, &'a ValueId>,
    pub ends: BTreeMap<&'a ValueId, &'a ValueId>,
    pub guards: BTreeMap<&'a ValueId, &'a ValueId>,
    pub steps: BTreeSet<&'a ValueId>,
}

impl<'a> Plan<'a> {
    pub fn new(function: &'a Function, functions: &[FunctionInfo]) -> Self {
        use RangeOperation::*;
        let range_call = |op: &'a Operation, kind| match op {
            Operation::Call(call) if functions[call.function].range_operation == Some(kind) => {
                Some(call)
            }
            _ => None,
        };
        let mut sources = BTreeMap::new();
        for block in &function.blocks {
            for pair in block.instructions.windows(2) {
                if let (Some(create), Some(iterate)) =
                    (range_call(&pair[0], Create), range_call(&pair[1], Iterate))
                    && iterate.args[0].id == create.result.id
                {
                    sources.insert(&iterate.result.id, &create.result.id);
                }
            }
        }
        if sources.is_empty() {
            return Self::default();
        }

        let mut uses = BTreeMap::new();
        let mut incoming = vec![0; function.blocks.len()];
        incoming[0] = 1;
        for block in &function.blocks {
            for op in &block.instructions {
                storage::operands(op, |id| *uses.entry(id).or_insert(0) += 1);
            }
            match &block.terminator {
                Terminator::Jump(to) => incoming[to.0] += 1,
                Terminator::Branch { condition, yes, no } => {
                    *uses.entry(&condition.id).or_insert(0) += 1;
                    incoming[yes.0] += 1;
                    incoming[no.0] += 1;
                }
                Terminator::Return { value: Some(v), .. } => *uses.entry(&v.id).or_insert(0) += 1,
                _ => {}
            }
        }

        let mut plan = Self::default();
        for block in &function.blocks {
            let Terminator::Branch { condition, yes, .. } = &block.terminator else {
                continue;
            };
            let Some(test) = block
                .instructions
                .last()
                .and_then(|op| range_call(op, HasNext))
            else {
                continue;
            };
            let cursor = &test.args[0].id;
            let Some(&end) = sources.get(cursor) else {
                continue;
            };
            if test.result.id != condition.id
                || uses.get(&condition.id) != Some(&1)
                || uses.get(cursor) != Some(&2)
                || uses.get(end) != Some(&1)
            {
                continue;
            }

            // The successful branch is the only way to reach next. LIR can
            // leave an empty block between the branch and the loop body.
            let mut target = yes.0;
            let bridge = &function.blocks[target];
            if incoming[target] == 1
                && bridge.instructions.is_empty()
                && let Terminator::Jump(to) = bridge.terminator
            {
                target = to.0;
            }
            let step: Option<&Call> = function.blocks[target]
                .instructions
                .first()
                .and_then(|op| range_call(op, Next));
            if let Some(step) = step
                && incoming[target] == 1
                && step.args[0].id == *cursor
            {
                plan.initializers.insert(end, cursor);
                plan.ends.insert(cursor, end);
                plan.guards.insert(&condition.id, cursor);
                plan.steps.insert(&step.result.id);
            }
        }
        plan
    }

    pub fn is_storage(&self, id: &ValueId) -> bool {
        self.ends.contains_key(id) || self.initializers.contains_key(id)
    }
}
