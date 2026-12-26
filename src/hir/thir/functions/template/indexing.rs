//! Specialize indexed writes on type parameters and callback results. A trait reads
//! and writes an intermediate value. A native place stays attached to
//! its root across side effects in subsequent keys and the right operand.
use super::{deferred::Resolved, *};
use crate::hir::{IndexUpdate, IndexedWrite, Projection};

impl Folder<'_, '_> {
    pub(super) fn indexed_write(&mut self, mut update: IndexedWrite) -> Result<Statement, String> {
        let vector = update.vector;
        let position = update.setter.position;
        let mut receiver = vector;
        self.local(&mut receiver);
        let step = match self.delayed.get(&update.setter.function) {
            Some(Resolved::Field { index, ty }) => Projection::Field {
                index: *index,
                ty: ty.clone(),
            },
            // Vec and Str have only their standard Int setters. The bound
            // has already been checked in the definition and at the call.
            _ if self.locals[receiver.0].sequence_element().is_some() => {
                let access = update
                    .read
                    .as_mut()
                    .map_or(&mut update.setter, |r| &mut r.getter);
                let Argument::Value(key) = &mut access.arguments[1] else {
                    unreachable!()
                };
                Projection::Index(position, std::mem::replace(key, Value::Unit))
            }
            Some(Resolved::Function { .. }) | None => {
                update.vector = receiver;
                if let Some(read) = &mut update.read {
                    self.call(&mut read.getter)?;
                    self.ty(&mut read.result)?;
                }
                self.block(&mut update.inner)?;
                self.call(&mut update.setter)?;
                let mut statements = Vec::new();
                update.emit(&self.locals, self.root, &mut statements)?;
                return Ok(Statement::Discard(Value::Block {
                    statements,
                    tail: Box::new(Value::Unit),
                }));
            }
            _ => unreachable!("expected an index setter"),
        };
        let Some(Argument::Value(mut value)) = update.setter.arguments.pop() else {
            unreachable!()
        };
        let compound = update.read.map(|read| {
            self.elided.push(read.key);
            if update.inner.is_empty() {
                IndexUpdate::Capture(read.old)
            } else {
                value = Value::Block {
                    statements: update.inner,
                    tail: Box::new(Value::Local(read.old, None)),
                };
                IndexUpdate::Nested(read.old)
            }
        });
        Ok(Statement::SetIndex {
            position,
            result: update.result,
            vector,
            indices: vec![step],
            compound,
            value,
        })
    }

    // A native operator on a previously abstract element must update the
    // actual place. In particular, a failed min/max comparison skips the
    // store, leaving any changes made by the RHS visible to the result.
    pub(super) fn native_update(compound: &mut Option<IndexUpdate>, value: &mut Value) {
        let Some(IndexUpdate::Capture(slot)) = *compound else {
            return;
        };
        match value {
            Value::Binary {
                op,
                position,
                left,
                right,
                ..
            } if matches!(**left, Value::Local(id, _) if id == slot) => {
                *compound = Some(IndexUpdate::Builtin(*op, *position));
                *value = std::mem::replace(right.as_mut(), Value::Unit);
            }
            Value::Block { statements, tail } if matches!(**tail, Value::Local(id, _) if id == slot) => {
                if let [
                    Statement::Update {
                        destination,
                        op,
                        position,
                        value: rhs,
                    },
                ] = statements.as_mut_slice()
                    && *destination == slot
                {
                    *compound = Some(IndexUpdate::Builtin(*op, *position));
                    *value = std::mem::replace(rhs, Value::Unit);
                }
            }
            _ => {}
        }
    }

    // Fold inside out. Only a single native child can be merged. Trait
    // methods keep the original read / modify / writeback boundary.
    pub(super) fn join_native_path(statement: &mut Statement) {
        let Statement::SetIndex {
            indices,
            compound: Some(IndexUpdate::Nested(child)),
            value: Value::Block { statements, .. },
            vector,
            ..
        } = statement
        else {
            return;
        };
        let [
            Statement::SetIndex {
                vector: inner,
                indices: path,
                ..
            },
        ] = statements.as_mut_slice()
        else {
            return;
        };
        if inner != child {
            return;
        }
        *inner = *vector;
        indices.append(path);
        *path = std::mem::take(indices);
        *statement = statements.pop().unwrap();
    }
}
