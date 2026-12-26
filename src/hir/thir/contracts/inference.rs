//! Infer remaining parameters from associated equalities after inferring the
//! receiver and trait arguments. Never search backwards for a receiver.
use super::*;
use crate::hir::types::GenericArgument;
use terms::Constructor;

impl Contracts<'_> {
    // An empty literal fixes the outer Vec constructor, but not its element.
    // Use the matching impl's associated equality before defaulting to Int.
    // This also works for user traits whose associated type is the element.
    pub(in crate::hir::thir) fn infer_literal_arguments(
        &self,
        decl: &generics::Declaration<'_>,
        values: &[generics::ArgumentType],
        order: &[usize],
        types: &mut Vec<Option<GenericArgument>>,
        sources: &SourceFiles,
    ) {
        if !decl
            .requirements
            .iter()
            .any(|r| !r.goal.associated.is_empty())
            || !values.iter().any(|v| v.inferable_depth.is_some())
        {
            return;
        }
        let mut hints = types.clone();
        for (&i, value) in order.iter().zip(values) {
            if value.inferable_depth.is_none()
                && !decl.parameters[i].0.infer(value.ty.clone(), &mut hints)
            {
                return;
            }
        }
        let mut defaults = hints.clone();
        decl.default_empty_vectors(values, order, &mut defaults);
        let params = &decl.function.type_parameters;
        let index = |id| params.iter().position(|p| p.name.position == id);
        for req in decl.requirements.iter() {
            let [Term::Variable(receiver)] = req.goal.arguments.as_slice() else {
                continue;
            };
            let Some(i) = index(*receiver) else { continue };
            let Some(GenericArgument::Type(crate::hir::Type::Vector(inner))) = &defaults[i] else {
                continue;
            };
            if hints[i].is_some() {
                continue;
            }
            // Project Vec<X> symbolically. Only a projection equal to X
            // constrains the element directly; never invert arbitrary types.
            let x = Term::Variable(*receiver);
            let vector = Term::Composite(Constructor::Vector, vec![x.clone()]);
            for (name, item) in &req.goal.associated {
                let mut projected = Term::Composite(
                    Constructor::Associated(req.goal.trait_id, name.clone()),
                    vec![vector.clone()],
                );
                if self.normalize_term(&mut projected, &[], sources).is_err() || projected != x {
                    continue;
                }
                let element = match item {
                    Term::Variable(id) => index(*id).and_then(|j| defaults[j].clone()),
                    other => other.as_argument(),
                };
                if let Some(GenericArgument::Type(ty)) = element
                    && ty.vector_depth() >= inner.vector_depth()
                {
                    hints[i] = Some(GenericArgument::Type(crate::hir::Type::vector_of(ty)));
                    break;
                }
                hints[i] = defaults[i].clone();
            }
        }
        *types = self.infer_partial(decl, hints, sources);
    }

    pub(in crate::hir::thir) fn complete_arguments(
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
    pub(in crate::hir::thir) fn infer_partial(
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
        self.infer_equalities(
            decl,
            &mut bindings,
            &self.current.borrow().assumptions,
            sources,
        );
        params
            .iter()
            .zip(&decl.kinds)
            .map(|(p, k)| {
                self.symbols
                    .borrow_mut()
                    .argument(bindings.get(&p.name.position)?, *k)
            })
            .collect()
    }

    pub(super) fn infer_equalities(
        &self,
        decl: &generics::Declaration<'_>,
        bindings: &mut HashMap<Position, Term>,
        assumptions: &[Requirement],
        sources: &SourceFiles,
    ) {
        // Each pass must bind a previously unknown parameter. For example,
        // T: Split<Part=U>, U: Parse<Output=R> also works in reverse order.
        let mut budget = 16384;
        while bindings.len() < decl.function.type_parameters.len() {
            let start = bindings.len();
            for req in decl.requirements.iter() {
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

// A same-named overload can block standard lambda inference only if its
// receiver and callback can match. Leave projections undecided until solved.
impl generics::Declaration<'_> {
    pub(in crate::hir::thir) fn accepts_lambda(
        &self,
        receiver: Option<&crate::hir::Type>,
        site: Position,
    ) -> bool {
        self.accepts_symbolic_lambda(receiver.map(Term::concrete).as_ref(), site)
    }

    pub(super) fn accepts_symbolic_lambda(&self, receiver: Option<&Term>, site: Position) -> bool {
        let mut bindings = HashMap::new();
        let mut matches = |parameter: &generics::Pattern, arg: &Term| {
            matches!(parameter, generics::Pattern::Projected { .. })
                || Term::pattern(parameter, &self.function.type_parameters)
                    .matches(arg, &mut bindings)
        };
        receiver.is_none_or(|ty| matches(&self.parameters[0].0, ty))
            && self
                .parameters
                .last()
                .is_some_and(|(p, _)| matches(p, &Term::Lambda(site)))
    }
}
