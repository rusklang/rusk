use super::*;

impl FunctionEmitter<'_, '_> {
    pub(super) fn call(
        &mut self,
        position: Option<crate::source::Position>,
        destination: Option<LocalId>,
        function: usize,
        arguments: &[CallArgument],
    ) {
        let callee = &self.functions[function];
        let parameters = callee.parameter_types();
        let return_type = callee.return_type;
        assert_eq!(arguments.len(), parameters.len(), "argument count mismatch");
        let mut arguments = arguments
            .iter()
            .zip(parameters)
            .zip(&callee.ref_parameters)
            .map(|((&argument, &ty), &by_ref)| match (argument, by_ref) {
                (CallArgument::Ref(LocalId(slot)), true) => {
                    assert_eq!(self.locals[slot], ty);
                    format!("ptr %slot{slot}")
                }
                (
                    CallArgument::FieldRef {
                        root,
                        index,
                        ty: child,
                    },
                    true,
                ) => {
                    assert_eq!(ty, child);
                    let owner = self.locals[root.0];
                    let base = self.aggregate_address(format!("%slot{}", root.0), owner);
                    let slot = self.field_address(&base, owner, index);
                    format!("ptr {slot}")
                }
                (CallArgument::Value(argument), false) => {
                    let value = self.operand(argument, ty);
                    if self.inline.owns_heap(ty) {
                        let Operand::Local(LocalId(slot)) = argument else {
                            unreachable!("a sequence argument requires an owned local");
                        };
                        writeln!(self.ir, "  store ptr null, ptr %slot{slot}").unwrap();
                    }
                    format!("{} {value}", llvm_type(self.inline, ty))
                }
                _ => unreachable!("LIR call argument mode does not match the parameter"),
            })
            .collect::<Vec<_>>();
        if callee.track_caller {
            let location = self
                .errors
                .location(self.function, position.expect("library call site"));
            arguments.push(format!("%rusk.loc {location}"));
        }
        let arguments = arguments.join(", ");
        let ty = return_type.map_or_else(|| "void".into(), |ty| llvm_type(self.inline, ty));
        let call = format_args!("call {ty} @rusk.fn.{function}({arguments})");
        if let Some(destination) = destination {
            let ty = return_type.expect("a call destination requires a return type");
            let value = self.temporary(call);
            self.store(destination, ty, &value);
        } else if return_type.is_some_and(|ty| self.inline.owns_heap(ty)) {
            let value = self.temporary(call);
            self.drop_sequence(&value, return_type.unwrap());
        } else {
            writeln!(self.ir, "  {call}").unwrap();
        }
        if self.fallible[function] {
            self.needs_cleanup = true;
            let failed = self.temporary("load i1, ptr @rusk.failed");
            let next = self.next_temp;
            writeln!(
                self.ir,
                "  br i1 {failed}, label %failure.cleanup, label %call.ok.{next}\ncall.ok.{next}:"
            )
            .unwrap();
        }
    }
}
