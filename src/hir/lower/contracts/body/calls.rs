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

    fn infer_call(
        &self,
        callee: &Declaration<'_>,
        call: &ast::Call,
        args: &[Option<Term>],
    ) -> Option<HashMap<Position, Term>> {
        let params = &callee.function.type_parameters;
        let order = callee.argument_order(args.len(), &call.keywords).ok()?;
        let mut bindings = HashMap::new();
        if !call.type_arguments.is_empty() {
            if params.len() != call.type_arguments.len() {
                return None;
            }
            for (p, t) in params.iter().zip(&call.type_arguments) {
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
        &self,
        call: &ast::Call,
        args: &[Option<Term>],
    ) -> Result<Option<Term>, String> {
        let mut failures = Vec::new();
        let mut result = None;
        let mut viable = false;
        for callee in self.signatures.named(&call.name) {
            let Some(bindings) = self.infer_call(callee, call, args) else {
                continue;
            };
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
                    let need = match receiver {
                        Some(ty) => format!("{ty}: {}", req.at.text),
                        None => req.at.text.clone(),
                    };
                    failure = Some(format!(
                        "{}\n{}\n{why}",
                        error(
                            self.sources,
                            &call.name,
                            format!(
                                "cannot prove trait requirement '{need}' for '{}' in generic function '{}'",
                                call.name.text, self.decl.function.name.text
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
        Ok(result)
    }
}

impl Body<'_> {
    pub(super) fn check_comparison(
        &self,
        left: Option<&Term>,
        operator: &Lexeme,
        right: Option<&Term>,
        provider: &str,
    ) -> Result<(), String> {
        // A comparison always requires the trait on the operand type, even
        // when the other expression has no symbolic type (e.g. a literal).
        let Some(ty) = [left, right]
            .into_iter()
            .flatten()
            .find(|ty| !ty.bound_by(&HashMap::new()))
        else {
            return Ok(());
        };
        self.check_operator(ty, operator, provider)
    }

    pub(super) fn check_operator(
        &self,
        ty: &Term,
        operator: &Lexeme,
        provider: &str,
    ) -> Result<(), String> {
        let owner = self.owner_name(ty);
        if owner
            .as_ref()
            .and_then(|s| self.bounds.get(s))
            .is_some_and(|bounds| bounds.iter().any(|def| trait_name(def).text == provider))
        {
            return Ok(());
        }
        let contracts = &self.signatures.contracts;
        let Some(trait_id) = contracts.trait_id(provider) else {
            return Ok(());
        };
        let goal = solve::Goal {
            trait_id,
            arguments: vec![ty.clone()],
            associated: vec![],
        };
        contracts
            .prove(goal, &mut Vec::new(), &self.decl.requirements, self.sources)
            .map_err(|reason| {
                let required =
                    owner.map_or(provider.to_owned(), |name| format!("{name}: {provider}"));
                let description = format!(
                    "operator '{}' requires '{}' in generic function '{}'",
                    operator.text, required, self.decl.function.name.text
                );
                format!("{}\n{reason}", error(self.sources, operator, description))
            })
    }
}
