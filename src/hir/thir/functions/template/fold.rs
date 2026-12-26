//! Exhaustive traversal of the shared expression and statement representation.
//! Types, local slots and call targets are the only substitution sites.
use super::*;
use crate::hir::{
    ForSource, IndexUpdate, Match, Pattern, Projection, Reader, Relation, SequenceTarget,
};
impl Folder<'_, '_> {
    pub(super) fn statements(
        &mut self,
        statements: &mut [Statement],
        locals: Vec<Type>,
    ) -> Result<Vec<Type>, String> {
        self.locals = locals;
        self.block(statements)?;
        // Keep slot numbers stable without retaining storage or record
        // layout dependencies for a cursor replaced by direct traversal.
        for slot in self.elided.drain(..) {
            self.locals[slot.0] = Type::Unit;
        }
        Ok(std::mem::take(&mut self.locals))
    }

    pub(super) fn block(&mut self, statements: &mut [Statement]) -> Result<(), String> {
        use Statement::*;
        for statement in statements {
            if matches!(statement, PendingIndex(_)) {
                let PendingIndex(update) = std::mem::replace(statement, Discard(Value::Unit))
                else {
                    unreachable!()
                };
                *statement = self.indexed_write(*update)?;
                // Trait calls were folded before expanding the write.
                if !matches!(statement, SetIndex { .. }) {
                    continue;
                }
            }
            match statement {
                PendingIndex(_) => unreachable!(),
                Uninitialized { local, .. } => self.local(local),
                Match(m) => self.arms(m, |this, items| this.block(items))?,
                Assign { destination, value }
                | Update {
                    destination, value, ..
                } => {
                    self.local(destination);
                    self.value(value)?;
                }
                SetIndex {
                    result,
                    vector,
                    indices,
                    compound,
                    value,
                    ..
                } => {
                    if let Some(id) = result {
                        self.local(id)
                    }
                    self.local(vector);
                    self.path(indices)?;
                    if let Some(IndexUpdate::Capture(slot) | IndexUpdate::Nested(slot)) = compound {
                        self.local(slot);
                    }
                    self.value(value)?;
                    Self::native_update(compound, value);
                    Self::join_native_path(statement);
                }
                Write(values, _) => {
                    for out in values {
                        self.value(&mut out.value)?;
                        if let Some((f, _, site)) = &mut out.writer {
                            if let Some(deferred::Resolved::Writer(choice)) = self.delayed.get(f) {
                                out.writer = choice.map(|(id, by_ref)| (id, by_ref, *site));
                            } else {
                                self.target(f)?;
                            }
                        }
                    }
                }
                Return(Some(v), _) | Discard(v) | Assert(v, ..) => self.value(v)?,
                Call(call) => {
                    let target = call.function;
                    self.call(call)?;
                    if let Some(deferred::Resolved::Update(op)) = self.delayed.get(&target) {
                        let Some(Argument::Value(value)) = call.arguments.pop() else {
                            unreachable!()
                        };
                        let Some(
                            Argument::Ref(destination)
                            | Argument::Value(Value::Local(destination, _)),
                        ) = call.arguments.pop()
                        else {
                            unreachable!()
                        };
                        *statement = Update {
                            destination,
                            op: *op,
                            position: call.position,
                            value,
                        };
                    }
                }
                Push { vector, value, .. } => {
                    self.sequence(vector)?;
                    self.value(value)?;
                }
                ReadScalar {
                    reader,
                    destination,
                    ..
                } => {
                    self.reader(reader)?;
                    self.local(destination);
                }
                ReadVector {
                    reader,
                    destination,
                    lengths,
                    ..
                } => {
                    self.reader(reader)?;
                    self.local(destination);
                    for v in lengths {
                        self.value(v)?;
                    }
                }
                While {
                    condition,
                    body,
                    else_block,
                    ..
                }
                | If {
                    condition,
                    then_block: body,
                    else_block,
                } => {
                    self.value(condition)?;
                    self.block(body)?;
                    self.block(else_block)?;
                }
                For {
                    destination,
                    source,
                    body,
                    else_block,
                } => {
                    self.local(destination);
                    match source {
                        ForSource::Sequence(v) => self.value(v)?,
                        ForSource::Cursor(cursor) => {
                            self.ty(&mut cursor.owner)?;
                            // A generic for over Vec or Str uses the same
                            // snapshot as a concrete loop. Do not materialize
                            // an extra copy inside an iterator record.
                            if cursor.owner.sequence_element().is_some()
                                && let Value::Call { call, .. } = &mut cursor.initial
                                && let [Argument::Value(value)] = call.arguments.as_mut_slice()
                            {
                                self.value(value)?;
                                self.elided.push(cursor.local);
                                *source =
                                    ForSource::Sequence(std::mem::replace(value, Value::Unit));
                            } else {
                                self.local(&mut cursor.local);
                                self.value(&mut cursor.initial)?;
                                self.value(&mut cursor.condition)?;
                                self.value(&mut cursor.next)?;
                            }
                        }
                        ForSource::Range {
                            start, end, step, ..
                        } => {
                            self.value(start)?;
                            self.value(end)?;
                            if let Some((v, _)) = step {
                                self.value(v)?;
                            }
                        }
                    }
                    self.block(body)?;
                    self.block(else_block)?;
                }
                Break(_) | Continue(_) | Return(None, _) => {}
            }
        }
        Ok(())
    }

    fn reader(&mut self, r: &mut Reader) -> Result<(), String> {
        match r {
            Reader::Token => {}
            Reader::Float(f) | Reader::Function { id: f, .. } => self.target(f)?,
            Reader::Tuple(fields) => {
                for (t, reader) in fields {
                    self.ty(t)?;
                    self.reader(reader)?;
                }
            }
        }
        Ok(())
    }

    fn sequence(&mut self, v: &mut SequenceTarget) -> Result<(), String> {
        self.local(&mut v.root);
        self.ty(&mut v.ty)?;
        self.path(&mut v.path)
    }

    fn path(&mut self, parts: &mut [Projection]) -> Result<(), String> {
        for p in parts {
            match p {
                Projection::Index(_, expr) => self.value(expr)?,
                Projection::Field { ty, .. } => self.ty(ty)?,
                Projection::PendingField(id) => {
                    let deferred::Resolved::Field { index, ty } = &self.delayed[id] else {
                        unreachable!()
                    };
                    *p = Projection::Field {
                        index: *index,
                        ty: ty.clone(),
                    };
                }
            }
        }
        Ok(())
    }

    pub(super) fn call(&mut self, c: &mut Call) -> Result<(), String> {
        if let Some(receiver) = &mut c.receiver {
            self.value(receiver)?;
        }
        for a in &mut c.arguments {
            match a {
                Argument::Value(v) => self.value(v)?,
                Argument::Ref(slot) => self.local(slot),
                Argument::FieldRef { root, ty, .. } => {
                    self.local(root);
                    self.ty(ty)?;
                }
            }
        }
        if let Some(resolved) = self.delayed.get(&c.function) {
            return resolved.bind(c, self.body, self.root.sources);
        }
        self.target(&mut c.function)
    }

    fn relation(&mut self, r: &mut Relation) -> Result<(), String> {
        if let Relation::Hook { function, op, .. } = r {
            if let Some(deferred::Resolved::Comparison(relation)) = self.delayed.get(function) {
                *r = *relation;
                return Ok(());
            }
            // Select the concrete comparison once the receiver is known.
            // This includes the native scalar operators and structural
            // PartialEq default, which must not call themselves recursively.
            if let Pending::Bound(binding) = &self.body.functions[function.0]
                && let Some(GenericArgument::Type(mut ty)) = binding.arguments.first().cloned()
            {
                self.ty(&mut ty)?;
                *r = crate::hir::thir::comparison::resolve(
                    *op,
                    &binding.member,
                    [ty.clone(), ty],
                    self.root,
                )?;
                return Ok(());
            }
            self.target(function)?;
        }
        Ok(())
    }

    fn arms<T>(
        &mut self,
        m: &mut Match<T>,
        visit: impl Fn(&mut Self, &mut T) -> Result<(), String>,
    ) -> Result<(), String> {
        self.value(&mut m.subject)?;
        for arm in &mut m.arms {
            self.pattern(&mut arm.pattern)?;
            if let Some(v) = &mut arm.guard {
                self.value(v)?;
            }
            visit(self, &mut arm.body)?;
        }
        Ok(())
    }

    fn pattern(&mut self, p: &mut Pattern) -> Result<(), String> {
        match p {
            Pattern::Variant { element, inner, .. } => {
                self.ty(element)?;
                self.pattern(inner)?;
            }
            Pattern::Fields(parts) => {
                for (t, p) in parts {
                    self.ty(t)?;
                    self.pattern(p)?;
                }
            }
            Pattern::Or(parts) => {
                for p in parts {
                    self.pattern(p)?;
                }
            }
            Pattern::Bind(slot) => self.local(slot),
            Pattern::Some(p) => self.pattern(p)?,
            Pattern::Literal(v) => self.value(v)?,
            Pattern::None | Pattern::Wildcard => {}
        }
        Ok(())
    }

    fn value(&mut self, v: &mut Value) -> Result<(), String> {
        use Value::*;
        match v {
            Constant(c) => {
                self.constant(c)?;
                *v = match c {
                    crate::hir::types::Constant::Int(n) => Int(*n),
                    crate::hir::types::Constant::Bool(b) => Bool(*b),
                    _ => unreachable!(),
                };
            }
            Unreachable(ty) => self.ty(ty)?,
            Block { statements, tail } => {
                self.block(statements)?;
                self.value(tail)?;
            }
            Function(f) => self.family(f)?,
            Match { branches, result } => {
                self.arms(branches, Self::value)?;
                self.ty(result)?;
            }
            Optional { element, value, .. } => {
                self.ty(element)?;
                if let Some(item) = value {
                    self.value(item)?;
                }
            }
            Unwrap {
                element, option, ..
            } => {
                self.ty(element)?;
                self.value(option)?;
            }
            WithLocal { local, value, body } => {
                self.local(local);
                self.value(value)?;
                self.value(body)?;
            }
            Matches { subject, pattern } => {
                self.value(subject)?;
                self.pattern(pattern)?;
            }
            TryRead {
                reader, element, ..
            } => {
                self.reader(reader)?;
                self.ty(element)?;
            }
            Record { ty, fields } => {
                self.ty(ty)?;
                for (_, field) in fields {
                    self.value(field)?;
                }
            }
            Field { receiver, ty, .. } => {
                self.value(receiver)?;
                self.ty(ty)?;
            }
            Local(slot, _) => self.local(slot),
            Vector { ty, elements, .. } => {
                self.ty(ty)?;
                for value in elements {
                    self.value(value)?;
                }
            }
            RepeatVector {
                ty, value, length, ..
            } => {
                self.ty(ty)?;
                self.value(value)?;
                self.value(length)?;
            }
            Index {
                vector,
                index,
                element,
                ..
            } => {
                self.ty(element)?;
                self.value(vector)?;
                self.value(index)?;
            }
            Length(x) | CountBits(_, x) => self.value(x)?,
            NormalizedIndex { index, length, .. }
            | Contains {
                sequence: index,
                needle: length,
            } => {
                self.value(index)?;
                self.value(length)?;
            }
            FloatBits { value, result } | Convert { value, result, .. } => {
                self.ty(result)?;
                self.value(value)?;
            }
            Pop { vector, .. } => self.sequence(vector)?,
            If {
                condition,
                then_value,
                else_value,
                result,
            } => {
                self.value(condition)?;
                self.value(then_value)?;
                self.value(else_value)?;
                self.ty(result)?;
            }
            Call { call, result } => {
                let id = call.function;
                self.call(call)?;
                self.ty(result)?;
                if let Some(deferred::Resolved::Sequence(site)) = self.delayed.get(&id) {
                    let mut args = std::mem::take(&mut call.arguments).into_iter();
                    let Some(Argument::Value(target)) = args.next() else {
                        unreachable!()
                    };
                    let position = call.position;
                    let vector =
                        site.target(target, &self.locals, self.root.sources, args.len() == 1)?;
                    *v = if let Some(Argument::Value(mut value)) = args.next() {
                        value.infer_vector_type(vector.ty.sequence_element().unwrap());
                        Value::after(Statement::Push {
                            vector,
                            value,
                            position,
                        })
                    } else {
                        Value::Pop { vector, position }
                    };
                } else if let Some(resolved) = self.delayed.get(&id)
                    && let Some(special) = resolved.value(call, result)
                {
                    *v = special;
                }
            }
            Binary {
                result,
                left,
                right,
                ..
            }
            | Overflowing {
                result,
                left,
                right,
                ..
            } => {
                self.ty(result)?;
                self.value(left)?;
                self.value(right)?;
            }
            Compare {
                op,
                left,
                right,
                rest,
            } => {
                self.relation(op)?;
                self.value(left)?;
                self.value(right)?;
                for (rel, v) in rest {
                    self.relation(rel)?;
                    self.value(v)?;
                }
            }
            Unit
            | ReadLine(_)
            | Variant { .. }
            | Int(_)
            | Int128(_)
            | Float(_)
            | Str { .. }
            | Char(_)
            | Bool(_) => {}
        }
        Ok(())
    }
}
