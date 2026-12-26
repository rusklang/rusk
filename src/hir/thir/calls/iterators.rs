//! The map result also depends on the callback's return type. All cursor
//! and item types come from ordinary associated type equalities.
use super::{ArgumentType, GenericArgument, Lowering, Type, ast, callable::Callee, resolve_at};
use crate::hir::thir::generics::Declaration;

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
        Some(Callee::Required) => {
            // map has one output parameter inferred from the callback signature.
            // This obligation has no runtime call (the cursor performs the call).
            use super::callable::{Deferred, Invocation, Operation};
            let inv = Invocation {
                op: Operation::Map(callback.ty.clone()),
                name: site.clone(),
                keywords: Vec::new(),
                explicit: Vec::new(),
                expected: None,
                arguments: vec![parameter],
                sites: vec![(site.position, None)],
            };
            let id = context.signatures.defer(Deferred::Invoke(inv));
            Some(context.signatures.contracts.result_slot(id, site))
        }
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
    let input = inferred_shape(call, previous, locals, context)?;
    parameters(input, call, previous, locals, context)
}

fn inferred_shape(
    call: &ast::Call,
    previous: &[crate::hir::Value],
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Option<CallbackInputs> {
    callback_inputs(call, context.signatures, context.sources, |decl| {
        decl.accepts_lambda(
            previous.first().map(|v| v.ty(locals)).as_ref(),
            call.name.position,
        )
    })
}

fn parameters(
    input: CallbackInputs,
    call: &ast::Call,
    previous: &[crate::hir::Value],
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Option<Vec<Type>> {
    input.bind(
        |provider| {
            let owner = previous.first()?.ty(locals);
            if owner.delayed() {
                Some(context.component(
                    &call.name,
                    &owner,
                    super::callable::Component::Item(provider),
                ))
            } else {
                context
                    .signatures
                    .contracts
                    .callback_item(&owner, provider, context.sources)
            }
        },
        || Some(previous.get(1)?.ty(locals)),
        Type::Int,
    )
}

pub(in crate::hir::thir) enum CallbackInputs {
    Item,
    Pair,
    SequenceItem,
    SequencePair,
    Accumulate,
    Integer,
}

impl CallbackInputs {
    pub(in crate::hir::thir) fn bind<T: Clone>(
        self,
        item: impl FnOnce(&'static str) -> Option<T>,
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
pub(in crate::hir::thir) fn callback_inputs(
    call: &ast::Call,
    signatures: &super::super::Signatures<'_>,
    sources: &crate::source::SourceFiles,
    accepts: impl Fn(&Declaration<'_>) -> bool,
) -> Option<CallbackInputs> {
    let methods = call
        .method
        .then(|| signatures.methods(&call.name))
        .into_iter()
        .flatten();
    let candidates = methods
        .chain(signatures.named(&call.name, sources))
        .filter(|decl| {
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
    shape(&call.name.text, call.arguments.len())
}

pub(super) fn shape(name: &str, count: usize) -> Option<CallbackInputs> {
    match (name, count) {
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

/// Check the contract of the selected standard adapter with typed inputs.
/// A caller's Callable parameter has no signature until specialization.
pub(super) fn check_callback(
    selected: Option<CallbackInputs>,
    call: &ast::Call,
    values: &[crate::hir::Value],
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<(), String> {
    let Some((callback, previous)) = values.split_last() else {
        return Ok(());
    };
    if previous.first().is_some_and(|v| v.ty(locals).delayed()) {
        return Ok(());
    }
    let ty = callback.ty(locals);
    let Some(callee) = Callee::resolve(&ty, context) else {
        return Ok(());
    };
    if matches!(callee, Callee::Required) {
        return Ok(());
    }
    let Some(shape) = selected.or_else(|| inferred_shape(call, previous, locals, context)) else {
        return Ok(());
    };
    let Some(parameters) = parameters(shape, call, previous, locals, context) else {
        return Ok(());
    };
    let site = call.arguments.last().unwrap();
    let sources = context.sources;
    let literal = matches!(site, ast::Expression::Lambda { .. });
    let mismatch = |expected: &Type, actual: &Type| {
        let mut d = super::super::diagnostic::Diagnostic::mismatch(
            site.position(),
            format!("callback for '{}'", call.name.text),
            expected,
            actual,
        );
        if !context.signatures.contracts.checking() {
            d.instantiated(call.name.position, &call.name.text);
        }
        d.render(sources)
    };
    let result = match callee {
        Callee::Required => unreachable!(),
        Callee::Closure(sig) => {
            if parameters.len() != sig.parameters.len() {
                return Err(site.position().diagnostic(
                    sources,
                    format!(
                        "expected {} callback parameters, got {}",
                        parameters.len(),
                        sig.parameters.len()
                    ),
                ));
            }
            for ((ty, _), given) in sig.parameters.iter().zip(&parameters) {
                if ty != given {
                    return Err(if literal {
                        mismatch(given, ty)
                    } else {
                        mismatch(ty, given)
                    });
                }
            }
            sig.result.clone()
        }
        Callee::Family(family) => {
            let arguments: Vec<_> = parameters
                .iter()
                .cloned()
                .map(ArgumentType::known)
                .collect();
            let name = context.signatures.family_name(family.declaration);
            resolve_at(
                name,
                Some(&call.name),
                &[],
                &arguments,
                &family.arguments,
                None,
                context,
            )?
            .ok_or_else(|| {
                site.position().diagnostic(
                    sources,
                    format!(
                        "no matching overload of '{}' for callback '{}'",
                        name.text, call.name.text
                    ),
                )
            })?
            .result
            .clone()
        }
    }
    .unwrap_or(Type::Unit);
    if result.delayed() {
        return Ok(());
    }
    let provider = match call.name.text.as_str() {
        "fold" | "scan" | "reduce" => {
            let expected = &parameters[0];
            if &result == expected {
                return Ok(());
            }
            if call.name.text == "reduce" {
                return Err(site.position().diagnostic(sources,format!("cannot assign {result:?} to 'accumulator' of type {expected:?}: callback expects {expected:?}, got {result:?}")));
            }
            return Err(mismatch(expected, &result));
        }
        "all" | "any" | "partition" | "first_true" => {
            return if result == Type::Bool {
                Ok(())
            } else {
                Err(mismatch(&Type::Bool, &result))
            };
        }
        "filter"
        | "sort_by_comp"
        | "next_permutation_by_comp"
        | "prev_permutation_by_comp"
        | "min_by_comp"
        | "max_by_comp"
        | "argmin_by_comp"
        | "argmax_by_comp" => "Truth",
        "sort_by_key" => "Ord",
        _ => return Ok(()),
    };
    context
        .signatures
        .contracts
        .require(provider, &result, &call.name, sources)
}
