//! Track abstract receiver types through lexical scopes, including aliases
//! and shadowing. Concrete expressions are typed by ordinary HIR lowering.
use super::*;
use crate::hir::Type;
use crate::hir::lower::lower_integer_op;
use ast::{Expression as E, Pattern as P, Statement as S};
// An unknown binding still shadows a type parameter or free function.
pub(super) type Scope = HashMap<String, Option<Term>>;
pub(super) type ResultType = Result<Option<Term>, String>;

pub(super) fn bind(scope: &mut Scope, name: &Lexeme, ty: Option<Term>) {
    scope.insert(name.text.clone(), ty);
}

impl Body<'_> {
    fn pattern(&self, scope: &mut Scope, p: &P, ty: Option<Term>) -> Result<(), String> {
        match p {
            P::Named(n, None) => bind(scope, n, ty),
            P::Tuple(xs) => {
                let mut types = match ty {
                    Some(Term::Composite(terms::Constructor::Tuple, fields)) => fields.into_iter(),
                    _ => Vec::new().into_iter(),
                };
                for x in xs {
                    self.pattern(scope, x, types.next())?;
                }
            }
            P::Named(n, Some(xs))
            | P::Variant {
                variant: n,
                payload: xs,
                ..
            } if n.text == "Some" && xs.len() == 1 => {
                let item = match ty {
                    Some(Term::Composite(terms::Constructor::Option, mut fields)) => fields.pop(),
                    _ => None,
                };
                self.pattern(scope, &xs[0], item)?;
            }
            P::Named(_, Some(xs)) | P::Variant { payload: xs, .. } => {
                for x in xs {
                    self.pattern(scope, x, None)?;
                }
            }
            P::Or(xs) => {
                for x in xs {
                    self.pattern(scope, x, ty.clone())?;
                }
            }
            P::Record { fields, .. } => {
                for field in fields {
                    if let ast::PatternField::Field(name, p) = field {
                        self.pattern(scope, p, self.field_type(ty.as_ref(), name)?)?;
                    }
                }
            }
            P::Literal(_) => {}
        }
        Ok(())
    }

    pub(super) fn parameters(
        &mut self,
        params: &[ast::TypedBinding],
        scope: &mut Scope,
    ) -> Result<(), String> {
        for (index, p) in params.iter().enumerate() {
            if let Some(e) = &p.default {
                if let Some(names) = &p.default_names {
                    let inherited = params[..index]
                        .iter()
                        .zip(names.iter())
                        .map(|(earlier, name)| {
                            (
                                name.clone(),
                                scope.get(&earlier.name.text).cloned().flatten(),
                            )
                        })
                        .collect();
                    self.expr(e, &inherited)?;
                } else {
                    self.expr(e, scope)?;
                }
            }
            let ty = if p.name.text == "self" && self.bounds.contains_key("Self") {
                self.owner_term("Self")
            } else {
                self.checked_annotation(&p.ty)?
            };
            bind(scope, &p.name, ty);
        }
        Ok(())
    }

    pub(super) fn function(&mut self, f: &ast::Function, mut scope: Scope) -> Result<(), String> {
        self.parameters(&f.parameters, &mut scope)?;
        let result = f
            .result
            .as_ref()
            .map(|t| self.checked_annotation(t))
            .transpose()?
            .flatten();
        let previous = std::mem::replace(&mut self.result, ReturnTarget::Function(result));
        self.block(&f.body, scope, None)?;
        self.result = previous;
        Ok(())
    }

    fn guard(
        &mut self,
        p: &ast::GuardedPattern,
        ty: Option<Term>,
        scope: &mut Scope,
    ) -> Result<(), String> {
        self.pattern(scope, &p.pattern, ty)?;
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
                let ty = self.expr(e, &scope)?;
                self.condition_type(e, ty.as_ref())?;
            }
        }
        Ok(scope)
    }

    fn block(&mut self, stmts: &[S], mut scope: Scope, tail: Option<&E>) -> ResultType {
        let local_base = self.local_types.len();
        // All type names, including aliases, are visible throughout the
        // block. Check their definitions below, in the declaring scope.
        for s in stmts {
            if let S::TypeDeclaration(decl) = s {
                self.local_types.push(decl.name.text.clone());
            }
        }
        // Local functions are hoisted and may shadow a top-level overload.
        for statement in stmts {
            if let S::Function(f) = statement {
                let site = f.name.position;
                let inputs = f
                    .parameters
                    .iter()
                    .map(|p| self.annotation(&p.ty))
                    .collect();
                self.lambda_parameters.insert(site, inputs);
                if let Some(result) = f.result.as_ref().and_then(|ty| self.annotation(ty)) {
                    self.lambda_results.insert(site, result);
                }
                bind(&mut scope, &f.name, Some(Term::Lambda(site)));
            }
        }
        for s in stmts {
            match s {
                S::Function(f) => self.function(f, scope.clone())?,
                S::Uninitialized {
                    pattern: p,
                    annotation,
                } => self.pattern(
                    &mut scope,
                    p,
                    annotation
                        .as_ref()
                        .map(|t| self.checked_annotation(t))
                        .transpose()?
                        .flatten(),
                )?,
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
                    let binding = if let Some(annotation) = ty {
                        let expected = self.checked_annotation(annotation)?;
                        self.check_result(value, expected.as_ref(), inferred.as_ref())?;
                        expected
                    } else {
                        inferred
                    };
                    self.pattern(&mut scope, p, binding)?;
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
                S::Assign(a) => {
                    self.assignment(a, &scope)?;
                }
                S::Call(c) => {
                    self.call(c, &scope)?;
                }
                S::Write(xs, _) => {
                    for e in xs {
                        if let Some(ty) = self.expr(e, &scope)? {
                            self.check_writer(e, &ty)?;
                        }
                    }
                }
                S::Read(inputs) => {
                    for i in inputs {
                        for e in &i.lengths {
                            self.expr(e, &scope)?;
                        }
                        let ty = match &i.ty {
                            Some(t) => self.checked_annotation(t)?,
                            None => self.binding(&scope, &i.name)?,
                        };
                        if let Some(t) = &ty {
                            self.check_reader(&i.name, t, i.lengths.len())?;
                        }
                        if i.ty.is_some() {
                            bind(&mut scope, &i.name, ty);
                        }
                    }
                }
                S::Return { keyword, value } => {
                    let unit = E::Unit(keyword.position);
                    let e = value.as_ref().unwrap_or(&unit);
                    let actual = self.expr(e, &scope)?;
                    match &self.result {
                        ReturnTarget::Lambda(None) => self.result = ReturnTarget::Lambda(actual),
                        ReturnTarget::Function(expected) | ReturnTarget::Lambda(expected) => {
                            self.check_result(e, expected.as_ref(), actual.as_ref())?;
                        }
                    }
                }
                S::Discard(e) => {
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
                    let mut item = None;
                    match source.as_ref() {
                        ast::ForSource::Sequence(e) => {
                            if let Some(ty) = self.expr(e, &scope)? {
                                item = self.iteration_item(e, ty)?;
                            }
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
                        ast::ForBinding::Name(Some(n)) => bind(&mut inner, n, item),
                        ast::ForBinding::Name(None) => {}
                        ast::ForBinding::Pattern(p) => self.guard(p, item, &mut inner)?,
                    }
                    self.block(body, inner, None)?;
                    self.block(else_block, scope.clone(), None)?;
                }
                S::TypeDeclaration(decl) => {
                    self.check_local_declaration(decl)?;
                }
                S::Break(..) | S::Continue(..) => {}
            }
        }
        let result = match tail {
            Some(e) => {
                let ty = self.expr(e, &scope)?;
                // Explicit returns contribute to the enclosing function or
                // lambda, not to the type of an if/match arm's unreachable tail.
                if !crate::hir::flow::abstract_body::reaches_tail(stmts) {
                    Ok(None)
                } else {
                    Ok(ty)
                }
            }
            None => Ok(None),
        };
        self.local_types.truncate(local_base);
        result
    }

    fn assignment(&mut self, a: &ast::Assignment, scope: &Scope) -> ResultType {
        let mut target = self.binding(scope, &a.name)?;
        for (depth, i) in a.indices.iter().enumerate() {
            target = if let ast::Projection::Index(site, e) = i {
                let key = self.expr(e, scope)?;
                let write = depth + 1 == a.indices.len();
                let item = self.index_type(target.as_ref(), key.as_ref(), e, *site, true)?;
                if !write || a.compound.is_some() {
                    let read = self.index_type(target.as_ref(), key.as_ref(), e, *site, false)?;
                    if let (Some(r), Some(w)) = (&read, &item)
                        && r != w
                    {
                        return Err(site.diagnostic(
                            self.sources,
                            "indexed update requires matching read and write types",
                        ));
                    }
                }
                item
            } else if let ast::Projection::Field(name) = i {
                self.field_type(target.as_ref(), name)?
            } else {
                None
            };
        }
        let value = self.expr(&a.value, scope)?;
        if let Some((op, position)) = a.compound {
            self.binary(lower_integer_op(op), position, true, target.clone(), value)?;
        } else {
            self.check_result(&a.value, target.as_ref(), value.as_ref())?;
        }
        Ok(target)
    }

    fn call(&mut self, c: &ast::Call, scope: &Scope) -> ResultType {
        self.check_type_arguments(&c.type_arguments)?;
        // Ordinary methods and free functions can share a name with a field
        // or local. Only demand Callable if no such fallback can be selected.
        let signatures = self.signatures;
        let sources = self.sources;
        let has_named_candidate = || {
            signatures.methods(&c.name).next().is_some()
                || signatures.named(&c.name, sources).next().is_some()
        };
        let callable = if let Some(e) = &c.callee {
            Some(self.expr(e, scope)?)
        } else {
            scope
                .get(&c.name.text)
                .filter(|_| {
                    !c.method
                        || (!has_named_candidate()
                            && !crate::hir::lower::calls::is_sequence_builtin(&c.name.text))
                })
                .cloned()
        };
        let mut args = Vec::with_capacity(c.arguments.len());
        for e in &c.arguments {
            let inputs = (callable.is_none()
                && args.len() + 1 == c.arguments.len()
                && matches!(
                    e,
                    E::Lambda { .. } | E::Name(_) | E::SpecializedFunction(..)
                ))
            .then(|| {
                crate::hir::lower::calls::iterators::callback_inputs(
                    c,
                    signatures,
                    sources,
                    |decl| {
                        decl.accepts_symbolic_lambda(
                            args.first().and_then(Option::as_ref),
                            c.name.position,
                        )
                    },
                )
            })
            .flatten();
            let arg = if let Some(inputs) = inputs {
                let hints = self.callback_hints(inputs, &args);
                self.callback_argument(&c.name, e, scope, hints.as_deref())?
            } else {
                self.expr(e, scope)?
            };
            args.push(arg);
        }
        if let Some(ty) = callable {
            if let Some(ty) = ty {
                if let Term::Lambda(site) = ty {
                    if !c.type_arguments.is_empty() && !self.families.contains_key(&site) {
                        return Err(error(
                            self.sources,
                            &c.name,
                            "lambda does not take type arguments",
                        ));
                    }
                    return self.invoke_known(site, &c.name, &args, Some(c));
                }
                self.prove_operator(&ty, None, &c.name, "Callable")?;
            }
            return Ok(None);
        }
        if !c.method
            && args.is_empty()
            && !self.local_types.contains(&c.name.text)
            && self.bounds.contains_key(&c.name.text)
        {
            let name = &c.name.text;
            return Err(c.name.position.diagnostic(self.sources, format!(
                "cannot construct type parameter '{name}' with {name}(); use {name}::default() with {name}: Default"
            )));
        }
        if c.method {
            let Some(receiver) = args.first().and_then(Option::as_ref) else {
                return Ok(None);
            };
            let Some(owner) = self.owner_name(receiver) else {
                if let Term::Composite(terms::Constructor::Record(def), _) = receiver
                    && self.records[def.id].iter().any(|(n, _)| *n == c.name.text)
                    && let Ok(Some(ty)) = self.field_type(Some(receiver), &c.name)
                    && self.owner_name(&ty).is_some()
                    && !has_named_candidate()
                {
                    self.prove_operator(&ty, None, &c.name, "Callable")?;
                    return Ok(None);
                }
                if scope.contains_key(&c.name.text) {
                    return Ok(None);
                }
                return self.named_call(c, &args, true);
            };
            let result = self.resolve(
                &owner,
                MemberCall {
                    name: &c.name,
                    dot: true,
                    keywords: &c.keywords,
                    type_arguments: &c.type_arguments,
                    expressions: &c.arguments,
                    args: &args,
                },
                None,
            )?;
            if !matches!(
                self.dispatch.fixed.get(&c.name.position),
                Some(Target::Free)
            ) {
                return Ok(result);
            }
        }
        self.named_call(c, &args, false)
    }

    pub(super) fn expr(&mut self, e: &E, scope: &Scope) -> ResultType {
        let ty = self.infer_expr(e, scope)?;
        if ty.as_ref().is_some_and(|t| !t.within_budget(&mut 16384, 0)) {
            return Err(e.position().diagnostic(
                self.sources,
                "generic expression type expansion limit exceeded",
            ));
        }
        Ok(ty)
    }

    fn infer_expr(&mut self, e: &E, scope: &Scope) -> ResultType {
        match e {
            E::Name(n) => return self.value_name(n, scope),
            E::Call(c) => return self.call(c, scope),
            E::ThreeWay(c) => {
                let left = self.expr(&c.arguments[0], scope)?;
                let right = self.expr(&c.arguments[1], scope)?;
                self.check_comparison(
                    (&c.arguments[0], left.as_ref()),
                    &c.name,
                    (&c.arguments[1], right.as_ref()),
                    "Ord",
                )?;
            }
            E::Variant {
                owner,
                variant,
                invocation,
                payload,
            } => {
                let option = owner.name.text == "Option";
                let inferred_owner = owner.arguments.is_empty()
                    && (option || self.aliases.contains_key(owner.name.text.as_str()));
                if !inferred_owner
                    && self
                        .signatures
                        .contracts
                        .trait_path(owner, self.aliases)
                        .is_none()
                {
                    self.checked_annotation(owner)?;
                }
                let args = payload
                    .iter()
                    .map(|x| self.expr(x, scope))
                    .collect::<Result<Vec<_>, _>>()?;
                if option
                    && (matches!(variant.text.as_str(), "Some" | "None")
                        || self.signatures.associated(&variant.text).next().is_none())
                {
                    return self.option_variant(owner, variant, payload, args);
                }
                if let Some(keywords) = invocation {
                    if owner.arguments.is_empty() && self.bounds.contains_key(&owner.name.text) {
                        return self.resolve(
                            &owner.name.text,
                            MemberCall {
                                name: variant,
                                dot: false,
                                keywords,
                                type_arguments: &[],
                                expressions: payload,
                                args: &args,
                            },
                            None,
                        );
                    }
                    if self
                        .signatures
                        .contracts
                        .trait_path(owner, self.aliases)
                        .is_some()
                        && let Some(Some(receiver)) = args.first()
                        && let Some(subject) = self.owner_name(receiver)
                    {
                        return self.resolve(
                            &subject,
                            MemberCall {
                                name: variant,
                                dot: true,
                                keywords,
                                type_arguments: &[],
                                expressions: payload,
                                args: &args,
                            },
                            Some(&owner.name),
                        );
                    }
                    return self.associated_call(owner, variant, keywords, &args);
                }
            }
            E::Block {
                statements, tail, ..
            } => return self.block(statements, scope.clone(), Some(tail)),
            E::Lambda {
                parameters, body, ..
            } => {
                let result = self.lambda_body(parameters, body, scope, None)?;
                if let Some(ty) = result {
                    self.lambda_results.insert(e.position(), ty);
                }
                if let ast::LambdaParameters::Typed(params) = parameters {
                    let inputs = params.iter().map(|p| self.annotation(&p.ty)).collect();
                    self.lambda_parameters.insert(e.position(), inputs);
                }
                return Ok(Some(Term::Lambda(e.position())));
            }
            E::Match(m) => {
                let ty = self.expr(&m.subject, scope)?;
                let mut result = None;
                for (p, x) in &m.arms {
                    let mut inner = scope.clone();
                    self.guard(p, ty.clone(), &mut inner)?;
                    let arm = self.expr(x, &inner)?;
                    self.check_result(x, result.as_ref(), arm.as_ref())?;
                    result = result.or(arm);
                }
                return Ok(result);
            }
            E::If {
                condition,
                then_value,
                else_value,
                origin,
            } => {
                let inner = self.condition(condition, scope.clone())?;
                let then_ty = self.expr(then_value, &inner)?;
                let else_ty = self.expr(else_value, scope)?;
                if matches!(origin, ast::IfOrigin::Logical(_)) {
                    self.condition_type(then_value, then_ty.as_ref())?;
                    self.condition_type(else_value, else_ty.as_ref())?;
                    return Ok(Some(Term::Atom(Type::Bool)));
                }
                self.check_result(else_value, then_ty.as_ref(), else_ty.as_ref())?;
                return Ok(then_ty.or(else_ty));
            }
            E::Assignment { target, .. } => return self.assignment(target, scope),
            E::Tuple { elements, .. } | E::Vector { elements, .. } => {
                let fields = elements
                    .iter()
                    .map(|x| self.expr(x, scope))
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(if matches!(e, E::Tuple { .. }) {
                    fields
                        .into_iter()
                        .collect::<Option<Vec<_>>>()
                        .map(|ts| Term::Composite(terms::Constructor::Tuple, ts))
                } else {
                    let mut element = None;
                    for (e, ty) in elements.iter().zip(fields) {
                        self.check_result(e, element.as_ref(), ty.as_ref())?;
                        element = element.or(ty);
                    }
                    element.map(|t| Term::Composite(terms::Constructor::Vector, vec![t]))
                });
            }
            E::Record {
                name,
                type_arguments,
                fields,
            } => {
                let record = self.checked_annotation(&TypeName {
                    name: name.clone(),
                    arguments: type_arguments.clone(),
                })?;
                if let Some(Term::Composite(terms::Constructor::Record(def), args)) = &record {
                    let layout = &self.records[def.id];
                    let indices = crate::hir::lower::records::initializer_indices(
                        def,
                        layout,
                        name,
                        fields,
                        self.sources,
                    )?;
                    for ((_, x), i) in fields.iter().zip(indices) {
                        let expected =
                            Term::instantiate_pattern(&layout[i].1, &|index| args[index].clone());
                        let actual = self.expr(x, scope)?;
                        self.check_result(x, Some(&expected), actual.as_ref())?;
                    }
                } else {
                    for (_, x) in fields {
                        self.expr(x, scope)?;
                    }
                }
                return Ok(record);
            }
            E::Field { receiver, name } => {
                let owner = self.expr(receiver, scope)?;
                return self.field_type(owner.as_ref(), name);
            }
            E::LogicalNot { operand, operator } => {
                let Some(ty) = self.expr(operand, scope)? else {
                    return Ok(None);
                };
                return self.logical_not(ty, operator);
            }
            E::Negate { operand, operator }
            | E::Positive { operand, operator }
            | E::BitNot { operand, operator } => {
                let Some(ty) = self.expr(operand, scope)? else {
                    return Ok(None);
                };
                if !ty.bound_by(&HashMap::new()) {
                    let (provider, _) = crate::hir::lower::expressions::unary_trait(operator);
                    self.check_operator(&ty, operator, provider)?;
                    return Ok(self.signatures.contracts.trait_id(provider).map(|id| {
                        Term::Composite(
                            terms::Constructor::Associated(id, "Output".into()),
                            vec![ty],
                        )
                    }));
                }
            }
            E::RepeatVector { value, length, .. } => {
                let t = self.expr(value, scope)?;
                self.expr(length, scope)?;
                return Ok(t.map(|x| Term::Composite(terms::Constructor::Vector, vec![x])));
            }
            E::Index {
                vector,
                index,
                position,
            } => {
                let ty = self.expr(vector, scope)?;
                let key = self.expr(index, scope)?;
                return self.index_type(ty.as_ref(), key.as_ref(), index, *position, false);
            }
            E::Coalesce {
                option: left,
                fallback: right,
                position,
            } => {
                let option = self.expr(left, scope)?;
                let fallback = self.expr(right, scope)?;
                let Some(operand) = option else {
                    return Ok(None);
                };
                let args = [Some(operand)];
                let hook = |text: &str| -> ResultType {
                    let name = Lexeme {
                        text: text.into(),
                        position: *position,
                    };
                    let (rank, ty) = self.symbolic_call(
                        &name,
                        &[],
                        &[],
                        &args,
                        None,
                        self.signatures
                            .named(&name, self.sources)
                            .map(|d| (d, None)),
                    )?;
                    if rank.is_none() {
                        return Err(self.no_matching_call(&name, text, &args));
                    }
                    Ok(ty)
                };
                let test = hook(crate::hooks::COALESCE_TEST)?;
                self.check_known_type(left, Some(&Term::Atom(Type::Bool)), test.as_ref())?;
                let present = hook(crate::hooks::COALESCE_VALUE)?;
                self.check_result(right, present.as_ref(), fallback.as_ref())?;
                return Ok(present);
            }
            E::Binary {
                op,
                operator,
                left,
                right,
            } => {
                let left = self.expr(left, scope)?;
                let right = self.expr(right, scope)?;
                return self.binary(lower_integer_op(*op), operator.position, false, left, right);
            }
            E::Compare { left, first, rest } => {
                let mut prev_expr = left.as_ref();
                let mut prev = self.expr(left, scope)?;
                for part in std::iter::once(first.as_ref()).chain(rest) {
                    let next = self.expr(&part.right, scope)?;
                    let provider = match part.op {
                        ast::ComparisonOp::Equal | ast::ComparisonOp::NotEqual => "PartialEq",
                        _ => "PartialOrd",
                    };
                    self.check_comparison(
                        (prev_expr, prev.as_ref()),
                        &part.operator,
                        (&part.right, next.as_ref()),
                        provider,
                    )?;
                    prev_expr = &part.right;
                    prev = next;
                }
                return Ok(Some(Term::Atom(crate::hir::Type::Bool)));
            }
            E::Unit(_) => return Ok(Some(Term::Atom(Type::Unit))),
            E::SpecializedFunction(n, types) => {
                self.check_type_arguments(types)?;
                if let Some(local) = scope.get(&n.text) {
                    if matches!(local, Some(Term::Lambda(site)) if !self.families.contains_key(site))
                    {
                        return Err(error(
                            self.sources,
                            n,
                            "lambda does not take type arguments",
                        ));
                    }
                    return Ok(None);
                }
                if !self
                    .signatures
                    .named(n, self.sources)
                    .any(|d| self.accepts_specialization(d, types))
                {
                    return Err(error(
                        self.sources,
                        n,
                        format!("no matching function specialization for '{}'", n.text),
                    ));
                }
                return Ok(self.family_value(n, types));
            }
            E::Number(token) => {
                return Ok(Some(Term::Atom(if token.text.ends_with("i128") {
                    Type::Int128
                } else if token.text.contains(['.', 'e', 'E']) {
                    Type::Float
                } else {
                    Type::Int
                })));
            }
            E::Char(_) => return Ok(Some(Term::Atom(Type::Char))),
            E::Str(_) => return Ok(Some(Term::Atom(Type::Str))),
            E::Bool { .. } => return Ok(Some(Term::Atom(Type::Bool))),
        }
        Ok(None)
    }
}
