//! A definition owns a typed body, a local function namespace and its record
//! layouts. Bodies contain no source expressions. Specialization never visits
//! the source tree to make another overload or inference decision.
mod deferred;
mod fold;
mod operation;
mod types;

use super::super::{
    RecordFields, contracts,
    diagnostic::{Diagnostic, Failure},
    interner::{DefId, TypeId},
};
use super::{instances::InstanceKey, *};
use crate::hir::{Argument, Call, LocalId, Statement, Value};
use std::rc::Rc;

pub(super) type Checked = Result<Rc<Body>, String>;

pub(super) struct Body {
    locals: Rc<[TypeId]>,
    statements: Vec<Statement>,
    functions: Vec<Pending>,
    lambdas: HashMap<usize, Rc<Signature>>,
    defaults: Vec<(usize, FunctionId)>,
    first_record: usize,
    records: Vec<RecordFields>,
}

pub(super) fn needed(decl: &Declaration<'_>) -> bool {
    use ast::FunctionOrigin::*;
    !decl.concrete()
        && matches!(
            decl.function.origin,
            User | Library | LibraryPrivate | Derived
        )
}

pub(in crate::hir::thir) fn check_definitions(
    root: &Lowering<'_, '_>,
    check_library: bool,
) -> Result<(), String> {
    let mut errors = Vec::new();
    let checked = root.signatures.templates.take();
    let first_record = root.records.borrow().len();
    for decl in &root.signatures.declarations {
        if !needed(decl)
            || root
                .signatures
                .method_info
                .get(&decl.index)
                .is_some_and(|m| !m.needs_check())
            || (!check_library
                && !decl.function.origin.uses_user_types()
                && root.sources.is_library(decl.function.name.position.file))
        {
            continue;
        }
        let error = match checked.get(&DefId(decl.index)) {
            Some(Ok(_)) => continue,
            Some(Err(error)) => error.clone(),
            None => {
                // The specialization queue is drained. No code can reference
                // the local layouts, closures or obligations of this body.
                let result = type_check(decl, root);
                root.records.borrow_mut().truncate(first_record);
                match result {
                    Ok(_) => continue,
                    Err(error) => error,
                }
            }
        };
        errors.push(error);
        if errors.len() >= 16 && !check_library {
            break;
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn type_check(
    decl: &Declaration<'_>,
    root: &Lowering<'_, '_>,
) -> Result<(Function, Instances), String> {
    let table = root.signatures;
    #[cfg(all(test, feature = "profile-hir"))]
    let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Definition);
    let args = table.contracts.enter(decl);
    let key = InstanceKey {
        declaration: DefId(decl.index),
        types: table.pool.ids(&args),
    };
    let order: Vec<_> = (0..decl.parameters.len()).collect();
    let params: Vec<_> = args.into_iter().map(Some).collect();
    let site = decl.function.name.position;
    // Calls in an unused generic must not enqueue code or consume the budget
    // for concrete specializations. Restore the queue even after a diagnostic.
    let outer = table.instances.take();
    let result = signature(decl, &params, &order, site, root.sources).and_then(|sig| {
        lower_named(
            NamedInstance {
                site,
                key,
                signature: Rc::new(sig),
                order,
                trace: None,
            },
            root,
            table.library.unwrap(),
        )
    });
    table.contracts.leave();
    let instances = table.instances.replace(outer);
    Ok((result?, instances))
}

fn template(decl: &Declaration<'_>, root: &Lowering<'_, '_>) -> Checked {
    let table = root.signatures;
    let id = DefId(decl.index);
    if let Some(ready) = table.templates.borrow().get(&id) {
        #[cfg(all(test, feature = "profile-hir"))]
        crate::compiler::profile::count_event(crate::compiler::profile::Metric::TemplateHit, 1);
        return ready.clone();
    }
    let first_record = root.records.borrow().len();
    let result = type_check(decl, root);
    let records = root.records.borrow_mut()[first_record..]
        .iter_mut()
        .map(std::mem::take)
        .collect();
    let checked = result.map(|(body, instances)| {
        let mut defaults: Vec<_> = instances
            .defaults
            .into_iter()
            .map(|((_, i), slot)| (i, slot))
            .collect();
        defaults.sort_by_key(|(i, _)| *i);
        let locals: Vec<_> = body.locals.into_iter().map(GenericArgument::Type).collect();
        Rc::new(Body {
            locals: table.pool.ids(&locals),
            statements: body.statements,
            functions: instances
                .queue
                .into_iter()
                .map(|p| p.expect("unfinished local function"))
                .collect(),
            lambdas: instances.lambdas,
            defaults,
            records,
            first_record,
        })
    });
    table.templates.borrow_mut().insert(id, checked.clone());
    checked
}

pub(super) fn specialize(
    instance: NamedInstance,
    root: &Lowering<'_, '_>,
) -> Result<Function, String> {
    let table = root.signatures;
    #[cfg(all(test, feature = "profile-hir"))]
    let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Specialize);
    let id = instance.key.declaration.0;
    let mut decl = &table.declarations[id];
    let mut args = table.pool.arguments(&instance.key.types);
    if let Some(method) = table.method_info.get(&id).filter(|m| m.default_body) {
        args = table
            .contracts
            .default_arguments(method, &args, root.sources)?;
        decl = table.trait_member(&method.function.name);
    }
    let body = template(decl, root)?;
    let first = root.records.borrow().len();
    let mut folder = Folder {
        root,
        body: &body,
        args: contracts::Arguments::new(&decl.function.type_parameters, &args),
        functions: vec![None; body.functions.len()],
        slots: Vec::new(),
        elided: Vec::new(),
        delayed: HashMap::new(),
        records: first,
    };
    folder.function(&instance, decl).map_err(|e| {
        e.render(
            instance.trace.as_deref(),
            decl.function.name.position,
            root.sources,
        )
    })
}

struct Folder<'a, 'ast> {
    root: &'a Lowering<'a, 'ast>,
    body: &'a Body,
    args: contracts::Arguments,
    functions: Vec<Option<FunctionId>>,
    delayed: HashMap<FunctionId, deferred::Resolved>,
    slots: Vec<LocalId>,
    elided: Vec<LocalId>,
    records: usize,
}

impl Folder<'_, '_> {
    fn function(
        &mut self,
        instance: &NamedInstance,
        decl: &Declaration<'_>,
    ) -> Result<Function, Failure> {
        let table = self.root.signatures;
        // Local nominal layouts can be inspected by a later deferred field
        // access. Captures are the only layouts whose types may themselves
        // depend on invocation results.
        let mut layouts = self.body.records.clone();
        let mut captures = Vec::with_capacity(self.body.lambdas.len());
        for (i, fields) in layouts.iter_mut().enumerate() {
            if self
                .body
                .lambdas
                .contains_key(&(self.body.first_record + i))
            {
                captures.push((self.records + i, std::mem::take(fields)));
            } else {
                for (_, field) in fields {
                    self.field(field)?;
                }
            }
        }
        self.root.records.borrow_mut().extend(layouts);
        self.resolve_deferred()?;
        for (id, mut fields) in captures {
            for (_, field) in &mut fields {
                self.field(field)?;
            }
            self.root.records.borrow_mut()[id] = fields;
        }
        for (i, helper) in self.body.functions.iter().enumerate() {
            if let Pending::Ready(body) = helper
                && let Some(id) = self.functions[i]
            {
                let function = self.helper(body)?;
                table.finish_lambda(id, function);
            }
        }
        let mut locals: Vec<_> = table
            .pool
            .arguments(&self.body.locals)
            .into_iter()
            .map(|a| a.ty().unwrap().clone())
            .collect();
        for ty in &mut locals {
            self.ty(ty)?;
        }
        // Canonical parameters occupy the prefix of a template. Actuals arrive
        // in evaluation order. Append omitted arguments in declaration order.
        let n = decl.parameters.len();
        let mut slots = vec![None; n];
        for (slot, &i) in instance.order.iter().enumerate() {
            slots[i] = Some(LocalId(slot));
        }
        let mut next = instance.order.len();
        let mut statements = Vec::new();
        for &(i, helper) in &self.body.defaults {
            if slots[i].is_some() {
                continue;
            }
            let Pending::Ready(body) = &self.body.functions[helper.0] else {
                unreachable!()
            };
            let key = (instance.key.clone(), i);
            let function = if let Some(id) = table.default_id(&key) {
                id
            } else {
                table.register_default(key, self.helper(body)?)
            };
            let destination = LocalId(next);
            next += 1;
            let call = Call {
                position: decl.function.parameters[i]
                    .default
                    .as_ref()
                    .unwrap()
                    .position(),
                receiver: None,
                function,
                arguments: slots[..i]
                    .iter()
                    .map(|s| Argument::Ref(s.expect("earlier parameter")))
                    .collect(),
            };
            statements.push(Statement::Assign {
                destination,
                value: Value::Call {
                    call,
                    result: locals[i].clone(),
                },
            });
            slots[i] = Some(destination);
        }
        self.slots = slots
            .into_iter()
            .map(|s| s.expect("parameter slot"))
            .collect();
        let original = locals[..n].to_vec();
        for (i, &slot) in self.slots.iter().enumerate() {
            locals[slot.0] = original[i].clone();
        }
        let mut items = self.body.statements.clone();
        self.statements(&mut items, &mut locals)?;
        statements.extend(items);
        Ok(Function {
            track_caller: self
                .root
                .sources
                .is_library(decl.function.name.position.file),
            locals,
            ref_parameters: instance.signature.parameters.iter().map(|p| p.1).collect(),
            result: instance.signature.result.clone(),
            statements,
        })
    }

    fn helper(&mut self, function: &Function) -> Result<Function, String> {
        let mut body = function.clone();
        for ty in &mut body.locals {
            self.ty(ty)?
        }
        if let Some(ty) = &mut body.result {
            self.ty(ty)?
        }
        self.statements(&mut body.statements, &mut body.locals)?;
        Ok(body)
    }

    fn local(&self, id: &mut LocalId) {
        if let Some(slot) = self.slots.get(id.0) {
            *id = *slot
        }
    }

    fn target(&mut self, id: &mut FunctionId) -> Result<(), String> {
        let table = self.root.signatures;
        let sources = self.root.sources;
        if let Some(ready) = self.functions[id.0] {
            *id = ready;
            return Ok(());
        }
        let target = match &self.body.functions[id.0] {
            Pending::Named(call) => {
                let decl = &table.declarations[call.key.declaration.0];
                let mut args = table.pool.arguments(&call.key.types);
                self.arguments(&mut args)?;
                table
                    .instantiate(decl, args, call.order.clone(), call.site, sources)?
                    .id
            }
            Pending::Bound(call) => {
                let mut args = call.arguments.clone();
                self.arguments(&mut args)?;
                let (implementation, mut bindings) =
                    table.contracts.witness(call, &args, sources)?;
                let decl = table
                    .associated(&call.member.text)
                    .map(|(d, _)| d)
                    .find(|d| {
                        let method = table.method_info[&d.index];
                        method.trait_id == Some(call.provider)
                            && method.implementation == Some(implementation)
                    })
                    .ok_or_else(|| {
                        error(
                            sources,
                            &call.member,
                            "no method for selected implementation",
                        )
                    })?;
                let mut extra = call.extra.clone();
                self.arguments(&mut extra)?;
                let mut extra = extra.into_iter();
                let types = decl
                    .function
                    .type_parameters
                    .iter()
                    .map(|p| {
                        bindings
                            .remove(&p.name.position)
                            .or_else(|| extra.next())
                            .ok_or_else(|| {
                                error(sources, &call.member, "missing method type argument")
                            })
                    })
                    .collect::<Result<_, _>>()?;
                table
                    .instantiate(
                        decl,
                        types,
                        call.order.clone(),
                        call.member.position,
                        sources,
                    )?
                    .id
            }
            Pending::Equality(ty, site) => {
                let mut ty = ty.clone();
                self.ty(&mut ty)?;
                table.equality(&ty, *site, sources)?
            }
            Pending::Deferred(_) => unreachable!("unresolved call"),
            Pending::Ready(_) => unreachable!("unreserved lambda"),
        };
        self.functions[id.0] = Some(target);
        *id = target;
        Ok(())
    }
}
