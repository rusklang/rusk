//! An expected array type supplies the element hint for a vector literal.
//! Reuse the library constructor so runtime lengths follow the same checks.
use super::*;
use crate::hir::{
    Argument, Call,
    types::{Constant, GenericArgument},
};
use generics::ArgumentType;

pub(super) fn literal(
    expression: &ast::Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
    expected: &Type,
) -> Result<Option<Value>, String> {
    let Type::Record {
        definition,
        arguments,
    } = expected
    else {
        return Ok(None);
    };
    use crate::hooks::RecordHook;
    let size = match (definition.hook(context.sources), arguments.as_ref()) {
        (Some(RecordHook::StaticArray), [_, GenericArgument::Constant(n)]) => Some(n),
        (Some(RecordHook::Array), [_]) => None,
        _ => return Ok(None),
    };
    let GenericArgument::Type(element) = &arguments[0] else {
        return Ok(None);
    };
    let vector = Type::vector_of(element.clone());
    let mut value = lower_expected(expression, bindings, locals, context, Some(vector.clone()))?;
    value.infer_vector_type(vector.clone());
    let position = expression.position();
    let actual = value.ty(locals);
    if !context.compatible(position, &vector, &actual) {
        return Err(position.diagnostic(
            context.sources,
            format!("expected {vector:?}, got {actual:?}"),
        ));
    }
    let length = match &value {
        Value::Vector { elements, .. } => Some(Constant::Int(elements.len() as i64)),
        Value::RepeatVector { length, .. } => match length.as_ref() {
            Value::Int(n) => Some(Constant::Int(*n)),
            Value::Constant(n) => Some(n.clone()),
            _ => None,
        },
        _ => None,
    };
    if let (Some(n), Some(len)) = (size, length)
        && n != &len
    {
        if let (Constant::Int(expected), Constant::Int(actual)) = (n, &len) {
            check_length(position, *expected, *actual, context.sources)?;
        } else {
            context
                .signatures
                .defer(calls::callable::Deferred::ArrayLength {
                    site: position,
                    expected: n.clone(),
                    actual: len,
                });
        }
    }
    let name = ast::Lexeme {
        text: definition.name.clone(),
        position,
    };
    let signature = calls::overload::resolve_call(
        (&name, calls::overload::Lookup::Library),
        None,
        &[],
        &[ArgumentType::known(vector)],
        arguments,
        Some(expected.clone()),
        context,
    )?
    .signature()
    .ok_or_else(|| {
        position.diagnostic(
            context.sources,
            format!("no array constructor for {expected:?}"),
        )
    })?;
    Ok(Some(Value::Call {
        call: Call {
            position,
            receiver: None,
            function: signature.id,
            arguments: vec![Argument::Value(value)],
        },
        result: expected.clone(),
    }))
}

pub(super) fn check_length(
    position: crate::source::Position,
    expected: i64,
    actual: i64,
    sources: &SourceFiles,
) -> Result<(), String> {
    if expected != actual {
        return Err(position.diagnostic(
            sources,
            format!("expected {expected} array elements, got {actual}"),
        ));
    }
    Ok(())
}
