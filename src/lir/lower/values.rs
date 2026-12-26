use super::*;

impl FunctionLowering<'_> {
    pub(super) fn value(&mut self, value: &hir::Value) -> Operand {
        match value {
            hir::Value::Constant(_) => unreachable!("unresolved constant in HIR"),
            hir::Value::Unit => Operand::Bool(false),
            hir::Value::Unreachable(ty) => Operand::Local(self.local(self.storage.ty(ty))),
            hir::Value::Block { statements, tail } => {
                if !self.statements(statements) {
                    // Remaining operations in the enclosing expression are unreachable.
                    let dead = self.new_block();
                    self.start_block(dead);
                }
                self.value(tail)
            }
            hir::Value::Match { branches, result } => {
                let destination = self.local(self.storage.ty(result));
                if !self.match_arms(branches, |this, body| {
                    let value = this.value(body);
                    this.operations
                        .push(Operation::Assign { destination, value });
                    true
                }) {
                    // All remaining paths transferred control in a guard.
                    let dead = self.new_block();
                    self.start_block(dead);
                }
                Operand::Local(destination)
            }
            hir::Value::Int128(n) => Operand::Int128(*n),
            hir::Value::Float(n) => Operand::Float(*n),
            hir::Value::FloatBits { value, result } => {
                let value = self.value(value);
                let ty = self.storage.ty(result);
                let destination = self.local(ty);
                self.operations
                    .push(Operation::BitCast { destination, value });
                Operand::Local(destination)
            }
            hir::Value::Int(value) => Operand::Int(*value),
            hir::Value::CountBits(op, value) => {
                let value = self.value(value);
                let destination = self.local(Type::Int);
                self.operations.push(Operation::CountBits {
                    destination,
                    op: *op,
                    value,
                });
                Operand::Local(destination)
            }
            hir::Value::Optional {
                element,
                value,
                position,
            } => {
                let payload = value.as_ref().map(|v| self.value(v));
                let dest = self.local(self.storage.ty(&hir::Type::option_of(element.clone())));
                self.store_option(dest, payload, *position);
                Operand::Local(dest)
            }
            hir::Value::Unwrap {
                option, position, ..
            } => {
                let option = self.value(option);
                let length = self.vector_length(option);
                let empty = self.binary(BinaryOp::Equal, length, Operand::Int(0), Type::Bool);
                self.fail_if(empty, RuntimeError::AbsentOption(*position));
                self.vector_load(option, Operand::Int(0))
            }
            hir::Value::WithLocal { local, value, body } => {
                let value = self.value(value);
                self.operations.push(Operation::Assign {
                    destination: LocalId(local.0),
                    value,
                });
                self.value(body)
            }
            hir::Value::Matches { subject, pattern } => {
                let subject = self.value(subject);
                self.match_pattern(subject, pattern)
            }
            hir::Value::TryRead {
                element,
                position,
                reader,
            } => self.try_read(element, reader, *position),
            hir::Value::ReadLine(position) => {
                let destination = self.local(Type::Str);
                self.read_string(destination, *position, true);
                Operand::Local(destination)
            }
            hir::Value::Function(_) => Operand::Bool(false),
            hir::Value::Variant { index, .. } => Operand::Int(*index as i64),
            hir::Value::Char(value) => Operand::Char(*value),
            hir::Value::Str { bytes, position } => self.string_literal(bytes, *position),
            hir::Value::Bool(value) => Operand::Bool(*value),
            hir::Value::Local(local, position) => {
                if let Some(mut owner) = self.nested_place(*local) {
                    return match owner.indices.pop().expect("nested receiver") {
                        super::super::PathStep::Index(key) => self.path_load(&owner, key),
                        super::super::PathStep::Field { index, ty } => {
                            self.field_load(owner, index, ty)
                        }
                    };
                }
                self.read_local(*local, *position);
                Operand::Local(LocalId(local.0))
            }
            hir::Value::If {
                condition,
                then_value,
                else_value,
                result,
            } => self.if_expression(condition, then_value, else_value, self.storage.ty(result)),
            hir::Value::Vector {
                ty,
                position,
                elements,
                ..
            } => self.vector_literal(self.storage.ty(ty), elements, *position),
            hir::Value::RepeatVector {
                ty,
                position,
                value,
                length,
            } => self.repeat_vector(self.storage.ty(ty), value, length, *position),
            hir::Value::Record { ty, fields } => {
                let mut placed = vec![Operand::Int(0); fields.len()];
                for (index, field) in fields {
                    let operand = self.value(field);
                    placed[*index] = self.snapshot(operand);
                }
                let destination = self.local(self.storage.ty(ty));
                self.operations.push(Operation::Record {
                    destination,
                    fields: placed,
                });
                Operand::Local(destination)
            }
            hir::Value::Field {
                receiver,
                index,
                ty,
            } => {
                let record = self.index_path(receiver);
                self.field_load(record, *index, self.storage.ty(ty))
            }
            hir::Value::Index { .. } => self.indexed_value(value),
            hir::Value::Contains { sequence, needle } => {
                let sequence = self.value_before(sequence, needle);
                let needle = self.value(needle);
                self.contains(sequence, needle)
            }
            hir::Value::NormalizedIndex { index, length } => {
                let raw = self.value_before(index, length);
                let size = self.value(length);
                self.positional_key(raw, size)
            }
            hir::Value::Length(vector) => {
                let path = self.index_path(vector);
                self.path_length(&path)
            }
            hir::Value::Pop { vector, position } => {
                self.read_local(vector.root, Some(*position));
                let path = self.place_path(vector.root, &vector.path);
                self.vector_pop(path, RuntimeError::EmptyVectorPop(*position))
            }
            hir::Value::Call { call, result } => {
                let destination = self.local(self.storage.ty(result));
                self.call(call, Some(destination));
                Operand::Local(destination)
            }
            hir::Value::Compare {
                op,
                left,
                right,
                rest,
            } => self.comparison_chain(left, *op, right, rest),
            hir::Value::Convert {
                value,
                result,
                position,
            } => {
                let value = self.value(value);
                match (value.ty(&self.locals), self.storage.ty(result)) {
                    (from, to) if from == to => self.snapshot(value),
                    (Type::Str, Type::Char) => {
                        let length = self.vector_length(value);
                        let invalid =
                            self.binary(BinaryOp::NotEqual, length, Operand::Int(1), Type::Bool);
                        self.fail_if(invalid, RuntimeError::InvalidStringToChar(*position));
                        self.vector_load(value, Operand::Int(0))
                    }
                    (t, Type::Str) if t == Type::vector_of(Type::Char) => {
                        let length = self.vector_length(value);
                        let destination = self.local(Type::Str);
                        self.vector_allocate(destination, length, *position);
                        let text = Operand::Local(destination);
                        self.vector_each(length, |this, index| {
                            let byte = this.vector_load(value, index);
                            this.operations.push(Operation::VectorStore {
                                vector: text.into(),
                                index,
                                value: byte,
                            });
                        });
                        text
                    }
                    (Type::Float, to @ (Type::Int | Type::Int128)) => {
                        let limit = if to == Type::Int {
                            2_f64.powi(63)
                        } else {
                            2_f64.powi(127)
                        };
                        let lower = self.binary(
                            BinaryOp::GreaterEqual,
                            value,
                            Operand::Float(-limit),
                            Type::Bool,
                        );
                        let upper = self.binary(
                            BinaryOp::LessThan,
                            value,
                            Operand::Float(limit),
                            Type::Bool,
                        );
                        let ok = self.binary(BinaryOp::BoolAnd, lower, upper, Type::Bool);
                        let bad =
                            self.binary(BinaryOp::Equal, ok, Operand::Bool(false), Type::Bool);
                        self.fail_if(bad, RuntimeError::FloatConversion(*position, to));
                        self.numeric_cast(value, to)
                    }
                    (Type::Int | Type::Int128, Type::Float) => {
                        self.numeric_cast(value, Type::Float)
                    }
                    (Type::Int128, Type::Int) => {
                        let narrow = self.numeric_cast(value, Type::Int);
                        let restored = self.numeric_cast(narrow, Type::Int128);
                        let invalid = self.binary(BinaryOp::NotEqual, value, restored, Type::Bool);
                        self.fail_if(invalid, RuntimeError::IntegerOverflow(*position));
                        narrow
                    }
                    (Type::Int | Type::Bool, Type::Int128) => {
                        let number = self.extend_to_int(value);
                        self.numeric_cast(number, Type::Int128)
                    }
                    (Type::Str, width @ (Type::Int | Type::Int128)) => {
                        self.parse_decimal(value, width, *position)
                    }
                    (Type::Int, Type::Str) => self.format_decimal(value, *position),
                    (Type::Char, Type::Str) => self.single_character_string(value, *position),
                    (_, Type::Char) => {
                        let code = self.extend_to_int(value);
                        self.checked_char(code, *position)
                    }
                    (_, Type::Int) => self.extend_to_int(value),
                    _ => unreachable!("invalid conversion"),
                }
            }
            hir::Value::Overflowing {
                op,
                left,
                right,
                result,
            } => {
                let left = self.value_before(left, right);
                let right = self.value(right);
                let (value, overflow) = self.overflowing(*op, left, right);
                let destination = self.local(self.storage.ty(result));
                self.operations.push(Operation::Record {
                    destination,
                    fields: vec![value, overflow],
                });
                Operand::Local(destination)
            }
            hir::Value::Binary {
                op,
                position,
                left,
                right,
                ..
            } => {
                let left = self.value_before(left, right);
                let right = self.value(right);
                self.integer_operation(*op, left, right, *position)
            }
        }
    }
}
