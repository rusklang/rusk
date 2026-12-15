//! Check the control-flow contracts shared by the two backends.
use super::{BlockId, Function, Operand, Program, Terminator, Type};

impl Program {
    pub(crate) fn validate_control_flow(&self) {
        let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::LirValidation);
        self.entry.validate_control_flow("entry");
        for (index, function) in self.functions.iter().enumerate() {
            function.validate_control_flow(index);
        }
    }
}

impl Function {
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
                Terminator::Branch {
                    condition,
                    if_true,
                    if_false,
                } => {
                    assert!(
                        ty(condition) == Type::Bool,
                        "LIR invariant violated: {name} block {block} requires a Bool condition"
                    );
                    target(if_true);
                    target(if_false);
                }
                Terminator::Jump(id) => target(id),
                Terminator::Unreachable | Terminator::Fail(_) => {}
            }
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
