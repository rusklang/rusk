use super::*;

impl FunctionLowering<'_> {
    pub(super) fn statements(&mut self, statements: &[hir::Statement]) -> bool {
        for statement in statements {
            match statement {
                hir::Statement::Uninitialized {
                    can_have_hook,
                    local,
                    name,
                    position,
                } => self.declare_uninitialized(*local, name, *position, *can_have_hook),
                hir::Statement::AssignHook { destination, call } => {
                    self.assign_with_hook(*destination, call)
                }
                hir::Statement::Match(branches) => {
                    if !self.match_arms(branches, |this, body| this.statements(body)) {
                        return false;
                    }
                }
                hir::Statement::Assign { destination, value } => {
                    let value = self.value(value);
                    self.operations.push(Operation::Assign {
                        destination: LocalId(destination.0),
                        value,
                    });
                    self.write_local(*destination);
                }
                hir::Statement::ReadScalar {
                    reader,
                    destination,
                    position,
                } => {
                    self.read_value(LocalId(destination.0), reader, *position);
                    self.write_local(*destination);
                }
                hir::Statement::Update {
                    destination,
                    op,
                    position,
                    value,
                } => {
                    let left =
                        self.value_before(&hir::Value::Local(*destination, Some(*position)), value);
                    let right = self.value(value);
                    let destination = LocalId(destination.0);
                    if matches!(op, hir::IntegerOp::Add)
                        && self.locals[destination.0].sequence_element().is_some()
                        && matches!(left, Operand::Local(id) if id.0 == destination.0)
                    {
                        // Bound the loop by the original length even for a += a.
                        let length = self.vector_length(right);
                        self.vector_each(length, |this, i| {
                            let element = this.vector_load(right, i);
                            this.vector_push(destination, element, *position);
                        });
                        continue;
                    }
                    self.update_integer(*op, left, right, *position, |this, value| {
                        this.operations
                            .push(Operation::Assign { destination, value });
                    });
                }
                hir::Statement::SetIndex {
                    position,
                    result,
                    vector,
                    indices,
                    compound,
                    value,
                } => {
                    self.read_local(*vector, Some(*position));
                    self.set_index(
                        *vector,
                        indices,
                        *compound,
                        value,
                        result.map(|r| LocalId(r.0)),
                    );
                }
                hir::Statement::ReadVector {
                    reader,
                    destination,
                    lengths,
                    position,
                } => {
                    let lengths = lengths
                        .iter()
                        .map(|n| {
                            let n = self.value(n);
                            self.snapshot(n)
                        })
                        .collect::<Vec<_>>();
                    self.read_vector(LocalId(destination.0), &lengths, reader, *position);
                    self.write_local(*destination);
                }
                hir::Statement::Write(values, mode) => {
                    for (index, output) in values.iter().enumerate() {
                        if index != 0 {
                            self.write_text(" ");
                        }
                        let value = self.value(&output.value);
                        if let Some((function, by_ref, position)) = output.writer {
                            let argument = if by_ref {
                                let Operand::Local(local) = value else {
                                    unreachable!("checked ref writer");
                                };
                                CallArgument::Ref(local)
                            } else {
                                self.value_argument(function, 0, value)
                            };
                            self.operations.push(Operation::Call {
                                destination: None,
                                function: FunctionId(function.0),
                                position: Some(position),
                                arguments: vec![argument],
                            });
                        } else {
                            self.write(value);
                        }
                    }
                    if !matches!(mode, hir::OutputMode::Raw) {
                        self.write_text("\n");
                    }
                    if matches!(mode, hir::OutputMode::FlushLine) {
                        self.operations.push(Operation::FlushOutput);
                    }
                }
                hir::Statement::Return(value) => {
                    let value = value.as_ref().map(|value| self.value(value));
                    self.end_block(Terminator::Return(value));
                    return false;
                }
                hir::Statement::Call(call) => self.call(call, None),
                hir::Statement::Assert(value, position, message) => {
                    let condition = self.value(value);
                    let failed =
                        self.binary(BinaryOp::Equal, condition, Operand::Bool(false), Type::Bool);
                    self.fail_if(
                        failed,
                        RuntimeError::AssertionFailed(*position, message.clone()),
                    );
                }
                hir::Statement::Discard(value) => {
                    self.value(value);
                }
                hir::Statement::Push {
                    vector,
                    value,
                    position,
                } => {
                    self.read_local(vector.root, Some(*position));
                    let path = self.place_path(vector.root, &vector.path);
                    let mut item = self.value(value);
                    if value.may_write(vector.root) {
                        self.recheck_path(&path, &vector.path);
                    }
                    // A recursive record can be appended to its own child vector.
                    if matches!(item,Operand::Local(LocalId(id)) if id==vector.root.0) {
                        item = self.snapshot(item);
                    }
                    self.push_path(path, item, *position);
                }
                hir::Statement::While {
                    test_after_body,
                    condition,
                    body,
                    else_block,
                } => {
                    if !self.while_statement(*test_after_body, condition, body, else_block) {
                        return false;
                    }
                }
                hir::Statement::For {
                    destination,
                    source,
                    body,
                    else_block,
                } => {
                    if !self.for_statement(LocalId(destination.0), source, body, else_block) {
                        return false;
                    }
                }
                hir::Statement::Break(depth) => {
                    let target = self
                        .loops
                        .iter()
                        .rev()
                        .nth(*depth)
                        .expect("HIR break is inside a loop")
                        .break_target;
                    self.end_block(target.map_or(Terminator::Unreachable, Terminator::Jump));
                    return false;
                }
                hir::Statement::Continue(depth) => {
                    let target = self
                        .loops
                        .iter()
                        .rev()
                        .nth(*depth)
                        .expect("HIR continue must be inside a loop")
                        .continue_target;
                    self.end_block(Terminator::Jump(target));
                    return false;
                }
                hir::Statement::If {
                    condition,
                    then_block,
                    else_block,
                } => {
                    if !self.if_statement(condition, then_block, else_block) {
                        return false;
                    }
                }
            }
            if !hir::statement_flow(statement).next {
                self.end_block(Terminator::Unreachable);
                return false;
            }
        }
        true
    }
}
