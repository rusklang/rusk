use super::*;
use crate::hir::{
    IntegerOp,
    thir::{
        calls::{
            self,
            callable::{Callee, Deferred, Invocation},
        },
        generics::ArgumentType,
    },
};
use std::collections::HashSet;

pub(super) enum Resolved {
    Function { sig: Rc<Signature>, closure: bool },
    Native(IntegerOp),
    Position(crate::hir::thir::indexed_update::KeyMode),
    Comparison(crate::hir::Relation),
    Condition(crate::hir::thir::conditions::Predicate),
}

impl Resolved {
    pub(super) fn bind(
        &self,
        call: &mut Call,
        body: &Body,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let Resolved::Function { sig, closure } = self else {
            return Ok(());
        };
        if let Pending::Deferred(op) = &body.functions[call.function.0]
            && let Deferred::Invoke(inv) = op.as_ref()
        {
            let mut references = HashSet::new();
            for (i, (arg, (ty, by_ref))) in
                call.arguments.iter_mut().zip(&sig.parameters).enumerate()
            {
                let Argument::Value(value) = arg else {
                    unreachable!()
                };
                value.infer_vector_type(ty.clone());
                if *by_ref {
                    let (at, variable) = &inv.sites[i];
                    let slot = calls::reference(
                        (*at, variable.as_ref()),
                        value,
                        &inv.name.text,
                        i,
                        &mut references,
                        sources,
                    )?;
                    *arg = Argument::Ref(slot);
                }
            }
            if *closure {
                call.arguments
                    .insert(0, Argument::Value(*call.receiver.take().unwrap()));
            }
        }
        call.function = sig.id;
        Ok(())
    }

    pub(super) fn value(&self, call: &mut Call, result: &Type) -> Option<Value> {
        match self {
            Self::Position(mode) => {
                let Argument::Value(owner) = call.arguments.pop().unwrap() else {
                    unreachable!()
                };
                let Argument::Value(key) = call.arguments.pop().unwrap() else {
                    unreachable!()
                };
                Some(mode.apply(key, owner))
            }
            Self::Condition(predicate) => {
                let Argument::Value(v) = call.arguments.pop().unwrap() else {
                    unreachable!()
                };
                Some(predicate.apply(v))
            }
            Self::Native(op) => {
                let mut args = std::mem::take(&mut call.arguments).into_iter();
                let mut next = || match args.next().unwrap() {
                    Argument::Value(v) => Box::new(v),
                    _ => unreachable!(),
                };
                Some(Value::Binary {
                    op: *op,
                    result: result.clone(),
                    position: call.position,
                    left: next(),
                    right: next(),
                })
            }
            Self::Function { sig, .. } if sig.result.is_none() => {
                Some(Value::after(Statement::Call(call.clone())))
            }
            _ => None,
        }
    }
}

impl Folder<'_, '_> {
    // Invocation arguments are typed before the call itself, so results
    // consumed by later obligations are available in reservation order.
    pub(super) fn resolve_deferred(&mut self) -> Result<(), String> {
        for (i, pending) in self.body.functions.iter().enumerate() {
            // A builtin implementation of the selected binary operator uses
            // exactly the same native instruction as in a non-generic body.
            if let Pending::Bound(call) = pending
                && let Some(op) = call.binary
            {
                let mut args = call.arguments.clone();
                self.arguments(&mut args)?;
                if let [GenericArgument::Type(a), GenericArgument::Type(b)] = args.as_slice()
                    && op
                        .result(a.clone(), b.clone(), self.root.ordering)
                        .is_some()
                {
                    self.delayed.insert(FunctionId(i), Resolved::Native(op));
                }
                continue;
            }
            let Pending::Deferred(op) = pending else {
                continue;
            };
            let (name, expected, result, resolved) = match op.as_ref() {
                Deferred::Position { site, owner, key } => {
                    let (mut owner, mut key) = (owner.clone(), key.clone());
                    self.ty(&mut owner)?;
                    self.ty(&mut key)?;
                    let mode = crate::hir::thir::indexed_update::KeyMode::resolve(
                        &owner, &key, site, self.root,
                    )?;
                    self.delayed.insert(FunctionId(i), Resolved::Position(mode));
                    continue;
                }
                Deferred::Comparison { site, op, types } => {
                    let mut operands = types.clone();
                    for t in &mut operands {
                        self.ty(t)?;
                    }
                    let relation =
                        crate::hir::thir::comparison::resolve(*op, site, operands, self.root)?;
                    self.delayed
                        .insert(FunctionId(i), Resolved::Comparison(relation));
                    continue;
                }
                Deferred::Equal {
                    site,
                    expected,
                    actual,
                } => {
                    let (mut a, mut b) = (expected.clone(), actual.clone());
                    self.ty(&mut a)?;
                    self.ty(&mut b)?;
                    if a != b {
                        return Err(site
                            .diagnostic(self.root.sources, format!("expected {a:?}, got {b:?}")));
                    }
                    continue;
                }
                Deferred::Condition { site, ty, negate } => {
                    let mut t = ty.clone();
                    self.ty(&mut t)?;
                    let predicate = crate::hir::thir::conditions::Predicate::select(
                        &t, site, *negate, self.root,
                    )?;
                    if *negate {
                        self.args.result(site.position, &predicate.result());
                    }
                    self.delayed
                        .insert(FunctionId(i), Resolved::Condition(predicate));
                    continue;
                }
                Deferred::Invoke(inv) => {
                    let (sig, closure) = self.invoke(inv)?;
                    (
                        &inv.name,
                        &inv.expected,
                        sig.result.clone().unwrap_or(Type::Unit),
                        Resolved::Function { sig, closure },
                    )
                }
                Deferred::Binary {
                    name,
                    op,
                    left,
                    right,
                    expected,
                } => {
                    let (mut a, mut b) = (left.clone(), right.clone());
                    self.ty(&mut a)?;
                    self.ty(&mut b)?;
                    if let Some(t) = op.result(a.clone(), b.clone(), self.root.ordering) {
                        (name, expected, t, Resolved::Native(*op))
                    } else {
                        let (provider, method) =
                            calls::binary_method(*op, false, name, &a, &b, self.root)?;
                        let site = ast::Lexeme {
                            text: method.into(),
                            position: name.position,
                        };
                        let values = [ArgumentType::known(a), ArgumentType::known(b)];
                        let sig = self
                            .root
                            .signatures
                            .trait_method(provider, true, &site, &values, self.root.sources)?
                            .ok_or_else(|| {
                                error(
                                    self.root.sources,
                                    name,
                                    format!("missing {provider}::{method}"),
                                )
                            })?;
                        (
                            name,
                            expected,
                            sig.result.clone().unwrap_or(Type::Unit),
                            Resolved::Function {
                                sig,
                                closure: false,
                            },
                        )
                    }
                }
            };
            if let Some(mut ty) = expected.clone() {
                self.ty(&mut ty)?;
                if ty != result {
                    return Err(error(
                        self.root.sources,
                        name,
                        format!("expected {ty:?}, got {result:?} from '{}'", name.text),
                    ));
                }
            } else {
                self.args.result(name.position, &result);
            }
            self.delayed.insert(FunctionId(i), resolved);
        }
        Ok(())
    }

    fn invoke(&self, inv: &Invocation) -> Result<(Rc<Signature>, bool), String> {
        let mut ty = inv.receiver.clone();
        self.ty(&mut ty)?;
        let mut args = inv.arguments.clone();
        for a in &mut args {
            self.ty(&mut a.ty)?;
        }
        let name = &inv.name;
        let sources = self.root.sources;
        let (sig, closure) = match Callee::resolve(&ty, self.root) {
            Some(Callee::Family(f)) => {
                let lookup = self.root.signatures.family_name(f.declaration);
                let mut explicit = inv.explicit.clone();
                self.arguments(&mut explicit)?;
                if !f.arguments.is_empty() {
                    if !explicit.is_empty() {
                        return Err(error(
                            sources,
                            name,
                            "type arguments already supplied to this function value",
                        ));
                    }
                    explicit.clone_from(&f.arguments);
                }
                let mut expected = inv.expected.clone();
                if let Some(t) = &mut expected {
                    self.ty(t)?;
                }
                let sig = calls::resolve_at(
                    lookup,
                    Some(name),
                    &inv.keywords,
                    &args,
                    &explicit,
                    expected,
                    self.root,
                )?
                .ok_or_else(|| {
                    error(
                        sources,
                        name,
                        format!(
                            "no matching overload of '{}' for callback '{}'",
                            lookup.text, name.text
                        ),
                    )
                })?;
                (sig, false)
            }
            Some(Callee::Closure(sig)) => {
                if let Some(key) = inv.keywords.first() {
                    return Err(error(sources, key, "lambda does not take named arguments"));
                }
                if !inv.explicit.is_empty() {
                    return Err(error(sources, name, "lambda does not take type arguments"));
                }
                if sig.parameters.len() != args.len() {
                    return Err(error(
                        sources,
                        name,
                        format!(
                            "lambda expects {} arguments, got {}",
                            sig.parameters.len(),
                            args.len()
                        ),
                    ));
                }
                (sig, true)
            }
            _ => {
                return Err(error(
                    sources,
                    name,
                    format!("value of type {ty:?} is not callable"),
                ));
            }
        };
        for (i, (arg, (expected, _))) in args.iter().zip(&sig.parameters).enumerate() {
            if arg.ty != *expected && arg.inferable_depth.is_none() {
                return Err(inv.sites[i].0.diagnostic(
                    sources,
                    format!(
                        "argument {} of '{}' expects {expected:?}, got {:?}",
                        i + 1,
                        name.text,
                        arg.ty
                    ),
                ));
            }
        }
        Ok((sig, closure))
    }
}
