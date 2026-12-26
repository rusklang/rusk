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
    known[0] = Some(ty);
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
    for (expr, hint) in expressions.iter().zip(hints).skip(1) {
        values.push(lower_expected(expr, bindings, locals, context, hint)?);
    }
    bind_index_method(name, expressions, values, locals, context, expected)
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
    if values.iter().any(|v| v.ty(locals).delayed()) {
        let getter = name.text == "index";
        let expected = if getter { expected } else { Some(Type::Unit) };
        let inv = callable::Invocation::new(
            callable::Operation::IndexMethod,
            &name,
            expressions,
            &values,
            locals,
            expected,
        );
        let (call, result) = inv.reserve(None, values, context);
        return Ok((call, getter.then_some(result)));
    }
    let types: Vec<_> = values
        .iter()
        .map(|v| ArgumentType::from_value(v, locals))
        .collect();
    let methods = dispatch(&name, context)?;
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
        &Lowering {
            dispatch: &methods,
            ..context.clone()
        },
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
