//! Infer symbolic arguments for calls inside generic bodies. A caller's
//! type variables stay rigid even when a concrete impl exists for one use.
use super::*;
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

    pub(super) fn annotation(&self, t: &TypeName) -> Option<Term> {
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

    pub(super) fn check_method_arguments(
        &self,
        call: &ast::Call,
        args: &[Option<Term>],
        function: &ast::Function,
    ) -> Result<(), String> {
        let Some(index) = self.dispatch.requirements.get(&call.name.position) else {
            return Ok(());
        };
        let req = &self.decl.requirements[*index];
        let def = self.signatures.contracts.traits[req.at.text.as_str()];
        let bindings = def
            .parameters
            .iter()
            .zip(&req.goal.arguments[1..])
            .map(|(p, t)| (p.name.position, t.clone()))
            .collect();
        for ((param, expr), actual) in function
            .parameters
            .iter()
            .zip(&call.arguments)
            .zip(args)
            .skip(1)
        {
            if param.named || !function.type_parameters.is_empty() {
                continue;
            }
            let ty = &param.ty;
            let want = if ty.name.text == "Self" {
                req.goal.arguments[0].clone()
            } else if let Some(member) = ty.name.text.strip_prefix("Self::") {
                // A method on Child may use an associated type declared on
                // Parent. Use the same projection as the caller's T::Item.
                let projection = self
                    .owner_name(&req.goal.arguments[0])
                    .map(|owner| format!("{owner}::{member}"))
                    .and_then(|path| self.owner_term(&path));
                projection.unwrap_or_else(|| {
                    Term::Composite(
                        terms::Constructor::Associated(req.goal.trait_id, member.to_owned()),
                        req.goal.arguments.clone(),
                    )
                })
            } else if let Ok(t) = Term::parse(ty, &def.parameters, self.aliases, self.sources) {
                t.substitute(&bindings)
            } else {
                continue;
            };
            self.check_known_type(expr, Some(&want), actual.as_ref())?;
        }
        Ok(())
    }

    pub(super) fn infer_call(
        &self,
        callee: &Declaration<'_>,
        keywords: &[Lexeme],
        type_arguments: &[TypeName],
        args: &[Option<Term>],
    ) -> Option<HashMap<Position, Term>> {
        let params = &callee.function.type_parameters;
        let order = callee.argument_order(args.len(), keywords).ok()?;
        let mut bindings = HashMap::new();
        if !type_arguments.is_empty() {
            if params.len() != type_arguments.len() {
                return None;
            }
            for (p, t) in params.iter().zip(type_arguments) {
                let value = self.annotation(t).or_else(|| {
                    generics::resolve_argument(t, self.aliases, self.sources)
                        .ok()
                        .map(|a| Term::argument(&a))
                })?;
                bindings.insert(p.name.position, value);
            }
        }
        for (arg, index) in args.iter().zip(order) {
            if let Some(actual) = arg {
                let expected = Term::pattern(&callee.parameters[index].0, params);
                if !expected.matches(actual, &mut bindings) {
                    return None;
                }
            }
        }
        Some(bindings)
    }

    pub(super) fn free_call(
        &mut self,
        call: &ast::Call,
        args: &[Option<Term>],
    ) -> Result<Option<Term>, String> {
        let (viable, result) = self.symbolic_call(
            &call.name,
            &call.keywords,
            &call.type_arguments,
            args,
            self.signatures.named(&call.name).map(|d| (d, None)),
        )?;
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
            self.signatures
                .associated(&name.text)
                .map(|(d, p)| (d, Some((p, &ty)))),
        )?;
        Ok(result)
    }

    fn symbolic_call<'a>(
        &self,
        name: &Lexeme,
        keywords: &[Lexeme],
        type_arguments: &[TypeName],
        args: &[Option<Term>],
        candidates: impl Iterator<
            Item = (
                &'a Declaration<'a>,
                Option<(&'a generics::Pattern, &'a Term)>,
            ),
        >,
    ) -> Result<(bool, Option<Term>), String> {
        let mut failures = Vec::new();
        let mut result = None;
        let mut viable = false;
        for (callee, owner) in candidates {
            let Some(mut bindings) = self.infer_call(callee, keywords, type_arguments, args) else {
                continue;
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
            let mut failure = None;
            for req in &callee.requirements {
                if !req.bound_by(&bindings) {
                    continue;
                }
                let goal = req.apply(&bindings);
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
                    failure = Some(format!(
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
                    break;
                }
            }
            if let Some(e) = failure {
                failures.push(e);
                continue;
            }
            let ty = callee.result.as_ref().and_then(|p| {
                let t = Term::pattern(p, &callee.function.type_parameters);
                t.bound_by(&bindings).then(|| t.substitute(&bindings))
            });
            if !viable {
                result = ty;
            } else if result != ty {
                result = None;
            }
            viable = true;
        }
        if !viable && !failures.is_empty() {
            return Err(failures.join("\n"));
        }
        Ok((viable, result))
    }
}
