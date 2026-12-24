//! Check the control-flow contracts shared by the two backends.
use super::{BlockId, CallArgument, Function, Operand, Operation, Program, Terminator, Type};

impl Program {
    pub(crate) fn validate_control_flow(&mut self) {
        let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::LirValidation);
        self.entry.validate_control_flow("entry");
        self.entry.validate_operations("entry");
        for (index, function) in self.functions.iter_mut().enumerate() {
            function.validate_control_flow(index);
            function.validate_operations(index);
        }
        // All slot and parameter bounds are now known, including recursive calls.
        for caller in std::iter::once(&self.entry).chain(&self.functions) {
            self.validate_calls(caller);
        }
    }

    fn validate_calls(&self, caller: &Function) {
        for op in caller.blocks.iter().flat_map(|block| &block.operations) {
            let Operation::Call {
                function,
                arguments,
                destination,
                position,
            } = op
            else {
                continue;
            };
            let id = function.0;
            let Some(callee) = self.functions.get(id) else {
                panic!("LIR invariant violated: call to missing function {id}");
            };
            assert!(
                !callee.track_caller || position.is_some(),
                "LIR invariant violated: missing call site for function {id}"
            );
            assert!(
                destination.is_none_or(|dst| Some(caller.locals[dst.0]) == callee.return_type),
                "LIR invariant violated: wrong return slot for function {id}"
            );
            assert!(
                arguments.len() == callee.ref_parameters.len(),
                "LIR invariant violated: wrong argument count for function {id}"
            );
            for (i, argument) in arguments.iter().enumerate() {
                let actual = self.argument_type(argument, &caller.locals, callee.ref_parameters[i]);
                assert!(
                    actual == Some(callee.locals[i]),
                    "LIR invariant violated: invalid argument {i} for function {id}"
                );
            }
        }
    }

    fn argument_type(
        &self,
        argument: &CallArgument,
        locals: &[Type],
        by_ref: bool,
    ) -> Option<Type> {
        match *argument {
            CallArgument::PathRef(ref path) => {
                let Operand::Local(root) = path.root else {
                    return None;
                };
                if !by_ref || path.indices.is_empty() {
                    return None;
                }
                let mut current = *locals.get(root.0)?;
                for step in &path.indices {
                    current = match *step {
                        super::PathStep::Field { index, ty } => {
                            let Type::Record(id) = current else {
                                return None;
                            };
                            if self.records.get(&id)?.fields.get(index) != Some(&ty) {
                                return None;
                            }
                            ty
                        }
                        super::PathStep::Index(key) if key.ty(locals) == Type::Int => {
                            current.sequence_element()?
                        }
                        _ => return None,
                    }
                }
                Some(current)
            }
            CallArgument::Value(value) => (!by_ref).then(|| value.ty(locals)),
            CallArgument::Ref(slot) => by_ref.then(|| locals[slot.0]),
            CallArgument::FieldRef { root, index, ty } => {
                let Type::Record(id) = locals[root.0] else {
                    return None;
                };
                let field = self.records.get(&id)?.fields.get(index)?;
                (by_ref && *field == ty).then_some(ty)
            }
        }
    }
}

impl Function {
    // Reuse the substitution visitor without changing any operands.
    fn validate_operations(&mut self, name: impl std::fmt::Display) {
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
                if let Operation::Move {
                    source,
                    destination,
                } = *op
                {
                    assert!(
                        source.0 != destination.0
                            && self.locals[source.0].owned()
                            && self.locals[source.0] == self.locals[destination.0]
                            && self.ref_parameters.get(source.0) != Some(&true),
                        "LIR invariant violated: {name} block {block} has invalid ownership transfer"
                    );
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
        assert!(
            self.borrowed_parameters
                .iter()
                .enumerate()
                .all(|(i, borrowed)| !borrowed || self.is_ref_parameter(i)),
            "LIR invariant violated: {name} borrows a non-reference parameter"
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
    fn calls_require_the_declared_mode_type_and_result() {
        let function = |locals, ref_parameters, return_type| Function {
            track_caller: false,
            locals,
            ref_parameters,
            borrowed_parameters: vec![],
            return_type,
            blocks: vec![BasicBlock {
                operations: vec![],
                terminator: Terminator::Return(return_type.map(|_| Operand::Int(0))),
            }],
        };
        let mut program = Program {
            records: Default::default(),
            entry: function(vec![Type::Int, Type::Bool, Type::Record(0)], vec![], None),
            functions: vec![function(vec![Type::Int], vec![true], Some(Type::Int))],
        };
        program.records.insert(
            0,
            crate::lir::ir::RecordLayout {
                fields: vec![Type::Int],
                immutable: false,
            },
        );
        let field = |index, ty| CallArgument::FieldRef {
            root: LocalId(2),
            index,
            ty,
        };
        for (args, result, valid) in [
            (vec![CallArgument::Ref(LocalId(0))], Some(LocalId(0)), true),
            (vec![field(0, Type::Int)], None, true),
            (vec![field(1, Type::Int)], None, false),
            (vec![field(0, Type::Bool)], None, false),
            (vec![CallArgument::Value(Operand::Int(1))], None, false),
            (vec![CallArgument::Ref(LocalId(1))], None, false),
            (vec![CallArgument::Ref(LocalId(0))], Some(LocalId(1)), false),
            (vec![], None, false),
        ] {
            program.entry.blocks[0].operations = vec![Operation::Call {
                function: super::super::FunctionId(0),
                arguments: args,
                destination: result,
                position: None,
            }];
            let outcome = std::panic::catch_unwind(|| program.validate_calls(&program.entry));
            assert_eq!(outcome.is_ok(), valid);
        }
    }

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
                borrowed_parameters: vec![],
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
