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
    let Some(vector) = vector_type(expected, context.sources) else {
        return Ok(None);
    };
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
    let signature = Literal::new(position, &value).constructor(expected, vector, context)?;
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

// An opaque callback result can supply the array type only during
// specialization. The same hooks and constructor apply in either phase.
pub(super) fn vector_type(expected: &Type, sources: &SourceFiles) -> Option<Type> {
    use crate::hooks::RecordHook;
    let Type::Record {
        definition,
        arguments,
    } = expected
    else {
        return None;
    };
    match (definition.hook(sources), arguments.as_ref()) {
        (
            Some(RecordHook::StaticArray),
            [GenericArgument::Type(t), GenericArgument::Constant(_)],
        )
        | (Some(RecordHook::Array), [GenericArgument::Type(t)]) => Some(Type::vector_of(t.clone())),
        _ => None,
    }
}

#[derive(Clone)]
pub(super) struct Literal {
    pub(super) position: crate::source::Position,
    pub(super) length: Option<Constant>,
}

impl Literal {
    pub(super) fn new(position: crate::source::Position, value: &Value) -> Self {
        let length = match value {
            Value::Vector { elements, .. } => Some(Constant::Int(elements.len() as i64)),
            Value::RepeatVector { length, .. } => match length.as_ref() {
                Value::Int(n) => Some(Constant::Int(*n)),
                Value::Constant(n) => Some(n.clone()),
                _ => None,
            },
            _ => None,
        };
        Self { position, length }
    }

    pub(super) fn constructor(
        self,
        expected: &Type,
        vector: Type,
        context: &Lowering<'_, '_>,
    ) -> Result<std::rc::Rc<functions::Signature>, String> {
        let Self { position, length } = self;
        let Type::Record {
            definition,
            arguments,
        } = expected
        else {
            unreachable!()
        };
        let size = match arguments.as_ref() {
            [_, GenericArgument::Constant(n)] => Some(n),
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
        calls::overload::resolve_call(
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
        })
    }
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
