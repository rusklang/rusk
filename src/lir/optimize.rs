//! Target-independent optimizations after all type and initialization checks.
mod fold;
mod liveness;
mod operands;

use super::{
    BinaryOp, CallArgument, CharOperand, CheckedOp, Function, LocalId, Operand, Operation,
    PathStep, Program, SequencePath, Terminator, Type,
};
use std::collections::HashMap;

impl Program {
    pub(crate) fn optimize(&mut self) {
        for function in std::iter::once(&mut self.entry).chain(&mut self.functions) {
            propagate(function);
        }
        self.simplify_control_flow();
        for function in std::iter::once(&mut self.entry).chain(&mut self.functions) {
            liveness::optimize(function);
        }
        self.simplify_control_flow();
        self.retain_reachable();
    }
}

#[derive(Default)]
struct Facts {
    // A copy is valid only while the source has not been reassigned.
    values: HashMap<usize, (Operand, usize)>,
    versions: HashMap<usize, usize>,
    lengths: HashMap<usize, i64>,
}

impl Facts {
    fn version(&self, value: Operand) -> usize {
        match value {
            Operand::Local(id) => self.versions.get(&id.0).copied().unwrap_or(0),
            _ => 0,
        }
    }

    fn substitute(&self, operand: &mut Operand) {
        if let Operand::Local(id) = *operand
            && let Some(&(value, stamp)) = self.values.get(&id.0)
            && self.version(value) == stamp
        {
            *operand = value;
        }
    }

    fn invalidate(&mut self, slot: LocalId) {
        self.values.remove(&slot.0);
        self.lengths.remove(&slot.0);
        *self.versions.entry(slot.0).or_default() += 1;
    }

    fn update(&mut self, op: &mut Operation, locals: &[Type], refs: &[bool]) {
        use Operation::*;
        let by_ref = |id: LocalId| refs.get(id.0) == Some(&true);
        // Never propagate addresses or assume distinct reference arguments.
        match op {
            Call { arguments, .. } => {
                for arg in arguments {
                    if let CallArgument::Ref(id) | CallArgument::FieldRef { root: id, .. } = arg {
                        self.invalidate(*id);
                    }
                }
            }
            CheckedBinary { overflow, .. } => self.invalidate(*overflow),
            ReadStr { status, .. } | ReadInt { status, .. } => self.invalidate(*status),
            VectorAllocate { failed, .. } => self.invalidate(*failed),
            VectorPush { vector, failed, .. } => {
                self.invalidate(*failed);
                if let Operand::Local(root) = vector.root {
                    self.invalidate(root);
                }
            }
            VectorSetLength { vector, .. } => {
                if let Operand::Local(root) = vector.root {
                    self.invalidate(root);
                }
            }
            _ => {}
        }
        let Some(destination) = op.result_slot() else {
            return;
        };
        if let VectorLength { vector, .. } = op
            && vector.indices.is_empty()
            && let Operand::Local(id) = vector.root
            && let Some(&length) = self.lengths.get(&id.0)
        {
            *op = Assign {
                destination,
                value: Operand::Int(length),
            };
        }
        self.invalidate(destination);
        if by_ref(destination) {
            return;
        }
        match *op {
            Assign { value, .. } if !locals[destination.0].owned() => {
                if !matches!(value, Operand::Local(id) if by_ref(id) || id.0 == destination.0) {
                    self.values
                        .insert(destination.0, (value, self.version(value)));
                }
            }
            VectorAllocate {
                length: Operand::Int(n),
                ..
            } => {
                self.lengths.insert(destination.0, n);
            }
            Assign {
                value: Operand::Local(source),
                ..
            } => {
                if let Some(&n) = self.lengths.get(&source.0) {
                    self.lengths.insert(destination.0, n);
                }
            }
            _ => {}
        }
    }
}

fn propagate(function: &mut Function) {
    let blocks = &mut function.blocks;
    let mut incoming = vec![0usize; blocks.len()];
    incoming[0] = 1;
    for block in blocks.iter() {
        match block.terminator {
            Terminator::Jump(to) => incoming[to.0] += 1,
            Terminator::Branch {
                if_true, if_false, ..
            } => {
                incoming[if_true.0] += 1;
                incoming[if_false.0] += 1;
            }
            _ => {}
        }
    }
    let mut seen = vec![false; blocks.len()];
    for start in 0..blocks.len() {
        let mut current = start;
        let mut facts = Facts::default();
        while !seen[current] {
            seen[current] = true;
            let block = &mut blocks[current];
            for mut op in std::mem::take(&mut block.operations) {
                op.inputs(|v| facts.substitute(v));
                if let Operation::CheckedBinary {
                    destination,
                    overflow,
                    op: kind,
                    left,
                    right,
                } = op
                    && let Some((value, failed)) = fold::checked(kind, left, right)
                {
                    let mut flag = Operation::Assign {
                        destination: overflow,
                        value: Operand::Bool(failed),
                    };
                    facts.update(&mut flag, &function.locals, &function.ref_parameters);
                    block.operations.push(flag);
                    op = Operation::Assign { destination, value };
                }
                fold::simplify(&mut op);
                facts.update(&mut op, &function.locals, &function.ref_parameters);
                block.operations.push(op);
            }
            if let Some(value) = block.terminator.input() {
                facts.substitute(value);
            }
            if let Terminator::Branch {
                condition: Operand::Bool(t),
                if_true,
                if_false,
            } = block.terminator
            {
                block.terminator = Terminator::Jump(if t { if_true } else { if_false });
            }
            // Follow a straight-line trace, including the success edge of
            // runtime checks. Drop facts at joins and loop headers.
            let next = match block.terminator {
                Terminator::Jump(to) => to,
                Terminator::Branch { if_false, .. } => if_false,
                _ => break,
            };
            if incoming[next.0] != 1 {
                break;
            }
            current = next.0;
        }
    }
}
