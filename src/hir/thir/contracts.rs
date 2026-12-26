//! Index trait declarations before checking any references. The source
//! position identifies a declaration independently of its spelling.
mod bound;
pub(super) use bound::{BoundCall, Operator, Request};
mod symbols;
use crate::hir::types::GenericArgument;
pub(super) use symbols::Substitution as Arguments;
pub(in crate::hir) use symbols::Symbol;

/// Lexical method restrictions, only needed for explicit trait paths,
/// index syntax and Self calls in a default method.
#[derive(Clone)]
pub(super) enum Target {
    Trait(Position),
    Either(Position, Position),
}
pub(super) type Dispatch = HashMap<Position, Target>;
mod constants;
mod inference;
mod inherited;
mod members;
mod projection;
pub(super) use projection::{Projection, Projections};
mod methods;
mod substitution;
pub(super) use methods::{Method, methods};
mod solve;
pub(super) use solve::Requirement;
mod terms;
use generics::TypeBindings;
use terms::Term;

use super::{error, generics};
use crate::source::{Position, SourceFiles};
use crate::syntax::ast::{self, Contract, ContractHead, Lexeme, TraitBound, TypeName};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Contracts<'a> {
    current: std::cell::RefCell<symbols::Environment>,
    symbols: symbols::SharedSymbols,
    proven: solve::Proven,
    inherited: HashMap<Position, inherited::Members>,
    parents: HashMap<Position, Vec<Requirement>>,
    implied: HashMap<Position, Vec<Requirement>>,
    traits: HashMap<&'a str, &'a Contract>,
    inherent_constants: Vec<Implementation<'a>>,
    implementations: HashMap<Position, Vec<Implementation<'a>>>,
    projection_rules: HashMap<Position, projection::Candidates>,
}

struct Implementation<'a> {
    name: &'a Lexeme,
    rule: std::rc::Rc<projection::Rule>,
    conditions: Vec<solve::Requirement>,
}

impl<'a> Contracts<'a> {
    pub(super) fn collect(
        program: &'a ast::Program,
        user_types: &TypeBindings<'_>,
        library_types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Self, String> {
        #[cfg(all(test, feature = "profile-hir"))]
        let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Contracts);
        let mut index = Self::default();
        for decl in &program.contracts {
            if let ContractHead::Trait { name, .. } = &decl.head
                && let Some(first) = index.traits.insert(&name.text, decl)
            {
                return Err(duplicate(sources, "trait", name, trait_name(first)));
            }
        }
        let mut finished = HashMap::new();
        for decl in &program.contracts {
            if matches!(decl.head, ContractHead::Trait { .. }) {
                index.check_parents(decl, &mut finished, &mut Vec::new(), sources)?;
            }
            index.check_parameters(&decl.parameters, &decl.predicates, sources)?;
            index.check_members(decl, sources)?;
        }
        index.register_bounds(&finished, user_types, library_types, sources)?;
        let mut obligations = Vec::new();
        let mut inherent_conditions = Vec::new();
        // check_parents numbers the trait DAG in postorder. Index parent impls
        // first, preserving source order within each family.
        let mut ordered: Vec<_> = program.contracts.iter().enumerate().collect();
        ordered.sort_by_key(|(_, decl)| match &decl.head {
            ContractHead::Impl {
                implemented: Some(tr),
                ..
            } => index
                .traits
                .get(tr.name.text.as_str())
                .map(|d| finished[&trait_name(d).position]),
            _ => None,
        });
        for (order, decl) in ordered {
            if let ContractHead::Impl {
                implemented: Some(tr),
                target,
            } = &decl.head
            {
                let definition = index.lookup(&tr.name, &tr.arguments, sources)?;
                let name = trait_name(definition);
                if name.text == "Callable" && sources.is_standard_definition(name.position.file) {
                    return Err(error(
                        sources,
                        &tr.name,
                        "only functions and closures implement Callable",
                    ));
                }
                if !sources.is_standard_definition(tr.name.position.file)
                    && sources.is_standard_definition(name.position.file)
                    && !program.type_declarations.iter().any(|d| {
                        d.name.text == target.name.text
                            && !matches!(d.definition, ast::TypeDefinition::Alias(_))
                    })
                {
                    return Err(error(
                        sources,
                        &tr.name,
                        "cannot implement a standard trait for a foreign type",
                    ));
                }
                let types = if sources.is_standard_definition(tr.name.position.file) {
                    library_types
                } else {
                    user_types
                };
                let mut head = vec![Term::parse(target, &decl.parameters, types, sources)?];
                head.extend(Term::args(
                    &tr.arguments,
                    definition,
                    &decl.parameters,
                    types,
                    sources,
                )?);
                let inherited =
                    index.inherited_members(tr, definition, &head, &decl.parameters, sources)?;
                if !inherited.is_empty() {
                    index.inherited.insert(tr.name.position, inherited);
                }
                let subst = index.substitution(decl, Some(definition));
                members::compare(decl, definition, &tr.name, types, sources, &subst)?;
                let conditions =
                    index.requirements(&decl.parameters, &decl.predicates, types, sources)?;
                let (mut associated, required) =
                    index.obligations(decl, definition, &head, types, sources)?;
                associated.extend(constants::collect(decl, Some(definition), types, sources)?);
                let family = index.implementations.entry(name.position).or_default();
                if let Some(first) = family
                    .iter()
                    .find(|old| terms::overlap(&old.rule.head, &head))
                {
                    return Err(format!(
                        "{}\n{}",
                        error(
                            sources,
                            &tr.name,
                            format!("overlapping implementations of trait '{}'", name.text)
                        ),
                        error(sources, first.name, "conflicting implementation here")
                    ));
                }
                obligations.push((order, name.position, family.len(), required));
                family.push(Implementation {
                    rule: std::rc::Rc::new(projection::Rule { head, associated }),
                    name: &tr.name,
                    conditions,
                });
            } else if let ContractHead::Impl {
                implemented: None,
                target,
            } = &decl.head
            {
                let types = if sources.is_standard_definition(target.name.position.file) {
                    library_types
                } else {
                    user_types
                };
                let head = vec![Term::parse(target, &decl.parameters, types, sources)?];
                let associated = constants::collect(decl, None, types, sources)?;
                let conditions =
                    index.requirements(&decl.parameters, &decl.predicates, types, sources)?;
                if !associated.is_empty() {
                    index.inherent_constants.push(Implementation {
                        name: &target.name,
                        rule: std::rc::Rc::new(projection::Rule { head, associated }),
                        conditions,
                    });
                } else if !conditions.is_empty() {
                    inherent_conditions.push((&target.name, conditions));
                }
            }
        }
        // Projected signatures share the completed rule list of their trait.
        // Conditions and parent declarations only need symbolic projections
        // while the implementation heads are still being indexed.
        for (&id, family) in &index.implementations {
            if family.iter().any(|i| !i.rule.associated.is_empty()) {
                index
                    .projection_rules
                    .insert(id, family.iter().map(|i| i.rule.clone()).collect());
            }
        }
        // Report the original derive request before any generated parent impl.
        obligations.sort_unstable_by_key(|(order, ..)| *order);
        for (order, id, i, required) in obligations {
            let imp = &index.implementations[&id][i];
            index.check_obligations(imp, required, sources)?;
            let types = if sources.is_standard_definition(imp.name.position.file) {
                library_types
            } else {
                user_types
            };
            index.check_method_bounds(&program.contracts[order], imp, types, sources)?;
        }
        for decl in &program.contracts {
            if matches!(&decl.head, ContractHead::Trait { .. }) {
                index.check_trait_bounds(decl, sources)?;
            }
        }
        for (name, conditions) in inherent_conditions {
            index.check_concrete(&conditions, "implementation of", name, sources)?;
        }
        for imp in &index.inherent_constants {
            index.check_concrete(&imp.conditions, "implementation of", imp.name, sources)?;
        }
        for ty in program
            .type_declarations
            .iter()
            .chain(&program.library_types)
        {
            if let ast::TypeDefinition::Record { parameters, .. }
            | ast::TypeDefinition::Enum { parameters, .. } = &ty.definition
            {
                index.check_parameters(parameters, &[], sources)?;
            }
        }
        Ok(index)
    }

    fn lookup(
        &self,
        name: &Lexeme,
        args: &[TypeName],
        sources: &SourceFiles,
    ) -> Result<&'a Contract, String> {
        let Some(&definition) = self.traits.get(name.text.as_str()) else {
            if generics::builtin_type(&name.text).is_some() {
                return Err(error(
                    sources,
                    name,
                    "constant parameter requires Int or Bool",
                ));
            }
            return Err(error(
                sources,
                name,
                format!("unknown trait '{}'", name.text),
            ));
        };
        if definition.parameters.len() != args.len() {
            return Err(error(
                sources,
                name,
                format!(
                    "trait '{}' expects {} arguments, got {}",
                    name.text,
                    definition.parameters.len(),
                    args.len()
                ),
            ));
        }
        Ok(definition)
    }

    fn check_parameters(
        &self,
        parameters: &[ast::GenericParameter],
        predicates: &[ast::Predicate],
        sources: &SourceFiles,
    ) -> Result<(), String> {
        generics::parameter_kinds(parameters, sources)?;
        for p in parameters {
            self.check_bounds(&p.bounds, sources)?;
        }
        for predicate in predicates {
            if predicate.subject.name.text.starts_with("__Rusk") {
                return Err(error(
                    sources,
                    &predicate.subject.name,
                    "reserved internal type name",
                ));
            }
            self.check_bounds(&predicate.bounds, sources)?;
        }
        Ok(())
    }

    fn check_bounds(&self, bounds: &[TraitBound], sources: &SourceFiles) -> Result<(), String> {
        for bound in bounds {
            self.lookup(&bound.name, &bound.arguments, sources)?;
            let mut bindings = HashMap::new();
            for (name, _) in &bound.bindings {
                if let Some(first) = bindings.insert(&name.text, name) {
                    return Err(duplicate(sources, "associated binding", name, first));
                }
            }
        }
        Ok(())
    }

    fn check_parents(
        &self,
        decl: &'a Contract,
        finished: &mut HashMap<Position, usize>,
        path: &mut Vec<&'a str>,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let ContractHead::Trait { name, parents } = &decl.head else {
            unreachable!()
        };
        if finished.contains_key(&name.position) {
            return Ok(());
        }
        if path.len() >= 128 {
            return Err(error(
                sources,
                name,
                "trait inheritance depth limit exceeded",
            ));
        }
        path.push(&name.text);
        self.check_bounds(parents, sources)?;
        for parent in parents {
            let next = self.lookup(&parent.name, &parent.arguments, sources)?;
            if let Some(start) = path.iter().position(|&n| n == parent.name.text) {
                return Err(error(
                    sources,
                    &parent.name,
                    format!(
                        "trait inheritance cycle: {} -> {}",
                        path[start..].join(" -> "),
                        parent.name.text
                    ),
                ));
            }
            self.check_parents(next, finished, path, sources)?;
        }
        path.pop();
        finished.insert(name.position, finished.len());
        Ok(())
    }
}

fn trait_name(decl: &Contract) -> &Lexeme {
    let ContractHead::Trait { name, .. } = &decl.head else {
        unreachable!()
    };
    name
}

fn duplicate(sources: &SourceFiles, kind: &str, name: &Lexeme, first: &Lexeme) -> String {
    format!(
        "{}\n{}",
        error(sources, name, format!("duplicate {kind} '{}'", name.text)),
        error(sources, first, "first declared here")
    )
}

impl Contracts<'_> {
    // A type (including a generic parameter) owns its existing path. Only
    // an otherwise unbound path can select a trait by name.
    pub(super) fn trait_path(
        &self,
        owner: &TypeName,
        types: &TypeBindings<'_>,
    ) -> Option<Position> {
        let name = owner.name.text.as_str();
        if !owner.arguments.is_empty()
            || types.contains_key(name)
            || generics::builtin_type(name).is_some()
        {
            return None;
        }
        self.trait_id(name)
    }

    pub(super) fn trait_id(&self, name: &str) -> Option<Position> {
        self.traits.get(name).map(|def| trait_name(def).position)
    }
}
