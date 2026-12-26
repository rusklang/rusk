mod arguments;
pub(super) mod associated;
pub(super) use associated::qualified;
mod builtins;
pub(super) mod callable;
mod diagnostics;
mod hashing;
pub(super) use hashing::derive as derive_hash;
mod indexing;
mod inference;
pub(super) mod iterators;
mod operators;
mod output;
pub(super) mod overload;
pub(super) use output::{output_value, writer};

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
pub(super) use arguments::{SequenceSite, bind_arguments, reference, reference_argument};

pub(super) use builtins::adapter;
pub(super) use indexing::{
    bind_index_method, dispatch as index_dispatch, index_method, store_hint,
};
use inference::{accepts_hint, parameter_hints};
pub(super) use inference::{argument_hints, known_argument_type};
pub(super) use operators::{
    binary_method, builtin_update, check_operands, compound_hook, trait_operator,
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
    let nested;
    let context = if expression.method
        && matches!(arguments.first(),Some(ast::Expression::Name(n)) if n.text=="self")
        && let Some(scope) = default_scope(name, context)
    {
        nested = scope;
        &Lowering {
            dispatch: &nested,
            ..context.clone()
        }
    } else {
        context
    };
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
        let value = if let ast::Expression::Lambda {
            position,
            parameters: ast::LambdaParameters::Inferred(names),
            body,
        } = argument
        {
            let types = iterators::callback_parameters(expression, &values, locals, context)
                .ok_or_else(|| {
                    position.diagnostic(
                        sources,
                        format!(
                            "cannot infer lambda parameters for '{}'; add type annotations",
                            name.text
                        ),
                    )
                })?;
            super::lambdas::lower(
                *position,
                super::lambdas::Parameters::Inferred(names, &types),
                body,
                bindings,
                locals,
                context,
            )?
        } else {
            lower_expected(argument, bindings, locals, context, hint)?
        };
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
    let lookup = if expression.method {
        overload::Lookup::Method
    } else {
        overload::Lookup::Free
    };
    let operation = match inference::lookup(
        name,
        expression.method,
        &expression.keywords,
        &types,
        &explicit,
        expected.as_ref(),
        context,
    )? {
        inference::Lookup::Selected(sig) => {
            return bind_call(expression, &sig, values, locals, context);
        }
        inference::Lookup::Choices(choices) => Some(callable::Operation::Bound(choices)),
        inference::Lookup::Open
            if overload::depends_on_result(
                (name, lookup),
                &expression.keywords,
                &types,
                &explicit,
                context,
            ) =>
        {
            Some(
                if expression.keywords.is_empty()
                    && matches!(
                        (name.text.as_str(), arguments.len()),
                        ("push" | "push_back", 2) | ("pop" | "pop_back", 1)
                    )
                {
                    callable::Operation::Sequence(
                        lookup,
                        std::rc::Rc::new(SequenceSite::new(&arguments[0])),
                    )
                } else {
                    callable::Operation::Named(lookup)
                },
            )
        }
        _ => None,
    };
    if let Some(operation) = operation {
        let request =
            callable::Invocation::new(operation, name, arguments, &values, locals, expected)
                .with_call(&expression.keywords, &explicit);
        return Ok(ResolvedCall::BuiltinValue(
            request.delay(None, values, context),
        ));
    }
    match overload::resolve_call(
        (name, lookup),
        Some(name),
        &expression.keywords,
        &types,
        &explicit,
        expected.clone(),
        context,
    )? {
        overload::Resolution::Function(signature, adapter) => {
            if adapter.is_some() {
                iterators::check_callback(adapter, expression, &values, locals, context)?;
            }
            return bind_call(expression, &signature, values, locals, context);
        }
        overload::Resolution::NativeLength => {
            return Ok(ResolvedCall::BuiltinValue(Value::Length(Box::new(
                values.remove(0),
            ))));
        }
        overload::Resolution::Fallback => {
            // A mismatched map callback may prevent inference of the output
            // type itself. Preserve the argument diagnostic in that case.
            if name.text == "map" {
                iterators::check_callback(None, expression, &values, locals, context)?;
            }
        }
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

fn default_scope(
    name: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Option<super::contracts::Dispatch> {
    // Calls on Self in a default body use the implementing trait even if
    // the concrete receiver has an unrelated inherent method of that name.
    let target = context.default_impl?;
    let dispatch = super::contracts::Dispatch::from([(name.position, target.clone())]);
    context
        .signatures
        .associated(&name.text)
        .any(|(d, _)| context.signatures.accepts(&dispatch, name, d.index))
        .then_some(dispatch)
}
