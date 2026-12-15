//! Eliminate unused definitions after all source functions have been checked.
//! Function values have already been specialized into direct calls at this stage.
use super::{Function, FunctionId, Operation, Program, Type};
use std::collections::HashSet;

impl Program {
    pub(crate) fn retain_reachable(&mut self) {
        let mut reachable = vec![false; self.functions.len()];
        let mut pending = vec![&self.entry];
        let mut layouts = HashSet::new();
        let mut types = Vec::new();
        while let Some(function) = pending.pop() {
            types.extend(
                function
                    .locals
                    .iter()
                    .copied()
                    .chain(function.return_type)
                    .filter_map(Type::record_leaf),
            );
            for op in function.blocks.iter().flat_map(|b| &b.operations) {
                if let Operation::Call {
                    function: FunctionId(id),
                    ..
                } = op
                    && !reachable[*id]
                {
                    reachable[*id] = true;
                    pending.push(&self.functions[*id]);
                }
            }
        }
        // Record IDs are map keys. Keep them stable even for recursive layouts
        // and for records reachable only through nested vector fields.
        while let Some((id, _)) = types.pop() {
            if layouts.insert(id) {
                types.extend(
                    self.records[&id]
                        .fields
                        .iter()
                        .copied()
                        .filter_map(Type::record_leaf),
                );
            }
        }
        self.records.retain(|id, _| layouts.contains(id));

        // Functions are indexed by position. Preserve declaration order and
        // rewrite every call, including recursion and the integer output helper.
        if reachable.iter().all(|&live| live) {
            return;
        }
        let mut remap = vec![None; self.functions.len()];
        let mut next = 0;
        let mut live = reachable.into_iter().enumerate();
        self.functions.retain(|_| {
            let (old, keep) = live.next().unwrap();
            if keep {
                remap[old] = Some(FunctionId(next));
                next += 1;
            }
            keep
        });
        for function in std::iter::once(&mut self.entry).chain(&mut self.functions) {
            remap_calls(function, &remap);
        }
    }
}

fn remap_calls(function: &mut Function, remap: &[Option<FunctionId>]) {
    for op in function.blocks.iter_mut().flat_map(|b| &mut b.operations) {
        if let Operation::Call { function: id, .. } = op {
            *id = remap[id.0].expect("reachable call must have a live target");
        }
    }
}
