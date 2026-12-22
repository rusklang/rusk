//! Built-in fallback after user overload and constructor lookup.
use super::*;

pub(super) struct CallTypes<'a> {
    pub(super) explicit: &'a [GenericArgument],
    pub(super) arguments: &'a [ArgumentType],
    pub(super) expected: Option<Type>,
    pub(super) element_hint: Option<Type>,
}

pub(super) fn resolve(
    expression: &ast::Call,
    types: CallTypes<'_>,
    mut values: Vec<Value>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<ResolvedCall, String> {
    let ast::Call {
        name, arguments, ..
    } = expression;
    let sources = context.sources;
    let CallTypes {
        explicit,
        arguments: argument_types,
        expected,
        element_hint,
    } = types;
    let no_match = |message| {
        diagnostics::no_match(
            expression,
            argument_types,
            explicit,
            expected.as_ref(),
            context,
            message,
        )
    };
    let option_constructor = matches!(name.text.as_str(), "Some" | "None" | "Option" | "try_read");
    if !expression.keywords.is_empty() {
        return Err(no_match(format!(
            "no matching overload of '{}' for named arguments",
            name.text
        )));
    }
    if context.standard_library
        && name.text == "__check_hash_key__"
        && let [GenericArgument::Type(key)] = explicit
        && values.is_empty()
    {
        hashing::field_function(key, name, context)?;
        return Ok(ResolvedCall::BuiltinValue(Value::Unit));
    }
    if name.text == "__hash__"
        && explicit.is_empty()
        && values.len() == 1
        && matches!(values[0].ty(locals), Type::Record { .. } | Type::Enum(_))
    {
        return hashing::derive(values.remove(0), name, locals, context)
            .map(ResolvedCall::BuiltinValue);
    }
    // The argument to the library's copy<T> already has value semantics.
    // Fall back only after trying concrete and generic __copy__ overloads.
    if context.standard_library
        && name.text == "__copy__"
        && explicit.is_empty()
        && values.len() == 1
    {
        return Ok(ResolvedCall::BuiltinValue(values.remove(0)));
    }
    if name.text == "__read__"
        && values.is_empty()
        && explicit.is_empty()
        && let Some(ty) = expected.clone()
    {
        let reader = super::super::readers::resolve(&ty, name.position, context)?;
        return Ok(ResolvedCall::BuiltinValue(Value::Read {
            ty,
            reader,
            position: name.position,
        }));
    }
    if values.is_empty()
        && let Some(ty) = super::super::records::record_type(name, explicit, context)?
        && let Type::Record { definition, .. } = &ty
    {
        if !context.records.borrow()[definition.id].is_empty() {
            return Err(error(
                sources,
                name,
                format!("no zero-argument constructor for {ty:?}"),
            ));
        }
        return Ok(ResolvedCall::BuiltinValue(Value::Record {
            ty,
            fields: Vec::new(),
        }));
    }
    if name.text == "__write__"
        && explicit.is_empty()
        && values.len() == 1
        && values[0].ty(locals).has_builtin_writer()
    {
        let output = crate::hir::OutputValue {
            value: values.pop().unwrap(),
            writer: None,
        };
        return Ok(ResolvedCall::Statement(Box::new(
            super::super::Statement::Write(vec![output], ast::OutputMode::Raw),
        )));
    }

    // Built-in type constructors and sequence methods take only type arguments.
    let explicit = explicit
        .iter()
        .map(|a| {
            a.ty().cloned().ok_or_else(|| {
                error(
                    sources,
                    name,
                    format!(
                        "no matching specialization of '{}'; expected a type argument",
                        name.text
                    ),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    if option_constructor {
        if explicit.len() > 1 || arguments.len() != usize::from(name.text == "Some") {
            return Err(error(
                sources,
                name,
                format!("invalid arguments to '{}'", name.text),
            ));
        }
        let mut value = values.pop();
        let element = element_hint
            .or_else(|| value.as_ref().map(|v| v.ty(locals)))
            .ok_or_else(|| {
                error(
                    sources,
                    name,
                    format!("cannot infer the element type of {}", name.text),
                )
            })?;
        if let Some(value) = &mut value {
            value.infer_vector_type(element.clone());
            if value.ty(locals) != element {
                return Err(error(sources, name, format!("expected {element:?}")));
            }
        }
        let position = name.position;
        let result = if name.text == "try_read" {
            let reader = super::super::readers::resolve(&element, position, context)?;
            Value::TryRead {
                element,
                position,
                reader,
            }
        } else {
            Value::Optional {
                element,
                value: value.map(Box::new),
                position,
            }
        };
        return Ok(ResolvedCall::BuiltinValue(result));
    }
    if matches!(
        name.text.as_str(),
        "is_some"
            | "is_none"
            | "unwrap"
            | "__unwrap__"
            | "__coalesce_test__"
            | "__coalesce_value__"
    ) && values.len() == 1
        && let Some(element) = values[0].ty(locals).option_element()
    {
        if !explicit.is_empty() && explicit.as_slice() != std::slice::from_ref(&element) {
            return Err(error(
                sources,
                name,
                format!("expected Option<{:?}>", explicit[0]),
            ));
        }
        let result =
            super::super::coalescing::option_operation(name, values.pop().unwrap(), element);
        return Ok(ResolvedCall::BuiltinValue(result));
    }
    if !explicit.is_empty() {
        let is_vec_builtin = matches!(
            name.text.as_str(),
            "contains" | "len" | "is_empty" | "push" | "push_back" | "pop" | "pop_back"
        );
        if let ([element], Some(first), true) =
            (explicit.as_slice(), values.first_mut(), is_vec_builtin)
        {
            let vector = Type::vector_of(element.clone());
            first.infer_vector_type(vector.clone());
            if first.ty(locals) != vector {
                return Err(error(
                    sources,
                    name,
                    format!("expected {vector:?} for '{}'", name.text),
                ));
            }
        } else {
            return Err(no_match(format!(
                "no matching specialization of '{}'",
                name.text
            )));
        }
    }
    let builtin = match context
        .types
        .get(name.text.as_str())
        .and_then(super::super::generics::TypeBinding::parameter)
    {
        Some(Type::Int) => "Int",
        Some(Type::Int128) => "Int128",
        Some(Type::Float) => "Float",
        Some(Type::Char) => "Char",
        Some(Type::Bool) => "Bool",
        Some(Type::Str) => "Str",
        Some(Type::Option(child)) if arguments.is_empty() => {
            return Ok(ResolvedCall::BuiltinValue(Value::Optional {
                element: child.as_ref().clone(),
                value: None,
                position: name.position,
            }));
        }
        Some(ty @ Type::Vector(_)) if arguments.is_empty() => {
            return Ok(ResolvedCall::BuiltinValue(Value::Vector {
                ty: ty.clone(),
                position: name.position,
                elements: Vec::new(),
                inferable: false,
            }));
        }
        _ => name.text.as_str(),
    };
    // A user declaration may extend a built-in with different argument types.
    // Consume each lowered expression only after selecting its implementation.
    let mut lowered = values.into_iter();
    if matches!(name.text.as_str(), "len" | "is_empty") {
        let [argument] = arguments.as_slice() else {
            return Err(error(
                sources,
                name,
                format!("'{}' expects one argument", name.text),
            ));
        };
        let value = lowered.next().expect("arity checked");
        if value.ty(locals).sequence_element().is_none() {
            return Err(argument
                .position()
                .diagnostic(sources, format!("'{}' expects a vector or Str", name.text)));
        }
        let length = Value::Length(Box::new(value));
        let result = if name.text == "is_empty" {
            Value::Compare {
                op: crate::hir::Relation::Native(ComparisonOp::Equal),
                left: Box::new(length),
                right: Box::new(Value::Int(0)),
                rest: Vec::new(),
            }
        } else {
            length
        };
        return Ok(ResolvedCall::BuiltinValue(result));
    }
    match (builtin, arguments.as_slice()) {
        ("__compiler_version__" | "__compiler_source_url__" | "__compiler_revision__", [])
            if context.standard_library =>
        {
            let text = match builtin {
                "__compiler_version__" => crate::metadata::VERSION,
                "__compiler_source_url__" => crate::metadata::SOURCE_URL,
                _ => crate::metadata::REVISION,
            };
            return Ok(ResolvedCall::BuiltinValue(Value::Str {
                bytes: text.as_bytes().to_vec(),
                position: name.position,
            }));
        }
        ("__compiler_modified__", []) if context.standard_library => {
            return Ok(ResolvedCall::BuiltinValue(Value::Bool(
                crate::metadata::MODIFIED,
            )));
        }
        ("__float_bits__" | "__float_from_bits__", [_]) if context.standard_library => {
            let value = lowered.next().expect("arity checked");
            let (input, result) = if builtin == "__float_bits__" {
                (Type::Float, Type::Int)
            } else {
                (Type::Int, Type::Float)
            };
            if value.ty(locals) != input {
                return Err(error(sources, name, format!("expected {input:?}")));
            }
            return Ok(ResolvedCall::BuiltinValue(Value::FloatBits {
                value: Box::new(value),
                result,
            }));
        }
        ("__overflowing_add__" | "__overflowing_sub__" | "__overflowing_mul__", [_, _])
            if context.standard_library =>
        {
            use crate::types::CheckedOp;
            let left = lowered.next().expect("arity checked");
            let right = lowered.next().expect("arity checked");
            let ty = left.ty(locals);
            if !matches!(ty, Type::Int | Type::Int128) || right.ty(locals) != ty {
                return Err(error(
                    sources,
                    name,
                    "expected two integers of the same type",
                ));
            }
            let op = match builtin {
                "__overflowing_add__" => CheckedOp::Add,
                "__overflowing_sub__" => CheckedOp::Subtract,
                "__overflowing_mul__" => CheckedOp::Multiply,
                _ => unreachable!(),
            };
            return Ok(ResolvedCall::BuiltinValue(Value::Overflowing {
                op,
                left: Box::new(left),
                right: Box::new(right),
                result: Type::Tuple(vec![ty, Type::Bool].into()),
            }));
        }
        ("__popcount__" | "__trailing_zeros__" | "__leading_zeros__", [argument])
            if context.standard_library =>
        {
            let value = require_type(
                lowered.next().unwrap(),
                Type::Int,
                locals,
                argument.position(),
                sources,
                "bit count expects an Int",
            )?;
            let op = match builtin {
                "__popcount__" => BitCount::Ones,
                "__trailing_zeros__" => BitCount::TrailingZeros,
                "__leading_zeros__" => BitCount::LeadingZeros,
                _ => unreachable!(),
            };
            return Ok(ResolvedCall::BuiltinValue(Value::CountBits(
                op,
                Box::new(value),
            )));
        }
        ("contains", [sequence, needle]) => {
            let mut collection = lowered.next().expect("arity checked");
            let mut sought = lowered.next().expect("arity checked");
            collection.infer_vector_type(Type::vector_of(sought.ty(locals)));
            let ty = collection.ty(locals);
            let element = ty.sequence_element().ok_or_else(|| {
                sequence
                    .position()
                    .diagnostic(sources, "'contains' expects a vector or Str")
            })?;
            sought.infer_vector_type(element.clone());
            let needle_type = sought.ty(locals);
            if ty == Type::Str {
                if !matches!(needle_type, Type::Char | Type::Str) {
                    return Err(needle
                        .position()
                        .diagnostic(sources, "string search expects Char or Str"));
                }
            } else if needle_type != element {
                return Err(needle.position().diagnostic(
                    sources,
                    format!("expected {element:?}, got {needle_type:?}"),
                ));
            }
            return Ok(ResolvedCall::BuiltinValue(Value::Contains {
                sequence: Box::new(collection),
                needle: Box::new(sought),
            }));
        }
        ("contains", _) => {
            return Err(error(sources, name, "'contains' expects two arguments"));
        }
        ("assert", [argument]) => {
            let value = lowered.next().expect("arity checked");
            let condition = require_type(
                value,
                Type::Bool,
                locals,
                argument.position(),
                sources,
                "'assert' expects Bool",
            )?;
            return Ok(ResolvedCall::Statement(Box::new(
                super::super::Statement::Assert(
                    condition,
                    name.position,
                    "assertion failed".into(),
                ),
            )));
        }
        ("assert", _) => return Err(error(sources, name, "'assert' expects one argument")),
        ("read_line", []) => {
            return Ok(ResolvedCall::BuiltinValue(Value::ReadLine(name.position)));
        }
        ("read_line", _) => {
            return Err(error(sources, name, "'read_line' expects no arguments"));
        }
        ("__float_from_integer__", [_]) if context.standard_library => {
            let value = lowered.next().expect("arity checked");
            if !matches!(value.ty(locals), Type::Int | Type::Int128) {
                return Err(error(sources, name, "expected an integer"));
            }
            return Ok(ResolvedCall::BuiltinValue(Value::Convert {
                value: Box::new(value),
                result: Type::Float,
                position: name.position,
            }));
        }
        ("Float", []) => return Ok(ResolvedCall::BuiltinValue(Value::Float(0.0))),
        ("Int128", []) => return Ok(ResolvedCall::BuiltinValue(Value::Int128(0))),
        ("Int", []) => return Ok(ResolvedCall::BuiltinValue(Value::Int(0))),
        ("Bool", []) => return Ok(ResolvedCall::BuiltinValue(Value::Bool(false))),
        ("Char", []) => return Ok(ResolvedCall::BuiltinValue(Value::Char(0))),
        ("Str", []) => {
            return Ok(ResolvedCall::BuiltinValue(Value::Str {
                bytes: Vec::new(),
                position: name.position,
            }));
        }
        ("Float" | "Int128" | "Int" | "Char" | "Bool" | "Str", [_]) => {
            let mut value = lowered.next().expect("arity checked");
            if builtin == "Str" {
                value.infer_vector_type(Type::vector_of(Type::Char));
            }
            let source = value.ty(locals);
            if builtin == "Bool"
                && matches!(source, Type::Unit | Type::Record { .. } | Type::Enum(_))
            {
                return Ok(ResolvedCall::BuiltinValue(truth(
                    value,
                    locals,
                    &arguments[0],
                    context,
                )?));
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
                    return Ok(ResolvedCall::BuiltinValue(truth(
                        value,
                        locals,
                        &arguments[0],
                        context,
                    )?));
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
            return Ok(ResolvedCall::BuiltinValue(converted));
        }
        ("Float" | "Int128" | "Int" | "Char" | "Bool" | "Str", _) => {
            return Err(error(
                sources,
                name,
                format!("'{}' expects zero or one argument", name.text),
            ));
        }
        ("push" | "push_back", [target, value]) => {
            let vector = sequence_target(target, lowered.next().unwrap(), locals, context, true)?;
            let ty = vector
                .ty
                .sequence_element()
                .expect("validated sequence target");
            let mut lowered = lowered.next().expect("arity checked");
            lowered.infer_vector_type(ty.clone());
            let value = require_type(
                lowered,
                ty.clone(),
                locals,
                value.position(),
                sources,
                &format!("expected {ty:?}"),
            )?;
            return Ok(ResolvedCall::Statement(Box::new(
                super::super::Statement::Push {
                    vector,
                    value,
                    position: name.position,
                },
            )));
        }
        ("pop" | "pop_back", [target]) => {
            let vector = sequence_target(target, lowered.next().unwrap(), locals, context, false)?;
            return Ok(ResolvedCall::BuiltinValue(Value::Pop {
                vector,
                position: name.position,
            }));
        }
        ("push" | "push_back", _) => {
            return Err(error(
                sources,
                name,
                format!("'{}' expects two arguments", name.text),
            ));
        }
        ("pop" | "pop_back", _) => {
            return Err(error(
                sources,
                name,
                format!("'{}' expects one argument", name.text),
            ));
        }
        _ => {}
    }
    let mut declarations = context.signatures.named(name);
    let first = declarations
        .next()
        .ok_or_else(|| error(sources, name, format!("undefined function '{}'", name.text)))?;
    if first.concrete() && declarations.next().is_none() {
        // Keep the positional diagnostic for existing callers. A keyword-only
        // parameter can never be supplied by an extra positional argument.
        let order = match first.argument_order(arguments.len(), &[]) {
            Ok(order) => order,
            Err(_) if first.function.parameters.iter().any(|p| p.named) => {
                return Err(error(
                    sources,
                    name,
                    format!("no matching overload of '{}'", name.text),
                ));
            }
            Err(_) => (0..first.parameters.len()).collect(),
        };
        let signature =
            context
                .signatures
                .instantiate(first, vec![], order, name.position, sources)?;
        return bind_call(expression, &signature, lowered.collect(), locals, context);
    }
    let types =
        diagnostics::argument_type_names(argument_types.iter().map(|arg| arg.ty.clone()), sources);
    Err(no_match(format!(
        "no matching overload of '{}' for ({types})",
        name.text
    )))
}
