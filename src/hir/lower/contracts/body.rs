//! Resolve calls on abstract receivers before specialization. A concrete
//! type's additional methods must not change the meaning of a generic body.
mod walk;
use super::super::Signatures;
use super::*;

use crate::hir::types::GenericArgument;

use std::rc::Rc;

#[derive(Clone)]
pub(in crate::hir::lower) enum Target {
    Free,
    Trait(Position),
    Implementation(Position, Rc<HashMap<Position, GenericArgument>>),
}

pub(in crate::hir::lower) type Dispatch = HashMap<Position, Target>;

#[derive(Default)]
pub(in crate::hir::lower) struct DispatchPlan {
    fixed: Dispatch,
    requirements: HashMap<Position, usize>,
}

impl DispatchPlan {
    pub(in crate::hir::lower) fn specialize(
        &self,
        contracts: &Contracts<'_>,
        decl: &generics::Declaration<'_>,
        args: &[GenericArgument],
        sources: &SourceFiles,
    ) -> Result<Dispatch, String> {
        let mut dispatch = self.fixed.clone();
        for target in dispatch.values_mut() {
            if let Target::Implementation(_, bindings) = target {
                *bindings = Rc::new(
                    decl.function
                        .type_parameters
                        .iter()
                        .zip(args)
                        .map(|(p, a)| (p.name.position, a.clone()))
                        .collect(),
                );
            }
        }
        if self.requirements.is_empty() {
            return Ok(dispatch);
        }
        let values = decl
            .function
            .type_parameters
            .iter()
            .zip(args)
            .map(|(p, a)| (p.name.position, Term::argument(a)))
            .collect();
        let mut selected: HashMap<usize, Target> = HashMap::new();
        for (&site, &index) in &self.requirements {
            let target = if let Some(id) = selected.get(&index) {
                id.clone()
            } else {
                let goal = decl.requirements[index].apply(&values);
                let (implementation, bindings) = contracts
                    .implementations
                    .get(&goal.trait_id)
                    .into_iter()
                    .flatten()
                    .find_map(|i| Some((i, i.rule.matches(&goal.arguments)?)))
                    .ok_or_else(|| {
                        site.diagnostic(sources, "cannot select implementation for bound method")
                    })?;
                let arguments = bindings
                    .into_iter()
                    .map(|(id, t)| Some((id, t.as_argument()?)))
                    .collect::<Option<_>>()
                    .ok_or_else(|| {
                        site.diagnostic(sources, "unresolved implementation argument")
                    })?;
                let target =
                    Target::Implementation(implementation.name.position, Rc::new(arguments));
                selected.insert(index, target.clone());
                target
            };
            dispatch.insert(site, target);
        }
        Ok(dispatch)
    }
}

struct Body<'a> {
    signatures: &'a Signatures<'a>,
    sources: &'a SourceFiles,
    bounds: HashMap<String, Vec<&'a Contract>>,
    dispatch: DispatchPlan,
    decl: &'a generics::Declaration<'a>,
    method: Option<&'a Method>,
}

impl Contracts<'_> {
    pub(in crate::hir::lower) fn check_body(
        &self,
        decl: &generics::Declaration<'_>,
        method: Option<&Method>,
        signatures: &Signatures<'_>,
        sources: &SourceFiles,
    ) -> Result<DispatchPlan, String> {
        let function = decl.function;
        let mut body = Body {
            signatures,
            sources,
            bounds: HashMap::new(),
            dispatch: DispatchPlan::default(),
            decl,
            method,
        };
        if let Some(m) = method.filter(|m| m.default_body)
            && let Some(def) = self
                .traits
                .values()
                .find(|d| Some(trait_name(d).position) == m.trait_id)
        {
            body.include("Self", def);
        }
        for p in &function.type_parameters {
            if p.kind.is_none() {
                body.bounds.entry(p.name.text.clone()).or_default();
                for bound in &p.bounds {
                    body.include(&p.name.text, self.traits[bound.name.text.as_str()]);
                }
            }
        }
        for pred in &function.predicates {
            if pred.subject.arguments.is_empty() {
                for bound in &pred.bounds {
                    body.include(
                        &pred.subject.name.text,
                        self.traits[bound.name.text.as_str()],
                    );
                }
            }
        }
        if !body.bounds.is_empty() {
            body.function(function, HashMap::new())?;
        }
        Ok(body.dispatch)
    }
}

impl<'a> Body<'a> {
    fn include(&mut self, owner: &str, def: &'a Contract) {
        let available = self.bounds.entry(owner.to_owned()).or_default();
        if available
            .iter()
            .any(|d| trait_name(d).position == trait_name(def).position)
        {
            return;
        }
        available.push(def);
        if let ContractHead::Trait { parents, .. } = &def.head {
            for parent in parents {
                self.include(
                    owner,
                    self.signatures.contracts.traits[parent.name.text.as_str()],
                );
            }
        }
    }

    fn bind_provider(
        &mut self,
        owner: &str,
        name: &Lexeme,
        provider: Position,
    ) -> Result<(), String> {
        if let Some(p) = self
            .decl
            .function
            .type_parameters
            .iter()
            .find(|p| p.name.text == owner)
        {
            let mut choices = self.decl.requirements.iter().enumerate().filter(|(_, r)| {
                r.goal.trait_id == provider
                    && r.goal.arguments.first() == Some(&Term::Variable(p.name.position))
            });
            if let Some((i, first)) = choices.next() {
                if choices.any(|(_, other)| other.goal.arguments != first.goal.arguments) {
                    return Err(error(
                        self.sources,
                        name,
                        format!(
                            "ambiguous method '{}' on '{owner}': multiple trait arguments",
                            name.text
                        ),
                    ));
                }
                self.dispatch.requirements.insert(name.position, i);
                return Ok(());
            }
        }
        let mut target = Target::Trait(provider);
        if owner == "Self"
            && let Some(m) = self.method
            && m.trait_id == Some(provider)
            && let Some(id) = m.implementation
        {
            target = Target::Implementation(id, Default::default());
        }
        self.dispatch.fixed.insert(name.position, target);
        Ok(())
    }

    fn resolve(&mut self, owner: &str, name: &Lexeme, dot: bool) -> Result<Option<String>, String> {
        let Some(bounds) = self.bounds.get(owner) else {
            return Ok(None);
        };
        let member = |def: &'a Contract| {
            def.items.iter().find_map(|item| {
                if let ast::AssociatedItem::Function { declaration: f, .. } = item
                    && f.name.text == name.text
                    && (!dot || f.parameters.first().is_some_and(|p| p.name.text == "self"))
                {
                    Some(f.as_ref())
                } else {
                    None
                }
            })
        };
        let mut choices = bounds
            .iter()
            .filter_map(|d| member(d).map(|f| (trait_name(d), f)));
        if let Some((provider, f)) = choices.next() {
            if let Some((other, _)) = choices.next() {
                return Err(error(
                    self.sources,
                    name,
                    format!(
                        "ambiguous method '{}' on '{owner}': '{}' and '{}'",
                        name.text, provider.text, other.text
                    ),
                ));
            }
            self.bind_provider(owner, name, provider.position)?;
            return Ok(f.result.as_ref().and_then(|t| {
                if t.arguments.is_empty() && t.name.text == "Self" {
                    Some(owner.to_owned())
                } else {
                    t.name
                        .text
                        .strip_prefix("Self::")
                        .map(|item| format!("{owner}::{item}"))
                }
            }));
        }
        if dot && self.signatures.named(name).next().is_some() {
            self.dispatch.fixed.insert(name.position, Target::Free);
            return Ok(None);
        }
        let mut possible: Vec<_> = self
            .signatures
            .contracts
            .traits
            .values()
            .filter(|d| member(d).is_some())
            .map(|d| trait_name(d).text.as_str())
            .collect();
        possible.sort_unstable();
        if !possible.is_empty() {
            return Err(error(
                self.sources,
                name,
                format!(
                    "missing trait bound for '{}': require {owner}: {}",
                    name.text,
                    possible.join(" or ")
                ),
            ));
        }
        Ok(None)
    }
}
