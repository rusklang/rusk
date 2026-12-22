use super::FunctionLowering;
use crate::{
    hir,
    lir::{BinaryOp, LocalId, Operand, Operation, RuntimeError, SequencePath, Terminator, Type},
    source::Position,
};

impl FunctionLowering<'_> {
    pub(super) fn vector_allocate(
        &mut self,
        destination: LocalId,
        length: Operand,
        position: Position,
    ) {
        self.check_vector_length(length, position);
        self.allocate_sequence(destination, length, position);
    }

    fn check_vector_length(&mut self, length: Operand, position: Position) {
        let negative = self.binary(BinaryOp::LessThan, length, Operand::Int(0), Type::Bool);
        self.fail_if(negative, RuntimeError::NegativeVectorLength(position));
    }

    fn allocate_sequence(&mut self, destination: LocalId, length: Operand, position: Position) {
        // Use one logical length limit for every element type on both targets.
        // The widest scalar (Int128) uses 16 bytes. Allocation also checks the
        // actual element width, header and address space on the target.
        const MAX_LENGTH: i64 = i64::MAX / (i128::BITS / u8::BITS) as i64;
        if self.locals[destination.0] != Type::Str
            && !matches!(length, Operand::Int(n) if n <= MAX_LENGTH)
        {
            let excessive = self.binary(
                BinaryOp::LessThan,
                Operand::Int(MAX_LENGTH),
                length,
                Type::Bool,
            );
            self.fail_if(excessive, RuntimeError::VectorLengthOutOfRange(position));
        }
        let failed = self.local(Type::Bool);
        self.operations.push(Operation::VectorAllocate {
            destination,
            length,
            failed,
        });
        let error = if self.locals[destination.0] == Type::Str {
            RuntimeError::StringAllocation(position)
        } else {
            RuntimeError::VectorAllocation(position)
        };
        self.fail_if(Operand::Local(failed), error);
    }

    pub(super) fn read_vector(
        &mut self,
        destination: LocalId,
        lengths: &[Operand],
        reader: &hir::Reader,
        position: Position,
    ) {
        for &length in lengths {
            self.check_vector_length(length, position);
        }
        self.read_vector_rows(destination, lengths, reader, position);
    }

    fn read_vector_rows(
        &mut self,
        destination: LocalId,
        lengths: &[Operand],
        reader: &hir::Reader,
        position: Position,
    ) {
        let (&length, inner) = lengths.split_first().expect("one length per vector layer");
        self.allocate_sequence(destination, length, position);
        let vector = Operand::Local(destination);
        let element = self.locals[destination.0]
            .sequence_element()
            .expect("expected array input");
        let slot = self.local(element);
        self.vector_each(length, |this, index| {
            if let hir::Reader::Function { id, dimensions } = reader
                && *dimensions == inner.len()
            {
                this.call_reader(slot, *id, inner, position);
            } else if inner.is_empty() {
                this.read_value(slot, reader, position);
            } else {
                this.read_vector_rows(slot, inner, reader, position);
            }
            this.operations.push(Operation::VectorStore {
                vector: vector.into(),
                index,
                value: Operand::Local(slot),
            });
        });
    }

    pub(super) fn vector_literal(
        &mut self,
        ty: Type,
        elements: &[hir::Value],
        position: Position,
    ) -> Operand {
        let destination = self.local(ty);
        self.vector_allocate(destination, Operand::Int(elements.len() as i64), position);
        let vector = Operand::Local(destination);
        for (index, element) in elements.iter().enumerate() {
            let value = self.value(element);
            self.operations.push(Operation::VectorStore {
                vector: vector.into(),
                index: Operand::Int(index as i64),
                value,
            });
        }
        vector
    }

    pub(super) fn string_literal(&mut self, bytes: &[u8], position: Position) -> Operand {
        let destination = self.local(Type::Str);
        self.vector_allocate(destination, Operand::Int(bytes.len() as i64), position);
        let vector = Operand::Local(destination);
        for (index, byte) in bytes.iter().copied().enumerate() {
            self.operations.push(Operation::VectorStore {
                vector: vector.into(),
                index: Operand::Int(index as i64),
                value: Operand::Char(byte),
            });
        }
        vector
    }

    pub(super) fn single_character_string(
        &mut self,
        value: Operand,
        position: Position,
    ) -> Operand {
        let dest = self.local(Type::Str);
        self.vector_allocate(dest, Operand::Int(1), position);
        let string = Operand::Local(dest);
        self.operations.push(Operation::VectorStore {
            vector: string.into(),
            index: Operand::Int(0),
            value,
        });
        string
    }

    pub(super) fn concatenate(
        &mut self,
        left: Operand,
        right: Operand,
        position: Position,
    ) -> Operand {
        let left_len = self.vector_length(left);
        let right_len = self.vector_length(right);
        let length = self.checked(crate::lir::CheckedOp::Add, left_len, right_len, position);
        let dest = self.local(left.ty(&self.locals));
        self.vector_allocate(dest, length, position);
        let result = Operand::Local(dest);
        self.vector_each(left_len, |this, index| {
            let value = this.vector_load(left, index);
            this.operations.push(Operation::VectorStore {
                vector: result.into(),
                index,
                value,
            });
        });
        self.vector_each(right_len, |this, index| {
            let value = this.vector_load(right, index);
            let index = this.binary(BinaryOp::Add, left_len, index, Type::Int);
            this.operations.push(Operation::VectorStore {
                vector: result.into(),
                index,
                value,
            });
        });
        result
    }

    pub(super) fn repeat_vector(
        &mut self,
        ty: Type,
        value: &hir::Value,
        length: &hir::Value,
        position: Position,
    ) -> Operand {
        let value = self.value_before(value, length);
        let length = self.value(length);
        let destination = self.local(ty);
        self.vector_allocate(destination, length, position);
        let vector = Operand::Local(destination);
        self.vector_each(length, |this, index| {
            this.operations.push(Operation::VectorStore {
                vector: vector.into(),
                index,
                value,
            });
        });
        vector
    }

    pub(super) fn vector_push(&mut self, vector: LocalId, value: Operand, position: Position) {
        self.push_path(Operand::Local(vector).into(), value, position);
    }

    pub(super) fn push_path(&mut self, vector: SequencePath, value: Operand, position: Position) {
        let ty = vector.ty(&self.locals);
        let failed = self.local(Type::Bool);
        self.operations.push(Operation::VectorPush {
            vector,
            value,
            failed,
        });
        let error = if ty == Type::Str {
            RuntimeError::StringAllocation(position)
        } else {
            RuntimeError::VectorAllocation(position)
        };
        self.fail_if(Operand::Local(failed), error);
    }

    pub(super) fn vector_pop(
        &mut self,
        vector: SequencePath,
        empty_error: RuntimeError,
    ) -> Operand {
        let length = self.path_length(&vector);
        let empty = self.binary(BinaryOp::Equal, length, Operand::Int(0), Type::Bool);
        self.fail_if(empty, empty_error);
        let length = self.binary(BinaryOp::Sub, length, Operand::Int(1), Type::Int);
        let value = self.path_load(&vector, length);
        self.operations
            .push(Operation::VectorSetLength { vector, length });
        value
    }

    pub(super) fn vector_length(&mut self, vector: Operand) -> Operand {
        self.path_length(&vector.into())
    }

    pub(super) fn path_length(&mut self, path: &SequencePath) -> Operand {
        // An inline Option stores its presence flag in field zero.
        if let Type::Record(id) = path.ty(&self.locals) {
            if self.storage.nullable_payload(id) {
                let destination = self.local(Type::Int);
                self.operations.push(Operation::RecordPresence {
                    destination,
                    record: path.clone(),
                });
                return Operand::Local(destination);
            }
            return self.field_load(path.clone(), 0, Type::Int);
        }
        let destination = self.local(Type::Int);
        self.operations.push(Operation::VectorLength {
            destination,
            vector: path.clone(),
        });
        Operand::Local(destination)
    }

    pub(super) fn write_vector(&mut self, vector: Operand) {
        let length = self.vector_length(vector);
        self.vector_each(length, |this, index| {
            let needs_space = this.binary(BinaryOp::NotEqual, index, Operand::Int(0), Type::Bool);
            let space = this.new_block();
            let number = this.new_block();
            this.branch(needs_space, space, number);
            this.start_block(space);
            this.write_text(" ");
            this.end_block(Terminator::Jump(number));
            this.start_block(number);
            let value = this.vector_load(vector, index);
            this.write(value);
        });
    }

    pub(super) fn write_string(&mut self, string: Operand) {
        let length = self.vector_length(string);
        self.vector_each(length, |this, index| {
            let byte = this.vector_load(string, index);
            this.write(byte);
        });
    }

    pub(super) fn vector_each(&mut self, length: Operand, body: impl FnOnce(&mut Self, Operand)) {
        let cursor = self.local(Type::Int);
        let index = Operand::Local(cursor);
        self.operations.push(Operation::Assign {
            destination: cursor,
            value: Operand::Int(0),
        });
        let test = self.new_block();
        let next = self.new_block();
        let done = self.new_block();
        self.end_block(Terminator::Jump(test));
        self.start_block(test);
        let more = self.binary(BinaryOp::LessThan, index, length, Type::Bool);
        self.branch(more, next, done);
        self.start_block(next);
        body(self, index);
        self.operations.push(Operation::Binary {
            destination: cursor,
            op: BinaryOp::Add,
            left: index,
            right: Operand::Int(1),
        });
        self.end_block(Terminator::Jump(test));
        self.start_block(done);
    }
}
