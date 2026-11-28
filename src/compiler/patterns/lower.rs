use super::*;
use crate::frontend::ast::{LetElse, MatchArm};

#[derive(Clone)]
struct Probe {
    matched: Value,
    bindings: Vec<(Name, Value)>,
}

struct GuardSuccess {
    scopes: Vec<BTreeMap<String, Variable>>,
    diverged: bool,
}

pub(in crate::compiler) struct PatternCondition {
    pub value: Value,
    bindings: Vec<(Name, Value)>,
    guard: Option<GuardSuccess>,
}

impl Compiler {
    fn pattern_probe(&mut self, pattern: &TypedPattern, value: Value) -> Result<Probe, String> {
        let mut bindings = vec![];
        for (_, (name, ty)) in pattern.bindings()? {
            let result = Value {
                id: self.temp(),
                ty,
            };
            self.context.body.push(Instruction::Declare {
                result: result.clone(),
                initial: None,
            });
            self.context.pending_temps.push(result.id.clone());
            bindings.push((name, result));
        }
        let matched = self.literal("Bool", "false", &pattern.span)?;
        let yes = self.literal("Bool", "true", &pattern.span)?;
        let probe = Probe { matched, bindings };
        self.pattern_tasks(
            &[(pattern.clone(), value)],
            BTreeMap::new(),
            &probe,
            &yes,
            &mut 100_000,
        )?;
        Ok(probe)
    }

    fn pattern_branch(
        &mut self,
        condition: Value,
        action: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let outer = std::mem::take(&mut self.context.pending_temps);
        let body = self.capture(|c| {
            action(c)?;
            c.release_temps();
            Ok(())
        })?;
        self.context.pending_temps = outer;
        self.context.body.push(Instruction::If {
            condition,
            yes: body,
            no: Body::default(),
        });
        Ok(())
    }
    fn pattern_tasks(
        &mut self,
        tasks: &[(TypedPattern, Value)],
        mut bindings: BTreeMap<String, Value>,
        probe: &Probe,
        yes: &Value,
        budget: &mut usize,
    ) -> Result<(), String> {
        let Some(((pattern, value), tail)) = tasks.split_first() else {
            for (name, slot) in &probe.bindings {
                self.context.body.push(Instruction::Rebind {
                    span: None,
                    target: Place::Local(slot.id.clone()),
                    value: bindings[&name.text].clone(),
                });
            }
            self.context.body.push(Instruction::StoreBool {
                target: probe.matched.clone(),
                value: yes.clone(),
            });
            return Ok(());
        };
        if *budget == 0 {
            return Err(pattern.span.error("pattern lowering limit exceeded"));
        }
        *budget -= 1;
        let value = self.readonly_view(value.clone(), &pattern.span);
        match &pattern.kind {
            Kind::Wild(name) => {
                if let Some(n) = name {
                    bindings.insert(n.text.clone(), value.clone());
                }
                self.pattern_tasks(tail, bindings, probe, yes, budget)
            }
            Kind::Or(alternatives) => {
                for alternative in alternatives {
                    let condition =
                        self.call("__not__", vec![probe.matched.clone()], None, &pattern.span)?;
                    let mut next = vec![(alternative.clone(), value.clone())];
                    next.extend_from_slice(tail);
                    self.pattern_branch(condition, |c| {
                        c.pattern_tasks(&next, bindings.clone(), probe, yes, budget)
                    })?;
                }
                Ok(())
            }
            Kind::Constructor(constructor, fields) => {
                let condition = match constructor {
                    Constructor::Variant(index) => Some(self.emit(
                        "Bool",
                        Rvalue::VariantTest {
                            owner: value.clone(),
                            index: *index,
                        },
                    )),
                    Constructor::Literal(_) => Some(self.call(
                        "__eq__",
                        vec![value.clone(), pattern.literal.clone().unwrap()],
                        None,
                        &pattern.span,
                    )?),
                    Constructor::Product => None,
                };
                let action = |c: &mut Self| {
                    let mut next = vec![];
                    for (index, field) in fields.iter().enumerate() {
                        if matches!(field.kind, Kind::Wild(None)) {
                            continue;
                        }
                        let expression = match constructor {
                            Constructor::Variant(variant) => Rvalue::VariantField {
                                owner: value.clone(),
                                variant: *variant,
                                index,
                            },
                            _ => Rvalue::Field {
                                owner: value.clone(),
                                index,
                            },
                        };
                        let item = c.emit(&field.ty, expression);
                        next.push((field.clone(), item));
                    }
                    next.extend_from_slice(tail);
                    c.pattern_tasks(&next, bindings, probe, yes, budget)
                };
                if let Some(condition) = condition {
                    self.pattern_branch(condition, action)
                } else {
                    action(self)
                }
            }
        }
    }
    pub(in crate::compiler) fn pattern_condition(
        &mut self,
        condition: &Condition,
    ) -> Result<PatternCondition, String> {
        let plain = |value| PatternCondition {
            value,
            bindings: vec![],
            guard: None,
        };
        match condition {
            Condition::Expr(e) => Ok(plain(self.condition(e)?)),
            Condition::Let(pattern, source, guard) => {
                let value = self.expr(source, None)?;
                if self.context.diverged {
                    return Ok(plain(Value::never()));
                }
                self.pattern_value_condition(pattern, value, guard.as_deref())
            }
        }
    }

    pub(in crate::compiler) fn pattern_value_condition(
        &mut self,
        pattern: &Pattern,
        value: Value,
        guard: Option<&Expr>,
    ) -> Result<PatternCondition, String> {
        let pattern = self.resolve_pattern(pattern, &value.ty)?;
        let probe = self.pattern_probe(&pattern, value)?;
        let (value, guard) = if let Some(guard) = guard {
            let (value, success) = self.evaluate_pattern_guard(&probe, guard, &guard.span)?;
            (value, Some(success))
        } else {
            (probe.matched, None)
        };
        Ok(PatternCondition {
            value,
            bindings: probe.bindings,
            guard,
        })
    }

    pub(in crate::compiler) fn let_else(&mut self, declaration: &LetElse) -> Result<(), String> {
        if let Some(ty) = &declaration.ty {
            self.check_type(ty)?;
        }
        let (expression, copied) = match &declaration.initializer {
            Initializer::Shared(expression) => (expression, false),
            Initializer::Copied(expression) => (expression, true),
        };
        let expected = declaration.ty.as_ref().map(|ty| ty.text.as_str());
        let mut value = self.expr(expression, expected)?;
        let annotate = |name| DeclaredName {
            binding: declaration.binding.clone(),
            access: declaration.access.clone(),
            ..DeclaredName::plain(name)
        };
        if self.context.diverged {
            let loops = self.context.loops.clone();
            let inferred = self.context.inferred_return.clone();
            self.context.diverged = false;
            self.let_else_failure(declaration)?;
            self.context.loops = loops;
            self.context.inferred_return = inferred;
            self.context.diverged = true;

            if let Some(ty) = expected {
                let pattern = self.resolve_pattern(&declaration.pattern, ty)?;
                for (name, ty) in pattern.bindings()?.into_values() {
                    self.declare_dead_binding(&Binding::Name(annotate(name)), &ty)?;
                }
            } else {
                let mut names = Vec::new();
                dead_pattern_names(&declaration.pattern, &mut names);
                for name in names {
                    self.declare_dead_binding(
                        &Binding::Name(annotate(name.clone())),
                        crate::ir::hir::DIVERGED,
                    )?;
                }
            }
            return Ok(());
        }
        if copied {
            value = self.copy_value(value, &expression.span)?;
        }
        if let Some(ty) = expected {
            self.same(ty, &value.ty, &expression.span)?;
            value = self.qualify_value(value, ty, &expression.span);
        }
        let pattern = self.resolve_pattern(&declaration.pattern, &value.ty)?;
        let probe = self.pattern_probe(&pattern, value)?;
        let failure = self.let_else_failure(declaration)?;
        self.context.body.push(Instruction::If {
            condition: probe.matched,
            yes: Body::default(),
            no: failure,
        });
        for (name, value) in probe.bindings {
            self.declare_annotated(&annotate(name), value.ty.clone(), Some(value))?;
        }
        Ok(())
    }

    fn let_else_failure(&mut self, declaration: &LetElse) -> Result<Body, String> {
        let before = self.context.scopes.clone();
        let failure = self.capture(|c| c.statement(&declaration.otherwise))?;
        if !self.context.diverged {
            return Err(declaration.else_span.error("let ... else block must exit"));
        }
        self.context.scopes = before;
        self.context.diverged = false;
        Ok(failure)
    }

    pub(in crate::compiler) fn scoped_pattern_values(
        &mut self,
        bindings: &[(Name, Value)],
        action: impl FnOnce(&mut Self) -> Result<Value, String>,
    ) -> Result<Value, String> {
        if bindings.is_empty() {
            return action(self);
        }
        let outer = std::mem::take(&mut self.context.pending_temps);
        self.context.scopes.push(BTreeMap::new());
        let mut result = Value::never();
        let slot = self.temp();
        let body = self.capture(|c| {
            for (name, value) in bindings {
                c.declare(name, value.ty.clone(), Some(value.clone()))?;
            }
            result = action(c)?;
            if !c.context.diverged {
                c.context.body.push(Instruction::Rebind {
                    span: None,
                    target: Place::Local(slot.clone()),
                    value: result.clone(),
                });
                c.release_temps();
            }
            Ok(())
        })?;
        self.context.scopes.pop();
        self.context.pending_temps = outer;
        if self.context.diverged {
            self.context.body.push(Instruction::Scope(body));
            return Ok(Value::never());
        }
        result.id = slot;
        self.context.body.push(Instruction::Declare {
            result: result.clone(),
            initial: None,
        });
        self.context.body.push(Instruction::Scope(body));
        self.context.pending_temps.push(result.id.clone());
        Ok(result)
    }
    pub(in crate::compiler) fn pattern_statement(
        &mut self,
        condition: &PatternCondition,
        statement: &Stmt,
    ) -> Result<(), String> {
        if let Some(guard) = &condition.guard {
            self.context.scopes = guard.scopes.clone();
            self.context.diverged = guard.diverged;
        }
        if condition.bindings.is_empty() {
            self.statement(statement)?;
        } else {
            self.context.scopes.push(BTreeMap::new());
            let body = self.capture(|c| {
                for (name, value) in &condition.bindings {
                    c.declare(name, value.ty.clone(), Some(value.clone()))?;
                }
                c.statement(statement)
            });
            self.context.scopes.pop();
            self.context.body.push(Instruction::Scope(body?));
        }
        if condition.guard.as_ref().is_some_and(|guard| guard.diverged) {
            self.context.body.push(Instruction::Unreachable);
        }
        Ok(())
    }

    pub(in crate::compiler) fn pattern_expression(
        &mut self,
        condition: &PatternCondition,
        expression: &Expr,
        expected: Option<&str>,
    ) -> Result<Value, String> {
        self.pattern_value_after_guard(
            &condition.bindings,
            condition.guard.as_ref(),
            expression,
            expected,
        )
    }

    fn pattern_value_after_guard(
        &mut self,
        bindings: &[(Name, Value)],
        guard: Option<&GuardSuccess>,
        expression: &Expr,
        expected: Option<&str>,
    ) -> Result<Value, String> {
        if let Some(guard) = guard {
            self.context.scopes = guard.scopes.clone();
        }
        self.scoped_pattern_values(bindings, |c| {
            if guard.is_some_and(|guard| guard.diverged) {
                c.context.diverged = true;
                c.check_unreachable(&Stmt::Expr(expression.clone()))?;
                c.context.body.push(Instruction::Unreachable);
                Ok(Value::never())
            } else {
                c.expr(expression, expected)
            }
        })
    }

    fn evaluate_pattern_guard(
        &mut self,
        probe: &Probe,
        guard: &Expr,
        span: &Span,
    ) -> Result<(Value, GuardSuccess), String> {
        let mut success = None;
        let value = self.conditional(
            probe.matched.clone(),
            Some("Bool"),
            |c, _| {
                let value = c.scoped_pattern_values(&probe.bindings, |c| {
                    let result = c.condition(guard)?;
                    if !c.context.diverged {
                        let writeback = c.capture(|c| {
                            for (name, slot) in &probe.bindings {
                                let current = c.find_var(name)?;
                                c.context.body.push(Instruction::Rebind {
                                    span: None,
                                    target: Place::Local(slot.id.clone()),
                                    value: Value {
                                        id: current.id,
                                        ty: current.ty,
                                    },
                                });
                            }
                            Ok(())
                        })?;
                        c.context.body.push(Instruction::If {
                            condition: result.clone(),
                            yes: writeback,
                            no: Body::default(),
                        });
                    }
                    Ok(result)
                })?;
                success = Some(GuardSuccess {
                    scopes: c.context.scopes.clone(),
                    diverged: c.context.diverged,
                });
                Ok(value)
            },
            |c, _| c.literal("Bool", "false", span),
            span,
        )?;
        Ok((value, success.unwrap()))
    }
    pub(in crate::compiler) fn match_expression(
        &mut self,
        source: &Expr,
        arms: &[MatchArm],
        expected: Option<&str>,
        span: &Span,
    ) -> Result<Value, String> {
        let value = self.expr(source, None)?;
        if self.context.diverged {
            return Ok(Value::never());
        }
        let typed = self.check_match_patterns(arms, &value.ty, span)?;
        let probes = typed
            .iter()
            .map(|p| self.pattern_probe(p, value.clone()))
            .collect::<Result<Vec<_>, _>>()?;
        self.pattern_arms(arms, &probes, expected, span)
    }

    pub(super) fn check_match_patterns(
        &mut self,
        arms: &[MatchArm],
        ty: &str,
        span: &Span,
    ) -> Result<Vec<TypedPattern>, String> {
        let mut coverage = vec![];
        let mut typed = vec![];
        for arm in arms {
            let pattern = self.resolve_pattern(&arm.pattern, ty)?;
            if self
                .pattern_witness(&coverage, std::slice::from_ref(&pattern))?
                .is_none()
            {
                return Err(pattern
                    .span
                    .error("unreachable match arm (duplicate or covered pattern)"));
            }
            if arm.guard.is_none() {
                coverage.push(vec![pattern.clone()]);
            }
            typed.push(pattern);
        }
        let wildcard = TypedPattern::wild(ty, span);
        if let Some(missing) = self.pattern_witness(&coverage, &[wildcard])? {
            return Err(span.error(format!(
                "non-exhaustive match; missing: {}",
                missing.join(", ")
            )));
        }
        Ok(typed)
    }
    fn pattern_arms(
        &mut self,
        arms: &[crate::frontend::ast::MatchArm],
        probes: &[Probe],
        expected: Option<&str>,
        span: &Span,
    ) -> Result<Value, String> {
        if arms.len() == 1 {
            return self
                .scoped_pattern_values(&probes[0].bindings, |c| c.expr(&arms[0].body, expected));
        }
        let (condition, success) = if let Some(guard) = &arms[0].guard {
            let (condition, success) = self.evaluate_pattern_guard(&probes[0], guard, span)?;
            (condition, Some(success))
        } else {
            (probes[0].matched.clone(), None)
        };
        self.conditional(
            condition,
            expected,
            |c, h| {
                c.pattern_value_after_guard(&probes[0].bindings, success.as_ref(), &arms[0].body, h)
            },
            |c, h| c.pattern_arms(&arms[1..], &probes[1..], h, span),
            span,
        )
    }
}

// A diverging initializer has no value type. Retain the syntactic bindings
// for checking subsequent unreachable statements.
fn dead_pattern_names<'a>(pattern: &'a Pattern, names: &mut Vec<&'a Name>) {
    match &pattern.kind {
        PatternKind::Named(name, None) if name.text != "_" && !name.text.contains([':', '<']) => {
            names.push(name);
        }
        PatternKind::Named(_, Some(children)) | PatternKind::Tuple(children) => {
            for child in children {
                dead_pattern_names(child, names);
            }
        }
        PatternKind::Record(_, fields, _) => {
            for (_, child) in fields {
                dead_pattern_names(child, names);
            }
        }
        PatternKind::Or(children) => dead_pattern_names(&children[0], names),
        _ => {}
    }
}
