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
    let size = match (definition.name.as_str(), arguments.as_ref()) {
        ("StaticArray", [_, GenericArgument::Constant(Constant::Int(n))]) => Some(*n),
        ("Array", [_]) => None,
        _ => return Ok(None),
    };
    if !context
        .sources
        .is_standard_definition(definition.position.file)
    {
        return Ok(None);
    }
    let GenericArgument::Type(element) = &arguments[0] else {
        return Ok(None);
    };
    let vector = Type::vector_of(element.clone());
    let mut value = lower_expected(expression, bindings, locals, context, Some(vector.clone()))?;
    value.infer_vector_type(vector.clone());
    let position = expression.position();
    let actual = value.ty(locals);
    if actual != vector {
        return Err(position.diagnostic(
            context.sources,
            format!("expected {vector:?}, got {actual:?}"),
        ));
    }
    let length = match &value {
        Value::Vector { elements, .. } => Some(elements.len() as i64),
        Value::RepeatVector { length, .. } => match length.as_ref() {
            Value::Int(n) => Some(*n),
            _ => None,
        },
        _ => None,
    };
    if let (Some(n), Some(len)) = (size, length)
        && n != len
    {
        return Err(position.diagnostic(
            context.sources,
            format!("expected {n} array elements, got {len}"),
        ));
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
