//! Infer remaining parameters from associated equalities after inferring the
//! receiver and trait arguments. Never search backwards for a receiver.
use super::*;
use crate::hir::types::GenericArgument;
use terms::Constructor;

impl Contracts<'_> {
    pub(in crate::hir::lower) fn complete_arguments(
        &self,
        decl: &generics::Declaration<'_>,
        types: Vec<Option<GenericArgument>>,
        sources: &SourceFiles,
    ) -> Option<Vec<GenericArgument>> {
        if types.iter().all(Option::is_some) {
            return types.into_iter().collect();
        }
        self.infer_partial(decl, types, sources)
            .into_iter()
            .collect()
    }
    pub(in crate::hir::lower) fn infer_partial(
        &self,
        decl: &generics::Declaration<'_>,
        types: Vec<Option<GenericArgument>>,
        sources: &SourceFiles,
    ) -> Vec<Option<GenericArgument>> {
        let params = &decl.function.type_parameters;
        let mut bindings = params
            .iter()
            .zip(types)
            .filter_map(|(p, t)| Some((p.name.position, Term::argument(&t?))))
            .collect();
        self.infer_equalities(decl, &mut bindings, &[], sources);
        params
            .iter()
            .map(|p| bindings.get(&p.name.position)?.as_argument())
            .collect()
    }

    pub(super) fn infer_equalities(
        &self,
        decl: &generics::Declaration<'_>,
        bindings: &mut HashMap<Position, Term>,
        assumptions: &[Requirement<'_>],
        sources: &SourceFiles,
    ) {
        // Each pass must bind a previously unknown parameter. For example,
        // T: Split<Part=U>, U: Parse<Output=R> also works in reverse order.
        let mut budget = 16384;
        while bindings.len() < decl.function.type_parameters.len() {
            let start = bindings.len();
            for req in &decl.requirements {
                let goal = &req.goal;
                if goal.associated.is_empty()
                    || !goal.arguments.iter().all(|t| t.bound_by(bindings))
                {
                    continue;
                }
                for (member, pattern) in &goal.associated {
                    if pattern.bound_by(bindings) {
                        continue;
                    }
                    let mut term = Term::Composite(
                        Constructor::Associated(goal.trait_id, member.clone()),
                        goal.arguments
                            .iter()
                            .map(|t| t.substitute(bindings))
                            .collect(),
                    );
                    if !term.within_budget(&mut budget, 0) {
                        return;
                    }
                    if self
                        .normalize_term(&mut term, assumptions, sources)
                        .is_err()
                    {
                        continue;
                    }
                    if !term.within_budget(&mut budget, 0) {
                        return;
                    }
                    let mut proposed = bindings.clone();
                    if pattern.matches(&term, &mut proposed) {
                        *bindings = proposed;
                    }
                }
            }
            if bindings.len() == start {
                break;
            }
        }
    }
}
