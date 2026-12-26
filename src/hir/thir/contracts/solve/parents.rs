//! Expose inherited facts to the same projection and proof machinery as
//! direct bounds. Deduplicate after substitution, including diamond paths.
use super::*;

impl<'a> Contracts<'a> {
    // A constraint on a child trait is checked against the defining parent
    // with its instantiated arguments. Unrelated bounds cannot supply it.
    pub(super) fn binding_owner(
        &self,
        at: &'a Lexeme,
        goal: &Goal,
        member: &Lexeme,
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Requirement, String> {
        let mut chain = vec![Requirement {
            at: at.clone(),
            goal: goal.clone(),
        }];
        self.expand_parents(&mut chain, 0, types, sources)?;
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

    pub(in crate::hir::thir::contracts) fn expand_parents(
        &self,
        requirements: &mut Vec<Requirement>,
        mut next: usize,
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        // Most bounds have no parents. Avoid cloning their arguments unless
        // expansion actually needs a set to deduplicate inherited facts.
        let mut seen: Option<HashSet<Goal>> = None;
        let mut budget = 16384;
        while next < requirements.len() {
            let req = &requirements[next];
            next += 1;
            let def = self.traits[req.at.text.as_str()];
            let ContractHead::Trait { name, parents } = &def.head else {
                unreachable!()
            };
            // Add one level of associated facts. A requirement on
            // T::Item must not expand recursively into T::Item::Item.
            let receiver_term = req.goal.arguments[0].clone();
            let mut implied = parents
                .iter()
                .map(|p| (receiver_term.clone(), p))
                .collect::<Vec<_>>();
            if matches!(receiver_term, Term::Variable(_)) {
                for item in &def.items {
                    if let ast::AssociatedItem::Type {
                        name: member,
                        bounds,
                        ..
                    } = item
                    {
                        for bound in bounds {
                            let projection = Term::Composite(
                                terms::Constructor::Associated(name.position, member.text.clone()),
                                req.goal.arguments.clone(),
                            );
                            implied.push((projection, bound));
                        }
                    }
                }
            }
            if implied.is_empty() {
                continue;
            }
            let seen =
                seen.get_or_insert_with(|| requirements.iter().map(|r| r.goal.clone()).collect());
            // Self is a rigid variable in parent argument expressions.
            let mut params = def.parameters.clone();
            let mut receiver = name.clone();
            receiver.text = "Self".into();
            params.insert(
                0,
                ast::GenericParameter {
                    name: receiver,
                    kind: None,
                    bounds: Vec::new(),
                },
            );
            let values: Bindings = params
                .iter()
                .zip(&req.goal.arguments)
                .map(|(p, t)| (p.name.position, t.clone()))
                .collect();
            for (subject, parent) in implied {
                let base = self.lookup(&parent.name, &parent.arguments, sources)?;
                let mut arguments = vec![subject];
                arguments.extend(
                    Term::args(&parent.arguments, base, &params, types, sources)?
                        .into_iter()
                        .map(|t| t.substitute(&values)),
                );
                let mut associated = Vec::new();
                for (item, ty) in &parent.bindings {
                    associated.push((
                        item.text.clone(),
                        Term::parse(ty, &params, types, sources)?.substitute(&values),
                    ));
                }
                if !arguments
                    .iter()
                    .chain(associated.iter().map(|(_, t)| t))
                    .all(|t| t.within_budget(&mut budget, 0))
                {
                    return Err(error(
                        sources,
                        &parent.name,
                        "inherited trait requirement expansion limit exceeded",
                    ));
                }
                let goal = Goal {
                    trait_id: trait_name(base).position,
                    arguments,
                    associated,
                };
                if seen.insert(goal.clone()) {
                    requirements.push(Requirement {
                        at: parent.name.clone(),
                        goal,
                    });
                }
            }
        }
        Ok(())
    }
}
