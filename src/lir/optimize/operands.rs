use super::{
    CallArgument, CharOperand, LocalId, Operand, Operation, PathStep, SequencePath, Terminator,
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
            VectorLength { vector, .. } => path(vector, &mut visit),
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
            | HasToken { .. }
            | ReadNonspaceByte { .. }
            | ReadStr { .. }
            | ReadInt { .. } => {}
        }
    }

    // The main result only. Secondary results and mutations are handled as
    // barriers during propagation and never removed as dead assignments.
    pub(super) fn result_slot(&self) -> Option<LocalId> {
        use Operation::*;
        match *self {
            Record { destination, .. }
            | FieldLoad { destination, .. }
            | Assign { destination, .. }
            | Move { destination, .. }
            | Binary { destination, .. }
            | CheckedBinary { destination, .. }
            | CountBits { destination, .. }
            | ZeroExtendToInt { destination, .. }
            | BitCast { destination, .. }
            | NumericCast { destination, .. }
            | TruncateToChar { destination, .. }
            | Select { destination, .. }
            | VectorAllocate { destination, .. }
            | VectorLength { destination, .. }
            | VectorLoad { destination, .. }
            | HasToken { destination }
            | ReadNonspaceByte { destination }
            | ReadStr { destination, .. }
            | ReadInt { destination, .. } => Some(destination),
            Call { destination, .. } => destination,
            FieldStore { .. }
            | VectorPush { .. }
            | VectorStore { .. }
            | VectorSetLength { .. }
            | Write(_)
            | FlushOutput => None,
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
