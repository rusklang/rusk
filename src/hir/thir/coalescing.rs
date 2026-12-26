use super::{Lowering, calls, lower_expected, require_type};
use crate::hooks;
use crate::{
    hir::{Argument, Call, LocalId, Type, Value},
    source::Position,
    syntax::ast::{Expression, Lexeme},
};
use std::collections::HashMap;

pub(super) fn lower(
    position: Position,
    operand: &Expression,
    fallback: &Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
    expected: Option<Type>,
) -> Result<Value, String> {
    let name = |text: &str| Lexeme {
        text: text.into(),
        position,
    };
    let expected = expected.or_else(|| {
        if matches!(operand, Expression::Name(id) if id.text == "None" && !bindings.contains_key("None")) {
            calls::known_argument_type(fallback, bindings, locals)
        } else {
            None
        }
    });
    let (_, hints) = calls::argument_hints(
        (&name(hooks::COALESCE_VALUE), &[]),
        std::slice::from_ref(operand),
        bindings,
        locals,
        &[],
        expected.clone(),
        context,
    );
    let hint = operand_hint(
        operand,
        hints.into_iter().next().flatten(),
        expected.clone(),
        bindings,
        locals,
        context,
    );
    let subject = lower_expected(operand, bindings, locals, context, hint)?;
    let (local, initializer) = match subject {
        Value::Local(local, _) if matches!(operand, Expression::Name(_)) => (local, None),
        value => {
            let local = LocalId(locals.len());
            locals.push(value.ty(locals));
            (local, Some(value))
        }
    };
    let hook = |text: &str, builtin: OptionOperation, expected| -> Result<Value, String> {
        let name = name(text);
        let argument = Value::Local(local, Some(operand.position()));
        let ty = argument.ty(locals);
        if ty.delayed() {
            let values = vec![argument];
            return Ok(calls::callable::Invocation::new(
                calls::callable::Operation::Named(calls::overload::Lookup::Free),
                &name,
                [operand],
                &values,
                locals,
                expected,
            )
            .delay(None, values, context));
        }
        let types = [super::generics::ArgumentType::known(ty.clone())];
        if let Some(signature) = calls::resolve_overload(&name, &types, &[], expected, context)? {
            let arg = if signature.parameters[0].1 {
                // Check the source value before it was saved in a temporary:
                // the unbound name None is a constructor, not a ref argument.
                Argument::Ref(calls::reference_argument(
                    operand,
                    initializer.as_ref().unwrap_or(&argument),
                    text,
                    0,
                    &mut Default::default(),
                    context.sources,
                )?)
            } else {
                Argument::Value(argument)
            };
            let call = Call {
                position,
                receiver: None,
                function: signature.id,
                arguments: vec![arg],
            };
            let result = signature.result.clone().ok_or_else(|| {
                position.diagnostic(context.sources, format!("'{text}' does not return a value"))
            })?;
            return Ok(Value::Call { call, result });
        }
        let element = ty.option_element().ok_or_else(|| {
            position.diagnostic(
                context.sources,
                if context.signatures.contracts.checking() {
                    format!("operator '??': no matching overload of '{text}' for {ty:?}")
                } else {
                    format!("expected an Option operand or a '{text}' implementation for {ty:?}")
                },
            )
        })?;
        Ok(builtin.lower(position, argument, element))
    };
    let test = hook(
        hooks::COALESCE_TEST,
        OptionOperation::IsSome,
        Some(Type::Bool),
    )?;
    let present = hook(hooks::COALESCE_VALUE, OptionOperation::Unwrap, expected)?;
    let test = require_type(
        test,
        Type::Bool,
        locals,
        position,
        context,
        "'__coalesce_test__' must return Bool",
    )?;
    let result = present.ty(locals);
    let mut alternative =
        lower_expected(fallback, bindings, locals, context, Some(result.clone()))?;
    alternative.infer_vector_type(result.clone());
    let alternative = require_type(
        alternative,
        result.clone(),
        locals,
        fallback.position(),
        context,
        "incompatible Option fallback",
    )?;
    let body = Value::If {
        condition: Box::new(test),
        then_value: Box::new(present),
        else_value: Box::new(alternative),
        result,
    };
    Ok(match initializer {
        Some(value) => Value::WithLocal {
            local,
            value: Box::new(value),
            body: Box::new(body),
        },
        None => body,
    })
}

// Keep Option constructors contextual even when unrelated user types implement
// the protocol. A known payload or an Option-specific overload takes priority
// over the result hint: an overload can change the type returned by unwrap.
pub(super) fn operand_hint(
    operand: &Expression,
    candidate: Option<Type>,
    element: Option<Type>,
    bindings: &HashMap<&str, LocalId>,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Option<Type> {
    let is_option = match operand {
        Expression::Name(name) => name.text == "None" && !bindings.contains_key("None"),
        Expression::Call(call) => {
            let mut declarations = context
                .signatures
                .named(&call.name, context.sources)
                .peekable();
            if declarations.peek().is_some() {
                declarations.all(|d| d.returns_option())
            } else {
                if call.name.text == "Some"
                    && let [payload] = call.arguments.as_slice()
                    && let Some(ty) = calls::known_argument_type(payload, bindings, locals)
                {
                    return Some(Type::option_of(ty));
                }
                is_constructor(&call.name.text)
            }
        }
        _ => false,
    };
    candidate
        .filter(|ty| !is_option || ty.option_element().is_some())
        .or_else(|| element.map(Type::option_of))
}

pub(super) fn is_constructor(name: &str) -> bool {
    matches!(name, "Some" | "None" | "Option" | "try_read")
}

#[derive(Clone, Copy)]
pub(super) enum OptionOperation {
    IsSome,
    IsNone,
    Unwrap,
}

impl OptionOperation {
    pub(super) fn named(name: &str) -> Option<Self> {
        match name {
            "is_some" | hooks::COALESCE_TEST => Some(Self::IsSome),
            "is_none" => Some(Self::IsNone),
            "unwrap" | hooks::UNWRAP | hooks::COALESCE_VALUE => Some(Self::Unwrap),
            _ => None,
        }
    }

    pub(super) fn lower(self, position: Position, value: Value, element: Type) -> Value {
        let option = Box::new(value);
        let op = match self {
            Self::Unwrap => {
                return Value::Unwrap {
                    element,
                    option,
                    position,
                };
            }
            Self::IsNone => crate::hir::ComparisonOp::Equal,
            Self::IsSome => crate::hir::ComparisonOp::NotEqual,
        };
        Value::Compare {
            op: crate::hir::Relation::Native(op),
            left: Box::new(Value::Length(option)),
            right: Box::new(Value::Int(0)),
            rest: Vec::new(),
        }
    }
}
