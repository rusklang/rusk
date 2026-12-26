use super::super::contracts::{Dispatch, Target};
use super::*;

// Limit overload resolution to the index contracts. Hints need the same
// candidates as the call, but nested key and value expressions do not.
pub(in crate::hir::thir) fn dispatch(
    name: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<Dispatch, String> {
    let contracts = &context.signatures.contracts;
    let id = |s: &str| {
        contracts.trait_id(s).ok_or_else(|| {
            error(
                context.sources,
                name,
                format!("missing standard trait '{s}'"),
            )
        })
    };
    let target = if name.text == "index_set" {
        Target::Trait(id("IndexSet")?)
    } else {
        Target::Either(id("Index")?, id("IndexMut")?)
    };
    Ok(Dispatch::from([(name.position, target)]))
}

pub(in crate::hir::thir) fn index_method<const N: usize>(
    name: ast::Lexeme,
    expressions: [&ast::Expression; N],
    receiver: Value,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
    expected: Option<Type>,
) -> Result<(Call, Option<Type>), String> {
    let ty = receiver.ty(locals);
    let mut known = expressions.map(|expr| known_argument_type(expr, bindings, locals));
    known[0] = Some(ty.clone());
    let methods = dispatch(&name, context)?;
    let hints = inference::contextual_hints(expressions.into_iter(), &known, |types| {
        parameter_hints(
            (&name, &[]),
            types,
            &[],
            expected.clone(),
            &Lowering {
                dispatch: &methods,
                ..context.clone()
            },
            |i, hint| i == 0 || accepts_hint(expressions[i], hint, bindings),
        )
    });
    let mut values = vec![receiver];
    for (i, (expr, hint)) in expressions.iter().zip(hints).enumerate().skip(1) {
        if i == 2 && ty.delayed() {
            // Obtain the value hint from the setter alone. A simple store
            // does not require a getter or read the destination.
            let literal = match expressions[1] {
                ast::Expression::Number(token) => token.text.parse().ok(),
                _ => None,
            };
            let key = values[1].ty(locals);
            let slot =
                context.component(&name, &ty, callable::Component::IndexHint { key, literal });
            let contextual = matches!(
                expr,
                ast::Expression::Number(_)
                    | ast::Expression::Negate { .. }
                    | ast::Expression::Vector { .. }
                    | ast::Expression::RepeatVector { .. }
                    | ast::Expression::Tuple { .. }
                    | ast::Expression::If { .. }
                    | ast::Expression::Match(_)
                    | ast::Expression::Block { .. }
            ) || matches!(expr, ast::Expression::Name(n) if n.text == "None")
                || matches!(expr, ast::Expression::Call(c) if matches!(c.name.text.as_str(), "None" | "Option"));
            let mut value = lower_expected(
                expr,
                bindings,
                locals,
                context,
                contextual.then(|| slot.clone()),
            )?;
            super::super::expressions::infer_vector(
                &mut value,
                &slot,
                expr.position(),
                locals,
                context,
            );
            values.push(value);
        } else {
            values.push(lower_expected(expr, bindings, locals, context, hint)?);
        }
    }
    bind_index_method(name, expressions, values, locals, context, expected)
}

pub(in crate::hir::thir) fn store_hint(
    name: &ast::Lexeme,
    owner: Type,
    key: Type,
    literal: Option<usize>,
    context: &Lowering<'_, '_>,
) -> Result<Option<Type>, String> {
    if let Type::Tuple(items) = &owner {
        return Ok(literal.and_then(|i| items.get(i).cloned()));
    }
    if let Some(element) = owner.sequence_element() {
        return Ok(Some(element));
    }
    let methods = dispatch(name, context)?;
    let mut hints = parameter_hints(
        (name, &[]),
        &[Some(owner), Some(key), None],
        &[],
        None,
        &Lowering {
            dispatch: &methods,
            ..context.clone()
        },
        |_, _| true,
    );
    Ok(hints.pop().flatten())
}

pub(in crate::hir::thir) fn bind_index_method<const N: usize>(
    name: ast::Lexeme,
    expressions: [&ast::Expression; N],
    values: Vec<Value>,
    locals: &[Type],
    context: &Lowering<'_, '_>,
    expected: Option<Type>,
) -> Result<(Call, Option<Type>), String> {
    let ty = values[0].ty(locals);
    let types: Vec<_> = values
        .iter()
        .map(|v| ArgumentType::from_value(v, locals))
        .collect();
    let methods = dispatch(&name, context)?;
    let indexed = Lowering {
        dispatch: &methods,
        ..context.clone()
    };
    let operation =
        match inference::lookup(&name, true, &[], &types, &[], expected.as_ref(), &indexed)? {
            inference::Lookup::Selected(sig) => {
                let call = bind_arguments(
                    &name,
                    expressions.into_iter(),
                    &sig,
                    values,
                    locals,
                    context,
                )?;
                return Ok((call, sig.result.clone()));
            }
            inference::Lookup::Choices(choices) => Some(callable::Operation::Bound(choices)),
            inference::Lookup::Open => {
                let literal = match expressions[1] {
                    ast::Expression::Number(token) => Some(token.clone()),
                    _ => None,
                };
                Some(callable::Operation::Index(literal))
            }
            inference::Lookup::Ready => None,
        };
    if let Some(operation) = operation {
        let getter = name.text == "index";
        let expected = if getter { expected } else { Some(Type::Unit) };
        let inv =
            callable::Invocation::new(operation, &name, expressions, &values, locals, expected);
        let (call, result) = inv.reserve(None, values, context);
        return Ok((call, getter.then_some(result)));
    }
    let need = || {
        let key = &types[1].ty;
        let missing = if name.text == "index" {
            format!("{ty:?}: Index<{key:?}, _> or {ty:?}: IndexMut<{key:?}, _>")
        } else {
            format!("{ty:?}: IndexSet<{key:?}, _>")
        };
        error(
            context.sources,
            &name,
            format!("indexing requires {missing}"),
        )
    };
    let signature = overload::resolve_call(
        (&name, overload::Lookup::Method),
        None,
        &[],
        &types,
        &[],
        expected,
        &indexed,
    )
    .map_err(|e| {
        if !context.signatures.contracts.checking() {
            return e;
        }
        if name.text == "index" && !matches!(ty, Type::Rigid(_)) {
            let providers = context.signatures.methods(&name).filter(|decl| {
                context.signatures.method_trait(decl.index)
                    == context.signatures.contracts.trait_id("IndexMut")
            });
            for decl in providers {
                if decl.infer(&types, &[0, 1], &[], None).is_some() {
                    return format!(
                        "{}\n{e}",
                        error(
                            context.sources,
                            &name,
                            format!("cannot prove IndexMut for {ty:?}")
                        )
                    );
                }
            }
        }
        if name.text == "index" {
            format!("{}\n{e}", need())
        } else {
            e
        }
    })?
    .signature()
    .ok_or_else(|| {
        if context.signatures.contracts.checking() {
            return need();
        }
        let (operation, provider) = if name.text == "index" {
            ("indexing", "Index or IndexMut")
        } else {
            ("indexed assignment", "IndexSet")
        };
        expressions[0].position().diagnostic(
            context.sources,
            format!(
                "{operation} requires {provider} for {ty:?} with key {:?}",
                types[1].ty
            ),
        )
    })?;
    let call = bind_arguments(
        &name,
        expressions.into_iter(),
        &signature,
        values,
        locals,
        context,
    )?;
    Ok((call, signature.result.clone()))
}
