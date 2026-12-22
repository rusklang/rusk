use super::FunctionLowering;
use crate::{
    hir,
    lir::{LocalId, Operand, Operation, Terminator, Type},
    source::Position,
};

impl FunctionLowering<'_> {
    // Inactive fields are never exposed. Zero them so equality and copying
    // never read uninitialized memory or invoke a user-defined constructor.
    fn inactive_value(&mut self, ty: Type) -> Operand {
        match ty {
            Type::Bool => Operand::Bool(false),
            Type::Int => Operand::Int(0),
            Type::Int128 => Operand::Int128(0),
            Type::Char => Operand::Char(0),
            Type::Float => Operand::Float(0.0),
            Type::Record(id) => {
                let destination = self.local(ty);
                let fields = self
                    .storage
                    .fields(id)
                    .into_iter()
                    .map(|t| self.inactive_value(t))
                    .collect();
                self.operations.push(Operation::Record {
                    destination,
                    fields,
                });
                Operand::Local(destination)
            }
            _ => unreachable!("indirect payload"),
        }
    }

    pub(super) fn store_option(
        &mut self,
        dest: LocalId,
        payload: Option<Operand>,
        position: Position,
    ) {
        let length = Operand::Int(i64::from(payload.is_some()));
        if let Type::Record(id) = self.locals[dest.0] {
            if self.storage.nullable_payload(id) {
                self.operations.push(match payload {
                    Some(value) => Operation::Assign {
                        destination: dest,
                        value,
                    },
                    None => Operation::AbsentRecord { destination: dest },
                });
                return;
            }
            let value = payload.unwrap_or_else(|| self.inactive_value(self.storage.fields(id)[1]));
            self.operations.push(Operation::Record {
                destination: dest,
                fields: vec![length, value],
            });
            return;
        }
        self.vector_allocate(dest, length, position);
        if let Some(value) = payload {
            self.operations.push(Operation::VectorStore {
                vector: Operand::Local(dest).into(),
                index: Operand::Int(0),
                value,
            });
        }
    }

    pub(super) fn try_read(
        &mut self,
        element: &hir::Type,
        reader: &hir::Reader,
        position: Position,
    ) -> Operand {
        self.flush_before_input();
        let present = self.local(Type::Bool);
        self.operations.push(Operation::HasToken {
            destination: present,
        });
        let dest = self.local(self.storage.ty(&hir::Type::option_of(element.clone())));
        let read = self.new_block();
        let empty = self.new_block();
        let done = self.new_block();
        self.branch(Operand::Local(present), read, empty);
        self.start_block(read);
        let item = self.local(self.storage.ty(element));
        self.read_value(item, reader, position);
        self.store_option(dest, Some(Operand::Local(item)), position);
        self.end_block(Terminator::Jump(done));
        self.start_block(empty);
        self.store_option(dest, None, position);
        self.end_block(Terminator::Jump(done));
        self.start_block(done);
        Operand::Local(dest)
    }
}
