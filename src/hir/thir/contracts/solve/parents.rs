//! Expose inherited facts to the same projection and proof machinery as
//! direct bounds. Deduplicate after substitution, including diamond paths.
use super::*;

impl<'a> Contracts<'a> {
    // A constraint on a child trait is checked against the defining parent
    // with its instantiated arguments. Unrelated bounds cannot supply it.
    pub(super) fn binding_owner(
        &self,
        at: &Lexeme,
        goal: &Goal,
        member: &Lexeme,
        sources: &SourceFiles,
    ) -> Result<Requirement, String> {
        let mut chain = vec![Requirement {
            at: at.clone(),
            goal: goal.clone(),
        }];
        self.expand_bounds(&mut chain, 0, false, sources)?;
        let mut matches = chain.into_iter().skip(1).filter(|r| {
            r.goal.arguments[0] == goal.arguments[0]
                && declares_type(self.traits[r.at.text.as_str()], &member.text)
        });
        let first = matches.next().ok_or_else(|| {
            error(
                sources,
                member,
                format!("unknown associated type '{}' on '{}'", member.text, at.text),
            )
        })?;
        if matches.any(|r| {
            r.goal.trait_id != first.goal.trait_id || r.goal.arguments != first.goal.arguments
        }) {
            return Err(error(
                sources,
                member,
                format!(
                    "ambiguous associated type '{}' on '{}'",
                    member.text, at.text
                ),
            ));
        }
        Ok(first)
    }

    /// Parse bounds in the trait's own scope. Parent declarations come
    /// first so an inherited binding can name its actual declaring trait.
    pub(in crate::hir::thir::contracts) fn register_bounds(
        &mut self,
        order: &HashMap<Position, usize>,
        user: &TypeBindings<'_>,
        library: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let mut traits: Vec<_> = self.traits.values().copied().collect();
        traits.sort_unstable_by_key(|def| order[&trait_name(def).position]);
        let scope = |name: &Lexeme| {
            if sources.is_standard_definition(name.position.file) {
                library
            } else {
                user
            }
        };
        for &def in &traits {
            let ContractHead::Trait { name, parents } = &def.head else {
                unreachable!()
            };
            if parents.is_empty() {
                continue;
            }
            let mut direct = Vec::new();
            self.append_bounds(
                &mut direct,
                Term::Variable(name.position),
                parents,
                &methods::parameters(def),
                scope(name),
                sources,
            )?;
            self.parents.insert(name.position, direct);
        }

        // Parameter, where and associated type constraints are facts about
        // an implementation, but do not add to the trait's member namespace.
        let mut implied = HashMap::new();
        for def in traits {
            let name = trait_name(def);
            if let Some(p) = def.parameters.iter().find(|p| p.name.text == "Self") {
                return Err(duplicate(sources, "type parameter", &p.name, name));
            }
            let params = methods::parameters(def);
            let types = scope(name);
            let mut extra = Vec::new();
            if !def.predicates.is_empty() || def.parameters.iter().any(|p| !p.bounds.is_empty()) {
                let requirements = self.requirements(&params, &def.predicates, types, sources)?;
                // The first requirement is the synthetic Self: Trait fact.
                extra.extend(requirements.into_iter().skip(1));
            }
            for item in &def.items {
                if let ast::AssociatedItem::Type {
                    name: member,
                    bounds,
                    ..
                } = item
                    && !bounds.is_empty()
                {
                    let subject = Term::Composite(
                        terms::Constructor::Associated(name.position, member.text.clone()),
                        params
                            .iter()
                            .map(|p| Term::Variable(p.name.position))
                            .collect(),
                    );
                    self.append_bounds(&mut extra, subject, bounds, &params, types, sources)?;
                }
            }
            if !extra.is_empty() {
                implied.insert(name.position, extra);
            }
        }
        self.implied = implied;
        Ok(())
    }

    pub(in crate::hir::thir::contracts) fn check_trait_bounds(
        &self,
        def: &Contract,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let name = trait_name(def);
        if !self.parents.contains_key(&name.position) && !self.implied.contains_key(&name.position)
        {
            return Ok(());
        }
        let mut requirements = vec![Requirement {
            at: name.clone(),
            goal: Goal {
                trait_id: name.position,
                arguments: std::iter::once(Term::Variable(name.position))
                    .chain(
                        def.parameters
                            .iter()
                            .map(|p| Term::Variable(p.name.position)),
                    )
                    .collect(),
                associated: Vec::new(),
            },
        }];
        self.expand_bounds(&mut requirements, 0, true, sources)?;
        Self::check_bindings(&requirements, sources)?;
        self.check_concrete(&requirements, "trait", name, sources)
    }

    // Equality bindings reached along different paths must admit a common
    // instantiation. A variable may still be fixed by a caller.
    pub(super) fn check_bindings(
        requirements: &[Requirement],
        sources: &SourceFiles,
    ) -> Result<(), String> {
        for (i, req) in requirements.iter().enumerate() {
            for (member, value) in &req.goal.associated {
                for prev in &requirements[..i] {
                    if req.goal.trait_id != prev.goal.trait_id
                        || req.goal.arguments != prev.goal.arguments
                    {
                        continue;
                    }
                    if let Some((_, other)) = prev.goal.associated.iter().find(|(k, _)| k == member)
                        && value != other
                        && !terms::overlap(std::slice::from_ref(value), std::slice::from_ref(other))
                    {
                        return Err(format!(
                            "{}\n{}",
                            error(
                                sources,
                                &req.at,
                                format!("conflicting bindings for associated type '{member}'")
                            ),
                            error(sources, &prev.at, "previous binding here")
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    pub(in crate::hir::thir::contracts) fn expand_bounds(
        &self,
        requirements: &mut Vec<Requirement>,
        mut next: usize,
        include_implied: bool,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let mut seen: Option<HashSet<Goal>> = None;
        let mut budget = 16_384;
        loop {
            while next < requirements.len() {
                let req = &requirements[next];
                next += 1;
                let id = req.goal.trait_id;
                let direct = self.parents.get(&id);
                let extra = if include_implied {
                    self.implied.get(&id)
                } else {
                    None
                };
                if direct.is_none() && extra.is_none() {
                    continue;
                }
                let seen = seen
                    .get_or_insert_with(|| requirements.iter().map(|r| r.goal.clone()).collect());
                let def = self.traits[req.at.text.as_str()];
                let values: Bindings = std::iter::once(id)
                    .chain(def.parameters.iter().map(|p| p.name.position))
                    .zip(req.goal.arguments.iter().cloned())
                    .collect();
                let variable = matches!(req.goal.arguments.first(), Some(Term::Variable(_)));
                for rule in direct.into_iter().chain(extra).flatten() {
                    // Do not recursively expand T::Item into T::Item::Item.
                    if !variable
                        && matches!(
                            &rule.goal.arguments[0],
                            Term::Composite(terms::Constructor::Associated(..), _)
                        )
                    {
                        continue;
                    }
                    let goal = rule.apply(&values);
                    if !goal
                        .arguments
                        .iter()
                        .chain(goal.associated.iter().map(|(_, t)| t))
                        .all(|t| t.within_budget(&mut budget, 0))
                    {
                        return Err(error(
                            sources,
                            &rule.at,
                            "inherited trait requirement expansion limit exceeded",
                        ));
                    }
                    if seen.insert(goal.clone()) {
                        requirements.push(Requirement {
                            at: rule.at.clone(),
                            goal,
                        });
                    }
                }
            }
            if !include_implied {
                break;
            }
            // A declared T::Item: Bound and T: Source<Item=U> together give
            // U: Bound. The equality may have arrived via a different parent.
            for i in 0..requirements.len() {
                let Term::Composite(terms::Constructor::Associated(id, member), args) =
                    &requirements[i].goal.arguments[0]
                else {
                    continue;
                };
                let Some(value) = requirements
                    .iter()
                    .filter(|req| req.goal.trait_id == *id && req.goal.arguments == *args)
                    .flat_map(|req| &req.goal.associated)
                    .find(|(n, _)| n == member)
                    .map(|(_, v)| v.clone())
                else {
                    continue;
                };
                if !value.within_budget(&mut budget, 0) {
                    return Err(error(
                        sources,
                        &requirements[i].at,
                        "inherited trait requirement expansion limit exceeded",
                    ));
                }
                requirements[i].goal.arguments[0] = value;
                if let Some(seen) = &mut seen {
                    seen.insert(requirements[i].goal.clone());
                }
                next = next.min(i);
            }
            if next == requirements.len() {
                break;
            }
        }
        Ok(())
    }
}
