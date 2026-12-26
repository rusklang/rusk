//! Selection for expressions that consume an undeclared callback result.
//! The operands are already typed. Only their substituted types and source
//! locations are needed to select an instruction or implementation.
use super::{deferred::Resolved, *};
use crate::hir::thir::{
    calls::{
        self,
        callable::{Callee, Invocation, Operation},
        overload,
    },
    expressions, iteration, records,
};

pub(super) enum Inline {
    Length,
    Field(usize),
    Index,
    Unary(ast::Lexeme),
}

impl Inline {
    pub(super) fn apply(&self, call: &mut Call, ty: &Type) -> Value {
        let mut arguments = std::mem::take(&mut call.arguments).into_iter();
        let mut next = || match arguments.next().unwrap() {
            Argument::Value(v) => v,
            _ => unreachable!(),
        };
        match self {
            Self::Length => Value::Length(Box::new(next())),
            Self::Field(index) => Value::Field {
                receiver: Box::new(next()),
                index: *index,
                ty: ty.clone(),
            },
            Self::Index => Value::Index {
                position: call.position,
                vector: Box::new(next()),
                index: Box::new(next()),
                element: ty.clone(),
            },
            Self::Unary(name) => expressions::native_unary(next(), ty.clone(), name),
        }
    }
}

impl Folder<'_, '_> {
    pub(super) fn invoke(&self, inv: &Invocation) -> Result<(Type, Resolved), Failure> {
        let mut args = inv.arguments.clone();
        for a in &mut args {
            self.ty(&mut a.ty)?;
        }
        let name = &inv.name;
        let sources = self.root.sources;
        let mut explicit = inv.explicit.clone();
        self.arguments(&mut explicit)?;
        let mut expected = inv.expected.clone();
        if let Some(ty) = &mut expected {
            self.ty(ty)?;
        }
        let (sig, closure) = match &inv.op {
            Operation::Field => {
                let (index, ty) = records::field(&args[0].ty, name, self.root)?;
                return Ok((ty, Resolved::Inline(Inline::Field(index))));
            }
            Operation::Unary => {
                let ty = &args[0].ty;
                let (provider, method) = expressions::unary_trait(name);
                self.root
                    .signatures
                    .contracts
                    .require(provider, ty, name, sources)?;
                if matches!(ty, Type::Int | Type::Int128) {
                    return Ok((ty.clone(), Resolved::Inline(Inline::Unary(name.clone()))));
                }
                let member = ast::Lexeme {
                    text: method.into(),
                    position: name.position,
                };
                let sig = self
                    .root
                    .signatures
                    .trait_method(provider, true, &member, &args, sources)?
                    .ok_or_else(|| error(sources, name, format!("missing {provider}::{method}")))?;
                (sig, false)
            }
            Operation::Iterate(candidates) => {
                let (_, sig) =
                    iteration::select(candidates, &args[0].ty, name.position, self.root)?;
                (sig, false)
            }
            Operation::Update(op) => {
                if op.updates(&args[0].ty, args[1].ty.clone(), self.root.ordering) {
                    return Ok((Type::Unit, Resolved::Update(*op)));
                }
                let (provider, method) =
                    calls::binary_method(*op, true, name, &args[0].ty, &args[1].ty, self.root)?;
                let member = ast::Lexeme {
                    text: method.into(),
                    position: name.position,
                };
                let sig = self
                    .root
                    .signatures
                    .trait_method(provider, true, &member, &args, sources)?
                    .ok_or_else(|| error(sources, name, format!("missing {provider}::{method}")))?;
                (sig, false)
            }
            Operation::Index(_) | Operation::IndexMethod => {
                let owner = &args[0].ty;
                if let Operation::Index(literal) = &inv.op
                    && let Type::Tuple(items) = owner
                {
                    let token = literal.as_ref().ok_or_else(|| {
                        inv.sites[1].0.diagnostic(
                            sources,
                            "tuple index must be a nonnegative integer literal",
                        )
                    })?;
                    let (index, ty) = expressions::tuple_index(
                        items,
                        &ast::Expression::Number(token.clone()),
                        sources,
                    )?;
                    return Ok((ty, Resolved::Inline(Inline::Field(index))));
                }
                if matches!(inv.op, Operation::Index(_))
                    && let Some(element) = owner.sequence_element()
                    && args[1].ty == Type::Int
                {
                    return Ok((element, Resolved::Inline(Inline::Index)));
                }
                let dispatch = calls::index_dispatch(name, self.root)?;
                let sig = overload::resolve_call(
                    (name, overload::Lookup::Method),
                    None,
                    &[],
                    &args,
                    &[],
                    expected,
                    &Lowering {
                        dispatch: &dispatch,
                        ..self.root.clone()
                    },
                )?
                .signature()
                .ok_or_else(|| {
                    error(
                        sources,
                        name,
                        format!(
                            "indexing requires Index or IndexMut for {owner:?} with key {:?}",
                            args[1].ty
                        ),
                    )
                })?;
                (sig, false)
            }
            Operation::Named(lookup) => {
                let resolution = overload::resolve_call(
                    (name, *lookup),
                    Some(name),
                    &inv.keywords,
                    &args,
                    &explicit,
                    expected.clone(),
                    self.root,
                )?;
                match resolution {
                    overload::Resolution::Function(sig, _) => (sig, false),
                    overload::Resolution::NativeLength => {
                        return Ok((Type::Int, Resolved::Inline(Inline::Length)));
                    }
                    overload::Resolution::Fallback => (
                        calls::adapter(inv, *lookup, &args, &explicit, expected, self.root)?,
                        false,
                    ),
                }
            }
            Operation::Map(receiver) | Operation::Callback(receiver) => {
                let mut ty = receiver.clone();
                self.ty(&mut ty)?;
                let callee = Callee::resolve(&ty, self.root).ok_or_else(|| {
                    error(
                        sources,
                        name,
                        format!("value of type {ty:?} is not callable"),
                    )
                })?;
                let explicit =
                    callee.prepare(name, &inv.keywords, args.len(), &explicit, sources)?;
                let sig =
                    callee.select(name, &inv.keywords, &args, explicit, expected, self.root)?;
                (sig, matches!(callee, Callee::Closure(_)))
            }
        };
        if matches!(inv.op, Operation::Map(_))
            && sig.result.as_ref().is_none_or(|r| r == &Type::Unit)
        {
            return Err(Diagnostic::message(
                name.position,
                "no matching overload of 'map': callback must return a value",
            )
            .into());
        }
        for (i, (arg, (expected, _))) in args.iter().zip(&sig.parameters).enumerate() {
            if arg.ty != *expected
                && !arg
                    .inferable_depth
                    .is_some_and(|min| expected.vector_depth() >= min)
            {
                return Err(Diagnostic::mismatch(
                    inv.sites[i].0,
                    format!("argument {} of '{}'", i + 1, name.text),
                    expected,
                    &arg.ty,
                )
                .into());
            }
        }
        Ok((
            sig.result.clone().unwrap_or(Type::Unit),
            Resolved::Function { sig, closure },
        ))
    }
}
