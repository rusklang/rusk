mod defaults;
mod derived;
mod instances;
mod template;
pub(super) use template::check_definitions;

use instances::{Instances, NamedInstance, Pending};

use super::generics::{Declaration, TypeBinding, TypeBindings};
use super::{Lowering, ReturnContext, error, lower_block};
use crate::hir::types::GenericArgument;
use crate::{
    hir::{Function, FunctionId, Type, flow},
    source::{SourceFiles, SourceId},
    syntax::ast,
};
use std::{cell::RefCell, collections::HashMap};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum MethodPriority {
    Inherent,
    Trait,
    Free,
}

pub(super) struct Signature {
    pub(super) id: FunctionId,
    pub(super) parameters: Vec<(Type, bool)>,
    pub(super) result: Option<Type>,
}

#[derive(Default)]
pub(super) struct Signatures<'ast> {
    pub(super) contracts: super::contracts::Contracts<'ast>,
    associated: HashMap<&'ast str, Vec<(usize, super::generics::Pattern)>>,
    methods: HashMap<&'ast str, Vec<usize>>,
    method_info: HashMap<usize, &'ast super::contracts::Method>,
    by_name: HashMap<&'ast str, Vec<usize>>,
    private: HashMap<SourceId, HashMap<&'ast str, Vec<usize>>>,
    declarations: Vec<Declaration<'ast>>,
    dispatch: Vec<super::contracts::DispatchPlan>,
    templates: RefCell<HashMap<super::interner::DefId, std::rc::Rc<template::Body>>>,
    instances: RefCell<Instances>,
    pool: super::interner::Interner,
    scopes: Option<(&'ast TypeBindings<'ast>, &'ast TypeBindings<'ast>)>,
}

pub(super) use instances::signature;

impl Signatures<'_> {
    pub(super) fn aliases(&self, user: bool) -> &TypeBindings<'_> {
        let (local, lib) = self.scopes.unwrap();
        if user { local } else { lib }
    }
    pub(super) fn named(
        &self,
        name: &ast::Lexeme,
        sources: &SourceFiles,
    ) -> impl Iterator<Item = &Declaration<'_>> {
        // Standard-library calls only see their own free functions. User
        // implementations still participate through method and trait lookup.
        let standard = sources.is_standard_definition(name.position.file);
        self.private
            .get(&name.position.file)
            .and_then(|helpers| helpers.get(name.text.as_str()))
            .or_else(|| self.by_name.get(name.text.as_str()))
            .into_iter()
            .flatten()
            .map(|&i| &self.declarations[i])
            .filter(move |decl| !standard || decl.function.origin != ast::FunctionOrigin::User)
    }

    pub(super) fn associated(
        &self,
        name: &str,
    ) -> impl Iterator<Item = (&Declaration<'_>, &super::generics::Pattern)> {
        self.associated
            .get(name)
            .into_iter()
            .flatten()
            .map(|(i, pattern)| (&self.declarations[*i], pattern))
    }

    pub(super) fn methods(&self, name: &ast::Lexeme) -> impl Iterator<Item = &Declaration<'_>> {
        self.methods
            .get(name.text.as_str())
            .into_iter()
            .flatten()
            .map(|&i| &self.declarations[i])
    }

    // Explicit operator implementations are selected by trait identity.
    // Inherent methods and free functions of the same name are unrelated.
    pub(super) fn trait_method(
        &self,
        provider: &str,
        include_default: bool,
        name: &ast::Lexeme,
        arguments: &[super::generics::ArgumentType],
        sources: &SourceFiles,
    ) -> Result<Option<std::rc::Rc<Signature>>, String> {
        self.trait_method_for_result(provider, include_default, name, arguments, None, sources)
    }

    pub(super) fn trait_method_for_result(
        &self,
        provider: &str,
        include_default: bool,
        name: &ast::Lexeme,
        arguments: &[super::generics::ArgumentType],
        expected: Option<&Type>,
        sources: &SourceFiles,
    ) -> Result<Option<std::rc::Rc<Signature>>, String> {
        let Some(id) = self.contracts.trait_id(provider) else {
            return Ok(None);
        };
        if let Some(first) = arguments.first()
            && let Some(sig) = self.bound_method(
                super::contracts::Request {
                    receiver: &first.ty,
                    name,
                    method: true,
                    target: Some(&super::contracts::Target::Trait(id)),
                    keywords: &[],
                    values: arguments,
                    explicit: &[],
                    expected,
                },
                sources,
            )?
        {
            return Ok(Some(sig));
        }
        for decl in self.methods(name) {
            let method = self.method_info[&decl.index];
            if method.trait_id != Some(id) || (!include_default && method.default_body) {
                continue;
            }
            let Ok(order) = decl.argument_order(arguments.len(), &[]) else {
                continue;
            };
            let Some(types) = decl.infer(arguments, &order, &[], expected.cloned()) else {
                continue;
            };
            if let Some(expected) = expected {
                let bindings: Vec<_> = types.iter().cloned().map(Some).collect();
                if decl
                    .result
                    .as_ref()
                    .and_then(|r| r.substitute(&bindings))
                    .as_ref()
                    != Some(expected)
                {
                    continue;
                }
            }
            self.contracts
                .check_call(decl, &types, name.position, sources)?;
            return self
                .instantiate(decl, types, order, name.position, sources)
                .map(Some);
        }
        Ok(None)
    }

    pub(super) fn accepts(
        &self,
        dispatch: &super::contracts::Dispatch,
        name: &ast::Lexeme,
        index: usize,
    ) -> bool {
        match dispatch.get(&name.position) {
            Some(super::contracts::Target::Either(a, b)) => self
                .method_trait(index)
                .is_some_and(|id| id == *a || id == *b),
            Some(super::contracts::Target::Trait(id)) => self
                .method_info
                .get(&index)
                .is_some_and(|m| m.trait_id == Some(*id)),
            Some(super::contracts::Target::Implementation(id, _)) => self
                .method_info
                .get(&index)
                .is_some_and(|m| m.trait_id.zip(m.implementation) == Some(*id)),
            Some(super::contracts::Target::Free) => !self.method_info.contains_key(&index),
            None => true,
        }
    }

    pub(super) fn method_trait(&self, index: usize) -> Option<crate::source::Position> {
        self.method_info.get(&index)?.trait_id
    }

    pub(super) fn method_priority(&self, index: usize) -> MethodPriority {
        match self.method_info.get(&index) {
            Some(m) if m.trait_id.is_none() => MethodPriority::Inherent,
            Some(_) => MethodPriority::Trait,
            None => MethodPriority::Free,
        }
    }

    pub(super) fn family_name(&self, id: usize) -> &ast::Lexeme {
        &self.declarations[id].function.name
    }
}

pub(super) fn collect_signatures<'ast>(
    contracts: super::contracts::Contracts<'ast>,
    methods: &'ast [super::contracts::Method],
    functions: &'ast [ast::Function],
    records: &[super::records::RecordFields],
    user_types: &'ast TypeBindings<'ast>,
    library_types: &'ast TypeBindings<'ast>,
    sources: &SourceFiles,
) -> Result<Signatures<'ast>, String> {
    #[cfg(all(test, feature = "profile-hir"))]
    let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Signatures);
    let count = functions.len() + methods.len();
    let mut signatures = Signatures {
        declarations: Vec::with_capacity(count),
        dispatch: Vec::with_capacity(count),
        method_info: HashMap::with_capacity(methods.len()),
        contracts,
        scopes: Some((user_types, library_types)),
        ..Default::default()
    };
    for (index, function) in functions.iter().enumerate() {
        let aliases = if function.origin.uses_user_types() {
            user_types
        } else {
            library_types
        };
        let names = if function.origin == ast::FunctionOrigin::LibraryPrivate {
            signatures
                .private
                .entry(function.name.position.file)
                .or_default()
        } else {
            &mut signatures.by_name
        };
        names.entry(&function.name.text).or_default().push(index);
        signatures.declarations.push(Declaration::parse(
            function,
            index,
            aliases,
            &signatures.contracts,
            sources,
        )?);
    }
    for method in methods {
        let f = &method.function;
        let index = signatures.declarations.len();
        let aliases = if f.origin.uses_user_types() {
            user_types
        } else {
            library_types
        };
        if f.parameters.first().is_some_and(|p| p.name.text == "self") {
            signatures
                .methods
                .entry(&f.name.text)
                .or_default()
                .push(index);
        }
        let target =
            super::generics::Pattern::parse(&method.target, &f.type_parameters, aliases, sources)?;
        signatures
            .associated
            .entry(&f.name.text)
            .or_default()
            .push((index, target));
        signatures.method_info.insert(index, method);
        signatures.declarations.push(Declaration::parse(
            f,
            index,
            aliases,
            &signatures.contracts,
            sources,
        )?);
    }
    let mut errors = Vec::new();
    for decl in &signatures.declarations {
        if template::needed(decl) {
            signatures.dispatch.push(Default::default());
            continue;
        }
        let method = signatures.method_info.get(&decl.index).copied();
        let aliases = if decl.function.origin.uses_user_types() {
            user_types
        } else {
            library_types
        };
        match signatures
            .contracts
            .check_body(decl, method, &signatures, aliases, records, sources)
        {
            Ok(dispatch) => signatures.dispatch.push(dispatch),
            Err(e) => {
                errors.push(e);
                if errors.len() >= 16 {
                    break;
                }
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    for decl in &signatures.declarations {
        if decl.concrete() && decl.function.origin.uses_user_types() {
            signatures.instantiate(
                decl,
                vec![],
                (0..decl.parameters.len()).collect(),
                decl.function.name.position,
                sources,
            )?;
        }
    }
    Ok(signatures)
}

pub(super) fn check_local_names(
    function: &ast::Function,
    sources: &SourceFiles,
) -> Result<(), String> {
    for statement in function.body.iter() {
        if let ast::Statement::Function(local) = statement
            && function
                .parameters
                .iter()
                .any(|p| p.name.text == local.name.text)
        {
            return Err(error(
                sources,
                &local.name,
                format!("function '{}' conflicts with variable", local.name.text),
            ));
        }
    }
    Ok(())
}

pub(super) fn lower_functions<'ast>(
    root: &Lowering<'_, 'ast>,
    library_types: &TypeBindings<'ast>,
) -> Result<Vec<Function>, String> {
    #[cfg(all(test, feature = "profile-hir"))]
    let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Bodies);
    let mut lowered = Vec::new();
    // Lowering a body may register new instances, including forward or mutual calls.
    while let Some(pending) = root.signatures.take_pending(lowered.len())? {
        let body = match pending {
            Pending::Named(instance) => {
                let id = instance.key.declaration;
                if template::needed(&root.signatures.declarations[id.0]) {
                    template::specialize(instance, root)?
                } else {
                    lower_named(instance, root, library_types)?
                }
            }
            Pending::Equality(ty, site) => super::comparison::derive(ty, site, root)?,
            Pending::Ready(body) => body,
            Pending::Bound(_) | Pending::Deferred(_) => {
                unreachable!("unresolved requirement in HIR")
            }
        };
        lowered.push(body);
    }
    Ok(lowered)
}

fn lower_named<'ast>(
    instance: NamedInstance,
    root: &Lowering<'_, 'ast>,
    library_types: &TypeBindings<'ast>,
) -> Result<Function, String> {
    let NamedInstance {
        signature,
        key,
        order,
        trace,
        ..
    } = instance;
    let signatures = root.signatures;
    let sources = root.sources;
    let arguments = signatures.pool.arguments(&key.types);
    let function = signatures.declarations[key.declaration.0].function;
    check_local_names(function, sources)?;
    let mut types = if function.origin.uses_user_types() {
        root.types
    } else {
        library_types
    }
    .clone();
    types.extend(
        function
            .type_parameters
            .iter()
            .zip(&arguments)
            .map(|(p, t)| {
                (
                    p.name.text.as_str(),
                    match t {
                        GenericArgument::Type(t) => TypeBinding::Parameter(t.clone()),
                        GenericArgument::Constant(value) => TypeBinding::Constant(value.clone()),
                    },
                )
            }),
    );
    let projections = &signatures.declarations[key.declaration.0].projections;
    if !projections.is_empty() {
        let args: Vec<_> = arguments.iter().cloned().map(Some).collect();
        for (path, projection) in projections {
            if let Some(ty) = projection.as_ref().and_then(|p| p.resolve(&args)) {
                types.insert(
                    path.as_str(),
                    match ty {
                        GenericArgument::Type(t) => TypeBinding::Parameter(t),
                        GenericArgument::Constant(c) => TypeBinding::Constant(c),
                    },
                );
            }
        }
    }
    if let Some(m) = signatures.method_info.get(&key.declaration.0) {
        let target = super::generics::resolve_type(&m.target, &types, sources)?;
        types.insert("Self", TypeBinding::Parameter(target));
    }
    let default_impl = signatures
        .method_info
        .get(&key.declaration.0)
        .filter(|m| m.default_body)
        .and_then(|m| m.trait_id.zip(m.implementation))
        .map(|id| {
            super::contracts::Target::Implementation(
                id,
                std::rc::Rc::new(
                    function
                        .type_parameters
                        .iter()
                        .zip(&arguments)
                        .map(|(p, a)| (p.name.position, a.clone()))
                        .collect(),
                ),
            )
        });
    let context = Lowering {
        default_impl: default_impl.as_ref(),
        dispatch: &signatures.dispatch[key.declaration.0].specialize(
            &signatures.contracts,
            &signatures.declarations[key.declaration.0],
            &arguments,
            sources,
        )?,
        captures: None,
        diverging_bindings: &Default::default(),
        records: root.records,
        sources,
        signatures,
        types: &types,
        ordering: root.ordering,
        standard_library: !function.origin.uses_user_types(),
        result: ReturnContext::Function(signature.result.clone()),
        loop_labels: &[],
    };
    let mut locals: Vec<_> = signature
        .parameters
        .iter()
        .map(|(t, _)| t.clone())
        .collect();
    let mut bindings = HashMap::new();
    let initializers =
        defaults::bind_parameters(&key, function, &order, &context, &mut bindings, &mut locals)?;
    let body = match function.origin {
        ast::FunctionOrigin::DerivedDefault => {
            derived::default_body(&function.name, signature.result.as_ref(), &context)
        }
        ast::FunctionOrigin::DerivedHash => {
            let receiver = crate::hir::Value::Local(crate::hir::LocalId(0), None);
            super::calls::derive_hash(receiver, &function.name, &mut locals, &context)
                .map(|value| vec![crate::hir::Statement::ret(Some(value))])
        }
        ast::FunctionOrigin::DerivedOrder => {
            super::comparison::derive_order(&function.name, &mut locals, &context)
        }
        _ => lower_block(&function.body, &mut bindings, &mut locals, &context),
    }
    .and_then(|body| {
        let mut statements = initializers;
        statements.extend(body);
        if signature.result.is_some() && flow(&statements).next {
            if signature.result == Some(Type::Unit) {
                statements.push(crate::hir::Statement::ret(Some(crate::hir::Value::Unit)));
                return Ok(statements);
            }
            return Err(error(
                sources,
                &function.name,
                format!(
                    "function '{}' may finish without returning a value",
                    function.name.text
                ),
            ));
        }
        Ok(statements)
    });
    let statements = body.map_err(|message| match trace {
        Some(frame) => frame.annotate(message, sources),
        None => message,
    })?;
    Ok(Function {
        track_caller: sources.is_library(function.name.position.file),
        locals,
        ref_parameters: signature.parameters.iter().map(|&(_, r)| r).collect(),
        result: signature.result.clone(),
        statements,
    })
}
