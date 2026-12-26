//! Reserve stable function IDs before lowering recursive bodies. The outer key
//! counts specializations, the inner key distinguishes argument order at the ABI.
use super::super::interner::{DefId, TypeId};
use super::{Declaration, Signature, Signatures};
use crate::{
    hir::{Function, FunctionId, Type, types::GenericArgument},
    source::{Position, SourceFiles},
};
use std::{collections::HashMap, rc::Rc};

pub(super) struct Instantiation {
    name: String,
    site: Position,
    caller: Option<Rc<Instantiation>>,
}

pub(super) enum Pending {
    Named(NamedInstance),
    Deferred(Box<super::super::calls::callable::Deferred>),
    Bound(Box<super::super::contracts::BoundCall>),
    Equality(Type, Position),
    Ready(Function),
}

pub(super) struct NamedInstance {
    pub(super) site: Position,
    pub(super) signature: Rc<Signature>,
    pub(super) key: InstanceKey,
    pub(super) order: Vec<usize>,
    pub(super) trace: Option<Rc<Instantiation>>,
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub(super) struct InstanceKey {
    pub(super) declaration: DefId,
    pub(super) types: Rc<[TypeId]>,
}

#[derive(Default)]
pub(super) struct Instances {
    ids: HashMap<InstanceKey, HashMap<Vec<usize>, Rc<Signature>>>,
    pub(super) defaults: HashMap<(InstanceKey, usize), FunctionId>,
    pub(super) lambdas: HashMap<usize, Rc<Signature>>,
    pub(super) queue: Vec<Option<Pending>>,
    equality: HashMap<Type, FunctionId>,
    generic_count: usize,
    active_trace: Option<Rc<Instantiation>>,
}

impl Instantiation {
    pub(super) fn annotate(&self, mut message: String, sources: &SourceFiles) -> String {
        let mut next = Some(self);
        while let Some(frame) = next {
            message.push('\n');
            message.push_str(
                &frame
                    .site
                    .diagnostic(sources, format!("while instantiating '{}'", frame.name)),
            );
            next = frame.caller.as_deref();
        }
        message
    }
}

impl Signatures<'_> {
    // Release the RefCell borrow before the caller lowers the body. Lowering
    // can enqueue further functions or look up the current specialization.
    pub(super) fn take_pending(&self, index: usize) -> Result<Option<Pending>, String> {
        let mut instances = self.instances.borrow_mut();
        let Some(slot) = instances.queue.get_mut(index) else {
            return Ok(None);
        };
        let pending = slot
            .take()
            .ok_or_else(|| format!("incomplete function body at index {index}"))?;
        if let Pending::Named(instance) = &pending {
            instances.active_trace = instance.trace.clone();
        }
        Ok(Some(pending))
    }

    pub(super) fn default_id(&self, key: &(InstanceKey, usize)) -> Option<FunctionId> {
        self.instances.borrow().defaults.get(key).copied()
    }

    pub(super) fn register_default(&self, key: (InstanceKey, usize), body: Function) -> FunctionId {
        let mut instances = self.instances.borrow_mut();
        let id = FunctionId(instances.queue.len());
        instances.defaults.insert(key, id);
        instances.queue.push(Some(Pending::Ready(body)));
        id
    }

    // Reserve the ID before checking fields so recursive records can refer back
    // to the same comparator through a vector or an enum payload.
    pub(in crate::hir::thir) fn equality(
        &self,
        ty: &Type,
        site: Position,
        sources: &SourceFiles,
    ) -> Result<FunctionId, String> {
        let mut instances = self.instances.borrow_mut();
        if let Some(id) = instances.equality.get(ty) {
            return Ok(*id);
        }
        if instances.equality.len() >= crate::hir::MAX_SPECIALIZATIONS
            || !ty.within_specialization_limit()
        {
            return Err(site.diagnostic(sources, "equality specialization limit exceeded"));
        }
        let id = FunctionId(instances.queue.len());
        instances.equality.insert(ty.clone(), id);
        instances
            .queue
            .push(Some(Pending::Equality(ty.clone(), site)));
        Ok(id)
    }

    pub(in crate::hir::thir) fn reserve_lambda(
        &self,
        record: usize,
        parameters: Vec<(Type, bool)>,
        result: Option<Type>,
    ) -> FunctionId {
        let mut instances = self.instances.borrow_mut();
        let signature = Rc::new(Signature {
            id: FunctionId(instances.queue.len()),
            parameters,
            result,
        });
        let id = signature.id;
        instances.lambdas.insert(record, signature);
        instances.queue.push(None);
        id
    }

    pub(in crate::hir::thir) fn finish_lambda(&self, id: FunctionId, body: Function) {
        let mut instances = self.instances.borrow_mut();
        debug_assert!(instances.queue[id.0].is_none());
        instances.queue[id.0] = Some(Pending::Ready(body));
    }

    pub(in crate::hir::thir) fn lambda(&self, ty: &Type) -> Option<Rc<Signature>> {
        let Type::Record { definition, .. } = ty else {
            return None;
        };
        self.instances.borrow().lambdas.get(&definition.id).cloned()
    }

    pub(in crate::hir::thir) fn instantiate(
        &self,
        decl: &Declaration<'_>,
        types: Vec<GenericArgument>,
        order: Vec<usize>,
        site: Position,
        sources: &SourceFiles,
    ) -> Result<Rc<Signature>, String> {
        #[cfg(all(test, feature = "profile-hir"))]
        let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Instantiate);
        let mut instances = self.instances.borrow_mut();
        if types
            .iter()
            .filter_map(GenericArgument::ty)
            .any(|t| !t.within_specialization_limit())
        {
            return Err(site.diagnostic(sources, "generic function specialization limit exceeded"));
        }
        let key = InstanceKey {
            declaration: DefId(decl.index),
            types: self.pool.ids(&types),
        };
        if let Some(signature) = instances.ids.get(&key).and_then(|abi| abi.get(&order)) {
            return Ok(Rc::clone(signature));
        }
        self.contracts.check_call(decl, &types, site, sources)?;
        if !self.contracts.checking() && !decl.concrete() && !instances.ids.contains_key(&key) {
            // A new argument order can reuse the same declaration and type arguments.
            if instances.generic_count >= crate::hir::MAX_SPECIALIZATIONS {
                return Err(
                    site.diagnostic(sources, "generic function specialization limit exceeded")
                );
            }
            instances.generic_count += 1;
        }
        let id = FunctionId(instances.queue.len());
        let bindings: Vec<_> = types.into_iter().map(Some).collect();
        let mut resolved = signature(decl, &bindings, &order, site, sources)?;
        resolved.id = id;
        let signature = Rc::new(resolved);
        let caller = instances.active_trace.clone();
        let trace = if decl.concrete() {
            caller
        } else {
            Some(Rc::new(Instantiation {
                name: decl.function.name.text.clone(),
                site,
                caller,
            }))
        };
        instances.queue.push(Some(Pending::Named(NamedInstance {
            site,
            signature: signature.clone(),
            key: key.clone(),
            order: order.clone(),
            trace,
        })));
        instances
            .ids
            .entry(key)
            .or_default()
            .insert(order, signature.clone());
        Ok(signature)
    }
}

pub(in crate::hir::thir) fn signature(
    decl: &Declaration<'_>,
    bindings: &[Option<GenericArgument>],
    order: &[usize],
    site: Position,
    sources: &SourceFiles,
) -> Result<Signature, String> {
    let unresolved = || {
        site.diagnostic(
            sources,
            format!(
                "cannot resolve associated type in '{}'",
                decl.function.name.text
            ),
        )
    };
    Ok(Signature {
        id: FunctionId(usize::MAX),
        parameters: order
            .iter()
            .map(|&i| &decl.parameters[i])
            .map(|(p, r)| {
                p.substitute(bindings)
                    .map(|t| (t, *r))
                    .ok_or_else(unresolved)
            })
            .collect::<Result<_, _>>()?,
        result: decl
            .result
            .as_ref()
            .map(|p| p.substitute(bindings).ok_or_else(unresolved))
            .transpose()?,
    })
}

impl Signatures<'_> {
    pub(in crate::hir::thir) fn adapter(&self, body: Function) -> Rc<Signature> {
        let mut instances = self.instances.borrow_mut();
        let sig = Rc::new(Signature {
            id: FunctionId(instances.queue.len()),
            parameters: body
                .locals
                .iter()
                .cloned()
                .zip(body.ref_parameters.iter().copied())
                .collect(),
            result: body.result.clone(),
        });
        instances.queue.push(Some(Pending::Ready(body)));
        sig
    }

    pub(in crate::hir::thir) fn defer(
        &self,
        op: super::super::calls::callable::Deferred,
    ) -> FunctionId {
        debug_assert!(self.contracts.checking());
        let mut instances = self.instances.borrow_mut();
        let id = FunctionId(instances.queue.len());
        instances.queue.push(Some(Pending::Deferred(Box::new(op))));
        id
    }

    pub(in crate::hir::thir) fn mark_binary(
        &self,
        value: &crate::hir::Value,
        op: crate::hir::IntegerOp,
    ) {
        if let crate::hir::Value::Call { call, .. } = value
            && let Some(Pending::Bound(binding)) =
                &mut self.instances.borrow_mut().queue[call.function.0]
        {
            binding.binary = Some(op);
        }
    }

    pub(in crate::hir::thir) fn reserve_bound(
        &self,
        call: super::super::contracts::BoundCall,
        mut signature: Signature,
    ) -> Rc<Signature> {
        let mut instances = self.instances.borrow_mut();
        signature.id = FunctionId(instances.queue.len());
        instances.queue.push(Some(Pending::Bound(Box::new(call))));
        Rc::new(signature)
    }
}
