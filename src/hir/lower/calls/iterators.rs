//! The map result also depends on the callback's return type. All cursor
//! and item types come from ordinary associated type equalities.
use super::{ArgumentType, GenericArgument, Lowering, Type, ast, callable::Callee, resolve_at};
use crate::hir::lower::generics::Declaration;

pub(super) fn infer(
    decl: &Declaration<'_>,
    values: &[ArgumentType],
    order: &[usize],
    expected: Option<Type>,
    site: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<Option<Vec<GenericArgument>>, String> {
    if decl.function.origin != ast::FunctionOrigin::Library || decl.function.name.text != "map" {
        return Ok(None);
    }
    let [_, callback] = values else {
        return Ok(None);
    };
    let mut bindings = vec![None; decl.function.type_parameters.len()];
    if decl
        .infer_into(values, order, &mut bindings, expected)
        .is_err()
    {
        return Ok(None);
    }
    let mut bindings = context
        .signatures
        .contracts
        .infer_partial(decl, bindings, context.sources);
    let [_, _, _, Some(GenericArgument::Type(item)), None] = bindings.as_slice() else {
        return Ok(None);
    };
    let parameter = ArgumentType::known(item.clone());
    let result = match Callee::resolve(&callback.ty, context) {
        Some(Callee::Closure(sig)) if sig.parameters.len() == 1 && sig.parameters[0].0 == *item => {
            sig.result.clone()
        }
        Some(Callee::Family(family)) => resolve_at(
            context.signatures.family_name(family.declaration),
            Some(site),
            &[],
            &[parameter],
            &family.arguments,
            None,
            context,
        )?
        .and_then(|sig| sig.result.clone()),
        _ => None,
    };
    let Some(result) = result else {
        return Ok(None);
    };
    bindings[4] = Some(GenericArgument::Type(result));
    Ok(bindings.into_iter().collect())
}

// Only a matching library declaration may supply the callback shape.
// Previous arguments have been lowered exactly once, including the receiver.
pub(super) fn callback_parameters(
    call: &ast::Call,
    previous: &[crate::hir::Value],
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Option<Vec<Type>> {
    if previous.len() + 1 != call.arguments.len() {
        return None;
    }
    callback_inputs(call, context.signatures, context.sources, |decl| {
        decl.accepts_lambda(
            previous.first().map(|v| v.ty(locals)).as_ref(),
            call.name.position,
        )
    })?
    .bind(
        |provider| {
            context.signatures.contracts.callback_item(
                &previous.first()?.ty(locals),
                provider,
                context.sources,
            )
        },
        || Some(previous.get(1)?.ty(locals)),
        Type::Int,
    )
}

pub(in crate::hir::lower) enum CallbackInputs {
    Item,
    Pair,
    SequenceItem,
    SequencePair,
    Accumulate,
    Integer,
}

impl CallbackInputs {
    pub(in crate::hir::lower) fn bind<T: Clone>(
        self,
        item: impl FnOnce(&str) -> Option<T>,
        seed: impl FnOnce() -> Option<T>,
        integer: T,
    ) -> Option<Vec<T>> {
        Some(match self {
            Self::Item => vec![item("IntoIterator")?],
            Self::Pair => vec![item("IntoIterator")?; 2],
            Self::Accumulate => vec![seed()?, item("IntoIterator")?],
            Self::SequenceItem => vec![item("Sequence")?],
            Self::SequencePair => vec![item("Sequence")?; 2],
            Self::Integer => vec![integer],
        })
    }
}

// Definition checking and specialization must agree on which declaration
// supplies a lambda's parameter types. Do not assume a user overload has
// the standard callback signature.
pub(in crate::hir::lower) fn callback_inputs(
    call: &ast::Call,
    signatures: &super::super::Signatures<'_>,
    sources: &crate::source::SourceFiles,
    accepts: impl Fn(&Declaration<'_>) -> bool,
) -> Option<CallbackInputs> {
    let candidates = signatures.named(&call.name, sources).filter(|decl| {
        (call.type_arguments.is_empty()
            || call.type_arguments.len() == decl.function.type_parameters.len())
            && decl
                .argument_order(call.arguments.len(), &call.keywords)
                .is_ok()
    });
    let mut standard = false;
    for decl in candidates {
        if decl.function.origin != ast::FunctionOrigin::Library {
            if accepts(decl) {
                return None;
            }
            continue;
        }
        standard = true;
    }
    if !standard {
        return None;
    }
    match (call.name.text.as_str(), call.arguments.len()) {
        ("map" | "filter" | "all" | "any", 2) => Some(CallbackInputs::Item),
        ("sort_by_key" | "partition", 2) => Some(CallbackInputs::SequenceItem),
        ("sort_by_comp" | "next_permutation_by_comp" | "prev_permutation_by_comp", 2) => {
            Some(CallbackInputs::SequencePair)
        }
        ("fold" | "scan", 3) => Some(CallbackInputs::Accumulate),
        ("reduce" | "min_by_comp" | "max_by_comp" | "argmin_by_comp" | "argmax_by_comp", 2) => {
            Some(CallbackInputs::Pair)
        }
        ("first_true", 3) => Some(CallbackInputs::Integer),
        _ => None,
    }
}
