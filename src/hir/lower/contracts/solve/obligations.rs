//! Earlier impls may depend on later ones. Only prove obligations once
//! all heads are indexed and coherence has been checked.
use super::*;

type Obligations<'a> = (HashMap<String, Term>, Vec<Requirement<'a>>);

impl<'a> Contracts<'a> {
    pub(in crate::hir::lower::contracts) fn obligations(
        &self,
        decl: &Contract,
        definition: &'a Contract,
        head: &[Term],
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Obligations<'a>, String> {
        let ContractHead::Trait { parents, .. } = &definition.head else {
            unreachable!()
        };
        let subst = substitution::Substitution::new(decl, Some(definition));
        let mut required = Vec::new();
        let mut add = |subject: &Term, bounds: &'a [TraitBound]| -> Result<(), String> {
            for bound in bounds {
                let target = self.lookup(&bound.name, &bound.arguments, sources)?;
                let args = bound
                    .arguments
                    .iter()
                    .map(|t| subst.apply(t, true, sources))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut arguments = vec![subject.clone()];
                arguments.extend(Term::args(&args, target, &decl.parameters, types, sources)?);
                let mut associated = Vec::new();
                for (name, t) in &bound.bindings {
                    let ty = subst.apply(t, true, sources)?;
                    associated.push((
                        name.text.clone(),
                        Term::parse(&ty, &decl.parameters, types, sources)?,
                    ));
                }
                required.push(Requirement {
                    at: &bound.name,
                    goal: Goal {
                        trait_id: trait_name(target).position,
                        arguments,
                        associated,
                    },
                });
            }
            Ok(())
        };
        add(&head[0], parents)?;
        for (parameter, arg) in definition.parameters.iter().zip(&head[1..]) {
            add(arg, &parameter.bounds)?;
        }
        for predicate in &definition.predicates {
            let ty = subst.apply(&predicate.subject, true, sources)?;
            add(
                &Term::parse(&ty, &decl.parameters, types, sources)?,
                &predicate.bounds,
            )?;
        }
        let mut associated = HashMap::new();
        for item in &definition.items {
            if let ast::AssociatedItem::Type { name, bounds, .. } = item {
                let mut path = name.clone();
                path.text.insert_str(0, "Self::");
                let ty = subst.apply(
                    &TypeName {
                        name: path,
                        arguments: Vec::new(),
                    },
                    true,
                    sources,
                )?;
                let term = Term::parse(&ty, &decl.parameters, types, sources)?;
                add(&term, bounds)?;
                associated.insert(name.text.clone(), term);
            }
        }
        Ok((associated, required))
    }

    pub(in crate::hir::lower::contracts) fn check_obligations(
        &self,
        implementation: &Implementation<'_>,
        requirements: Vec<Requirement<'_>>,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        // A condition with no free parameter cannot become true later.
        // Check it independently so it cannot serve as its own assumption.
        for req in &implementation.conditions {
            if req.bound_by(&Bindings::new()) {
                self.prove(req.goal.clone(), &mut Vec::new(), &[], sources)
                    .map_err(|reason| {
                        let message = format!(
                            "unsatisfied concrete requirement '{}' for implementation of '{}'",
                            req.at.text, implementation.name.text
                        );
                        format!("{}\n{reason}", error(sources, req.at, message))
                    })?;
            }
        }
        for req in requirements {
            self.prove(
                req.goal,
                &mut Vec::new(),
                &implementation.conditions,
                sources,
            )
            .map_err(|reason| {
                format!(
                    "{}\n{}\n{reason}",
                    error(
                        sources,
                        implementation.name,
                        format!(
                            "implementation of '{}' requires '{}'",
                            implementation.name.text, req.at.text
                        )
                    ),
                    error(sources, req.at, "required here")
                )
            })?;
        }
        Ok(())
    }
}
