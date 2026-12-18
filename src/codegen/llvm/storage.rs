use super::*;

impl FunctionEmitter<'_, '_> {
    pub(super) fn temporary(&mut self, instruction: impl Display) -> String {
        let name = format!("%v{}", self.next_temp);
        self.next_temp += 1;
        writeln!(self.ir, "  {name} = {instruction}").unwrap();
        name
    }

    pub(super) fn operand(&mut self, value: Operand, expected: Type) -> String {
        assert_eq!(value.ty(self.locals), expected, "operand type mismatch");
        match value {
            Operand::Int128(value) => value.to_string(),
            Operand::Float(value) => format!("0x{:016X}", value.to_bits()),
            Operand::Int(value) => value.to_string(),
            Operand::Char(value) => value.to_string(),
            Operand::Bool(value) => value.to_string(),
            Operand::Local(LocalId(local)) => self.temporary(format_args!(
                "load {}, ptr %slot{local}",
                llvm_type(self.inline, expected)
            )),
        }
    }

    pub(super) fn store(&mut self, LocalId(destination): LocalId, ty: Type, value: &str) {
        assert_eq!(self.locals[destination], ty, "assignment type mismatch");
        if self.inline.owns_heap(ty) {
            self.release_sequence(destination);
        }
        writeln!(
            self.ir,
            "  store {} {value}, ptr %slot{destination}",
            llvm_type(self.inline, ty)
        )
        .unwrap();
    }

    pub(super) fn store_copy(&mut self, destination: LocalId, ty: Type, mut value: String) {
        if self.inline.owns_heap(ty) {
            value = self.clone_sequence(&value, ty);
        }
        self.store(destination, ty, &value);
    }

    pub(super) fn release_sequence(&mut self, slot: usize) {
        let previous = self.temporary(format_args!("load ptr, ptr %slot{slot}"));
        self.drop_sequence(&previous, self.locals[slot]);
    }

    pub(super) fn drop_sequence(&mut self, value: &str, ty: Type) {
        writeln!(self.ir, "  {}", records::drop_value(self.inline, ty, value)).unwrap();
    }

    pub(super) fn clone_sequence(&mut self, value: &str, ty: Type) -> String {
        self.temporary(records::clone_value(self.inline, ty, value))
    }

    pub(super) fn field_address(&mut self, base: &str, ty: Type, index: usize) -> String {
        let Type::Record(id) = ty else { unreachable!() };
        self.temporary(format_args!(
            "getelementptr %record.{id}, ptr {base}, i32 0, i32 {index}"
        ))
    }

    pub(super) fn write_element(&mut self, ptr: &str, ty: Type, value: Operand) {
        let mut value = self.operand(value, ty);
        if self.inline.owns_heap(ty) {
            value = self.clone_sequence(&value, ty);
            let previous = self.temporary(format_args!("load ptr, ptr {ptr}"));
            self.drop_sequence(&previous, ty);
        }
        writeln!(
            self.ir,
            "  store {} {value}, ptr {ptr}",
            llvm_type(self.inline, ty)
        )
        .unwrap();
    }

    pub(super) fn release_sequences(&mut self) {
        for (index, &ty) in self.locals.iter().enumerate() {
            if self.inline.owns_heap(ty) && !self.function.is_ref_parameter(index) {
                self.release_sequence(index);
            }
        }
    }

    pub(super) fn path_slot(&mut self, path: &SequencePath) -> (String, Type) {
        let Operand::Local(LocalId(root)) = path.root else {
            unreachable!("an aggregate needs addressable storage")
        };
        let mut slot = format!("%slot{root}");
        let mut ty = self.locals[root];
        for &step in &path.indices {
            let base = self.aggregate_address(slot, ty);
            (slot, ty) = match step {
                PathStep::Index(index) => self.element_address(&base, ty, index),
                PathStep::Field { index, ty: child } => {
                    (self.field_address(&base, ty, index), child)
                }
            };
        }
        (slot, ty)
    }

    pub(super) fn aggregate_address(&mut self, slot: String, ty: Type) -> String {
        if self.inline.is_inline(ty) {
            slot
        } else {
            self.temporary(format_args!("load ptr, ptr {slot}"))
        }
    }

    pub(super) fn sequence_path(&mut self, path: &SequencePath) -> (String, Type) {
        let (slot, ty) = self.path_slot(path);
        (self.aggregate_address(slot, ty), ty)
    }

    pub(super) fn sequence_element(
        &mut self,
        path: &SequencePath,
        index: Operand,
    ) -> (String, Type) {
        let (vector, ty) = self.sequence_path(path);
        self.element_address(&vector, ty, index)
    }

    pub(super) fn element_address(
        &mut self,
        vector: &str,
        ty: Type,
        index: Operand,
    ) -> (String, Type) {
        let element = ty.sequence_element().expect("expected sequence");
        let index = self.operand(index, Type::Int);
        let data = self.temporary(format_args!("getelementptr i64, ptr {vector}, i64 2"));
        let address = self.temporary(format_args!(
            "getelementptr {}, ptr {data}, i64 {index}",
            llvm_type(self.inline, element)
        ));
        (address, element)
    }
}
