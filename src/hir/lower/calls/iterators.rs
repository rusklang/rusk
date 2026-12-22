//! Complete the implicit cursor, item and callback result type parameters in
//! iterator APIs, using the same overloads as their Rusk bodies.
use super::{ArgumentType, GenericArgument, Lowering, Type, ast, callable::Callee, resolve_at};
use crate::hir::lower::generics::{Declaration, bind};
use crate::hooks;

pub(super) fn infer(
    decl: &Declaration<'_>,
    values: &[ArgumentType],
    order: &[usize],
    expected: Option<Type>,
    site: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<Option<Vec<GenericArgument>>, String> {
    if matches!(decl.function.name.text.as_str(), hooks::ITER | hooks::NEXT) {
        return Ok(None);
    }
    let constraints = decl.iteration_constraints();
    if !constraints.is_empty() {
        let mut types = vec![None; decl.function.type_parameters.len()];
        for constraint in constraints {
            let Some(index) = order.iter().position(|&i| i == constraint.source) else {
                return Ok(None);
            };
            let Some((cursor, item)) = iteration_types(&values[index].ty, site, context)? else {
                return Ok(None);
            };
            for (param, ty) in [(constraint.cursor, cursor), (constraint.item, item)] {
                let actual = GenericArgument::Type(ty);
                if !bind(&mut types[param], actual) {
                    return Ok(None);
                }
            }
        }
        return Ok(decl.infer_with_bindings(values, order, types, expected));
    }
    infer_adapter(decl, values, order, expected, site, context)
}

// The standard adapters encode additional relationships with callback and
// output types that cannot be extracted from cursor calls alone.
fn infer_adapter(
    decl: &Declaration<'_>,
    values: &[ArgumentType],
    order: &[usize],
    expected: Option<Type>,
    site: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<Option<Vec<GenericArgument>>, String> {
    enum Inference {
        Source,
        Compare,
        Map,
        Filter,
        Zip,
    }
    let inference = match decl.function.name.text.as_str() {
        "enumerate" | "__enumerate__" | "sum" | "min" | "max" | "argmin" | "argmax" => {
            Inference::Source
        }
        "min_by_comp" | "max_by_comp" | "argmin_by_comp" | "argmax_by_comp" => Inference::Compare,
        "map" => Inference::Map,
        "filter" => Inference::Filter,
        "zip" => Inference::Zip,
        _ => return Ok(None),
    };
    if decl.function.origin != ast::FunctionOrigin::Library
        || decl.function.type_parameters.len() < 3
    {
        return Ok(None);
    }
    let Some(source) = values.first() else {
        return Ok(None);
    };
    let Some((cursor, item)) = iteration_types(&source.ty, site, context)? else {
        return Ok(None);
    };
    let mut types = vec![source.ty.clone()];
    match (inference, values) {
        (Inference::Zip, [_, other]) => {
            let Some((right_cursor, right_item)) = iteration_types(&other.ty, site, context)?
            else {
                return Ok(None);
            };
            types.extend([other.ty.clone(), cursor, right_cursor, item, right_item]);
        }
        (kind @ (Inference::Map | Inference::Filter), [_, callback]) => {
            let parameter = ArgumentType::known(item.clone());
            let result = match Callee::resolve(&callback.ty, context) {
                Some(Callee::Closure(sig))
                    if sig.parameters.len() == 1 && sig.parameters[0].0 == item =>
                {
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
            types.extend([callback.ty.clone(), cursor, item]);
            if matches!(kind, Inference::Map) {
                if result == Type::Unit {
                    return Ok(None);
                }
                types.push(result);
            } else if result != Type::Bool {
                return Ok(None);
            }
        }
        (Inference::Source, _) => types.extend([cursor, item]),
        (Inference::Compare, [_, callback]) => types.extend([cursor, item, callback.ty.clone()]),
        _ => return Ok(None),
    }
    let args = types
        .into_iter()
        .map(GenericArgument::Type)
        .collect::<Vec<_>>();
    Ok(decl.infer(values, order, &args, expected))
}

fn iteration_types(
    source: &Type,
    site: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<Option<(Type, Type)>, String> {
    let hook = |name: &str, argument: Type| {
        let name = ast::Lexeme {
            text: name.to_owned(),
            position: site.position,
        };
        resolve_at(
            &name,
            Some(site),
            &[],
            &[ArgumentType::known(argument)],
            &[],
            None,
            context,
        )
        .map(|sig| sig.and_then(|sig| sig.result.clone()))
    };
    let Some(cursor) = hook(hooks::ITER, source.clone())? else {
        return Ok(None);
    };
    let Some(item) = hook(hooks::NEXT, cursor.clone())? else {
        return Ok(None);
    };
    Ok(Some((cursor, item)))
}
