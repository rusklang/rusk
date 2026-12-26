//! Resolve positive trait requirements with a fresh substitution per impl.
//! A caller's variables are rigid: only the selected impl's parameters bind.
use super::*;
use crate::hir::types::GenericArgument;
use std::cell::RefCell;

type Bindings = HashMap<Position, Term>;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Goal {
    pub(super) trait_id: Position,
    pub(super) arguments: Vec<Term>,
    pub(super) associated: Vec<(String, Term)>,
}

#[derive(Clone)]
pub(in crate::hir::thir) struct Requirement {
    pub(super) at: Lexeme,
    pub(super) goal: Goal,
}

#[derive(Default)]
pub(super) struct Proven(RefCell<HashSet<Goal>>);

impl Term {
    pub(super) fn bound_by(&self, bindings: &Bindings) -> bool {
        match self {
            Self::Variable(id) => bindings.contains_key(id),
            Self::Composite(_, xs) => xs.iter().all(|x| x.bound_by(bindings)),
            _ => true,
        }
    }

    pub(super) fn within_budget(&self, remaining: &mut usize, depth: usize) -> bool {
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

    pub(super) fn substitute(&self, bindings: &Bindings) -> Self {
        match self {
            Self::Variable(id) => bindings.get(id).unwrap_or(self).clone(),
            Self::Composite(op, args) => Self::Composite(
                op.clone(),
                args.iter().map(|t| t.substitute(bindings)).collect(),
            ),
            _ => self.clone(),
        }
    }

    pub(super) fn matches(&self, value: &Self, bindings: &mut Bindings) -> bool {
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

impl Requirement {
    pub(super) fn bound_by(&self, bindings: &Bindings) -> bool {
        self.goal
            .arguments
            .iter()
            .chain(self.goal.associated.iter().map(|(_, t)| t))
            .all(|t| t.bound_by(bindings))
    }

    pub(super) fn apply(&self, bindings: &Bindings) -> Goal {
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

fn declares_type(definition: &Contract, member: &str) -> bool {
    definition
        .items
        .iter()
        .any(|i| matches!(i,ast::AssociatedItem::Type{name,..} if name.text==member))
}

impl<'a> Contracts<'a> {
    fn add_binding(
        &self,
        requirements: &mut Vec<Requirement>,
        goal: &mut Goal,
        at: &Lexeme,
        member: &Lexeme,
        value: Term,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let pair = (member.text.clone(), value);
        if declares_type(self.traits[at.text.as_str()], &member.text) {
            goal.associated.push(pair);
        } else {
            let mut parent = self.binding_owner(at, goal, member, sources)?;
            parent.goal.associated = vec![pair];
            requirements.push(parent);
        }
        Ok(())
    }

    fn append_bounds(
        &self,
        requirements: &mut Vec<Requirement>,
        subject: Term,
        bounds: &[TraitBound],
        params: &[ast::GenericParameter],
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        self.check_bounds(bounds, sources)?;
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
            let mut goal = Goal {
                trait_id: trait_name(definition).position,
                arguments,
                associated: Vec::new(),
            };
            for (member, ty) in &bound.bindings {
                let value = Term::parse(ty, params, types, sources)?;
                self.add_binding(requirements, &mut goal, &bound.name, member, value, sources)?;
            }
            requirements.push(Requirement {
                at: bound.name.clone(),
                goal,
            });
        }
        Ok(())
    }

    pub(in crate::hir::thir) fn requirements(
        &self,
        params: &[ast::GenericParameter],
        predicates: &[ast::Predicate],
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Vec<Requirement>, String> {
        let mut requirements = Vec::new();
        let append = |requirements: &mut Vec<Requirement>,
                      subject: Term,
                      bounds: &[TraitBound]|
         -> Result<(), String> {
            self.append_bounds(requirements, subject, bounds, params, types, sources)
        };
        for p in params {
            append(
                &mut requirements,
                Term::Variable(p.name.position),
                &p.bounds,
            )?;
        }
        // Where predicates may precede the bound that declares their associated type.
        let is_projection = |p: &ast::Predicate| p.subject.name.text.contains("::");
        for predicate in predicates.iter().filter(|p| !is_projection(p)) {
            let subject = Term::parse(&predicate.subject, params, types, sources)?;
            append(&mut requirements, subject, &predicate.bounds)?;
        }
        self.expand_bounds(&mut requirements, 0, true, sources)?;
        if predicates.iter().any(is_projection) {
            let projections = self.projections(params, &requirements);
            let start = requirements.len();
            for predicate in predicates.iter().filter(|p| is_projection(p)) {
                let name = &predicate.subject.name;
                let projection = match projections.get(&name.text) {
                    Some(Some(p)) => p,
                    Some(None) => {
                        return Err(error(
                            sources,
                            name,
                            format!("ambiguous associated type '{}'", name.text),
                        ));
                    }
                    None => {
                        return Err(error(
                            sources,
                            name,
                            format!("no bound declares associated type '{}'", name.text),
                        ));
                    }
                };
                append(&mut requirements, projection.symbolic(), &predicate.bounds)?;
            }
            self.expand_bounds(&mut requirements, start, true, sources)?;
        }
        Self::check_bindings(&requirements, sources)?;
        Ok(requirements)
    }

    pub(in crate::hir::thir) fn check_call(
        &self,
        decl: &generics::Declaration<'_>,
        args: &[GenericArgument],
        site: Position,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        if decl.requirements.is_empty() {
            return Ok(());
        }
        let f = decl.function;
        let bindings: Bindings = f
            .type_parameters
            .iter()
            .zip(args)
            .map(|(p, arg)| (p.name.position, Term::argument(arg)))
            .collect();
        let current = self.current.borrow();
        for req in decl.requirements.iter() {
            let goal = req.apply(&bindings);
            if current.name.is_some()
                && goal
                    .arguments
                    .iter()
                    .chain(goal.associated.iter().map(|(_, t)| t))
                    .any(|t| self.symbols.borrow().depends_on_invocation(t))
            {
                // The chosen declaration is stored with the unresolved types.
                // instantiate checks the requirement again after substitution.
                continue;
            }
            self.prove(goal, &mut Vec::new(), &current.assumptions, sources)
                .map_err(|reason| {
                    if let Some(owner) = &current.name {
                        let need = self.describe(&req.apply(&bindings), &req.at.text);
                        return format!("{}\n{}\n{reason}",
                            site.diagnostic(sources,format!("cannot prove trait requirement '{need}' for '{}' in generic function '{}'", f.name.text,owner.text)),
                            error(sources,&req.at,"required here"));
                    }
                    format!(
                        "{}\n{}\n{}",
                        site.diagnostic(
                            sources,
                            format!(
                                "trait requirement '{}' not satisfied for '{}' with {args:?}",
                                req.at.text, f.name.text
                            )
                        ),
                        error(sources, &req.at, "required here"),
                        reason
                    )
                })?;
        }
        Ok(())
    }

    pub(super) fn prove(
        &self,
        mut goal: Goal,
        path: &mut Vec<Goal>,
        assumptions: &[Requirement],
        sources: &SourceFiles,
    ) -> Result<(), String> {
        #[cfg(all(test, feature = "profile-hir"))]
        let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Prove);
        if goal.known(assumptions) {
            return Ok(());
        }
        self.normalize(&mut goal, assumptions, sources)?;
        if goal.known(assumptions) {
            return Ok(());
        }
        if self.proven.0.borrow().contains(&goal) {
            #[cfg(all(test, feature = "profile-hir"))]
            crate::compiler::profile::count_event(crate::compiler::profile::Metric::ProofHit, 1);

            return Ok(());
        }
        // Function families and closure environments have compiler-generated
        // types. The selected overload and its ABI depend on the invocation.
        let callable = matches!(
            goal.arguments.as_slice(),
            [Term::Atom(crate::hir::Type::Function(_)) | Term::Lambda(_)]
        ) || matches!(goal.arguments.as_slice(), [Term::Composite(terms::Constructor::Record(def), _)] if def.is_closure);
        if callable && self.trait_id("Callable") == Some(goal.trait_id) {
            return Ok(());
        }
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
        if path.len() >= 64 || path.contains(&goal) {
            return Err(goal
                .trait_id
                .diagnostic(sources, "cyclic or excessively deep trait requirement"));
        }
        let mut family = self
            .implementations
            .get(&goal.trait_id)
            .into_iter()
            .flatten();
        let Some((implementation, bindings)) =
            family.find_map(|i| Some((i, i.rule.matches(&goal.arguments)?)))
        else {
            return Err(goal
                .trait_id
                .diagnostic(sources, "no matching implementation of this trait"));
        };
        for (name, expected) in &goal.associated {
            let actual = implementation
                .rule
                .associated
                .get(name)
                .map(|value| value.substitute(&bindings));
            if actual.as_ref() != Some(expected) {
                let detail = match (
                    actual.as_ref().and_then(Term::as_argument),
                    expected.as_argument(),
                ) {
                    (Some(item), Some(binding)) => {
                        format!(" (implementation: {item:?}, required: {binding:?})")
                    }
                    _ => String::new(),
                };
                return Err(error(
                    sources,
                    implementation.name,
                    format!("associated type '{name}' does not match the required binding{detail}"),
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
                            &requirement.at,
                            format!("implementation requires '{}'", requirement.at.text)
                        )
                    )
                })?;
        }
        let proven = path.pop().unwrap();
        if assumptions.is_empty() {
            self.proven.0.borrow_mut().insert(proven);
        }
        Ok(())
    }
}

mod normalize;
mod obligations;
mod parents;

impl Contracts<'_> {
    pub(in crate::hir::thir) fn require(
        &self,
        provider: &str,
        ty: &crate::hir::Type,
        site: &Lexeme,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        self.require_operation(provider, ty, None, site, sources)
    }

    pub(in crate::hir::thir) fn require_operation(
        &self,
        provider: &str,
        ty: &crate::hir::Type,
        rhs: Option<&crate::hir::Type>,
        site: &Lexeme,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let trait_id = self.trait_id(provider).ok_or_else(|| {
            error(
                sources,
                site,
                format!("missing standard trait '{provider}'"),
            )
        })?;
        let goal = Goal {
            trait_id,
            arguments: std::iter::once(ty).chain(rhs).map(Term::concrete).collect(),
            associated: vec![],
        };
        let current = self.current.borrow();
        self.prove(goal, &mut Vec::new(), &current.assumptions, sources)
            .map_err(|why| {
                if let Some(owner) = &current.name {
                    let kind = if provider == "Callable" {
                        "call to"
                    } else {
                        "operator"
                    };
                    let diagnostic = super::super::diagnostic::Diagnostic::missing(
                        site.position,
                        format!("{kind} '{}'", site.text),
                        ty.clone(),
                        provider.into(),
                        rhs.cloned(),
                        owner.text.clone(),
                    );
                    return format!("{}\n{why}", diagnostic.render(sources));
                }
                let argument = rhs.map(|r| format!("<{r:?}>")).unwrap_or_default();
                let message = format!(
                    "trait requirement '{provider}{argument}' not satisfied for {ty:?} at '{}'",
                    site.text
                );
                format!("{}\n{why}", error(sources, site, message))
            })
    }
}

impl Contracts<'_> {
    // Writable and WritableMut are alternatives for a single output item.
    // A value expression cannot be passed to the mutable alternative.
    #[cold]
    pub(in crate::hir::thir) fn missing_writer(
        &self,
        ty: &crate::hir::Type,
        site: &Lexeme,
        variable: bool,
        detail: String,
    ) -> super::super::diagnostic::Diagnostic {
        use super::super::diagnostic::Diagnostic;
        let mut diagnostic = if let Some(owner) = &self.current.borrow().name {
            let mut d = Diagnostic::missing(
                site.position,
                "operator 'write'".into(),
                ty.clone(),
                "Writable".into(),
                None,
                owner.text.clone(),
            );
            if variable {
                d.suggest(format!("A variable can also use '{ty:?}: WritableMut'"));
            } else if matches!(ty, crate::hir::Type::Tuple(_) | crate::hir::Type::Vector(_)) {
                d.suggest(detail);
            }
            d
        } else {
            return Diagnostic::message(site.position, detail);
        };
        for provider in ["Writable", "WritableMut"] {
            if (variable || provider == "Writable")
                && let Some(at) = self.trait_id(provider)
            {
                diagnostic.note(at, format!("trait '{provider}' declared here"));
            }
        }
        diagnostic
    }

    pub(in crate::hir::thir) fn operands(
        &self,
        provider: &str,
        receiver: &crate::hir::Type,
    ) -> Vec<crate::hir::Type> {
        let Some(id) = self.trait_id(provider) else {
            return Vec::new();
        };
        let value = Term::concrete(receiver);
        let current = self.current.borrow();
        let mut symbols = self.symbols.borrow_mut();
        current
            .assumptions
            .iter()
            .filter_map(|req| {
                let [lhs, rhs] = req.goal.arguments.as_slice() else {
                    return None;
                };
                if req.goal.trait_id != id || *lhs != value {
                    return None;
                }
                symbols.argument(rhs, None)?.ty().cloned()
            })
            .collect()
    }
}
