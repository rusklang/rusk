use super::calls::associated::{self, Lookup};
use super::{Lowering, calls::resolve_overload};
use super::{functions::Signature, generics::ArgumentType};
use crate::{
    hir::{LocalId, Reader, Type, Value},
    source::Position,
    syntax::ast::{self, Lexeme},
};

pub(super) fn resolve(
    ty: &Type,
    position: Position,
    context: &Lowering<'_, '_>,
) -> Result<Reader, String> {
    if *ty == Type::Float {
        let parser = Lexeme {
            text: "Float".into(),
            position,
        };
        let arguments = [super::generics::ArgumentType::known(Type::Str)];
        let signature = resolve_overload(&parser, &arguments, &[], Some(Type::Float), context)?
            .expect("built-in floating point parser");
        return Ok(Reader::Float(signature.id));
    }
    match ty {
        Type::Int | Type::Int128 | Type::Bool | Type::Str | Type::Char => Ok(Reader::Token),
        Type::Tuple(items) => Ok(Reader::Tuple(
            items
                .iter()
                .map(|field| Ok((field.clone(), resolve(field, position, context)?)))
                .collect::<Result<_, String>>()?,
        )),
        _ => {
            let name = Lexeme {
                text: "read".into(),
                position,
            };
            let missing =
                || position.diagnostic(context.sources, format!("no input reader for {ty:?}"));
            context
                .signatures
                .contracts
                .require("Readable", ty, &name, context.sources)
                .map_err(|why| format!("{why}\n{}", missing()))?;
            let target = context
                .signatures
                .contracts
                .trait_id("Readable")
                .map(super::contracts::Target::Trait);
            if let Some(sig) = context.signatures.bound_method(
                super::contracts::Request {
                    receiver: ty,
                    name: &name,
                    method: false,
                    target: target.as_ref(),
                    keywords: &[],
                    values: &[],
                    explicit: &[],
                    expected: Some(ty),
                },
                context.sources,
            )? {
                return Ok(Reader::Function {
                    id: sig.id,
                    dimensions: 0,
                });
            }
            let choices = associated::choices(ty, &name, 0, &[], Lookup::Reader, context)?
                .ok_or_else(missing)?;
            let signature = select_reader(choices, ty, &name, &[], context)?;
            Ok(Reader::Function {
                id: signature.id,
                dimensions: 0,
            })
        }
    }
}

fn select_reader(
    choices: associated::Choices<'_>,
    ty: &Type,
    name: &Lexeme,
    types: &[ArgumentType],
    context: &Lowering<'_, '_>,
) -> Result<std::rc::Rc<Signature>, String> {
    let signature = associated::select(choices, ty, name, types, Some(ty.clone()), context)?;
    if signature.result.as_ref() != Some(ty) {
        return Err(super::error(
            context.sources,
            name,
            format!("input reader for {ty:?} must return {ty:?}"),
        ));
    }
    Ok(signature)
}

pub(super) enum Input {
    Call(Value),
    Tokens { reader: Reader, lengths: Vec<Value> },
}

pub(super) fn lower_input(
    input: &ast::InputBinding,
    ty: &Type,
    bindings: &std::collections::HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Input, String> {
    let sources = context.sources;
    let position = input.name.position;
    let name = Lexeme {
        text: "read".into(),
        position,
    };
    let choices = if input.lengths.is_empty() {
        Vec::new()
    } else {
        associated::choices(
            ty,
            &name,
            input.lengths.len(),
            &input.keywords,
            Lookup::Reader,
            context,
        )?
        .unwrap_or_default()
    };
    let mut values = Vec::new();
    for (i, arg) in input.lengths.iter().enumerate() {
        let hint = match choices.as_slice() {
            [(d, initial, order)] => d.parameters[order[i]].0.substitute(initial),
            _ => None,
        };
        values.push(super::lower_expected(arg, bindings, locals, context, hint)?);
    }
    let types = values
        .iter()
        .map(|v| ArgumentType::from_value(v, locals))
        .collect::<Vec<_>>();
    if !choices.is_empty() {
        let signature = select_reader(choices, ty, &name, &types, context)?;
        let call = super::calls::bind_arguments(
            &name,
            input.lengths.iter(),
            &signature,
            values,
            locals,
            context,
        )?;
        return Ok(Input::Call(Value::Call {
            call,
            result: ty.clone(),
        }));
    }
    if let Some(key) = input.keywords.first() {
        return Err(super::error(
            sources,
            key,
            format!("no input reader matches named argument '{}'", key.text),
        ));
    }
    let reader = array_reader(input, ty, &name, &types, context)?;
    let lengths = values
        .into_iter()
        .zip(&input.lengths)
        .map(|(value, arg)| {
            super::require_type(
                value,
                Type::Int,
                locals,
                arg.position(),
                sources,
                "expected Int",
            )
        })
        .collect::<Result<_, _>>()?;
    Ok(Input::Tokens { reader, lengths })
}

fn array_reader(
    input: &ast::InputBinding,
    ty: &Type,
    name: &Lexeme,
    types: &[super::generics::ArgumentType],
    context: &Lowering<'_, '_>,
) -> Result<Reader, String> {
    let sources = context.sources;
    let position = name.position;
    // Each built-in vector layer consumes one length. The first matching
    // user reader handles the entire remaining row, once per outer element.
    let mut row = ty;
    for depth in 1..=types.len() {
        let Type::Vector(element) = row else { break };
        row = element;
        let remaining = &types[depth..];
        if remaining.is_empty() {
            break;
        }
        if let Some(choices) =
            associated::choices(row, name, remaining.len(), &[], Lookup::Reader, context)?
            && !choices.is_empty()
        {
            let signature = select_reader(choices, row, name, remaining, context)?;
            if signature.parameters.len() != remaining.len() {
                return Err(
                    position.diagnostic(sources, "nested input requires all reader arguments")
                );
            }
            if signature.parameters.iter().any(|(_, by_ref)| *by_ref) {
                return Err(
                    position.diagnostic(sources, "nested input lengths must be passed by value")
                );
            }
            return Ok(Reader::Function {
                id: signature.id,
                dimensions: remaining.len(),
            });
        }
    }
    let item = ty
        .input_element()
        .ok_or_else(|| position.diagnostic(sources, format!("no input reader for {ty:?}")))?;
    let reader = resolve(item, position, context)?;
    let depth = ty.input_depth();
    if input.lengths.len() != depth {
        if input.lengths.is_empty() {
            return Err(super::error(
                sources,
                &input.name,
                "array input requires a length",
            ));
        }
        if depth == 0 {
            return Err(input.lengths[0]
                .position()
                .diagnostic(sources, "scalar input cannot specify a length"));
        }
        return Err(super::error(
            sources,
            &input.name,
            format!("array input requires {depth} lengths"),
        ));
    }
    Ok(reader)
}
