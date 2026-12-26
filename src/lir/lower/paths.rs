//! Lower aggregate read paths, mutable places and checked writeback.
//! Reads snapshot a root that an index might replace. Writes keep the live
//! root and verify already-evaluated indices after a possible mutation.
use super::FunctionLowering;
use crate::{
    hir,
    lir::{BinaryOp, LocalId, Operand, Operation, PathStep, RuntimeError, SequencePath, Type},
    source::Position,
};

#[derive(Clone, Copy)]
struct IndexBounds {
    index: Operand,
    length: Operand,
    position: Position,
}

impl FunctionLowering<'_> {
    fn index_bounds(
        &mut self,
        path: &SequencePath,
        index: Operand,
        position: Position,
    ) -> IndexBounds {
        let length = self.path_length(path);
        IndexBounds {
            index: self.offset(index, length),
            length,
            position,
        }
    }

    // Compute the position once, before any change to the receiver.
    fn offset(&mut self, index: Operand, length: Operand) -> Operand {
        if let Operand::Int(n) = index {
            return if n >= 0 {
                index
            } else {
                self.binary(BinaryOp::Add, length, index, Type::Int)
            };
        }
        // Keep the addition independent of the sign test in hot read paths.
        // LIR Add wraps in both backends. Only a negative index selects the
        // sum, which is then representable even for MIN and a length of MAX.
        let negative = self.binary(BinaryOp::LessThan, index, Operand::Int(0), Type::Bool);
        let from_end = self.binary(BinaryOp::Add, length, index, Type::Int);
        let position = self.local(Type::Int);
        self.operations.push(Operation::Select {
            destination: position,
            condition: negative,
            if_true: from_end,
            if_false: index,
        });
        Operand::Local(position)
    }

    // Library index methods accept signed offsets, so a still-negative
    // position would be normalized a second time. MAX cannot be an element
    // of any sequence with an Int length. Let the actual method report it.
    pub(super) fn positional_key(&mut self, index: Operand, length: Operand) -> Operand {
        let position = self.offset(index, length);
        let invalid = self.binary(BinaryOp::LessThan, position, Operand::Int(0), Type::Bool);
        let key = self.local(Type::Int);
        self.operations.push(Operation::Select {
            destination: key,
            condition: invalid,
            if_true: Operand::Int(i64::MAX),
            if_false: position,
        });
        Operand::Local(key)
    }

    fn check_index_bounds(&mut self, path: &SequencePath, bounds: IndexBounds) {
        let error = if path.ty(&self.locals) == Type::Str {
            RuntimeError::StringIndexOutOfRange(bounds.position)
        } else {
            RuntimeError::IndexOutOfRange(bounds.position)
        };
        let outside = self.binary(
            BinaryOp::UnsignedGreaterEqual,
            bounds.index,
            bounds.length,
            Type::Bool,
        );
        self.fail_if(outside, error);
    }

    pub(super) fn vector_load(&mut self, vector: Operand, index: Operand) -> Operand {
        if let Type::Record(id) = vector.ty(&self.locals) {
            assert!(matches!(index, Operand::Int(0)));
            if self.storage.nullable_payload(id) {
                let destination = self.local(Type::Record(id));
                self.operations.push(Operation::Assign {
                    destination,
                    value: vector,
                });
                return Operand::Local(destination);
            }
            return self.field_load(vector.into(), 1, self.storage.fields(id)[1]);
        }
        self.path_load(&vector.into(), index)
    }

    pub(super) fn path_load(&mut self, vector: &SequencePath, index: Operand) -> Operand {
        let element = vector
            .ty(&self.locals)
            .sequence_element()
            .expect("expected a sequence");
        let destination = self.local(element);
        self.operations.push(Operation::VectorLoad {
            destination,
            vector: vector.clone(),
            index,
        });
        Operand::Local(destination)
    }

    pub(super) fn nested_place(&self, local: hir::LocalId) -> Option<SequencePath> {
        self.nested_places
            .iter()
            .rev()
            .find(|(id, _)| *id == local)
            .map(|(_, path)| path.clone())
    }

    pub(super) fn index_path(&mut self, value: &hir::Value) -> SequencePath {
        // The hidden receiver is bound to the live outer path, including
        // when normalizing a negative position before the getter or setter.
        if let hir::Value::Local(id, _) = value
            && let Some(path) = self.nested_place(*id)
        {
            return path;
        }
        enum Step<'a> {
            Index(&'a hir::Value, Position),
            Field(usize, Type),
        }
        let mut base = value;
        let mut steps = Vec::new();
        loop {
            match base {
                hir::Value::Index {
                    vector,
                    index,
                    position,
                    ..
                } => {
                    steps.push(Step::Index(index, *position));
                    base = vector;
                }
                hir::Value::Field {
                    receiver,
                    index,
                    ty,
                } => {
                    steps.push(Step::Field(*index, self.storage.ty(ty)));
                    base = receiver;
                }
                _ => break,
            }
        }
        let mut root = self.value(base);
        if let Operand::Local(LocalId(id)) = root
            && id < self.named_locals
            && steps
                .iter()
                .any(|s| matches!(s,Step::Index(expr,_) if expr.may_write(hir::LocalId(id))))
        {
            root = self.snapshot(root);
        }
        let mut path: SequencePath = root.into();
        for step in steps.into_iter().rev() {
            let step = match step {
                Step::Index(expr, pos) => {
                    let raw = self.value(expr);
                    let bounds = self.index_bounds(&path, raw, pos);
                    self.check_index_bounds(&path, bounds);
                    PathStep::Index(bounds.index)
                }
                Step::Field(index, ty) => PathStep::Field { index, ty },
            };
            path.indices.push(step);
        }
        path
    }

    pub(super) fn indexed_value(&mut self, value: &hir::Value) -> Operand {
        let mut path = self.index_path(value);
        let last = path.indices.pop().expect("indexed expression");
        let PathStep::Index(index) = last else {
            unreachable!()
        };
        self.path_load(&path, index)
    }

    pub(super) fn field_load(&mut self, record: SequencePath, index: usize, ty: Type) -> Operand {
        let destination = self.local(ty);
        self.operations.push(Operation::FieldLoad {
            destination,
            record,
            index,
        });
        Operand::Local(destination)
    }

    pub(super) fn recheck_path(&mut self, path: &SequencePath, projections: &[hir::Projection]) {
        let mut parent: SequencePath = path.root.into();
        for (&step, projection) in path.indices.iter().zip(projections) {
            if let (PathStep::Index(index), hir::Projection::Index(position, _)) =
                (step, projection)
            {
                let length = self.path_length(&parent);
                self.check_index_bounds(
                    &parent,
                    IndexBounds {
                        index,
                        length,
                        position: *position,
                    },
                );
            }
            parent.indices.push(step);
        }
    }

    pub(super) fn place_path(
        &mut self,
        root: hir::LocalId,
        projections: &[hir::Projection],
    ) -> SequencePath {
        self.project_place(root, projections, false).0
    }

    fn project_place(
        &mut self,
        root: hir::LocalId,
        projections: &[hir::Projection],
        write_only: bool,
    ) -> (SequencePath, Option<IndexBounds>) {
        let mut path: SequencePath = Operand::Local(LocalId(root.0)).into();
        let mut pending = None;
        for (depth, projection) in projections.iter().enumerate() {
            let step = match projection {
                hir::Projection::Index(position, expr) => {
                    let raw = self.value(expr);
                    if expr.may_write(root) {
                        self.recheck_path(&path, projections);
                    }
                    let bounds = self.index_bounds(&path, raw, *position);
                    if write_only && depth + 1 == projections.len() {
                        // The final element is never read in a simple store.
                        // An outer projection must be checked before descent.
                        pending = Some(bounds);
                    } else {
                        self.check_index_bounds(&path, bounds);
                    }
                    PathStep::Index(bounds.index)
                }
                hir::Projection::PendingField(_) => unreachable!("unresolved field in HIR"),
                hir::Projection::Field { index, ty } => PathStep::Field {
                    index: *index,
                    ty: self.storage.ty(ty),
                },
            };
            path.indices.push(step);
        }
        (path, pending)
    }

    pub(super) fn set_index(
        &mut self,
        root: hir::LocalId,
        projections: &[hir::Projection],
        compound: Option<hir::IndexUpdate>,
        value: &hir::Value,
        result_slot: Option<LocalId>,
    ) {
        let (mut path, pending) = self.project_place(root, projections, compound.is_none());
        // A compiler-generated child is only visible to its index methods.
        // Borrow the checked path if no key or RHS can invalidate it, and
        // the first mutation is the final setter. In particular, IndexMut
        // getters that could be observed by the RHS keep copy/writeback.
        if let Some(hir::IndexUpdate::Nested(child)) = compound
            && let hir::Value::Block { statements, .. } = value
            && let Some((hir::Statement::Call(_), prefix)) = statements.split_last()
            && !value.may_write(root)
            && !hir::writes(prefix, child)
        {
            self.nested_places.push((child, path));
            if !self.statements(statements) {
                let dead = self.new_block();
                self.start_block(dead);
            }
            self.nested_places.pop();
            return;
        }
        let last = path.indices.pop().expect("assignment projection");
        let load = |this: &mut Self, path: &SequencePath| match last {
            PathStep::Index(i) => this.path_load(path, i),
            PathStep::Field { index, ty } => this.field_load(path.clone(), index, ty),
        };
        let left = compound.map(|_| load(self, &path));
        if let (
            Some(hir::IndexUpdate::Capture(destination) | hir::IndexUpdate::Nested(destination)),
            Some(previous),
        ) = (compound, left)
        {
            self.operations.push(Operation::Assign {
                destination: LocalId(destination.0),
                value: previous,
            });
        }
        let right = self.value(value);
        // Indices have already been normalized. A side effect can invalidate
        // them, but must not cause another evaluation or normalization.
        let may_invalidate = value.may_write(root);
        let recheck = |this: &mut Self, path: &mut SequencePath| {
            if may_invalidate {
                path.indices.push(last);
                this.recheck_path(path, projections);
                path.indices.pop();
            } else if let Some(bounds) = pending {
                // Reuse the length captured for normalization only if the
                // RHS cannot change the path. The check still follows it.
                this.check_index_bounds(path, bounds);
            }
        };
        // A min/max update may skip its store, but its expression result
        // still reads the current place. Check once on the common path.
        let check_both_branches = result_slot.is_some()
            && matches!(
                compound,
                Some(hir::IndexUpdate::Builtin(
                    hir::IntegerOp::Minimum | hir::IntegerOp::Maximum,
                    _
                ))
            );
        if check_both_branches {
            recheck(self, &mut path);
        }
        let mut store = |this: &mut Self, result| {
            if !check_both_branches {
                recheck(this, &mut path);
            }
            this.operations.push(match last {
                PathStep::Index(index) => Operation::VectorStore {
                    vector: path.clone(),
                    index,
                    value: result,
                },
                PathStep::Field { index, .. } => Operation::FieldStore {
                    record: path.clone(),
                    index,
                    value: result,
                },
            });
        };
        if let (Some(hir::IndexUpdate::Builtin(op, position)), Some(left)) = (compound, left) {
            self.update_integer(op, left, right, position, store);
        } else {
            store(self, right);
        }
        if let Some(destination) = result_slot {
            let value = load(self, &path);
            self.operations
                .push(Operation::Assign { destination, value });
        }
    }
}
