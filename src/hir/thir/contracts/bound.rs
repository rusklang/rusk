//! A call through a requirement is checked against the trait declaration.
//! Only the witness (and its implementation parameters) depends on the caller.
use super::super::{
    Signatures,
    functions::Signature,
    generics::{ArgumentShapeError, ArgumentType, Declaration, InferenceFailure},
};
use super::*;
use crate::hir::{Type, types::GenericArgument};
use std::rc::Rc;

pub(in crate::hir::thir) struct BoundCall {
    pub(in crate::hir::thir) binary: Option<crate::hir::IntegerOp>,
    pub(in crate::hir::thir) provider: Position,
    pub(in crate::hir::thir) member: Lexeme,
    pub(in crate::hir::thir) arguments: Vec<GenericArgument>,
    pub(in crate::hir::thir) extra: Vec<GenericArgument>,
    pub(in crate::hir::thir) order: Vec<usize>,
}

pub(in crate::hir::thir) struct Request<'a> {
    pub(in crate::hir::thir) receiver: &'a Type,
    pub(in crate::hir::thir) name: &'a Lexeme,
    pub(in crate::hir::thir) method: bool,
    pub(in crate::hir::thir) target: Option<&'a Target>,
    pub(in crate::hir::thir) keywords: &'a [Lexeme],
    pub(in crate::hir::thir) values: &'a [ArgumentType],
    pub(in crate::hir::thir) explicit: &'a [GenericArgument],
    pub(in crate::hir::thir) expected: Option<&'a Type>,
}

impl Request<'_> {
    fn allows(&self, provider: Position) -> bool {
        match self.target {
            None => true,
            Some(Target::Trait(id)) => *id == provider,
            Some(Target::Either(a, b)) => *a == provider || *b == provider,
            _ => false,
        }
    }

    fn member<'a>(&self, def: &'a Contract) -> Option<&'a ast::Function> {
        if !self.allows(trait_name(def).position) {
            return None;
        }
        def.items.iter().find_map(|i| match i {
            ast::AssociatedItem::Function { declaration: f, .. }
                if f.name.text == self.name.text
                    && (!self.method
                        || f.parameters.first().is_some_and(|p| p.name.text == "self")) =>
            {
                Some(f.as_ref())
            }
            _ => None,
        })
    }

    fn check(
        &self,
        decl: &Declaration<'_>,
        arguments: Vec<GenericArgument>,
        contracts: &Contracts<'_>,
        sources: &SourceFiles,
    ) -> Result<BoundCall, String> {
        let f = decl.function;
        let name = self.name;
        let order = decl
            .argument_order(self.values.len(), self.keywords)
            .map_err(|shape| {
                let (at, reason) = match shape {
                    ArgumentShapeError::Arity => (
                        name,
                        format!("wrong number of positional arguments to '{}'", name.text),
                    ),
                    ArgumentShapeError::Unknown(i) => (
                        &self.keywords[i],
                        format!("unknown named argument '{}'", self.keywords[i].text),
                    ),
                    ArgumentShapeError::Missing(i) => (
                        name,
                        format!(
                            "missing required named argument '{}'",
                            f.parameters[i].name.text
                        ),
                    ),
                };
                format!(
                    "{}\n{}",
                    error(sources, at, reason),
                    error(sources, &f.name, "declared here")
                )
            })?;
        let base = arguments.len();
        let mut initial: Vec<_> = arguments.iter().cloned().map(Some).collect();
        initial.resize(decl.kinds.len(), None);
        if !self.explicit.is_empty() {
            if self.explicit.len() != initial.len() - base {
                return Err(error(
                    sources,
                    name,
                    format!(
                        "expected {} generic arguments, got {}",
                        initial.len() - base,
                        self.explicit.len()
                    ),
                ));
            }
            for (i, arg) in self.explicit.iter().enumerate() {
                if decl.kinds[base + i] != arg.constant_kind() {
                    return Err(error(
                        sources,
                        name,
                        "wrong argument kind for method parameter",
                    ));
                }
                initial[base + i] = Some(arg.clone());
            }
        }
        if let Err(reason) =
            decl.infer_into(self.values, &order, &mut initial, self.expected.cloned())
        {
            if let InferenceFailure::Argument(i) = reason
                && let Some(want) = decl.parameters[order[i]].0.substitute(&initial)
            {
                return Err(error(
                    sources,
                    name,
                    format!(
                        "'{}' expects {want:?}, got {:?}",
                        name.text, self.values[i].ty
                    ),
                ));
            }
            return Err(error(
                sources,
                name,
                format!("cannot infer type arguments of '{}'", name.text),
            ));
        }
        let Some(types) = contracts.complete_arguments(decl, initial, sources) else {
            return Err(error(
                sources,
                name,
                format!("cannot infer type arguments of '{}'", name.text),
            ));
        };
        contracts.check_call(decl, &types, name.position, sources)?;
        Ok(BoundCall {
            binary: None,
            provider: decl.function.type_parameters[0].name.position,
            member: name.clone(),
            arguments,
            extra: types[base..].to_vec(),
            order,
        })
    }
}

impl Signatures<'_> {
    pub(in crate::hir::thir) fn bound_method(
        &self,
        request: Request<'_>,
        sources: &SourceFiles,
    ) -> Result<Option<Rc<Signature>>, String> {
        let contracts = &self.contracts;
        if !contracts.checking() {
            return Ok(None);
        }
        let current = contracts.current.borrow();
        let receiver = Term::concrete(request.receiver);
        let mut seen = std::collections::HashSet::new();
        let mut best = None;
        let mut rejected = None;
        for req in &current.assumptions {
            if req.goal.arguments.first() != Some(&receiver)
                || !seen.insert((req.goal.trait_id, &req.goal.arguments))
            {
                continue;
            }
            let def = contracts.traits[req.at.text.as_str()];
            let Some(f) = request.member(def) else {
                continue;
            };
            let function = methods::signature(def, f);
            let aliases = self.aliases(f.origin.uses_user_types());
            let decl = Declaration::parse(&function, 0, aliases, contracts, sources)?;
            let args = req
                .goal
                .arguments
                .iter()
                .zip(&decl.kinds)
                .map(|(term, kind)| contracts.symbols.borrow_mut().argument(term, *kind))
                .collect::<Option<_>>()
                .ok_or_else(|| error(sources, request.name, "unresolved bound argument"))?;
            let found = match request.check(&decl, args, contracts, sources) {
                Ok(call) => call,
                Err(reason) => {
                    rejected.get_or_insert(reason);
                    continue;
                }
            };
            if let Some((_, other)) = best {
                return Err(error(
                    sources,
                    request.name,
                    format!(
                        "ambiguous method '{}' on '{:?}': '{}' and '{}'",
                        request.name.text, request.receiver, other, req.at.text
                    ),
                ));
            }
            let bindings: Vec<_> = found
                .arguments
                .iter()
                .chain(&found.extra)
                .cloned()
                .map(Some)
                .collect();
            let sig = super::super::functions::signature(
                &decl,
                &bindings,
                &found.order,
                request.name.position,
                sources,
            )?;
            best = Some(((found, sig), &req.at.text));
        }
        if let Some(((call, sig), _)) = best {
            return Ok(Some(self.reserve_bound(call, sig)));
        }
        if let Some(reason) = rejected {
            return Err(reason);
        }
        Ok(None)
    }
}

impl Contracts<'_> {
    pub(in crate::hir::thir) fn unknown_member(
        &self,
        ty: &Type,
        name: &Lexeme,
        provider: Option<Position>,
        sources: &SourceFiles,
    ) -> String {
        let target = provider.map(Target::Trait);
        let request = Request {
            receiver: ty,
            name,
            method: false,
            target: target.as_ref(),
            keywords: &[],
            values: &[],
            explicit: &[],
            expected: None,
        };
        let mut choices: Vec<_> = self
            .traits
            .values()
            .filter(|d| request.member(d).is_some())
            .map(|d| trait_name(d).text.as_str())
            .collect();
        choices.sort_unstable();
        if choices.is_empty() {
            error(
                sources,
                name,
                format!(
                    "unknown member '{}' on type parameter '{ty:?}': no applicable trait bound or free function",
                    name.text
                ),
            )
        } else {
            error(
                sources,
                name,
                format!(
                    "missing trait bound for '{}': require {ty:?}: {}",
                    name.text,
                    choices.join(" or ")
                ),
            )
        }
    }

    pub(in crate::hir::thir) fn witness(
        &self,
        call: &BoundCall,
        arguments: &[GenericArgument],
        sources: &SourceFiles,
    ) -> Result<(Position, HashMap<Position, GenericArgument>), String> {
        let terms: Vec<_> = arguments.iter().map(Term::argument).collect();
        for imp in self
            .implementations
            .get(&call.provider)
            .into_iter()
            .flatten()
        {
            if let Some(bindings) = imp.rule.matches(&terms) {
                let args = bindings
                    .into_iter()
                    .map(|(p, t)| Some((p, t.as_argument()?)))
                    .collect::<Option<_>>()
                    .ok_or_else(|| {
                        error(sources, &call.member, "unresolved implementation argument")
                    })?;
                return Ok((imp.name.position, args));
            }
        }
        Err(error(
            sources,
            &call.member,
            format!(
                "no implementation of '{}' for {arguments:?}",
                call.member.text
            ),
        ))
    }
}

impl Signatures<'_> {
    pub(in crate::hir::thir) fn bound_hints(
        &self,
        name: &Lexeme,
        known: &[Option<Type>],
        keywords: &[Lexeme],
        target: Option<&Target>,
        expected: Option<Type>,
        sources: &SourceFiles,
    ) -> Option<Vec<Option<Type>>> {
        let ty = known.first()?.as_ref()?;
        if !self.contracts.checking() {
            return None;
        }
        let receiver = Term::concrete(ty);
        let request = Request {
            receiver: ty,
            name,
            method: true,
            target,
            keywords,
            values: &[],
            explicit: &[],
            expected: expected.as_ref(),
        };
        let current = self.contracts.current.borrow();
        let mut choices = current.assumptions.iter().filter_map(|req| {
            if req.goal.arguments.first() != Some(&receiver) {
                return None;
            }
            let def = self.contracts.traits[req.at.text.as_str()];
            let f = request.member(def)?;
            let function = methods::signature(def, f);
            let decl = Declaration::parse(
                &function,
                0,
                self.aliases(f.origin.uses_user_types()),
                &self.contracts,
                sources,
            )
            .ok()?;
            let mut initial: Vec<_> = req
                .goal
                .arguments
                .iter()
                .zip(&decl.kinds)
                .map(|(term, k)| self.contracts.symbols.borrow_mut().argument(term, *k))
                .collect();
            initial.resize(decl.kinds.len(), None);
            decl.argument_hints(known, keywords, initial, expected.clone())
        });
        let mut hints = choices.next()?;
        for other in choices {
            for (hint, item) in hints.iter_mut().zip(other) {
                if *hint != item {
                    *hint = None;
                }
            }
        }
        Some(hints)
    }
}
