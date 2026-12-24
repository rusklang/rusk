//! Resolve calls on abstract receivers before specialization. A concrete
//! type's additional methods must not change the meaning of a generic body.
mod builtins;
mod callbacks;
mod calls;
mod member;
mod names;
use member::MemberCall;
mod indexing;
mod operators;
mod values;
mod walk;
use super::super::Signatures;
use super::*;

use crate::hir::types::GenericArgument;

use std::rc::Rc;

#[derive(Clone)]
pub(in crate::hir::lower) enum Target {
    Free,
    Trait(Position),
    Either(Position, Position),
    Implementation((Position, Position), Rc<HashMap<Position, GenericArgument>>),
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
                let mut goal = decl.requirements[index].apply(&values);
                contracts.normalize(&mut goal, &[], sources)?;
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
                let target = Target::Implementation(
                    (goal.trait_id, implementation.name.position),
                    Rc::new(arguments),
                );
                selected.insert(index, target.clone());
                target
            };
            dispatch.insert(site, target);
        }
        Ok(dispatch)
    }
}

enum ReturnTarget {
    Function(Option<Term>),
    Lambda(Option<Term>),
}

struct Body<'a> {
    signatures: &'a Signatures<'a>,
    sources: &'a SourceFiles,
    aliases: &'a TypeBindings<'a>,
    records: &'a [super::super::records::RecordFields],
    bounds: HashMap<String, Vec<&'a Contract>>,
    local_types: Vec<String>,
    lambda_results: HashMap<Position, Term>,
    lambda_parameters: HashMap<Position, Vec<Option<Term>>>,
    families: HashMap<Position, (Lexeme, Vec<TypeName>)>,
    inferred_reads: std::collections::HashSet<Position>,
    dispatch: DispatchPlan,
    result: ReturnTarget,
    decl: &'a generics::Declaration<'a>,
    method: Option<&'a Method>,
}

impl Contracts<'_> {
    pub(in crate::hir::lower) fn check_body(
        &self,
        decl: &generics::Declaration<'_>,
        method: Option<&Method>,
        signatures: &Signatures<'_>,
        aliases: &TypeBindings<'_>,
        records: &[super::super::records::RecordFields],
        sources: &SourceFiles,
    ) -> Result<DispatchPlan, String> {
        let function = decl.function;
        let mut body = Body {
            signatures,
            sources,
            aliases,
            records,
            bounds: HashMap::new(),
            local_types: Vec::new(),
            lambda_results: HashMap::new(),
            lambda_parameters: HashMap::new(),
            families: HashMap::new(),
            inferred_reads: Default::default(),
            dispatch: DispatchPlan::default(),
            result: ReturnTarget::Function(None),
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
            }
        }
        for req in &decl.requirements {
            if let Some(owner) = body.owner_name(&req.goal.arguments[0]) {
                body.include(&owner, self.traits[req.at.text.as_str()]);
            }
        }
        if !body.bounds.is_empty() || !function.type_parameters.is_empty() {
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
        if let Some(subject) = self.owner_term(owner) {
            let mut choices = self.decl.requirements.iter().enumerate().filter(|(_, r)| {
                r.goal.trait_id == provider && r.goal.arguments.first() == Some(&subject)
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
            target = Target::Implementation((provider, id), Default::default());
        }
        self.dispatch.fixed.insert(name.position, target);
        Ok(())
    }

    fn resolve(
        &mut self,
        owner: &str,
        call: MemberCall<'_>,
        provider: Option<&Lexeme>,
    ) -> Result<Option<Term>, String> {
        let name = call.name;
        let dot = call.dot;
        let Some(bounds) = self.bounds.get(owner) else {
            return Ok(None);
        };
        let member = |def: &'a Contract| {
            if provider.is_some_and(|p| p.text != trait_name(def).text) {
                return None;
            }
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
        let mut rejected = None;
        let mut choices = bounds.iter().filter_map(|d| {
            let f = member(d)?;
            match call.order(f) {
                Ok(order) => Some((trait_name(d), f, order)),
                Err(shape) => {
                    rejected.get_or_insert((f, shape));
                    None
                }
            }
        });
        if let Some((provider, f, order)) = choices.next() {
            if let Some((other, ..)) = choices.next() {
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
            return self.check_method_arguments(owner, &call, f, order);
        }
        if dot
            && provider.is_none()
            && self.signatures.named(name, self.sources).any(|decl| {
                matches!(
                    self.infer_call(decl, call.keywords, call.type_arguments, call.args, None),
                    Ok(Some(_))
                )
            })
        {
            self.dispatch.fixed.insert(name.position, Target::Free);
            return Ok(None);
        }
        if let Some((f, shape)) = rejected {
            return Err(call.shape_error(shape, f, self.sources));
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
        Err(error(
            self.sources,
            name,
            format!(
                "unknown member '{}' on type parameter '{owner}': no applicable trait bound or free function",
                name.text
            ),
        ))
    }
}
