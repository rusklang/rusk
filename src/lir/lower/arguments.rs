use super::*;

impl FunctionLowering<'_> {
    pub(super) fn snapshot(&mut self, value: Operand) -> Operand {
        let Operand::Local(LocalId(index)) = value else {
            return value;
        };
        if index >= self.named_locals {
            return value;
        }
        self.copy_operand(value)
    }

    pub(super) fn copy_operand(&mut self, value: Operand) -> Operand {
        let destination = self.local(value.ty(&self.locals));
        self.operations
            .push(Operation::Assign { destination, value });
        Operand::Local(destination)
    }

    pub(super) fn value_before(&mut self, value: &hir::Value, later: &hir::Value) -> Operand {
        let value = self.value(value);
        self.preserve_before(value, later)
    }

    pub(super) fn preserve_before(&mut self, value: Operand, later: &hir::Value) -> Operand {
        if let Operand::Local(LocalId(index)) = value
            && index < self.named_locals
            && later.may_write(hir::LocalId(index))
        {
            return self.snapshot(value);
        }
        value
    }

    pub(super) fn value_argument(
        &mut self,
        function: hir::FunctionId,
        index: usize,
        value: Operand,
    ) -> CallArgument {
        if self.storage.borrowed[function.0][index] {
            let Operand::Local(id) = value else {
                unreachable!("aggregate argument has a slot")
            };
            CallArgument::Ref(id)
        } else {
            CallArgument::Value(self.snapshot(value))
        }
    }

    pub(super) fn call(&mut self, call: &hir::Call, destination: Option<LocalId>) {
        if let Some(receiver) = &call.receiver {
            self.value(receiver);
        }
        let arguments = call
            .arguments
            .iter()
            .enumerate()
            .map(|(i, arg)| self.call_argument(call, i, arg))
            .collect();
        self.operations.push(Operation::Call {
            destination,
            function: FunctionId(call.function.0),
            position: Some(call.position),
            arguments,
        });
    }

    pub(super) fn call_argument(
        &mut self,
        call: &hir::Call,
        i: usize,
        argument: &hir::Argument,
    ) -> CallArgument {
        // These locals are synthetic receivers for mixed native and trait
        // paths. Only a borrowed or ref parameter may point at the path.
        if i == 0 && !self.nested_places.is_empty() {
            let receiver = match argument {
                hir::Argument::Ref(id) | hir::Argument::Value(hir::Value::Local(id, _)) => {
                    Some(*id)
                }
                _ => None,
            };
            if let Some((_, path)) = self
                .nested_places
                .iter()
                .rev()
                .find(|(id, _)| Some(*id) == receiver)
            {
                if matches!(argument, hir::Argument::Ref(_))
                    || self.storage.borrowed[call.function.0][i]
                {
                    return CallArgument::PathRef(Box::new(path.clone()));
                }
                let mut owner = path.clone();
                let value = match owner.indices.pop().expect("nested receiver") {
                    super::super::PathStep::Index(key) => self.path_load(&owner, key),
                    super::super::PathStep::Field { index, ty } => {
                        self.field_load(owner, index, ty)
                    }
                };
                return CallArgument::Value(value);
            }
        }
        match argument {
            hir::Argument::Value(arg) => {
                if self.storage.borrowed[call.function.0][i]
                    && let hir::Value::Field {
                        receiver,
                        index,
                        ty,
                    } = arg
                    && let hir::Value::Local(root, _) = **receiver
                    && !call.arguments[i + 1..]
                        .iter()
                        .any(|later| later.may_write(root))
                {
                    self.read_local(root, Some(call.position));
                    return CallArgument::FieldRef {
                        root: LocalId(root.0),
                        index: *index,
                        ty: self.storage.ty(ty),
                    };
                }
                let mut value = self.value(arg);
                if self.storage.borrowed[call.function.0][i]
                    && let Operand::Local(LocalId(id)) = value
                    && call.arguments[i + 1..]
                        .iter()
                        .any(|later| later.may_write(hir::LocalId(id)))
                {
                    value = self.snapshot(value);
                }
                self.value_argument(call.function, i, value)
            }
            hir::Argument::FieldRef { root, index, ty } => {
                self.read_local(*root, Some(call.position));
                CallArgument::FieldRef {
                    root: LocalId(root.0),
                    index: *index,
                    ty: self.storage.ty(ty),
                }
            }
            hir::Argument::Ref(local) => {
                self.read_local(*local, Some(call.position));
                CallArgument::Ref(LocalId(local.0))
            }
        }
    }
}
