//! An owner-qualified call uses the owner as an inference input without
//! adding a synthetic receiver to the runtime calling convention.
use super::super::generics::{TypeBinding, resolve_type};
use super::*;

pub(in crate::hir::thir) fn qualified(
    (owner, name): (&ast::TypeName, &ast::Lexeme),
    arguments: &[ast::Expression],
    keywords: &[ast::Lexeme],
    expected: Option<Type>,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<Value>, String> {
    let nested;
    let context = if owner.name.text == "Self"
        && let Some(scope) = super::default_scope(name, context)
    {
        nested = scope;
        &Lowering {
            dispatch: &nested,
            ..context.clone()
        }
    } else {
        context
    };
    let mut family = context.signatures.associated(&name.text).peekable();
    if family.peek().is_none()
        && !matches!(
            context
                .types
                .get(owner.name.text.as_str())
                .and_then(TypeBinding::ty),
            Some(Type::Rigid(_))
        )
        && context
            .signatures
            .contracts
            .trait_path(owner, context.types)
            .is_none()
    {
        return Ok(None);
    }
    let sources = context.sources;
    // Keep inferred enum constructors such as Result::Ok(x) available.
    if owner.arguments.is_empty()
        && matches!(context.types.get(owner.name.text.as_str()),Some(TypeBinding::RecordTemplate(r)) if !r.variants.is_empty() && (family.peek().is_none() || r.variants.iter().any(|(v,_)|v==&name.text)))
    {
        return Ok(None);
    }
    if owner.name.text == "Option" && matches!(name.text.as_str(), "Some" | "None") {
        return Ok(None);
    }
    let mut lowered = Vec::with_capacity(arguments.len());
    let (ty, mode) = if let Some(id) = context
        .signatures
        .contracts
        .trait_path(owner, context.types)
    {
        let receiver = arguments
            .first()
            .filter(|_| arguments.len() > keywords.len())
            .ok_or_else(|| error(sources, name, "trait method requires a positional receiver"))?;
        let value = lower_expected(receiver, bindings, locals, context, None)?;
        let ty = value.ty(locals);
        lowered.push(value);
        (ty, Lookup::Trait(id))
    } else {
        (
            resolve_type(owner, context.types, sources)?,
            Lookup::Qualified,
        )
    };
    let trait_call = matches!(mode, Lookup::Trait(_));
    if matches!(ty, Type::Rigid(_)) {
        for expr in arguments.iter().skip(lowered.len()) {
            lowered.push(lower_expected(expr, bindings, locals, context, None)?);
        }
        let actual: Vec<_> = lowered
            .iter()
            .map(|v| ArgumentType::from_value(v, locals))
            .collect();
        let provider = if let Lookup::Trait(id) = mode {
            Some(id)
        } else {
            None
        };
        let target = provider.map(super::super::contracts::Target::Trait);
        let sig = context
            .signatures
            .bound_method(
                super::super::contracts::Request {
                    receiver: &ty,
                    name,
                    method: trait_call,
                    target: target.as_ref(),
                    keywords,
                    values: &actual,
                    explicit: &[],
                    expected: expected.as_ref(),
                },
                sources,
            )?
            .ok_or_else(|| {
                context
                    .signatures
                    .contracts
                    .unknown_member(&ty, name, provider, sources)
            })?;
        let call = bind_arguments(name, arguments.iter(), &sig, lowered, locals, context)?;
        return Ok(Some(match &sig.result {
            Some(result) => Value::Call {
                call,
                result: result.clone(),
            },
            None => Value::after(super::super::Statement::Call(call)),
        }));
    }
    let Some(choices) = choices(&ty, name, arguments.len(), keywords, mode, context)? else {
        if trait_call {
            return Err(error(
                sources,
                name,
                format!("no method '{}::{}' for {ty:?}", owner.name.text, name.text),
            ));
        }
        return Ok(None);
    };
    for (i, expr) in arguments.iter().enumerate().skip(lowered.len()) {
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
    let signature = select(choices, &ty, name, &actual, expected, context)?;
    let call = bind_arguments(name, arguments.iter(), &signature, lowered, locals, context)?;
    Ok(Some(match &signature.result {
        Some(result) => Value::Call {
            call,
            result: result.clone(),
        },
        None => Value::after(super::super::Statement::Call(call)),
    }))
}

pub(in crate::hir::thir) enum Lookup {
    Qualified,
    Trait(crate::source::Position),
    Reader,
}
pub(in crate::hir::thir) type Choices<'a> = Vec<(
    &'a super::super::generics::Declaration<'a>,
    Vec<Option<GenericArgument>>,
    Vec<usize>,
)>;

pub(in crate::hir::thir) fn choices<'a>(
    ty: &Type,
    name: &ast::Lexeme,
    count: usize,
    keywords: &[ast::Lexeme],
    mode: Lookup,
    context: &'a Lowering<'_, '_>,
) -> Result<Option<Choices<'a>>, String> {
    let mut shape_error = None;
    let mut choices = Vec::new();
    let mut found_owner = false;
    for (decl, receiver) in context.signatures.associated(&name.text) {
        let accepts = match mode {
            Lookup::Trait(id) => {
                context.signatures.method_trait(decl.index) == Some(id)
                    && decl
                        .function
                        .parameters
                        .first()
                        .is_some_and(|p| p.name.text == "self")
                    && context
                        .signatures
                        .accepts(context.dispatch, name, decl.index)
            }
            Lookup::Qualified => context
                .signatures
                .accepts(context.dispatch, name, decl.index),
            Lookup::Reader if count == 0 => context
                .signatures
                .method_trait(decl.index)
                .is_some_and(|id| Some(id) == context.signatures.contracts.trait_id("Readable")),
            Lookup::Reader => context.signatures.method_trait(decl.index).is_none(),
        };
        if !accepts {
            continue;
        }
        let Some(mut initial) = decl.call_bindings(&[], context.dispatch.get(&name.position))
        else {
            continue;
        };
        if !receiver.matches_owner(ty, &mut initial) {
            continue;
        }
        found_owner = true;
        match decl.argument_order(count, keywords) {
            Ok(order) => choices.push((decl, initial, order)),
            Err(shape) => {
                shape_error = shape_error.or_else(|| {
                    diagnostics::KeywordError::from_shape(shape, decl.function, keywords)
                });
            }
        }
    }
    if choices.is_empty()
        && let Some(reason) = shape_error
    {
        return Err(reason.diagnostic(name, context.sources));
    }
    Ok(found_owner.then_some(choices))
}

pub(in crate::hir::thir) fn select(
    choices: Choices<'_>,
    ty: &Type,
    name: &ast::Lexeme,
    actual: &[ArgumentType],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<std::rc::Rc<Signature>, String> {
    let sources = context.sources;
    let mut matches = Vec::new();
    let mut failure = None;
    for (decl, mut initial, order) in choices {
        if decl
            .infer_into(actual, &order, &mut initial, expected.clone())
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
    Ok(signature)
}
