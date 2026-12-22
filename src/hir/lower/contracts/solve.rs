//! Resolve positive trait requirements with a fresh substitution per impl.
//! A caller's variables are rigid: only the selected impl's parameters bind.
use super::*;
use crate::hir::types::GenericArgument;
use std::cell::RefCell;

type Bindings = HashMap<Position, Term>;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Goal {
    trait_id: Position,
    arguments: Vec<Term>,
    associated: Vec<(String, Term)>,
}

pub(super) struct Requirement<'a> {
    at: &'a Lexeme,
    goal: Goal,
}

#[derive(Default)]
pub(super) struct Requirements<'a> {
    functions: HashMap<Position, Vec<Requirement<'a>>>,
    proven: RefCell<HashSet<Goal>>,
}

impl Term {
    fn within_budget(&self, remaining: &mut usize, depth: usize) -> bool {
        if depth > 128 || *remaining == 0 {
            return false;
        }
        *remaining -= 1;
        match self {
            Term::Composite(_, fields) => {
                fields.iter().all(|f| f.within_budget(remaining, depth + 1))
            }
            _ => true,
        }
    }

    fn substitute(&self, bindings: &Bindings) -> Self {
        match self {
            Self::Variable(id) => bindings.get(id).unwrap_or(self).clone(),
            Self::Composite(op, args) => Self::Composite(
                op.clone(),
                args.iter().map(|t| t.substitute(bindings)).collect(),
            ),
            _ => self.clone(),
        }
    }

    fn matches(&self, value: &Self, bindings: &mut Bindings) -> bool {
        match (self, value) {
            (Self::Variable(id), _) => match bindings.get(id) {
                Some(known) => known == value,
                None => {
                    bindings.insert(*id, value.clone());
                    true
                }
            },
            (Self::Composite(a, x), Self::Composite(b, y)) => {
                a == b && x.len() == y.len() && x.iter().zip(y).all(|(p, v)| p.matches(v, bindings))
            }
            _ => self == value,
        }
    }
}

impl Requirement<'_> {
    fn apply(&self, bindings: &Bindings) -> Goal {
        Goal {
            trait_id: self.goal.trait_id,
            associated: self
                .goal
                .associated
                .iter()
                .map(|(n, t)| (n.clone(), t.substitute(bindings)))
                .collect(),
            arguments: self
                .goal
                .arguments
                .iter()
                .map(|t| t.substitute(bindings))
                .collect(),
        }
    }
}

impl<'a> Contracts<'a> {
    pub(super) fn require_function(
        &mut self,
        f: &'a ast::Function,
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let required = self.requirements(&f.type_parameters, &f.predicates, types, sources)?;
        if !required.is_empty() {
            self.requirements
                .functions
                .insert(f.name.position, required);
        }
        Ok(())
    }

    pub(super) fn requirements(
        &self,
        params: &'a [ast::GenericParameter],
        predicates: &'a [ast::Predicate],
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Vec<Requirement<'a>>, String> {
        let mut requirements = Vec::new();
        let mut append = |subject: Term, bounds: &'a [TraitBound]| -> Result<(), String> {
            for bound in bounds {
                let definition = self.lookup(&bound.name, &bound.arguments, sources)?;
                let mut arguments = vec![subject.clone()];
                arguments.extend(Term::args(
                    &bound.arguments,
                    definition,
                    params,
                    types,
                    sources,
                )?);
                let mut associated = Vec::new();
                for (member, ty) in &bound.bindings {
                    if !definition.items.iter().any(|i|matches!(i,ast::AssociatedItem::Type{name,..} if name.text==member.text)){
                        return Err(error(sources,member,format!("unknown associated type '{}' on '{}'",member.text,bound.name.text)));
                    }
                    associated.push((
                        member.text.clone(),
                        Term::parse(ty, params, types, sources)?,
                    ));
                }
                requirements.push(Requirement {
                    at: &bound.name,
                    goal: Goal {
                        trait_id: trait_name(definition).position,
                        arguments,
                        associated,
                    },
                });
            }
            Ok(())
        };
        for p in params {
            append(Term::Variable(p.name.position), &p.bounds)?;
        }
        for predicate in predicates {
            let subject = Term::parse(&predicate.subject, params, types, sources)?;
            append(subject, &predicate.bounds)?;
        }
        Ok(requirements)
    }

    pub(in crate::hir::lower) fn check_call(
        &self,
        f: &ast::Function,
        args: &[GenericArgument],
        site: Position,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let Some(requirements) = self.requirements.functions.get(&f.name.position) else {
            return Ok(());
        };
        let bindings: Bindings = f
            .type_parameters
            .iter()
            .zip(args)
            .map(|(p, arg)| (p.name.position, Term::argument(arg)))
            .collect();
        for req in requirements {
            self.prove(req.apply(&bindings), &mut Vec::new(), &[], sources)
                .map_err(|reason| {
                    format!(
                        "{}\n{}\n{}",
                        site.diagnostic(
                            sources,
                            format!(
                                "trait requirement '{}' not satisfied for '{}' with {args:?}",
                                req.at.text, f.name.text
                            )
                        ),
                        error(sources, req.at, "required here"),
                        reason
                    )
                })?;
        }
        Ok(())
    }

    fn prove(
        &self,
        goal: Goal,
        path: &mut Vec<Goal>,
        assumptions: &[Requirement<'_>],
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let mut budget = 16384;
        if !goal
            .arguments
            .iter()
            .all(|t| t.within_budget(&mut budget, 0))
        {
            return Err(goal
                .trait_id
                .diagnostic(sources, "trait requirement expansion limit exceeded"));
        }
        if assumptions.iter().any(|a| {
            a.goal.trait_id == goal.trait_id
                && a.goal.arguments == goal.arguments
                && goal
                    .associated
                    .iter()
                    .all(|p| a.goal.associated.contains(p))
        }) || self.requirements.proven.borrow().contains(&goal)
        {
            return Ok(());
        }
        if path.len() >= 64 || path.contains(&goal) {
            return Err(goal
                .trait_id
                .diagnostic(sources, "cyclic or excessively deep trait requirement"));
        }
        let mut bindings = Bindings::new();
        let mut family = self
            .implementations
            .get(&goal.trait_id)
            .into_iter()
            .flatten();
        let Some(implementation) = family.find(|candidate| {
            bindings.clear();
            candidate
                .head
                .iter()
                .zip(&goal.arguments)
                .all(|(pattern, value)| pattern.matches(value, &mut bindings))
        }) else {
            return Err(goal
                .trait_id
                .diagnostic(sources, "no matching implementation of this trait"));
        };
        for (name, expected) in &goal.associated {
            if !implementation
                .associated
                .get(name)
                .is_some_and(|value| value.substitute(&bindings) == *expected)
            {
                return Err(error(
                    sources,
                    implementation.name,
                    format!("associated type '{name}' does not match the required binding"),
                ));
            }
        }
        path.push(goal);
        for requirement in &implementation.conditions {
            self.prove(requirement.apply(&bindings), path, assumptions, sources)
                .map_err(|why| {
                    format!(
                        "{}\n{why}",
                        error(
                            sources,
                            requirement.at,
                            format!("implementation requires '{}'", requirement.at.text)
                        )
                    )
                })?;
        }
        let proven = path.pop().unwrap();
        if assumptions.is_empty() {
            self.requirements.proven.borrow_mut().insert(proven);
        }
        Ok(())
    }
}

mod obligations;
