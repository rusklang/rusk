//! Expose inherited facts to the same projection and proof machinery as
//! direct bounds. Deduplicate after substitution, including diamond paths.
use super::*;

impl<'a> Contracts<'a> {
    pub(super) fn expand_parents(
        &self,
        requirements: &mut Vec<Requirement<'a>>,
        mut next: usize,
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let mut seen: HashSet<_> = requirements.iter().map(|r| r.goal.clone()).collect();
        let mut budget = 16384;
        while next < requirements.len() {
            let req = &requirements[next];
            next += 1;
            let def = self.traits[req.at.text.as_str()];
            let ContractHead::Trait { name, parents } = &def.head else {
                unreachable!()
            };
            if parents.is_empty() {
                continue;
            }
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
            for parent in parents {
                let base = self.lookup(&parent.name, &parent.arguments, sources)?;
                let mut arguments = vec![values[&name.position].clone()];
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
                        at: &parent.name,
                        goal,
                    });
                }
            }
        }
        Ok(())
    }
}
