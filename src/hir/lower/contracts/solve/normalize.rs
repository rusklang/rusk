//! Resolve projections using declared equalities before searching impls.
//! Keep the caller's rigid variables intact when checking a generic body.
use super::*;
use terms::Constructor;

impl Goal {
    pub(super) fn known(&self, assumptions: &[Requirement<'_>]) -> bool {
        assumptions.iter().any(|a| {
            a.goal.trait_id == self.trait_id
                && a.goal.arguments == self.arguments
                && self.associated.iter().all(|p| {
                    // Inferring U = T::Item in a call requiring T: Source<Item = U>
                    // adds no obligation beyond the caller's T: Source bound.
                    a.goal.associated.contains(p)
                        || matches!(&p.1, Term::Composite(Constructor::Associated(id,name),args)
                                if *id==self.trait_id && name==&p.0 && *args==self.arguments)
                })
        })
    }
}

impl Contracts<'_> {
    pub(in crate::hir::lower::contracts) fn normalize(
        &self,
        goal: &mut Goal,
        assumptions: &[Requirement<'_>],
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let mut budget = 16384;
        for term in goal
            .arguments
            .iter_mut()
            .chain(goal.associated.iter_mut().map(|(_, t)| t))
        {
            if !term.within_budget(&mut budget, 0) {
                return Err(goal
                    .trait_id
                    .diagnostic(sources, "trait requirement expansion limit exceeded"));
            }
            self.normalize_term(term, assumptions, sources)?;
        }
        Ok(())
    }

    pub(in crate::hir::lower::contracts) fn normalize_term(
        &self,
        term: &mut Term,
        assumptions: &[Requirement<'_>],
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let Term::Composite(op, args) = term else {
            return Ok(());
        };
        for arg in args.iter_mut() {
            self.normalize_term(arg, assumptions, sources)?;
        }
        let Constructor::Associated(owner, member) = op else {
            return Ok(());
        };
        let equality = assumptions
            .iter()
            .filter(|r| r.goal.trait_id == *owner && r.goal.arguments == *args)
            .flat_map(|r| &r.goal.associated)
            .find(|(n, _)| n == member)
            .map(|(_, t)| t.clone());
        let implementation = || {
            self.implementations
                .get(owner)
                .into_iter()
                .flatten()
                .find_map(|i| {
                    let bindings = i.rule.matches(args)?;
                    Some(i.rule.associated.get(member)?.substitute(&bindings))
                })
        };
        if let Some(value) = equality.or_else(implementation) {
            *term = value;
            return Ok(());
        }
        // An abstract projection can itself be a valid input to a blanket
        // impl, e.g. Vec<T::Item> where T::Item: Marker.
        if assumptions
            .iter()
            .any(|r| r.goal.trait_id == *owner && r.goal.arguments == *args)
        {
            return Ok(());
        }
        Err(owner.diagnostic(
            sources,
            format!("cannot resolve associated type '{member}'"),
        ))
    }
}
