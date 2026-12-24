use super::{
    CallArgument, CharOperand, LocalId, Operand, Operation, PathStep, SequencePath, Terminator,
    Type,
};

// Address operands are uses, but replacing them would change the referenced
// storage. Pass copies of those operands so the visitor can only count them.
fn path(path: &mut SequencePath, visit: &mut impl FnMut(&mut Operand)) {
    let mut root = path.root;
    visit(&mut root);
    for step in &mut path.indices {
        if let PathStep::Index(index) = step {
            visit(index);
        }
    }
}

impl Operation {
    pub(super) fn inputs(&mut self, mut visit: impl FnMut(&mut Operand)) {
        use Operation::*;
        match self {
            Record { fields, .. } => fields.iter_mut().for_each(visit),
            FieldLoad { record, .. } => path(record, &mut visit),
            FieldStore { record, value, .. } => {
                path(record, &mut visit);
                visit(value);
            }
            Assign { value, .. }
            | CountBits { value, .. }
            | BitCast { value, .. }
            | NumericCast { value, .. }
            | TruncateToChar { value, .. }
            | ZeroExtendToInt { value, .. } => visit(value),
            Move { source, .. } => visit(&mut Operand::Local(*source)),
            Binary { left, right, .. } | CheckedBinary { left, right, .. } => {
                visit(left);
                visit(right);
            }
            Call { arguments, .. } => {
                for arg in arguments {
                    match arg {
                        CallArgument::PathRef(place) => path(place, &mut visit),
                        CallArgument::Value(value) => visit(value),
                        CallArgument::Ref(id) | CallArgument::FieldRef { root: id, .. } => {
                            visit(&mut Operand::Local(*id))
                        }
                    }
                }
            }
            Select {
                condition,
                if_true,
                if_false,
                ..
            } => {
                visit(condition);
                visit(if_true);
                visit(if_false);
            }
            VectorAllocate { length, .. } => visit(length),
            RecordPresence { record: vector, .. } | VectorLength { vector, .. } => {
                path(vector, &mut visit)
            }
            VectorPush { vector, value, .. }
            | VectorSetLength {
                vector,
                length: value,
            } => {
                path(vector, &mut visit);
                visit(value);
            }
            VectorLoad { vector, index, .. } => {
                path(vector, &mut visit);
                visit(index);
            }
            VectorStore {
                vector,
                index,
                value,
            } => {
                path(vector, &mut visit);
                visit(index);
                visit(value);
            }
            Write(CharOperand::Local(id)) => visit(&mut Operand::Local(*id)),
            Write(_)
            | FlushOutput
            | AbsentRecord { .. }
            | HasToken { .. }
            | ReadNonspaceByte { .. }
            | ReadStr { .. }
            | ReadInt { .. } => {}
        }
    }

    // Only full definitions kill liveness. An in-place mutation still reads
    // the previous aggregate, including the fields it does not modify.
    pub(super) fn effects(&self) -> Effects<'_> {
        use Operation::*;
        let (result, secondary, effect) = match self {
            Assign { destination, .. }
            | Binary { destination, .. }
            | CountBits { destination, .. }
            | ZeroExtendToInt { destination, .. }
            | BitCast { destination, .. }
            | TruncateToChar { destination, .. }
            | Select { destination, .. }
            | RecordPresence { destination, .. }
            | VectorLength { destination, .. } => (Some(*destination), None, Effect::Pure),
            AbsentRecord { destination }
            | Record { destination, .. }
            | FieldLoad { destination, .. }
            | VectorLoad { destination, .. } => (Some(*destination), None, Effect::Aggregate),
            NumericCast { destination, .. } => (Some(*destination), None, Effect::Conversion),
            Move {
                destination,
                source,
            } => (Some(*destination), None, Effect::Transfer(*source)),
            CheckedBinary {
                destination,
                overflow,
                ..
            } => (
                Some(*destination),
                Some((*overflow, Type::Bool)),
                Effect::Checked,
            ),
            VectorAllocate {
                destination,
                failed,
                ..
            } => (
                Some(*destination),
                Some((*failed, Type::Bool)),
                Effect::Allocation,
            ),
            VectorPush { vector, failed, .. } => (
                None,
                Some((*failed, Type::Bool)),
                Effect::Resize(vector.root),
            ),
            VectorSetLength { vector, .. } => (None, None, Effect::Resize(vector.root)),
            FieldStore { record, .. } | VectorStore { vector: record, .. } => {
                (None, None, Effect::Store(record.root))
            }
            Call {
                destination,
                arguments,
                ..
            } => (*destination, None, Effect::Call(arguments)),
            ReadStr {
                destination,
                status,
                ..
            }
            | ReadInt {
                destination,
                status,
            } => (Some(*destination), Some((*status, Type::Int)), Effect::Io),
            HasToken { destination } | ReadNonspaceByte { destination } => {
                (Some(*destination), None, Effect::Io)
            }
            Write(_) | FlushOutput => (None, None, Effect::Io),
        };
        Effects {
            result,
            secondary,
            effect,
        }
    }
}

// Failures are explicit Fail terminators. Checked operations produce the
// condition consumed by a branch and must not be removed with a dead result.
pub(super) struct Effects<'a> {
    pub(super) result: Option<LocalId>,
    pub(super) secondary: Option<(LocalId, Type)>,
    effect: Effect<'a>,
}

enum Effect<'a> {
    Pure,
    Aggregate,
    Conversion,
    Checked,
    Allocation,
    Io,
    Transfer(LocalId),
    Store(Operand),
    Resize(Operand),
    Call(&'a [CallArgument]),
}

impl Effects<'_> {
    pub(super) fn removable(&self) -> bool {
        matches!(self.effect, Effect::Pure)
    }

    pub(super) fn definitions(&self) -> impl Iterator<Item = LocalId> {
        self.result
            .into_iter()
            .chain(self.secondary.map(|(id, _)| id))
    }

    // Element stores preserve the length of the outer vector.
    pub(super) fn mutations(&self, mut visit: impl FnMut(LocalId, bool)) {
        match self.effect {
            Effect::Call(args) => {
                for arg in args {
                    match *arg {
                        CallArgument::Ref(id) | CallArgument::FieldRef { root: id, .. } => {
                            visit(id, true)
                        }
                        CallArgument::PathRef(ref place) => {
                            if let Operand::Local(id) = place.root {
                                visit(id, true)
                            }
                        }
                        CallArgument::Value(_) => {}
                    }
                }
            }
            Effect::Transfer(id) => visit(id, true),
            Effect::Store(root) | Effect::Resize(root) => {
                if let Operand::Local(id) = root {
                    visit(id, matches!(self.effect, Effect::Resize(_)));
                }
            }
            Effect::Pure
            | Effect::Aggregate
            | Effect::Conversion
            | Effect::Checked
            | Effect::Allocation
            | Effect::Io => {}
        }
    }
}

impl Terminator {
    pub(super) fn input(&mut self) -> Option<&mut Operand> {
        match self {
            Self::Branch { condition, .. } | Self::Return(Some(condition)) => Some(condition),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{CheckedOp, FunctionId};

    #[test]
    fn checked_arithmetic_and_input_define_two_slots() {
        let destination = LocalId(1);
        let flag = LocalId(2);
        for (operation, ty) in [
            (
                Operation::CheckedBinary {
                    destination,
                    overflow: flag,
                    op: CheckedOp::Multiply,
                    left: Operand::Int(2),
                    right: Operand::Int(4),
                },
                Type::Bool,
            ),
            (
                Operation::ReadInt {
                    destination,
                    status: flag,
                },
                Type::Int,
            ),
            (
                Operation::VectorAllocate {
                    destination,
                    failed: flag,
                    length: Operand::Int(4),
                },
                Type::Bool,
            ),
        ] {
            let effects = operation.effects();
            assert!(!effects.removable());
            assert!(effects.secondary.unwrap().1 == ty);
            assert_eq!(
                effects.definitions().map(|id| id.0).collect::<Vec<_>>(),
                [1, 2]
            );
        }
    }

    #[test]
    fn substitution_preserves_reference_identity() {
        let mut call = Operation::Call {
            position: None,
            function: FunctionId(0),
            destination: None,
            arguments: vec![
                CallArgument::Ref(LocalId(0)),
                CallArgument::Value(Operand::Local(LocalId(1))),
                CallArgument::FieldRef {
                    root: LocalId(2),
                    index: 0,
                    ty: Type::Int,
                },
            ],
        };
        call.inputs(|v| *v = Operand::Int(42));
        let mut changed = Vec::new();
        call.effects().mutations(|id, _| changed.push(id.0));
        assert_eq!(changed, [0, 2]);
        let Operation::Call { arguments, .. } = call else {
            unreachable!()
        };
        assert!(matches!(
            arguments[1],
            CallArgument::Value(Operand::Int(42))
        ));
    }
}
