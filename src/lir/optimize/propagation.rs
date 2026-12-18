use super::{Function, Operand, Operation, fold};
use crate::lir::{LocalId, Terminator, Type};
use std::collections::HashMap;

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
        let effects = op.effects();
        effects.mutations(|slot, changes_length| {
            if changes_length {
                self.invalidate(slot);
            }
        });
        if let Some((slot, _)) = effects.secondary {
            self.invalidate(slot);
        }
        let Some(destination) = effects.result else {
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

pub(super) fn propagate(function: &mut Function) {
    let blocks = &mut function.blocks;
    let mut incoming = vec![0usize; blocks.len()];
    incoming[0] = 1;
    for block in blocks.iter() {
        for to in block.terminator.successors() {
            incoming[to.0] += 1;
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
