//! Infer symbolic arguments for calls inside generic bodies. A caller's
//! type variables stay rigid even when a concrete impl exists for one use.
use super::*;
use crate::hir::lower::functions::MethodPriority;
use generics::Declaration;

impl Body<'_> {
    pub(super) fn owner_term(&self, name: &str) -> Option<Term> {
        if name == "Self" && self.bounds.contains_key(name) {
            return Some(Term::Variable(self.decl.function.name.position));
        }
        if let Some(p) = self
            .decl
            .function
            .type_parameters
            .iter()
            .find(|p| p.name.text == name)
        {
            return Some(Term::Variable(p.name.position));
        }
        self.decl
            .projections
            .get(name)?
            .as_ref()
            .map(|p| p.symbolic())
    }

    pub(super) fn owner_name(&self, t: &Term) -> Option<String> {
        match t {
            Term::Variable(id) => {
                if *id == self.decl.function.name.position {
                    return Some("Self".into());
                }
                self.decl
                    .function
                    .type_parameters
                    .iter()
                    .find(|p| p.name.position == *id)
                    .map(|p| p.name.text.clone())
            }
            Term::Composite(terms::Constructor::Associated(_, member), args) => {
                Some(format!("{}::{member}", self.owner_name(args.first()?)?))
            }
            _ => None,
        }
    }

    fn uses_local_type(&self, t: &TypeName) -> bool {
        self.local_types.contains(&t.name.text)
            || t.arguments.iter().any(|arg| self.uses_local_type(arg))
    }

    pub(super) fn annotation(&self, t: &TypeName) -> Option<Term> {
        // Local declarations acquire fresh identities during specialization.
        // Never substitute a same-named outer type parameter for one.
        if !self.local_types.is_empty() && self.uses_local_type(t) {
            return None;
        }
        if t.arguments.is_empty()
            && let Some(term) = self.owner_term(&t.name.text)
        {
            return Some(term);
        }
        let params = &self.decl.function.type_parameters;
        let pattern = generics::Pattern::parse_with(
            t,
            params,
            self.aliases,
            self.sources,
            Some(&self.decl.projections),
        )
        .ok()?;
        Some(Term::pattern(&pattern, params))
    }

    pub(super) fn explicit_argument(&self, arg: &TypeName) -> Option<Term> {
        self.annotation(arg).or_else(|| {
            generics::resolve_argument(arg, self.aliases, self.sources)
                .ok()
                .map(|a| Term::argument(&a))
        })
    }

    // Reject shape mismatches before overload selection. A type parameter
    // and an Int or Bool constant parameter are different even when their
    // concrete values are unknown.
    pub(super) fn accepts_specialization(
        &self,
        decl: &Declaration<'_>,
        types: &[TypeName],
    ) -> bool {
        decl.kinds.len() == types.len()
            && decl.kinds.iter().zip(types).all(|(expected, t)| {
                let actual = if let Some(i) = self
                    .decl
                    .function
                    .type_parameters
                    .iter()
                    .position(|q| q.name.text == t.name.text)
                {
                    self.decl.kinds[i]
                } else if let Some(Some(projection)) = self.decl.projections.get(&t.name.text) {
                    projection.constant
                } else {
                    match self.explicit_argument(t) {
                        Some(Term::Constant(value)) => Some(value.kind()),
                        Some(_) => None,
                        None => return true,
                    }
                };
                *expected == actual
            })
    }

    pub(super) fn infer_call(
        &self,
        callee: &Declaration<'_>,
        keywords: &[Lexeme],
        type_arguments: &[TypeName],
        args: &[Option<Term>],
        expressions: Option<&[ast::Expression]>,
    ) -> Result<Option<HashMap<Position, Term>>, String> {
        let params = &callee.function.type_parameters;
        let Ok(order) = callee.argument_order(args.len(), keywords) else {
            return Ok(None);
        };
        let mut bindings = HashMap::new();
        if !type_arguments.is_empty() {
            if !self.accepts_specialization(callee, type_arguments) {
                return Ok(None);
            }
            for (p, t) in params.iter().zip(type_arguments) {
                let Some(value) = self.explicit_argument(t) else {
                    return Ok(None);
                };
                bindings.insert(p.name.position, value);
            }
        }
        for (i, (arg, index)) in args.iter().zip(order).enumerate() {
            if let Some(actual) = arg {
                let expected = Term::pattern(&callee.parameters[index].0, params);
                if !expected.matches(actual, &mut bindings) {
                    let Some(expressions) = expressions else {
                        return Ok(None);
                    };
                    if !expected.bound_by(&bindings) {
                        return Ok(None);
                    }
                    let want = expected.substitute(&bindings);
                    self.check_known_type(&expressions[i], Some(&want), Some(actual))
                        .map_err(|why| {
                            let parameter = &callee.function.parameters[index].name;
                            let note = format!(
                                "parameter '{}' of '{}' declared here",
                                parameter.text, callee.function.name.text
                            );
                            format!("{why}\n{}", error(self.sources, parameter, note))
                        })?;
                }
            }
        }
        // Use the result at this argument site: one named function can map
        // several different element types in the same body.
        if callee.function.origin == ast::FunctionOrigin::Library
            && callee.function.name.text == "map"
            && let [_, Some(Term::Lambda(site))] = args
            && let Some(result) = self.lambda_results.get(
                &expressions
                    .and_then(|es| es.last())
                    .map_or(*site, ast::Expression::position),
            )
            && let Some(output) = params.last()
        {
            bindings
                .entry(output.name.position)
                .or_insert_with(|| result.clone());
        }
        Ok(Some(bindings))
    }

    pub(super) fn named_call(
        &mut self,
        call: &ast::Call,
        args: &[Option<Term>],
        include_methods: bool,
    ) -> Result<Option<Term>, String> {
        // An unresolved argument may select either a user overload or an
        // Option constructor. Validate arity before deferring that choice.
        if !call.method
            && crate::hir::lower::coalescing::is_constructor(&call.name.text)
            && args.iter().any(Option::is_none)
        {
            self.check_call_shape(call, args, include_methods)?;
            return Ok(None);
        }
        // Built-in constructors and conversions can be selected after a
        // user overload fails. Their argument checks belong to that fallback.
        let sequence = matches!(
            args.first(),
            Some(Some(
                Term::Composite(terms::Constructor::Vector, _) | Term::Atom(crate::hir::Type::Str)
            ))
        );
        let sequence_builtin =
            sequence && crate::hir::lower::calls::is_sequence_builtin(&call.name.text);
        let has_fallback = sequence_builtin
            || crate::hir::lower::coalescing::is_constructor(&call.name.text)
            || generics::builtin_type(&call.name.text).is_some()
            || self.bounds.contains_key(&call.name.text);
        let native_search = matches!(args.first(), Some(Some(Term::Atom(ty)))
            if crate::hir::lower::calls::string_search(&call.name.text, Some(ty)))
            && call.keywords.is_empty()
            && call.type_arguments.is_empty();
        let resolved = self.symbolic_call(
            &call.name,
            &call.keywords,
            &call.type_arguments,
            args,
            (!has_fallback).then_some(call.arguments.as_slice()),
            include_methods
                .then(|| self.signatures.methods(&call.name))
                .into_iter()
                .flatten()
                .chain(self.signatures.named(&call.name, self.sources))
                .map(|d| (d, None)),
        );
        let (priority, result) = match resolved {
            Ok((Some(rank), ty)) => (Some(rank), ty),
            _ if native_search => return self.sequence_fallback(call, args),
            other => other?,
        };
        if include_methods && priority == Some(MethodPriority::Free) {
            self.dispatch.fixed.insert(call.name.position, Target::Free);
        }
        let viable = priority.is_some();
        if !viable && sequence_builtin {
            return self.sequence_fallback(call, args);
        }
        if !viable {
            self.check_call_shape(call, args, include_methods)?;
        }
        if !viable && matches!(call.name.text.as_str(), "assert" | "read_line") {
            let assertion = call.name.text == "assert";
            if args.len() != usize::from(assertion)
                || !call.keywords.is_empty()
                || !call.type_arguments.is_empty()
            {
                return Err(error(
                    self.sources,
                    &call.name,
                    format!("invalid arguments to '{}'", call.name.text),
                ));
            }
            if assertion {
                self.check_known_type(
                    &call.arguments[0],
                    Some(&Term::Atom(crate::hir::Type::Bool)),
                    args[0].as_ref(),
                )?;
                return Ok(None);
            }
            return Ok(Some(Term::Atom(crate::hir::Type::Str)));
        }
        // Preserve the element type through builtins only after ordinary
        // overload resolution has declined the call.
        if !viable && !call.method && matches!(call.name.text.as_str(), "Some" | "None" | "Option")
        {
            if let ([ty], [value]) = (call.type_arguments.as_slice(), args) {
                self.check_known_type(
                    &call.arguments[0],
                    self.annotation(ty).as_ref(),
                    value.as_ref(),
                )?;
            }
            let element = match (call.type_arguments.as_slice(), args) {
                ([t], _) => self.annotation(t),
                ([], [Some(t)]) if call.name.text == "Some" => Some(t.clone()),
                _ => None,
            };
            return Ok(element.map(|t| Term::Composite(terms::Constructor::Option, vec![t])));
        }
        if !viable && let [Some(Term::Composite(terms::Constructor::Option, fields))] = args {
            use crate::hir::lower::coalescing::OptionOperation;
            if let Some(op) = OptionOperation::named(&call.name.text) {
                if let [ty] = call.type_arguments.as_slice() {
                    self.check_known_type(
                        &call.arguments[0],
                        self.annotation(ty).as_ref(),
                        fields.first(),
                    )?;
                }
                return Ok(match op {
                    OptionOperation::Unwrap => fields.first().cloned(),
                    OptionOperation::IsSome | OptionOperation::IsNone => {
                        Some(Term::Atom(crate::hir::Type::Bool))
                    }
                });
            }
        }
        if !viable && !call.method && call.name.text == "try_read" && args.is_empty() {
            if let [argument] = call.type_arguments.as_slice()
                && let Some(ty) = self.annotation(argument)
            {
                self.check_reader(&call.name, &ty, 0)?;
                return Ok(Some(Term::Composite(terms::Constructor::Option, vec![ty])));
            }
            if call.type_arguments.is_empty() {
                self.inferred_reads.insert(call.name.position);
            }
        }
        if !viable
            && !call.method
            && let [Some(source)] = args
        {
            use crate::hir::Type;
            let dest = match call.name.text.as_str() {
                "Int" => Term::Atom(Type::Int),
                "Int128" => Term::Atom(Type::Int128),
                "Char" => Term::Atom(Type::Char),
                "Str" => Term::Atom(Type::Str),
                "Bool" => Term::Atom(Type::Bool),
                "Float" => Term::Atom(Type::Float),
                name if self.bounds.contains_key(name) => {
                    let Some(t) = self.owner_term(name) else {
                        return Ok(None);
                    };
                    t
                }
                _ => return Ok(None),
            };
            if !source.bound_by(&HashMap::new()) || !dest.bound_by(&HashMap::new()) {
                self.prove_operator(source, Some(&dest), &call.name, "Into")?;
            }
            return Ok(Some(dest));
        }
        Ok(result)
    }

    pub(super) fn associated_call(
        &self,
        owner: &TypeName,
        name: &Lexeme,
        keywords: &[Lexeme],
        args: &[Option<Term>],
    ) -> Result<Option<Term>, String> {
        let Some(ty) = self.annotation(owner) else {
            return Ok(None);
        };
        let (_, result) = self.symbolic_call(
            name,
            keywords,
            &[],
            args,
            None,
            self.signatures
                .associated(&name.text)
                .map(|(d, p)| (d, Some((p, &ty)))),
        )?;
        Ok(result)
    }

    pub(super) fn symbolic_call<'a>(
        &self,
        name: &Lexeme,
        keywords: &[Lexeme],
        type_arguments: &[TypeName],
        args: &[Option<Term>],
        expressions: Option<&[ast::Expression]>,
        candidates: impl Iterator<
            Item = (
                &'a Declaration<'a>,
                Option<(&'a generics::Pattern, &'a Term)>,
            ),
        >,
    ) -> Result<(Option<MethodPriority>, Option<Term>), String> {
        let mut failures = Vec::new();
        let mut result = None;
        let mut priority = None;
        for (callee, owner) in candidates {
            let rank = self.signatures.method_priority(callee.index);
            if priority.is_some_and(|best| rank > best) {
                continue;
            }
            // An unrelated method with the same name is not evidence
            // of a type error in a free function or builtin call.
            let checked = expressions.filter(|_| rank == MethodPriority::Free);
            let mut bindings =
                match self.infer_call(callee, keywords, type_arguments, args, checked) {
                    Ok(Some(bindings)) => bindings,
                    Ok(None) => continue,
                    Err(why) => {
                        failures.push(why);
                        continue;
                    }
                };
            if let Some((pattern, actual)) = owner
                && !Term::pattern(pattern, &callee.function.type_parameters)
                    .matches(actual, &mut bindings)
            {
                continue;
            }
            self.signatures.contracts.infer_equalities(
                callee,
                &mut bindings,
                &self.decl.requirements,
                self.sources,
            );
            if let Err(e) = self.check_call_bounds(name, &callee.requirements, &bindings) {
                failures.push(e);
                continue;
            }
            let ty = callee.result.as_ref().and_then(|p| {
                let t = Term::pattern(p, &callee.function.type_parameters);
                t.bound_by(&bindings).then(|| t.substitute(&bindings))
            });
            if priority.is_none_or(|best| rank < best) {
                priority = Some(rank);
                result = ty;
            } else if result != ty {
                result = None;
            }
        }
        if priority.is_none() && !failures.is_empty() {
            return Err(failures.join("\n"));
        }
        Ok((priority, result))
    }

    pub(super) fn check_call_bounds(
        &self,
        name: &Lexeme,
        requirements: &[Requirement<'_>],
        bindings: &HashMap<Position, Term>,
    ) -> Result<(), String> {
        for req in requirements {
            if !req.bound_by(bindings) {
                continue;
            }
            let goal = req.apply(bindings);
            if let Err(why) = self.signatures.contracts.prove(
                goal.clone(),
                &mut Vec::new(),
                &self.decl.requirements,
                self.sources,
            ) {
                let receiver = goal.arguments.first().and_then(|t| self.owner_name(t));
                let mut need = match receiver {
                    Some(ty) => format!("{ty}: {}", req.at.text),
                    None => req.at.text.clone(),
                };
                if goal.arguments.len() > 1 {
                    let args = goal.arguments[1..]
                        .iter()
                        .map(|t| self.operand_name(t))
                        .collect::<Vec<_>>()
                        .join(", ");
                    need.push_str(&format!("<{args}>"));
                }
                return Err(format!(
                    "{}\n{}\n{why}",
                    error(
                        self.sources,
                        name,
                        format!(
                            "cannot prove trait requirement '{need}' for '{}' in generic function '{}'",
                            name.text, self.decl.function.name.text
                        )
                    ),
                    error(self.sources, req.at, "required here")
                ));
            }
        }
        Ok(())
    }
}
