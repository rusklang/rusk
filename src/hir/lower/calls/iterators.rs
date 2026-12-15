//! Complete the implicit cursor, item and callback result type parameters in
//! iterator APIs, using the same overloads as their Rusk bodies.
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
    if matches!(
        decl.function.name.text.as_str(),
        "__iter__" | "__iter_next__"
    ) {
        return Ok(None);
    }
    if !decl.function.type_parameters.is_empty() {
        let constraints = iteration_constraints(decl.function);
        if !constraints.is_empty() {
            let mut types = vec![None; decl.function.type_parameters.len()];
            for constraint in constraints {
                let Some(index) = order.iter().position(|&i| i == constraint.source) else {
                    return Ok(None);
                };
                let Some((cursor, item)) = iteration_types(&values[index].ty, site, context)?
                else {
                    return Ok(None);
                };
                for (param, ty) in [(constraint.cursor, cursor), (constraint.item, item)] {
                    let actual = GenericArgument::Type(ty);
                    if types[param].get_or_insert_with(|| actual.clone()) != &actual {
                        return Ok(None);
                    }
                }
            }
            return Ok(decl.infer_with_bindings(values, order, types, expected));
        }
    }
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

// Typed protocol calls establish the source -> cursor -> item relationship
// even in user declarations. Do not guess from names of generic parameters.
struct IterationConstraint {
    source: usize,
    cursor: usize,
    item: usize,
}

fn iteration_constraints(f: &ast::Function) -> Vec<IterationConstraint> {
    fn binding<'a>(
        statement: &'a ast::Statement,
        hook: &str,
    ) -> Option<(&'a str, &'a str, &'a str)> {
        let ast::Statement::Let {
            pattern: ast::Pattern::Named(name, None),
            ty: Some(ty),
            value: ast::Expression::Call(call),
            failure: None,
        } = statement
        else {
            return None;
        };
        let [ast::Expression::Name(input)] = call.arguments.as_slice() else {
            return None;
        };
        if call.name.text != hook
            || call.callee.is_some()
            || !call.type_arguments.is_empty()
            || !ty.arguments.is_empty()
        {
            return None;
        }
        Some((&input.text, &name.text, &ty.name.text))
    }
    let parameter = |name: &str| {
        f.type_parameters
            .iter()
            .position(|p| p.kind.is_none() && p.name.text == name)
    };
    let mut constraints = Vec::new();
    let mut cursors = std::collections::HashMap::new();
    for statement in &f.body {
        if let Some((input, name, ty)) = binding(statement, "__iter__")
            && let Some(source) = f.parameters.iter().position(|p| p.name.text == input)
            && let Some(cursor) = parameter(ty)
        {
            cursors.insert(name, (source, cursor));
            continue;
        }
        if cursors.is_empty() {
            continue;
        }
        let steps = match statement {
            ast::Statement::While { body, .. } => body.as_slice(),
            other => std::slice::from_ref(other),
        };
        for step in steps {
            if let Some((receiver, _, ty)) = binding(step, "__iter_next__")
                && let Some(&(source, cursor)) = cursors.get(receiver)
                && let Some(item) = parameter(ty)
            {
                constraints.push(IterationConstraint {
                    source,
                    cursor,
                    item,
                });
            }
        }
    }
    constraints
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
    let Some(cursor) = hook("__iter__", source.clone())? else {
        return Ok(None);
    };
    let Some(item) = hook("__iter_next__", cursor.clone())? else {
        return Ok(None);
    };
    Ok(Some((cursor, item)))
}
