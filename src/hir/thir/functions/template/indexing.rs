//! Specialize indexed writes on opaque callback results. A trait reads
//! and writes an intermediate value. A native place stays attached to
//! its root across side effects in subsequent keys and the right operand.
use super::{deferred::Resolved, *};
use crate::hir::{IndexUpdate, IndexedWrite, Projection};

impl Folder<'_, '_> {
    pub(super) fn indexed_write(&mut self, mut update: IndexedWrite) -> Result<Statement, String> {
        let vector = update.vector;
        let position = update.setter.position;
        let step = match &self.delayed[&update.setter.function] {
            Resolved::Field { index, ty } => Projection::Field {
                index: *index,
                ty: ty.clone(),
            },
            Resolved::NativeSetter => {
                let access = update
                    .read
                    .as_mut()
                    .map_or(&mut update.setter, |r| &mut r.getter);
                let Argument::Value(key) = &mut access.arguments[1] else {
                    unreachable!()
                };
                Projection::Index(position, std::mem::replace(key, Value::Unit))
            }
            Resolved::Function { .. } => {
                self.local(&mut update.vector);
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
            result: None,
            vector,
            indices: vec![step],
            compound,
            value,
        })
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
