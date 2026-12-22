use super::*;

impl FunctionEmitter<'_, '_> {
    pub(super) fn operation(&mut self, operation: &Operation) {
        match *operation {
            Operation::AbsentRecord { destination } => {
                self.store(destination, self.locals[destination.0], "null");
            }
            Operation::RecordPresence {
                destination,
                ref record,
            } => {
                let (ptr, _) = self.sequence_path(record);
                let flag = self.temporary(format_args!("icmp ne ptr {ptr}, null"));
                let value = self.temporary(format_args!("zext i1 {flag} to i64"));
                self.store(destination, Type::Int, &value);
            }
            Operation::Record {
                destination,
                ref fields,
            } => {
                let ty = self.locals[destination.0];
                let Type::Record(id) = ty else { unreachable!() };
                if self.inline.contains(id) {
                    let mut aggregate = "zeroinitializer".to_owned();
                    for (index, &field) in fields.iter().enumerate() {
                        let child = field.ty(self.locals);
                        let value = self.operand(field, child);
                        let kind = llvm_type(self.inline, child);
                        aggregate = self.temporary(format_args!(
                            "insertvalue %record.{id} {aggregate}, {kind} {value}, {index}"
                        ));
                    }
                    self.store(destination, ty, &aggregate);
                    return;
                }
                let record = self.temporary(format_args!("call ptr @record.{id}.new()"));
                for (index, &field) in fields.iter().enumerate() {
                    let addr = self.field_address(&record, ty, index);
                    self.write_element(&addr, field.ty(self.locals), field);
                }
                self.store(destination, ty, &record);
            }
            Operation::FieldLoad {
                destination,
                ref record,
                index,
            } => {
                let (base, ty) = self.sequence_path(record);
                let ptr = self.field_address(&base, ty, index);
                let child = self.locals[destination.0];
                let value = self.temporary(format_args!(
                    "load {}, ptr {ptr}",
                    llvm_type(self.inline, child)
                ));
                self.store_copy(destination, child, value);
            }
            Operation::FieldStore {
                ref record,
                index,
                value,
            } => {
                let (base, ty) = self.sequence_path(record);
                let ptr = self.field_address(&base, ty, index);
                self.write_element(&ptr, value.ty(self.locals), value);
            }
            Operation::Move {
                destination,
                source,
            } => {
                let ty = self.locals[source.0];
                let value = self.operand(Operand::Local(source), ty);
                self.store(destination, ty, &value);
                if self.inline.owns_heap(ty) {
                    writeln!(self.ir, "  store ptr null, ptr %slot{}", source.0).unwrap();
                }
            }
            Operation::Assign { destination, value } => {
                let ty = value.ty(self.locals);
                let value = self.operand(value, ty);
                self.store_copy(destination, ty, value);
            }
            Operation::Binary {
                destination,
                op,
                left,
                right,
            } => {
                self.binary(destination, op, left, right);
            }
            Operation::CountBits {
                destination,
                op,
                value,
            } => {
                let value = self.operand(value, Type::Int);
                let result = match op {
                    BitCount::Ones => {
                        self.temporary(format_args!("call i64 @llvm.ctpop.i64(i64 {value})"))
                    }
                    BitCount::TrailingZeros => self.temporary(format_args!(
                        "call i64 @llvm.cttz.i64(i64 {value}, i1 false)"
                    )),
                    BitCount::LeadingZeros => self.temporary(format_args!(
                        "call i64 @llvm.ctlz.i64(i64 {value}, i1 false)"
                    )),
                };
                self.store(destination, Type::Int, &result);
            }
            Operation::CheckedBinary {
                destination,
                overflow,
                op,
                left,
                right,
            } => {
                let ty = left.ty(self.locals);
                let width = llvm_type(self.inline, ty);
                let intrinsic = match op {
                    CheckedOp::Add => "llvm.sadd.with.overflow",
                    CheckedOp::Subtract => "llvm.ssub.with.overflow",
                    CheckedOp::Multiply => "llvm.smul.with.overflow",
                };
                let left = self.operand(left, ty);
                let right = self.operand(right, ty);
                let pair = self.temporary(format_args!(
                    "call {{ {width}, i1 }} @{intrinsic}.{width}({width} {left}, {width} {right})"
                ));
                let value =
                    self.temporary(format_args!("extractvalue {{ {width}, i1 }} {pair}, 0"));
                self.store(destination, ty, &value);
                let flag = self.temporary(format_args!("extractvalue {{ {width}, i1 }} {pair}, 1"));
                self.store(overflow, Type::Bool, &flag);
            }
            Operation::BitCast { destination, value }
            | Operation::NumericCast { destination, value } => {
                let from = value.ty(self.locals);
                let to = self.locals[destination.0];
                let instruction = match (from, to) {
                    _ if matches!(operation, Operation::BitCast { .. }) => "bitcast",
                    (Type::Float, Type::Int | Type::Int128) => "fptosi",
                    (Type::Int | Type::Int128, Type::Float) => "sitofp",
                    (Type::Int, Type::Int128) => "sext",
                    (Type::Int128, Type::Int) => "trunc",
                    _ => unreachable!("invalid scalar numeric conversion"),
                };
                let number = self.operand(value, from);
                let result = self.temporary(format_args!(
                    "{instruction} {} {number} to {}",
                    llvm_type(self.inline, from),
                    llvm_type(self.inline, to)
                ));
                self.store(destination, to, &result);
            }
            Operation::ZeroExtendToInt { destination, value } => {
                let ty = value.ty(self.locals);
                let value = self.operand(value, ty);
                let result = self.temporary(format_args!(
                    "zext {} {value} to i64",
                    llvm_type(self.inline, ty)
                ));
                self.store(destination, Type::Int, &result);
            }
            Operation::TruncateToChar { destination, value } => {
                let value = self.operand(value, Type::Int);
                let result = self.temporary(format_args!("trunc i64 {value} to i8"));
                self.store(destination, Type::Char, &result);
            }
            Operation::Call {
                position,
                destination,
                function: FunctionId(function),
                ref arguments,
            } => {
                self.call(position, destination, function, arguments);
            }
            Operation::HasToken { destination } => {
                let byte = self.temporary("call i32 @rusk.input.first()");
                writeln!(self.ir, "  store i32 {byte}, ptr @rusk.input.pending").unwrap();
                let present = self.temporary(format_args!("icmp sge i32 {byte}, 0"));
                self.store(destination, Type::Bool, &present);
            }
            Operation::ReadNonspaceByte { destination } => {
                let byte = self.temporary("call i32 @rusk.input.first()");
                let value = self.temporary(format_args!("sext i32 {byte} to i64"));
                self.store(destination, Type::Int, &value);
            }
            Operation::ReadStr {
                line,
                destination,
                status,
            } => {
                let pair = self.temporary(format_args!(
                    "call {{ ptr, i64 }} @rusk.read.str(i1 {line})"
                ));
                let value = self.temporary(format_args!("extractvalue {{ ptr, i64 }} {pair}, 0"));
                self.store(destination, Type::Str, &value);
                let code = self.temporary(format_args!("extractvalue {{ ptr, i64 }} {pair}, 1"));
                self.store(status, Type::Int, &code);
            }
            Operation::ReadInt {
                destination,
                status,
            } => {
                let pair = self.temporary("call { i64, i64 } @rusk.read.int()");
                let value = self.temporary(format_args!("extractvalue {{ i64, i64 }} {pair}, 0"));
                self.store(destination, Type::Int, &value);
                let code = self.temporary(format_args!("extractvalue {{ i64, i64 }} {pair}, 1"));
                self.store(status, Type::Int, &code);
            }
            Operation::Select {
                destination: LocalId(local),
                condition,
                if_true,
                if_false,
            } => {
                let ty = self.locals[local];
                let condition = self.operand(condition, Type::Bool);
                let if_true = self.operand(if_true, ty);
                let if_false = self.operand(if_false, ty);
                let llvm_ty = llvm_type(self.inline, ty);
                let value = self.temporary(format_args!(
                    "select i1 {condition}, {llvm_ty} {if_true}, {llvm_ty} {if_false}"
                ));
                self.store_copy(LocalId(local), ty, value);
            }
            Operation::VectorAllocate {
                destination,
                length,
                failed,
            } => {
                let length = self.operand(length, Type::Int);
                let ty = self.locals[destination.0];
                let width = sequence_width(self.inline, ty);
                let value = self.temporary(format_args!(
                    "call ptr @rusk.vec.allocate(i64 {length}, i64 {width})"
                ));
                self.store(destination, ty, &value);
                let failed_value = self.temporary(format_args!("icmp eq ptr {value}, null"));
                self.store(failed, Type::Bool, &failed_value);
            }
            Operation::VectorPush {
                ref vector,
                value,
                failed,
            } => {
                let (slot, _) = self.path_slot(vector);
                let element = value.ty(self.locals);
                let value = self.operand(value, element);
                let status = if self.inline.owns_heap(element) {
                    let (levels, leaf, callback) = records::clone_layout(self.inline, element);
                    self.temporary(format_args!("call i1 @rusk.vec.push.child(ptr {slot}, ptr {value}, i64 {levels}, i64 {leaf}, ptr {callback})"))
                } else {
                    let ty = llvm_type(self.inline, element);
                    let suffix = ty.trim_start_matches('%');
                    self.temporary(format_args!(
                        "call i1 @rusk.vec.push.{suffix}(ptr {slot}, {ty} {value})"
                    ))
                };
                self.store(failed, Type::Bool, &status);
            }
            Operation::VectorSetLength { ref vector, length } => {
                // Pop removes the last initialized element.
                if let Some(child) = vector.ty(self.locals).sequence_element()
                    && self.inline.owns_heap(child)
                {
                    let (address, _) = self.sequence_element(vector, length);
                    let removed = self.temporary(format_args!("load ptr, ptr {address}"));
                    self.drop_sequence(&removed, child);
                }
                let (vector, _) = self.sequence_path(vector);
                let length = self.operand(length, Type::Int);
                writeln!(self.ir, "  store i64 {length}, ptr {vector}").unwrap();
            }
            Operation::VectorLength {
                destination,
                ref vector,
            } => {
                let (vector, _) = self.sequence_path(vector);
                let value = self.temporary(format_args!("load i64, ptr {vector}"));
                self.store(destination, Type::Int, &value);
            }
            Operation::VectorLoad {
                destination,
                ref vector,
                index,
            } => {
                let (ptr, element) = self.sequence_element(vector, index);
                let value = self.temporary(format_args!(
                    "load {}, ptr {ptr}",
                    llvm_type(self.inline, element)
                ));
                let value = if self.inline.owns_heap(element) {
                    self.clone_sequence(&value, element)
                } else {
                    value
                };
                self.store(destination, element, &value);
            }
            Operation::VectorStore {
                ref vector,
                index,
                value,
            } => {
                let (ptr, element) = self.sequence_element(vector, index);
                self.write_element(&ptr, element, value);
            }
            Operation::FlushOutput => {
                self.ir.push_str("  call i32 @fflush(ptr null)\n");
            }
            Operation::Write(character) => {
                let value = match character {
                    CharOperand::Constant(value) => value.to_string(),
                    CharOperand::Local(local) => {
                        let value = self.operand(Operand::Local(local), Type::Char);
                        self.temporary(format_args!("zext i8 {value} to i32"))
                    }
                };
                writeln!(self.ir, "  call i32 @putchar(i32 {value})").unwrap();
            }
        }
    }
}
