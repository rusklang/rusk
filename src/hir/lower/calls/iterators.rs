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
