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
    let candidates = context
        .signatures
        .named(&call.name, context.sources)
        .filter(|decl| {
            decl.argument_order(call.arguments.len(), &call.keywords)
                .is_ok()
        });
    let mut standard = false;
    for decl in candidates {
        if decl.function.origin != ast::FunctionOrigin::Library {
            return None;
        }
        standard = true;
    }
    if !standard {
        return None;
    }
    let source = previous.first()?.ty(locals);
    let item = || {
        context
            .signatures
            .contracts
            .iterator_item(&source, context.sources)
    };
    match (call.name.text.as_str(), previous) {
        ("map" | "filter" | "all" | "any" | "sort_by_key" | "partition", [_]) => {
            Some(vec![item()?])
        }
        ("fold" | "scan", [_, seed]) => Some(vec![seed.ty(locals), item()?]),
        (
            "reduce" | "min_by_comp" | "max_by_comp" | "argmin_by_comp" | "argmax_by_comp"
            | "sort_by_comp",
            [_],
        ) => Some(vec![item()?; 2]),
        ("first_true", [_, _]) => Some(vec![Type::Int]),
        _ => None,
    }
}
