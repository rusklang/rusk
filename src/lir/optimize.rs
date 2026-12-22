//! Target-independent optimizations after all type and initialization checks.
mod fold;
mod liveness;
mod propagation;

use super::{BinaryOp, CheckedOp, Function, Operand, Operation, Program};

impl Program {
    pub(crate) fn optimize(&mut self) {
        for function in std::iter::once(&mut self.entry).chain(&mut self.functions) {
            propagation::propagate(function);
        }
        self.simplify_control_flow();
        for function in std::iter::once(&mut self.entry).chain(&mut self.functions) {
            liveness::optimize(function);
        }
        self.simplify_control_flow();
        self.retain_reachable();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{BasicBlock, CallArgument, FunctionId, LocalId, Terminator, Type};

    fn function(locals: Vec<Type>, operations: Vec<Operation>, result: Operand) -> Function {
        Function {
            track_caller: false,
            ref_parameters: vec![],
            borrowed_parameters: vec![],
            return_type: Some(result.ty(&locals)),
            locals,
            blocks: vec![BasicBlock {
                operations,
                terminator: Terminator::Return(Some(result)),
            }],
        }
    }

    #[test]
    fn propagation_preserves_overflow_and_invalidates_references() {
        let mut f = function(
            vec![Type::Int, Type::Bool],
            vec![
                Operation::CheckedBinary {
                    destination: LocalId(0),
                    overflow: LocalId(1),
                    op: CheckedOp::Add,
                    left: Operand::Int(i64::MAX),
                    right: Operand::Int(1),
                },
                Operation::Call {
                    function: FunctionId(0),
                    arguments: vec![CallArgument::Ref(LocalId(0))],
                    destination: None,
                    position: None,
                },
            ],
            Operand::Local(LocalId(0)),
        );
        propagation::propagate(&mut f);
        assert!(matches!(
            f.blocks[0].operations[0],
            Operation::Assign {
                destination: LocalId(1),
                value: Operand::Bool(true)
            }
        ));
        assert!(matches!(
            f.blocks[0].terminator,
            Terminator::Return(Some(Operand::Local(LocalId(0))))
        ));
    }

    #[test]
    fn only_last_use_of_owned_non_reference_can_move() {
        for (reference, returned, moves) in [(false, 1, true), (true, 1, false), (false, 0, false)]
        {
            let mut f = function(
                vec![Type::Str, Type::Str],
                vec![
                    Operation::Assign {
                        destination: LocalId(1),
                        value: Operand::Local(LocalId(0)),
                    },
                    Operation::FlushOutput,
                ],
                Operand::Local(LocalId(returned)),
            );
            f.ref_parameters = vec![reference];
            liveness::optimize(&mut f);
            let ops = &f.blocks[0].operations;
            assert_eq!(ops.len(), if returned == 0 { 1 } else { 2 });
            assert_eq!(matches!(ops[0], Operation::Move { .. }), moves);
            assert!(matches!(ops.last(), Some(Operation::FlushOutput)));
        }
    }
}
