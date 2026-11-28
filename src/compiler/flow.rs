use super::{context::DoWhileBody, *};
impl Compiler {
    pub(super) fn do_while(
        &mut self,
        body: &Stmt,
        condition: &Expr,
        otherwise: Option<&Stmt>,
        label: Option<Name>,
    ) -> Result<(), String> {
        let id = self.loop_id();
        let body_id = self.loop_id();
        let mut context = LoopContext::new(id, label, None);
        context.do_while_body = Some(DoWhileBody {
            id: body_id,
            continue_states: vec![],
        });
        self.context.loops.push(context);

        let mut condition_value = None;
        let mut loop_body = self.capture(|c| {
            let mut body = c.capture(|c| c.statement(body))?;
            let context = c.context.loops.last_mut().unwrap();
            let body_context = context.do_while_body.take().unwrap();
            if body_context.continue_states.is_empty() {
                c.context.body.instructions.extend(body.instructions);
            } else {
                // A continue leaves the body scope and joins the condition.
                // The enclosing loop still handles break and the next iteration.
                if !c.context.diverged {
                    body.push(Instruction::Break(body_id));
                }
                c.context.body.push(Instruction::Loop { id: body_id, body });
            }
            c.join_loop_paths(body_context.continue_states);
            if c.context.diverged {
                return c.check_unreachable_with(|c| c.condition(condition).map(|_| ()));
            }
            let value = c.condition(condition)?;
            if !c.context.diverged {
                condition_value = Some(value);
            }
            Ok(())
        })?;
        let context = self.context.loops.pop().unwrap();
        if let Some(condition) = condition_value {
            // The else block belongs to the natural exit and cannot target this loop.
            let condition_temps = std::mem::take(&mut self.context.pending_temps);
            let natural_exit = self.capture(|c| {
                if let Some(otherwise) = otherwise {
                    c.context
                        .body
                        .push(Instruction::Release(condition_temps.clone()));
                    c.statement(otherwise)?;
                }
                if !c.context.diverged {
                    c.context.body.push(Instruction::Break(id));
                }
                Ok(())
            })?;
            loop_body.push(Instruction::If {
                condition,
                yes: Body::default(),
                no: natural_exit,
            });
            loop_body.push(Instruction::Release(condition_temps));
        } else if let Some(otherwise) = otherwise {
            self.check_unreachable(otherwise)?;
        }
        self.join_loop_paths(context.break_states);
        self.context.body.push(Instruction::Loop {
            id,
            body: loop_body,
        });
        Ok(())
    }

    fn join_loop_paths(&mut self, paths: Vec<Vec<BTreeMap<String, Variable>>>) {
        let mut paths = paths.into_iter();
        if self.context.diverged
            && let Some(mut first) = paths.next()
        {
            first.truncate(self.context.scopes.len());
            self.context.scopes = first;
            self.context.diverged = false;
        }
        for path in paths {
            self.intersect_initialization(&path);
        }
    }

    pub(super) fn check_unreachable(&mut self, statement: &Stmt) -> Result<(), String> {
        self.check_unreachable_with(|c| c.statement_inner(statement))
    }

    fn check_unreachable_with(
        &mut self,
        check: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let saved_body = std::mem::take(&mut self.context.body);
        let temps = std::mem::take(&mut self.context.pending_temps);
        let loops = self.context.loops.clone();
        let inferred = self.context.inferred_return.clone();
        self.context.diverged = false;
        let result = check(self);
        self.context.body = saved_body;
        self.context.pending_temps = temps;
        self.context.loops = loops;
        self.context.inferred_return = inferred;
        self.context.diverged = true;
        result
    }
    pub(super) fn declare_dead_binding(
        &mut self,
        binding: &Binding,
        ty: &str,
    ) -> Result<(), String> {
        match binding {
            Binding::Name(name) => {
                if name.text != "_" {
                    self.check_variable_name(&name.name)?;
                    self.context.scopes.last_mut().unwrap().insert(
                        name.text.clone(),
                        Variable {
                            scope: self.context.declaration_scope,
                            id: ValueId::Probe,
                            ty: ty.into(),
                            initialized: true,
                            access: name.access.as_ref().map(|annotation| {
                                crate::ir::hir::AccessInfo {
                                    name: name.text.clone(),
                                    declaration: name.span.clone(),
                                    annotation: annotation.clone(),
                                }
                            }),
                            binding: name.binding.as_ref().map(|annotation| {
                                crate::ir::hir::BindingInfo {
                                    name: name.text.clone(),
                                    declaration: name.span.clone(),
                                    annotation: annotation.clone(),
                                }
                            }),
                        },
                    );
                }
            }
            Binding::Tuple(items, _) => {
                let fields = self.records.get(ty).map(|r| r.fields.clone());
                for (i, item) in items.iter().enumerate() {
                    self.declare_dead_binding(
                        item,
                        fields
                            .as_ref()
                            .and_then(|f| f.get(i))
                            .map_or(crate::ir::hir::DIVERGED, |(_, t)| t.text.as_str()),
                    )?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn loop_target(&self, label: Option<&Name>, span: &Span) -> Result<usize, String> {
        if let Some(label) = label {
            self.context
                .loops
                .iter()
                .rposition(|l| l.label.as_ref().is_some_and(|n| n.text == label.text))
                .ok_or_else(|| {
                    label
                        .span
                        .error(format!("unknown loop label '{}'", label.text))
                })
        } else {
            self.context
                .loops
                .len()
                .checked_sub(1)
                .ok_or_else(|| span.error("break or continue outside a loop"))
        }
    }
    pub(super) fn block_expression(
        &mut self,
        statements: &[Stmt],
        tail: Option<&Expr>,
        expected: Option<&str>,
        span: &Span,
    ) -> Result<Value, String> {
        let outer = std::mem::take(&mut self.context.pending_temps);
        self.context.scopes.push(BTreeMap::new());
        let mut result = Value::never();
        let slot = self.temp();
        let body = self.with_declaration_scope(|c| {
            c.capture(|c| {
                let statements = c.prepare_block_declarations(statements)?;
                let tail = tail.map(|tail| c.scoped_expression(tail)).transpose()?;
                for statement in &statements {
                    c.statement(statement)?;
                }
                if c.context.diverged
                    && let Some(tail) = &tail
                {
                    c.statement(&Stmt::Expr(tail.clone()))?;
                }
                if !c.context.diverged {
                    result = if let Some(tail) = &tail {
                        c.expr(tail, expected)?
                    } else {
                        c.literal("Unit", "", span)?
                    };
                    if !c.context.diverged {
                        if let Some(expected) = expected {
                            c.same(expected, &result.ty, span)?;
                        }
                        c.context.body.push(Instruction::Rebind {
                            span: None,
                            target: Place::Local(slot.clone()),
                            value: result.clone(),
                        });
                        c.release_temps();
                    }
                }
                Ok(())
            })
        })?;
        self.context.scopes.pop();
        self.context.pending_temps = outer;
        if self.context.diverged {
            self.context.body.push(Instruction::Scope(body));
            return Ok(Value::never());
        }
        let result = Value {
            id: slot,
            ty: result.ty,
        };
        self.context.body.push(Instruction::Declare {
            result: result.clone(),
            initial: None,
        });
        self.context.body.push(Instruction::Scope(body));
        self.context.pending_temps.push(result.id.clone());
        Ok(result)
    }
}
