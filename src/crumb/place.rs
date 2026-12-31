//! A writable path keeps normalized keys, not pointers into reallocatable
//! buffers. Resolve it again after expressions that can replace the root.
use super::*;

enum Step {
    Field(String, usize),
    Index(Type, String, Position),
}
pub(super) struct Place {
    root: LocalId,
    steps: Vec<Step>,
    ty: Type,
}

impl FunctionEmitter<'_> {
    pub(super) fn resolve(&mut self, place: &Place) -> Result<String> {
        let mut ptr = format!("%l{}", place.root.0);
        for step in &place.steps {
            ptr = match step {
                Step::Field(ty, i) => self.instruction(format!("fieldptr {ty}, {ptr}, {i}")),
                Step::Index(t, i, pos) => {
                    let seq = self.writable(t, &ptr);
                    self.checked_at(t, &seq, i, *pos)?
                }
            };
        }
        Ok(ptr)
    }

    pub(super) fn place(
        &mut self,
        root: LocalId,
        path: &[Projection],
        write_only: bool,
    ) -> Result<Place> {
        let mut place = Place {
            root,
            steps: vec![],
            ty: self.locals[root.0].clone(),
        };
        for (depth, projection) in path.iter().enumerate() {
            match projection {
                Projection::Field { index, ty } => {
                    place.steps.push(Step::Field(self.repr(&place.ty)?, *index));
                    place.ty = ty.clone();
                }
                Projection::Index(pos, index) => {
                    let raw = self.value(index)?;
                    let ptr = self.resolve(&place)?;
                    let seq = self.instruction(format!("load $Seq, {ptr}"));
                    let len = self.part(&seq, 1);
                    let key = self.normalize(&raw, &len);
                    if !write_only || depth + 1 != path.len() {
                        self.checked_at(&place.ty, &seq, &key, *pos)?;
                    }
                    let child = place
                        .ty
                        .sequence_element()
                        .ok_or("expected an indexed sequence")?;
                    place.steps.push(Step::Index(place.ty, key, *pos));
                    place.ty = child;
                }
                Projection::PendingField(_) => return unsupported("pending fields"),
            }
        }
        Ok(place)
    }

    pub(super) fn set_index(
        &mut self,
        id: LocalId,
        path: &[Projection],
        update: Option<IndexUpdate>,
        v: &Value,
        result: Option<LocalId>,
    ) -> Result<()> {
        let place = self.place(id, path, update.is_none())?;
        let t = &place.ty;
        let e = self.repr(t)?;
        let old = if let Some(op) = update {
            let ptr = self.resolve(&place)?;
            let x = self.instruction(format!("load {e}, {ptr}"));
            let copy = self.copy_value(t, &x);
            match op {
                IndexUpdate::Capture(slot) | IndexUpdate::Nested(slot) => {
                    self.store(slot, &copy)?;
                    None
                }
                IndexUpdate::Builtin(..) => Some(copy),
            }
        } else {
            None
        };
        let mut x = if let Some(a) = &old {
            self.following(t, a, v)?
        } else {
            self.value(v)?
        };
        if let (Some(IndexUpdate::Builtin(op, p)), Some(a)) = (update, old) {
            if matches!(op, IntegerOp::Minimum | IntegerOp::Maximum) {
                self.conditional_store(t, op, &a, &x, |this| this.store_place(&place, &x))?;
                // Only the expression form needs a valid location on both paths.
                if let Some(slot) = result {
                    let ptr = self.resolve(&place)?;
                    let current = self.instruction(format!("load {e}, {ptr}"));
                    let copy = self.copy_value(t, &current);
                    self.store(slot, &copy)?;
                }
                return Ok(());
            }
            if aggregate(t) && matches!(op, IntegerOp::Add) {
                x = self.concat(t, &a, &x, p)?;
            } else {
                x = self.binary(op, scalar(t)?, &a, &x, p)?;
            }
        }
        self.store_place(&place, &x)?;
        if let Some(slot) = result {
            let copy = self.copy_value(t, &x);
            self.store(slot, &copy)?;
        }
        Ok(())
    }

    fn store_place(&mut self, place: &Place, x: &str) -> Result<()> {
        // The RHS is owned here, but the destination can still fail its
        // bounds check (including after a resize in the RHS).
        let t = &place.ty;
        let mark = self.snapshots.len();
        self.protect(t, x);
        let ptr = self.resolve(place)?;
        self.snapshots.truncate(mark);
        let e = self.repr(t)?;
        if aggregate(t) {
            let old = self.instruction(format!("load {e}, {ptr}"));
            self.drop_value(t, &old);
        }
        self.emit(format!("store {e} {x}, {ptr}"));
        Ok(())
    }
}
