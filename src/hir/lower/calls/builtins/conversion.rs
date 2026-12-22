//! Built-in constructors after resolving type parameters and user overloads.
use super::*;

pub(super) fn lower(
    builtin: &str,
    expression: &ast::Call,
    mut lowered: std::vec::IntoIter<Value>,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let name = &expression.name;
    let sources = context.sources;
    match (builtin, expression.arguments.as_slice()) {
        ("Float", []) => Ok(Value::Float(0.0)),
        ("Int128", []) => Ok(Value::Int128(0)),
        ("Int", []) => Ok(Value::Int(0)),
        ("Bool", []) => Ok(Value::Bool(false)),
        ("Char", []) => Ok(Value::Char(0)),
        ("Str", []) => Ok(Value::Str {
            bytes: Vec::new(),
            position: name.position,
        }),
        (_, [argument]) => {
            let mut value = lowered.next().expect("arity checked");
            if builtin == "Str" {
                value.infer_vector_type(Type::vector_of(Type::Char));
            }
            let source = value.ty(locals);
            if builtin == "Bool"
                && matches!(source, Type::Unit | Type::Record { .. } | Type::Enum(_))
            {
                return truth(value, locals, argument, context);
            }
            if matches!(
                source,
                Type::Unit | Type::Tuple(_) | Type::Record { .. } | Type::Enum(_) | Type::Option(_)
            ) {
                return Err(error(
                    sources,
                    name,
                    format!("cannot convert {source:?} to {builtin}"),
                ));
            }
            let result = match builtin {
                "Bool" => {
                    return truth(value, locals, argument, context);
                }
                "Float" if matches!(source, Type::Int | Type::Int128 | Type::Float) => Type::Float,
                "Int128"
                    if matches!(
                        source,
                        Type::Int128 | Type::Int | Type::Bool | Type::Str | Type::Float
                    ) =>
                {
                    Type::Int128
                }
                "Int" if !source.is_vector() => Type::Int,
                "Str" if !source.is_vector() || source == Type::vector_of(Type::Char) => Type::Str,
                "Char" if !source.is_vector() && !matches!(source, Type::Int128 | Type::Float) => {
                    Type::Char
                }
                _ => {
                    return Err(error(
                        sources,
                        name,
                        format!("cannot convert {source:?} to {}", name.text),
                    ));
                }
            };
            let converted = if source == result {
                value
            } else if source == Type::Bool && result == Type::Str {
                let string = |text: &[u8]| {
                    Box::new(Value::Str {
                        bytes: text.to_vec(),
                        position: name.position,
                    })
                };
                Value::If {
                    condition: Box::new(value),
                    then_value: string(b"Yes"),
                    else_value: string(b"No"),
                    result,
                }
            } else {
                Value::Convert {
                    value: Box::new(value),
                    result,
                    position: name.position,
                }
            };
            Ok(converted)
        }
        _ => Err(error(
            sources,
            name,
            format!("'{}' expects zero or one argument", name.text),
        )),
    }
}
