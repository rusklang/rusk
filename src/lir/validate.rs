//! Check the control-flow contracts shared by the two backends.
use super::{BlockId, Function, Operand, Operation, Program, Terminator, Type};

impl Program {
    pub(crate) fn validate_control_flow(&mut self) {
        let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::LirValidation);
        let count = self.functions.len();
        self.entry.validate_control_flow("entry");
        self.entry.validate_operations("entry", count);
        for (index, function) in self.functions.iter_mut().enumerate() {
            function.validate_control_flow(index);
            function.validate_operations(index, count);
        }
    }
}

impl Function {
    // Reuse the substitution visitor without changing any operands.
    fn validate_operations(&mut self, name: impl std::fmt::Display, functions: usize) {
        for (block, body) in self.blocks.iter_mut().enumerate() {
            let check = |id: super::LocalId| {
                assert!(
                    id.0 < self.locals.len(),
                    "LIR invariant violated: {name} block {block} uses missing local {}",
                    id.0
                )
            };
            for op in &mut body.operations {
                op.inputs(|value| {
                    if let Operand::Local(id) = *value {
                        check(id);
                    }
                });
                let effects = op.effects();
                effects.definitions().for_each(check);
                if let Some((id, ty)) = effects.secondary {
                    assert!(
                        self.locals[id.0] == ty && effects.result.is_none_or(|dst| dst.0 != id.0),
                        "LIR invariant violated: {name} block {block} has invalid secondary result"
                    );
                }
                match *op {
                    Operation::Call { function, .. } => assert!(
                        function.0 < functions,
                        "LIR invariant violated: {name} block {block} calls missing function {}",
                        function.0
                    ),
                    Operation::Move {
                        source,
                        destination,
                    } => assert!(
                        source.0 != destination.0
                            && self.locals[source.0].owned()
                            && self.locals[source.0] == self.locals[destination.0]
                            && self.ref_parameters.get(source.0) != Some(&true),
                        "LIR invariant violated: {name} block {block} has invalid ownership transfer"
                    ),
                    _ => {}
                }
            }
        }
    }

    pub(super) fn validate_control_flow(&self, name: impl std::fmt::Display) {
        assert!(
            !self.blocks.is_empty(),
            "LIR invariant violated: {name} has no entry block"
        );
        assert!(
            self.ref_parameters.len() <= self.locals.len(),
            "LIR invariant violated: {name} has more parameters than locals"
        );
        for (block, body) in self.blocks.iter().enumerate() {
            let target = |id: BlockId| {
                assert!(
                    id.0 < self.blocks.len(),
                    "LIR invariant violated: {name} block {block} jumps to missing block {}",
                    id.0
                )
            };
            let ty = |value: Operand| {
                if let Operand::Local(id) = value {
                    assert!(
                        id.0 < self.locals.len(),
                        "LIR invariant violated: {name} block {block} reads missing local {}",
                        id.0
                    );
                }
                value.ty(&self.locals)
            };
            match body.terminator {
                Terminator::Return(value) => assert!(
                    value.map(ty) == self.return_type,
                    "LIR invariant violated: {name} block {block} has an invalid return type"
                ),
                Terminator::Branch { condition, .. } => assert!(
                    ty(condition) == Type::Bool,
                    "LIR invariant violated: {name} block {block} requires a Bool condition"
                ),
                Terminator::Jump(_) | Terminator::Unreachable | Terminator::Fail(_) => {}
            }
            body.terminator.successors().for_each(target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{BasicBlock, LocalId};

    #[test]
    fn corrupt_jump_targets_are_rejected() {
        for terminator in [
            Terminator::Jump(BlockId(1)),
            Terminator::Branch {
                condition: Operand::Bool(true),
                if_true: BlockId(0),
                if_false: BlockId(1),
            },
            Terminator::Branch {
                condition: Operand::Int(0),
                if_true: BlockId(0),
                if_false: BlockId(0),
            },
            Terminator::Return(Some(Operand::Local(LocalId(1)))),
            Terminator::Return(Some(Operand::Int(1))),
        ] {
            let mut f = Function {
                track_caller: false,
                locals: vec![],
                ref_parameters: vec![],
                return_type: None,
                blocks: vec![BasicBlock {
                    operations: vec![],
                    terminator,
                }],
            };
            let error = std::panic::catch_unwind(|| f.validate_control_flow(0)).unwrap_err();
            assert!(
                error
                    .downcast_ref::<String>()
                    .unwrap()
                    .starts_with("LIR invariant violated:")
            );
            f.blocks[0].terminator = Terminator::Return(None);
            f.validate_control_flow(0);
        }
    }
}
