//! Determine the element type before checking an indexed update. Writing a
//! new value does not require the default-inserting read used by dictionaries.
use super::*;
use crate::hir::Type;

impl Body<'_> {
    pub(super) fn index_type(
        &mut self,
        receiver: Option<&Term>,
        key: Option<&Term>,
        expr: &ast::Expression,
        site: Position,
        write: bool,
    ) -> Result<Option<Term>, String> {
        let Some(receiver) = receiver else {
            return Ok(None);
        };
        if let Term::Composite(terms::Constructor::Tuple, args) = receiver {
            return crate::hir::lower::tuple_index(args, expr, self.sources).map(|(_, t)| Some(t));
        }
        if matches!(
            receiver,
            Term::Composite(terms::Constructor::Vector, _) | Term::Atom(Type::Str)
        ) {
            if !write
                && matches!(key,Some(Term::Composite(terms::Constructor::Record(definition),_)) if crate::hir::lower::expressions::is_slice_key(&definition.name))
            {
                return Ok(Some(receiver.clone()));
            }
            self.check_known_type(expr, Some(&Term::Atom(Type::Int)), key)?;
        }
        if let Term::Composite(terms::Constructor::Vector, args) = receiver {
            return Ok(args.first().cloned());
        }
        if matches!(receiver, Term::Atom(Type::Str)) {
            return Ok(Some(Term::Atom(Type::Char)));
        }
        if receiver.bound_by(&HashMap::new()) {
            return Ok(None);
        }
        let contracts = &self.signatures.contracts;
        let providers: &[&str] = if write {
            &["IndexSet"]
        } else {
            &["Index", "IndexMut"]
        };
        let mut candidates = Vec::new();
        for provider in providers {
            let Some(id) = contracts.trait_id(provider) else {
                continue;
            };
            for (i, req) in self.decl.requirements.iter().enumerate() {
                if req.goal.trait_id == id
                    && let [owner, k, v] = req.goal.arguments.as_slice()
                    && owner == receiver
                    && key.is_none_or(|actual| values::compatible(expr, k, actual))
                {
                    candidates.push((id, v.clone(), Some(i)));
                }
            }
        }
        if candidates.is_empty() {
            for provider in providers {
                let Some(id) = contracts.trait_id(provider) else {
                    continue;
                };
                for imp in contracts.implementations.get(&id).into_iter().flatten() {
                    let [owner, k, v] = imp.rule.head.as_slice() else {
                        continue;
                    };
                    let mut bindings = HashMap::new();
                    if !owner.matches(receiver, &mut bindings)
                        || key.is_some_and(|actual| {
                            !k.matches(actual, &mut bindings)
                                && !values::compatible(expr, &k.substitute(&bindings), actual)
                        })
                    {
                        continue;
                    }
                    if !v.bound_by(&bindings) || !k.bound_by(&bindings) {
                        // A result-directed implementation needs a concrete expected type.
                        return Ok(None);
                    }
                    let element = v.substitute(&bindings);
                    let goal = solve::Goal {
                        trait_id: id,
                        arguments: vec![receiver.clone(), k.substitute(&bindings), element.clone()],
                        associated: Vec::new(),
                    };
                    contracts
                        .prove(goal, &mut Vec::new(), &self.decl.requirements, self.sources)
                        .map_err(|why| {
                            format!(
                                "{}\n{why}",
                                site.diagnostic(
                                    self.sources,
                                    format!(
                                        "cannot prove {provider} for {}",
                                        self.operand_name(receiver)
                                    )
                                )
                            )
                        })?;
                    candidates.push((id, element, None));
                }
            }
        }
        let Some((id, element, requirement)) = candidates.first() else {
            let name = self.operand_name(receiver);
            let key = key
                .map(|k| self.operand_name(k))
                .unwrap_or_else(|| "_".into());
            let need = providers
                .iter()
                .map(|p| format!("{name}: {p}<{key}, _>"))
                .collect::<Vec<_>>()
                .join(" or ");
            return Err(site.diagnostic(
                self.sources,
                format!(
                    "indexing requires {need} in generic function '{}'",
                    self.decl.function.name.text
                ),
            ));
        };
        if candidates
            .iter()
            .any(|(other, t, _)| other != id || t != element)
        {
            return Err(site.diagnostic(self.sources, "ambiguous index operation"));
        }
        if !write && let Some(i) = requirement {
            self.dispatch.requirements.insert(site, *i);
        }
        Ok(Some(element.clone()))
    }
}
