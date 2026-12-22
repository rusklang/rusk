//! Track abstract receiver types through lexical scopes, including aliases
//! and shadowing. Concrete expressions are typed by ordinary HIR lowering.
use super::*;
use ast::{Expression as E, Pattern as P, Statement as S};
type Scope = HashMap<String, String>;
type ResultType = Result<Option<String>, String>;

fn bind(scope: &mut Scope, name: &Lexeme, ty: Option<String>) {
    if let Some(t) = ty {
        scope.insert(name.text.clone(), t);
    } else {
        scope.remove(&name.text);
    }
}

fn pattern(scope: &mut Scope, p: &P, ty: Option<String>) {
    match p {
        P::Named(n, None) => bind(scope, n, ty),
        P::Tuple(xs) | P::Named(_, Some(xs)) | P::Variant { payload: xs, .. } => {
            for x in xs {
                pattern(scope, x, None);
            }
        }
        P::Or(xs) => {
            for x in xs {
                pattern(scope, x, ty.clone());
            }
        }
        P::Record { fields, .. } => {
            for field in fields {
                if let ast::PatternField::Field(_, p) = field {
                    pattern(scope, p, None);
                }
            }
        }
        P::Literal(_) => {}
    }
}

impl Body<'_> {
    fn annotation(&self, t: &TypeName) -> Option<String> {
        (t.arguments.is_empty() && self.bounds.contains_key(&t.name.text))
            .then(|| t.name.text.clone())
    }

    fn parameters(
        &mut self,
        params: &[ast::TypedBinding],
        scope: &mut Scope,
    ) -> Result<(), String> {
        for p in params {
            if let Some(e) = &p.default {
                self.expr(e, scope)?;
            }
            let ty = if p.name.text == "self" && self.bounds.contains_key("Self") {
                Some("Self".to_owned())
            } else {
                self.annotation(&p.ty)
            };
            bind(scope, &p.name, ty);
        }
        Ok(())
    }

    pub(super) fn function(&mut self, f: &ast::Function, mut scope: Scope) -> Result<(), String> {
        self.parameters(&f.parameters, &mut scope)?;
        self.block(&f.body, scope, None)?;
        Ok(())
    }

    fn guard(
        &mut self,
        p: &ast::GuardedPattern,
        ty: Option<String>,
        scope: &mut Scope,
    ) -> Result<(), String> {
        pattern(scope, &p.pattern, ty);
        if let Some(e) = &p.guard {
            self.expr(e, scope)?;
        }
        Ok(())
    }

    fn condition(&mut self, c: &ast::Condition, mut scope: Scope) -> Result<Scope, String> {
        match c {
            ast::Condition::Pattern { pattern, value } => {
                let ty = self.expr(value, &scope)?;
                self.guard(pattern, ty, &mut scope)?;
            }
            ast::Condition::Expression(e) => {
                self.expr(e, &scope)?;
            }
        }
        Ok(scope)
    }

    fn block(&mut self, stmts: &[S], mut scope: Scope, tail: Option<&E>) -> ResultType {
        for s in stmts {
            match s {
                S::Function(f) => self.function(f, scope.clone())?,
                S::Uninitialized {
                    pattern: p,
                    annotation,
                } => pattern(
                    &mut scope,
                    p,
                    annotation.as_ref().and_then(|t| self.annotation(t)),
                ),
                S::Let {
                    pattern: p,
                    failure,
                    ty,
                    value,
                } => {
                    let inferred = self.expr(value, &scope)?;
                    if let Some((_, body)) = failure {
                        self.block(body, scope.clone(), None)?;
                    }
                    pattern(
                        &mut scope,
                        p,
                        ty.as_ref().map_or(inferred, |t| self.annotation(t)),
                    );
                }
                S::Match(m) => {
                    let ty = self.expr(&m.subject, &scope)?;
                    for (p, body) in &m.arms {
                        let mut inner = scope.clone();
                        self.guard(p, ty.clone(), &mut inner)?;
                        self.block(body, inner, None)?;
                    }
                }
                S::Block(body) => {
                    self.block(body, scope.clone(), None)?;
                }
                S::Assign(a) => self.assignment(a, &scope)?,
                S::Call(c) => {
                    self.call(c, &scope)?;
                }
                S::Write(xs, _) => {
                    for e in xs {
                        self.expr(e, &scope)?;
                    }
                }
                S::Read(inputs) => {
                    for i in inputs {
                        for e in &i.lengths {
                            self.expr(e, &scope)?;
                        }
                        bind(
                            &mut scope,
                            &i.name,
                            i.ty.as_ref().and_then(|t| self.annotation(t)),
                        );
                    }
                }
                S::Discard(e) | S::Return { value: Some(e), .. } => {
                    self.expr(e, &scope)?;
                }
                S::While {
                    condition,
                    body,
                    else_block,
                    ..
                }
                | S::If {
                    condition,
                    then_block: body,
                    else_block,
                } => {
                    let inner = self.condition(condition, scope.clone())?;
                    self.block(body, inner, None)?;
                    self.block(else_block, scope.clone(), None)?;
                }
                S::For {
                    source,
                    binding,
                    body,
                    else_block,
                    ..
                } => {
                    match source.as_ref() {
                        ast::ForSource::Sequence(e) => {
                            self.expr(e, &scope)?;
                        }
                        ast::ForSource::Range {
                            start, end, step, ..
                        } => {
                            self.expr(start, &scope)?;
                            self.expr(end, &scope)?;
                            if let Some(e) = step {
                                self.expr(e, &scope)?;
                            }
                        }
                    }
                    let mut inner = scope.clone();
                    match binding {
                        ast::ForBinding::Name(Some(n)) => bind(&mut inner, n, None),
                        ast::ForBinding::Name(None) => {}
                        ast::ForBinding::Pattern(p) => self.guard(p, None, &mut inner)?,
                    }
                    self.block(body, inner, None)?;
                    self.block(else_block, scope.clone(), None)?;
                }
                S::Break(..)
                | S::Continue(..)
                | S::TypeDeclaration(_)
                | S::Return { value: None, .. } => {}
            }
        }
        match tail {
            Some(e) => self.expr(e, &scope),
            None => Ok(None),
        }
    }

    fn assignment(&mut self, a: &ast::Assignment, scope: &Scope) -> Result<(), String> {
        for i in &a.indices {
            if let ast::Projection::Index(_, e) = i {
                self.expr(e, scope)?;
            }
        }
        self.expr(&a.value, scope)?;
        Ok(())
    }

    fn call(&mut self, c: &ast::Call, scope: &Scope) -> ResultType {
        if let Some(e) = &c.callee {
            self.expr(e, scope)?;
        }
        let mut result = None;
        for (i, e) in c.arguments.iter().enumerate() {
            let ty = self.expr(e, scope)?;
            if i == 0
                && c.method
                && let Some(owner) = ty
            {
                result = self.resolve(&owner, &c.name, true)?;
            }
        }
        Ok(result)
    }

    fn expr(&mut self, e: &E, scope: &Scope) -> ResultType {
        match e {
            E::Name(n) => return Ok(scope.get(&n.text).cloned()),
            E::Call(c) | E::ThreeWay(c) => return self.call(c, scope),
            E::Variant {
                owner,
                variant,
                invocation,
                payload,
            } => {
                for x in payload {
                    self.expr(x, scope)?;
                }
                if invocation.is_some() && owner.arguments.is_empty() {
                    return self.resolve(&owner.name.text, variant, false);
                }
            }
            E::Block {
                statements, tail, ..
            } => return self.block(statements, scope.clone(), Some(tail)),
            E::Lambda {
                parameters, body, ..
            } => {
                let mut inner = scope.clone();
                self.parameters(parameters, &mut inner)?;
                self.expr(body, &inner)?;
            }
            E::Match(m) => {
                let ty = self.expr(&m.subject, scope)?;
                let mut result = None;
                for (p, x) in &m.arms {
                    let mut inner = scope.clone();
                    self.guard(p, ty.clone(), &mut inner)?;
                    result = self.expr(x, &inner)?.or(result);
                }
                return Ok(result);
            }
            E::If {
                condition,
                then_value,
                else_value,
                ..
            } => {
                let inner = self.condition(condition, scope.clone())?;
                return Ok(self
                    .expr(then_value, &inner)?
                    .or(self.expr(else_value, scope)?));
            }
            E::Assignment { target, .. } => self.assignment(target, scope)?,
            E::Tuple { elements, .. } | E::Vector { elements, .. } => {
                for x in elements {
                    self.expr(x, scope)?;
                }
            }
            E::Record { fields, .. } => {
                for (_, x) in fields {
                    self.expr(x, scope)?;
                }
            }
            E::Field {
                receiver: operand, ..
            }
            | E::LogicalNot { operand, .. }
            | E::Negate { operand, .. }
            | E::Positive { operand, .. }
            | E::BitNot { operand, .. } => {
                self.expr(operand, scope)?;
            }
            E::RepeatVector {
                value: left,
                length: right,
                ..
            }
            | E::Index {
                vector: left,
                index: right,
                ..
            }
            | E::Coalesce {
                option: left,
                fallback: right,
                ..
            }
            | E::Binary { left, right, .. } => {
                self.expr(left, scope)?;
                self.expr(right, scope)?;
            }
            E::Compare { left, first, rest } => {
                self.expr(left, scope)?;
                self.expr(&first.right, scope)?;
                for p in rest {
                    self.expr(&p.right, scope)?;
                }
            }
            E::Unit(_)
            | E::Number(_)
            | E::Char(_)
            | E::Str(_)
            | E::Bool { .. }
            | E::SpecializedFunction(..) => {}
        }
        Ok(None)
    }
}
