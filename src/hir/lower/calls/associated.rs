//! An owner-qualified call uses the owner as an inference input without
//! adding a synthetic receiver to the runtime calling convention.
use super::super::generics::{TypeBinding, resolve_type};
use super::*;

pub(in crate::hir::lower) fn qualified(
    (owner, name): (&ast::TypeName, &ast::Lexeme),
    arguments: &[ast::Expression],
    keywords: &[ast::Lexeme],
    expected: Option<Type>,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<Value>, String> {
    let mut family = context.signatures.associated(&name.text).peekable();
    if family.peek().is_none() {
        return Ok(None);
    }
    let sources = context.sources;
    // Keep inferred enum constructors such as Result::Ok(x) available.
    if owner.arguments.is_empty()
        && matches!(context.types.get(owner.name.text.as_str()),Some(TypeBinding::RecordTemplate(r)) if r.variants.iter().any(|(v,_)|v==&name.text))
    {
        return Ok(None);
    }
    if owner.name.text == "Option" && matches!(name.text.as_str(), "Some" | "None") {
        return Ok(None);
    }
    let ty = resolve_type(owner, context.types, sources)?;
    let mut choices = Vec::new();
    let mut found_owner = false;
    for (decl, receiver) in family {
        if !context
            .signatures
            .accepts(context.dispatch, name, decl.index)
        {
            continue;
        }
        let Some(mut initial) = decl.call_bindings(&[], context.dispatch.get(&name.position))
        else {
            continue;
        };
        if !receiver.matches_owner(&ty, &mut initial) {
            continue;
        }
        found_owner = true;
        if let Ok(order) = decl.argument_order(arguments.len(), keywords) {
            choices.push((decl, initial, order));
        }
    }
    if !found_owner {
        return Ok(None);
    }
    let mut lowered = Vec::new();
    for (i, expr) in arguments.iter().enumerate() {
        let hint = match choices.as_slice() {
            [(d, types, order)] => d.parameters[order[i]].0.substitute(types),
            _ => None,
        };
        lowered.push(lower_expected(expr, bindings, locals, context, hint)?);
    }
    let actual: Vec<_> = lowered
        .iter()
        .map(|v| ArgumentType::from_value(v, locals))
        .collect();
    let mut matches = Vec::new();
    let mut failure = None;
    for (decl, mut initial, order) in choices {
        if decl
            .infer_into(&actual, &order, &mut initial, expected.clone())
            .is_err()
        {
            continue;
        }
        let Some(types) =
            context
                .signatures
                .contracts
                .complete_arguments(decl, initial, context.sources)
        else {
            continue;
        };
        if let Err(e) =
            context
                .signatures
                .contracts
                .check_call(decl, &types, name.position, sources)
        {
            failure.get_or_insert(e);
            continue;
        }
        let rank = (context.signatures.method_priority(decl.index), decl.rank);
        matches.push((rank, decl, types, order));
    }
    let Some(best) = matches.iter().map(|m| m.0).min() else {
        return Err(failure.unwrap_or_else(|| {
            error(
                sources,
                name,
                format!("no matching associated function '{ty:?}::{}'", name.text),
            )
        }));
    };
    matches.retain(|m| m.0 == best);
    if matches.len() > 1 {
        return Err(error(
            sources,
            name,
            format!("ambiguous associated function '{ty:?}::{}'", name.text),
        ));
    }
    let (_, decl, types, order) = matches.pop().unwrap();
    let signature = context
        .signatures
        .instantiate(decl, types, order, name.position, sources)?;
    let call = bind_arguments(name, arguments.iter(), &signature, lowered, locals, context)?;
    Ok(Some(match &signature.result {
        Some(result) => Value::Call {
            call,
            result: result.clone(),
        },
        None => Value::after(super::super::Statement::Call(call)),
    }))
}
