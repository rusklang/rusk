use crate::hooks;
mod arguments;
mod associated;
pub(super) use associated::qualified;
mod builtins;
mod callable;
mod diagnostics;
mod hashing;
pub(super) use hashing::derive as derive_hash;
mod indexing;
mod inference;
mod iterators;
mod operators;
mod overload;

use super::coalescing::OptionOperation;
use super::functions::Signature;
use super::generics::ArgumentType;
use super::{Lowering, error, lower_expected, require_type, truth};
use crate::hir::types::GenericArgument;
use crate::{
    hir::{Argument, Call, ComparisonOp, LocalId, Type, Value},
    source::SourceFiles,
    syntax::ast,
};
use std::collections::{HashMap, HashSet};

use arguments::bind_call;
pub(super) use arguments::{bind_arguments, reference_argument, sequence_target};

pub(super) use indexing::{bind_index_hook, index_hook};
use inference::{accepts_hint, parameter_hints};
pub(super) use inference::{argument_hints, known_argument_type};
pub(super) use operators::{
    MutationHook, bind_operator, builtin_update, compound_hook, operator_hook, trait_operator,
};
pub(super) use overload::{resolve_at, resolve_overload};

pub(super) enum ResolvedCall {
    BuiltinValue(Value),
    Statement(Box<super::Statement>),
    Function { call: Call, result: Option<Type> },
}

pub(super) fn lower_call(
    expression: &ast::Call,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
    expected: Option<Type>,
) -> Result<ResolvedCall, String> {
    let ast::Call {
        name, arguments, ..
    } = expression;
    let sources = context.sources;
    let explicit = expression
        .type_arguments
        .iter()
        .map(|ty| super::generics::resolve_argument(ty, context.types, sources))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(expr) = &expression.callee {
        let receiver = super::lower_expression(expr, bindings, locals, context)?;
        let ty = receiver.ty(locals);
        let callee = callable::Callee::resolve(&ty, context).ok_or_else(|| {
            error(
                sources,
                name,
                format!("value of type {ty:?} is not callable"),
            )
        })?;
        return callee.invoke(
            receiver,
            callable::Site {
                keywords: &expression.keywords,
                name,
                arguments,
                explicit: &explicit,
                expected,
            },
            callable::Inputs::Source(bindings),
            locals,
            context,
        );
    }
    // A local function value can use dot syntax as a free function.
    // Preserve receiver-method priority when both forms are in scope.
    if (!expression.method || context.signatures.methods(name).next().is_none())
        && let Some(&id) = bindings.get(name.text.as_str())
        && let Some(callee) = callable::Callee::resolve(&locals[id.0], context)
    {
        return callee.invoke(
            super::lambdas::local(id, name.position, context),
            callable::Site {
                keywords: &expression.keywords,
                name,
                arguments,
                explicit: &explicit,
                expected,
            },
            callable::Inputs::Source(bindings),
            locals,
            context,
        );
    }
    if !expression.method && bindings.contains_key(name.text.as_str()) {
        return Err(error(
            sources,
            name,
            format!("variable '{}' is not callable", name.text),
        ));
    }
    let (_, mut hints) = argument_hints(
        (name, &expression.keywords),
        arguments,
        bindings,
        locals,
        &explicit,
        expected.clone(),
        context,
    );
    let explicit_element = explicit.first().and_then(GenericArgument::ty);
    let element_hint = explicit_element
        .cloned()
        .or_else(|| expected.as_ref().and_then(Type::option_element));
    if let [argument] = arguments.as_slice() {
        let hint = &mut hints[0];
        if name.text == "Some" && hint.is_none() {
            *hint = element_hint.clone();
        } else if let Some(operation) = OptionOperation::named(&name.text) {
            let element = match operation {
                OptionOperation::IsSome | OptionOperation::IsNone => explicit_element,
                OptionOperation::Unwrap => explicit_element.or(expected.as_ref()),
            };
            *hint = super::coalescing::operand_hint(
                argument,
                hint.take(),
                element.cloned(),
                bindings,
                locals,
                context,
            );
        }
    }
    let mut values = Vec::with_capacity(arguments.len());
    for (i, (argument, hint)) in arguments.iter().zip(hints).enumerate() {
        let value = lower_expected(argument, bindings, locals, context, hint)?;
        if expression.method
            && i == 0
            && let Ok((index, ty)) = super::records::field(&value.ty(locals), name, context)
            && let Some(callee) = callable::Callee::resolve(&ty, context)
        {
            let receiver = Value::Field {
                receiver: Box::new(value),
                index,
                ty,
            };
            return callee.invoke(
                receiver,
                callable::Site {
                    keywords: &expression.keywords,
                    name,
                    arguments: &arguments[1..],
                    explicit: &explicit,
                    expected,
                },
                callable::Inputs::Source(bindings),
                locals,
                context,
            );
        }
        values.push(value);
    }
    if context.standard_library && name.text == "__require__" {
        let [condition, Value::Str { bytes, .. }] = &values[..] else {
            return Err(error(
                sources,
                name,
                "library check expects a Bool and a literal diagnostic",
            ));
        };
        if condition.ty(locals) != Type::Bool || !explicit.is_empty() {
            return Err(error(sources, name, "invalid library check"));
        }
        let message = String::from_utf8(bytes.clone()).expect("ASCII Rusk literal");
        return Ok(ResolvedCall::Statement(Box::new(super::Statement::Assert(
            values.remove(0),
            name.position,
            message,
        ))));
    }
    let types: Vec<_> = values
        .iter()
        .map(|value| ArgumentType::from_value(value, locals))
        .collect();
    if let Some(signature) = overload::resolve_call(
        (name, expression.method),
        Some(name),
        &expression.keywords,
        &types,
        &explicit,
        expected.clone(),
        context,
    )? {
        return bind_call(expression, &signature, values, locals, context);
    }

    // A same-named method on another type must not hide a local callback.
    // Reuse already lowered arguments, including mutations and captures.
    if expression.method
        && let Some(&id) = bindings.get(name.text.as_str())
        && let Some(callee) = callable::Callee::resolve(&locals[id.0], context)
    {
        return callee.invoke(
            super::lambdas::local(id, name.position, context),
            callable::Site {
                keywords: &expression.keywords,
                name,
                arguments,
                explicit: &explicit,
                expected,
            },
            callable::Inputs::Lowered(values),
            locals,
            context,
        );
    }

    // Keep explicit conversions separate from zero-argument Default construction.
    if !values.is_empty()
        && !expression.method
        && explicit.is_empty()
        && let Some(ty) = context
            .types
            .get(name.text.as_str())
            .and_then(super::generics::TypeBinding::parameter)
        && let Some(concrete) = (match ty {
            Type::Record { definition, .. } => Some(definition.name.as_str()),
            Type::Enum(definition) => Some(definition.name.as_str()),
            Type::Unit => Some("Unit"),
            _ => None,
        })
    {
        let constructor = ast::Lexeme {
            text: concrete.into(),
            position: name.position,
        };
        if let Some(signature) = resolve_at(
            &constructor,
            Some(name),
            &expression.keywords,
            &types,
            &[],
            Some(ty.clone()),
            context,
        )? && signature.result.as_ref() == Some(ty)
        {
            return bind_call(expression, &signature, values, locals, context);
        }
    }
    builtins::resolve(
        expression,
        builtins::CallTypes {
            explicit: &explicit,
            arguments: &types,
            expected,
            element_hint,
        },
        values,
        locals,
        context,
    )
}

pub(super) fn output_value(
    expression: &ast::Expression,
    value: Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<crate::hir::OutputValue, String> {
    use crate::hir::OutputValue;
    let ty = value.ty(locals);
    if ty.has_builtin_writer() {
        return Ok(OutputValue {
            value,
            writer: None,
        });
    }
    let name = ast::Lexeme {
        text: hooks::WRITE.into(),
        position: expression.position(),
    };
    let signature = resolve_overload(
        &name,
        &[ArgumentType::known(ty.clone())],
        &[],
        None,
        context,
    )?
    .ok_or_else(|| {
        error(
            context.sources,
            &name,
            format!("no output writer for {ty:?}"),
        )
    })?;
    if !matches!(signature.result, None | Some(Type::Unit)) {
        return Err(error(
            context.sources,
            &name,
            "'__write__' must return Unit",
        ));
    }
    let by_ref = signature.parameters[0].1;
    if by_ref
        && !matches!(
            (expression, &value),
            (ast::Expression::Name(_), Value::Local(_, _))
        )
    {
        return Err(error(
            context.sources,
            &name,
            "ref output writer requires a variable",
        ));
    }
    Ok(OutputValue {
        value,
        writer: Some((signature.id, by_ref, expression.position())),
    })
}
