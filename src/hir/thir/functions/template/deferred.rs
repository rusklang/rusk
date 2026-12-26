use super::*;
use crate::hir::{
    IntegerOp,
    thir::{
        arrays,
        calls::{
            self,
            callable::{Component, Deferred},
        },
        generics::ArgumentType,
    },
};
use std::collections::HashSet;

pub(super) enum Resolved {
    Function { sig: Rc<Signature>, closure: bool },
    Inline(super::operation::Inline),
    Native(IntegerOp),
    IntegerLiteral(i128),
    VectorHint,
    NativeSetter,
    Sequence(Rc<calls::SequenceSite>),
    Field { index: usize, ty: Type },
    Update(IntegerOp),
    Writer(Option<(FunctionId, bool)>),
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
        } else if let Pending::Deferred(op) = &body.functions[call.function.0]
            && matches!(op.as_ref(), Deferred::VectorHint { .. })
        {
            let [Argument::Value(value)] = call.arguments.as_mut_slice() else {
                unreachable!()
            };
            value.infer_vector_type(sig.parameters[0].0.clone());
        }
        call.function = sig.id;
        Ok(())
    }

    pub(super) fn value(&self, call: &mut Call, result: &Type) -> Option<Value> {
        match self {
            Self::IntegerLiteral(n) => Some(if *result == Type::Int128 {
                Value::Int128(*n)
            } else {
                Value::Int(*n as i64)
            }),
            Self::VectorHint => {
                let Some(Argument::Value(mut value)) = call.arguments.pop() else {
                    unreachable!()
                };
                value.infer_vector_type(result.clone());
                Some(value)
            }
            Self::Inline(op) => Some(op.apply(call, result)),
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
    pub(super) fn resolve_deferred(&mut self) -> Result<(), Failure> {
        let table = self.root.signatures;
        // Reserve all siblings first, including mutually recursive closures.
        let mut lambdas: Vec<_> = self.body.lambdas.iter().collect();
        lambdas.sort_by_key(|(_, sig)| sig.id.0);
        let mut lambdas = lambdas.into_iter().peekable();
        for (i, pending) in self.body.functions.iter().enumerate() {
            if let Some((&record, sig)) = lambdas.next_if(|(_, sig)| sig.id.0 == i) {
                let mut parameters = sig.parameters.clone();
                for (ty, _) in &mut parameters {
                    self.ty(ty)?;
                }
                let mut result = sig.result.clone();
                if let Some(ty) = &mut result {
                    self.ty(ty)?;
                }
                self.functions[sig.id.0] =
                    Some(table.reserve_lambda(self.record(record), parameters, result));
            }

            // Native updates must read the old value before evaluating a
            // possibly mutating RHS. A call through ref self would read it later.
            if let Pending::Bound(call) = pending
                && let Some(operator) = call.operator
            {
                use contracts::Operator;
                let mut args = call.arguments.clone();
                self.arguments(&mut args)?;
                if let [GenericArgument::Type(a), GenericArgument::Type(b)] = args.as_slice() {
                    let ordering = self.root.ordering;
                    let native = match operator {
                        Operator::Binary(op)
                            if op.result(a.clone(), b.clone(), ordering).is_some() =>
                        {
                            Resolved::Native(op)
                        }
                        Operator::Update(op) if op.updates(a, b.clone(), ordering) => {
                            Resolved::Update(op)
                        }
                        _ => continue,
                    };
                    self.delayed.insert(FunctionId(i), native);
                }
                continue;
            }
            let Pending::Deferred(op) = pending else {
                continue;
            };
            let (name, expected, result, resolved) = match op.as_ref() {
                Deferred::IntegerLiteral { site, hint, value } => {
                    let mut ty = hint.clone();
                    self.ty(&mut ty)?;
                    if ty != Type::Int128 {
                        ty = Type::Int;
                        if i64::try_from(*value).is_err() {
                            return Err(Diagnostic::message(
                                *site,
                                "integer literal out of range for Int",
                            )
                            .into());
                        }
                    }
                    self.args.result(FunctionId(i), &ty);
                    self.delayed
                        .insert(FunctionId(i), Resolved::IntegerLiteral(*value));
                    continue;
                }
                Deferred::VectorHint {
                    hint,
                    argument,
                    literal,
                } => {
                    let mut ty = hint.clone();
                    self.ty(&mut ty)?;
                    let mut arg = argument.clone();
                    self.ty(&mut arg.ty)?;
                    let resolved = if let Some(mut literal) = literal.clone()
                        && let Some(vector) = arrays::vector_type(&ty, self.root.sources)
                    {
                        if !arg.accepts(&vector) {
                            return Err(Diagnostic::mismatch(
                                literal.position,
                                "array literal",
                                &vector,
                                &arg.ty,
                            )
                            .into());
                        }
                        if let Some(n) = &mut literal.length {
                            self.constant(n)?;
                        }
                        let sig = literal.constructor(&ty, vector, self.root)?;
                        Resolved::Function {
                            sig,
                            closure: false,
                        }
                    } else {
                        if !arg.accepts(&ty) {
                            ty = arg.ty;
                        }
                        Resolved::VectorHint
                    };
                    self.args.result(FunctionId(i), &ty);
                    self.delayed.insert(FunctionId(i), resolved);
                    continue;
                }
                Deferred::MutableField { site, owner } => {
                    use crate::hir::thir::records;
                    let mut owner = owner.clone();
                    self.ty(&mut owner)?;
                    let (index, ty) = records::field(&owner, site, self.root)?;
                    records::mutable_fields(&owner, site.position, self.root.sources)?;
                    self.args.result(FunctionId(i), &ty);
                    self.delayed
                        .insert(FunctionId(i), Resolved::Field { index, ty });
                    continue;
                }
                Deferred::ArrayLength {
                    site,
                    expected,
                    actual,
                } => {
                    use crate::hir::types::Constant;
                    let (mut a, mut b) = (expected.clone(), actual.clone());
                    self.constant(&mut a)?;
                    self.constant(&mut b)?;
                    let (Constant::Int(expected), Constant::Int(actual)) = (a, b) else {
                        unreachable!()
                    };
                    crate::hir::thir::arrays::check_length(
                        *site,
                        expected,
                        actual,
                        self.root.sources,
                    )?;
                    continue;
                }
                Deferred::Component { site, owner, kind } => {
                    let mut ty = owner.clone();
                    self.ty(&mut ty)?;
                    let part = match (kind, &ty) {
                        (Component::Tuple(i), Type::Tuple(fields)) => fields.get(*i).cloned(),
                        (Component::TupleHint(i), Type::Tuple(fields)) => {
                            Some(fields.get(*i).cloned().unwrap_or(Type::Unit))
                        }
                        (Component::TupleHint(_), _) => Some(Type::Unit),
                        (Component::VectorElement, _) => {
                            let vector = arrays::vector_type(&ty, self.root.sources);
                            Some(
                                vector
                                    .as_ref()
                                    .unwrap_or(&ty)
                                    .sequence_element()
                                    .unwrap_or(Type::Unit),
                            )
                        }
                        (Component::IndexHint { key, literal }, _) => {
                            let mut key = key.clone();
                            self.ty(&mut key)?;
                            // Unit supplies no numeric width or vector layers when
                            // several setters remain viable. Selection follows
                            // once the actual RHS is known.
                            Some(
                                calls::store_hint(site, ty.clone(), key, *literal, self.root)?
                                    .unwrap_or(Type::Unit),
                            )
                        }
                        (Component::Parameter(i), Type::Record { arguments, .. }) => {
                            arguments.get(*i).and_then(GenericArgument::ty).cloned()
                        }
                        (Component::Element, _) => ty.option_element(),
                        (Component::Item(provider), _) => {
                            table
                                .contracts
                                .callback_item(&ty, provider, self.root.sources)
                        }
                        _ => None,
                    }
                    .ok_or_else(|| {
                        error(
                            self.root.sources,
                            site,
                            format!("incompatible type for '{}': {ty:?}", site.text),
                        )
                    })?;
                    self.args.result(FunctionId(i), &part);
                    continue;
                }
                Deferred::Writer { site, ty, variable } => {
                    let mut ty = ty.clone();
                    self.ty(&mut ty)?;
                    let selection = calls::writer(&ty, *site, *variable, self.root)?;
                    self.delayed
                        .insert(FunctionId(i), Resolved::Writer(selection));
                    continue;
                }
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
                Deferred::Operand {
                    site,
                    actual,
                    allowed,
                } => {
                    let mut actual = actual.clone();
                    self.ty(&mut actual)?;
                    let mut allowed = allowed.clone();
                    for ty in &mut allowed {
                        self.ty(ty)?;
                    }
                    if !allowed.contains(&actual) {
                        let types = allowed
                            .iter()
                            .map(|t| format!("{t:?}"))
                            .collect::<Vec<_>>()
                            .join(" or ");
                        return Err(Diagnostic::message(
                            site.position,
                            format!("operator '{}' expects {types}, got {actual:?}", site.text),
                        )
                        .into());
                    }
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
                        return Err(Diagnostic::result(*site, None, a, b).into());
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
                        self.args.result(FunctionId(i), &predicate.result());
                    }
                    self.delayed
                        .insert(FunctionId(i), Resolved::Condition(predicate));
                    continue;
                }
                Deferred::Invoke(inv) => {
                    let (result, selected) = self.invoke(inv)?;
                    (&inv.name, &inv.expected, result, selected)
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
                    return Err(
                        Diagnostic::result(name.position, Some(&name.text), ty, result).into(),
                    );
                }
            } else {
                self.args.result(FunctionId(i), &result);
            }
            self.delayed.insert(FunctionId(i), resolved);
        }
        Ok(())
    }
}
