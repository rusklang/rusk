//! Compute live-out sets for mutable LIR slots. A slot is live across an edge
//! if any successor can read it before the next complete definition.
use super::{Function, Operand, Operation};
use std::collections::HashSet;

fn live_out(function: &mut Function) -> Vec<HashSet<usize>> {
    let n = function.blocks.len();
    let predecessors = function.predecessors();
    let mut defined = vec![HashSet::new(); n];
    let mut pending = Vec::new();
    for (i, block) in function.blocks.iter_mut().enumerate() {
        let mut inputs = HashSet::new();
        for op in &mut block.operations {
            op.inputs(|value| {
                if let Operand::Local(id) = value
                    && !defined[i].contains(&id.0)
                {
                    inputs.insert(id.0);
                }
            });
            for id in op.effects().definitions() {
                defined[i].insert(id.0);
            }
        }
        if let Some(Operand::Local(id)) = block.terminator.input()
            && !defined[i].contains(&id.0)
        {
            inputs.insert(id.0);
        }
        pending.extend(inputs.into_iter().map(|slot| (i, slot)));
    }
    let mut out = vec![HashSet::new(); n];
    while let Some((block, slot)) = pending.pop() {
        for &prev in &predecessors[block] {
            if out[prev].insert(slot) && !defined[prev].contains(&slot) {
                pending.push((prev, slot));
            }
        }
    }
    out
}

pub(super) fn optimize(function: &mut Function) {
    let outgoing = live_out(function);
    let refs = &function.ref_parameters;
    for (block, mut live) in function.blocks.iter_mut().zip(outgoing) {
        if let Some(Operand::Local(id)) = block.terminator.input() {
            live.insert(id.0);
        }
        block.operations.reverse();
        block.operations.retain_mut(|op| {
            let effects = op.effects();
            if let Some((id, _)) = effects.secondary {
                live.remove(&id.0);
            }
            if let Some(dst) = effects.result {
                let used = live.remove(&dst.0);
                // A write through a reference is observable after return.
                if !used && refs.get(dst.0) != Some(&true) && effects.removable() {
                    return false;
                }
                // Only LIR value assignments can transfer ownership. A source
                // copy hook is already an explicit call and stays observable.
                if let Operation::Assign {
                    value: Operand::Local(source),
                    ..
                } = *op
                    && function.locals[source.0].owned()
                    && source.0 != dst.0
                    && refs.get(source.0) != Some(&true)
                    && !live.contains(&source.0)
                {
                    *op = Operation::Move {
                        destination: dst,
                        source,
                    };
                }
            }
            op.inputs(|value| {
                if let Operand::Local(id) = value {
                    live.insert(id.0);
                }
            });
            true
        });
        block.operations.reverse();
    }
}
