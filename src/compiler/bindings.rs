use super::*;
impl Compiler {
    pub(super) fn declare_annotated(
        &mut self,
        name: &DeclaredName,
        ty: String,
        value: Option<Value>,
    ) -> Result<(), String> {
        let mut name = name.clone();
        if access_types::inner(&ty).is_some() {
            name.access = Some(access_types::info(&name.span, &name.text).annotation);
        }
        let name = &name;
        if let Some(annotation) = &name.escape {
            let Some(Value {
                id: ValueId::Parameter(parameter),
                ..
            }) = &value
            else {
                return Err(annotation
                    .span
                    .error("escape modifiers require a parameter identity"));
            };
            self.context.body.push(Instruction::AnnotateEscape {
                parameter: *parameter,
                info: crate::ir::hir::EscapeInfo {
                    name: name.text.clone(),
                    declaration: name.span.clone(),
                    annotation: annotation.clone(),
                },
            });
        }
        self.declare(&name.name, ty, value)?;
        if let Some(annotation) = &name.binding {
            let info = crate::ir::hir::BindingInfo {
                name: name.text.clone(),
                declaration: name.span.clone(),
                annotation: annotation.clone(),
            };
            let variable = self
                .context
                .scopes
                .last_mut()
                .unwrap()
                .get_mut(&name.text)
                .unwrap();
            variable.binding = Some(info.clone());
            self.context.body.push(Instruction::AnnotateBinding {
                value: Value {
                    id: variable.id.clone(),
                    ty: variable.ty.clone(),
                },
                info,
            });
        }
        if let Some(annotation) = &name.access {
            let info = crate::ir::hir::AccessInfo {
                name: name.text.clone(),
                declaration: name.span.clone(),
                annotation: annotation.clone(),
            };
            let variable = self
                .context
                .scopes
                .last_mut()
                .unwrap()
                .get_mut(&name.text)
                .unwrap();
            variable.access = Some(info.clone());
            self.context.body.push(Instruction::AnnotateAccess {
                value: Value {
                    id: variable.id.clone(),
                    ty: variable.ty.clone(),
                },
                info,
            });
        }
        Ok(())
    }
    pub(super) fn rebind_variable(
        &mut self,
        name: &Name,
        variable: &Variable,
        value: Value,
        span: &Span,
    ) -> Result<(), String> {
        self.same(&variable.ty, &value.ty, span)?;
        self.check_fixed_rebind(variable, span)?;
        self.context.body.push(Instruction::Rebind {
            span: Some(span.clone()),
            target: Place::Local(variable.id.clone()),
            value,
        });
        for scope in self.context.scopes.iter_mut().rev() {
            if let Some(binding) = scope.get_mut(&name.text) {
                binding.initialized = true;
                break;
            }
        }
        Ok(())
    }

    pub(super) fn check_fixed_rebind(
        &self,
        variable: &Variable,
        span: &Span,
    ) -> Result<(), String> {
        if variable.initialized
            && let Some(info) = &variable.binding
            && info.annotation.mode == BindingMode::Fixed
        {
            return Err(crate::analysis::bindings::rebinding_error(info, span));
        }
        Ok(())
    }
}
