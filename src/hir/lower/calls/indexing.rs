use super::*;
use crate::hooks;

pub(in crate::hir::lower) fn index_hook<const N: usize>(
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
    let hints = parameter_hints(
        (&name, &[]),
        &known,
        &[],
        expected.clone(),
        context,
        |i, hint| i == 0 || accepts_hint(expressions[i], hint, bindings),
    );
    let mut values = vec![receiver];
    for (expr, hint) in expressions.iter().zip(hints).skip(1) {
        values.push(lower_expected(expr, bindings, locals, context, hint)?);
    }
    bind_index_hook(name, expressions, values, locals, context, expected)
}

pub(in crate::hir::lower) fn bind_index_hook<const N: usize>(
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
    let signature = resolve_overload(&name, &types, &[], expected, context)?.ok_or_else(|| {
        let operation = if name.text == hooks::GET_ITEM {
            "indexing"
        } else {
            "indexed assignment"
        };
        expressions[0].position().diagnostic(
            context.sources,
            format!(
                "{operation} requires a vector or Str, a tuple or a matching '{}' for {ty:?}",
                name.text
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
