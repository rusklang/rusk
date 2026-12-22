use super::{ArgumentType, Lowering, error, resolve_overload};
use crate::hooks;
use crate::{
    hir::{Argument, Call, FunctionId, LocalId, Match, MatchArm, Pattern, Statement, Type, Value},
    syntax::ast::Lexeme,
    types::RecordAccess,
};

// Specializing this helper checks the key even for containers that stay empty.
// Recursive fields go through a named specialization rather than expanding
// their entire layout into a single expression.
pub(super) fn field_function(
    ty: &Type,
    site: &Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<FunctionId, String> {
    let hash = Lexeme {
        text: "hash".into(),
        position: site.position,
    };
    let position = context
        .signatures
        .named(&hash)
        .map(|d| d.function.name.position)
        .find(|p| context.sources.is_library(p.file))
        .ok_or_else(|| error(context.sources, site, "missing standard hash function"))?;
    let helper = Lexeme {
        text: "hash_field".into(),
        position,
    };
    let args = [
        ArgumentType::known(Type::Int),
        ArgumentType::known(ty.clone()),
    ];
    let signature = resolve_overload(&helper, &args, &[], Some(Type::Int), context)?
        .ok_or_else(|| error(context.sources, site, "missing hash field operation"))?;
    Ok(signature.id)
}

pub(super) fn derive(
    value: Value,
    site: &Lexeme,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let ty = value.ty(locals);
    let position = site.position;
    let eq = Lexeme {
        text: hooks::EQUAL.into(),
        position,
    };
    let args = [
        ArgumentType::known(ty.clone()),
        ArgumentType::known(ty.clone()),
    ];
    let method = Lexeme {
        text: "eq".into(),
        position,
    };
    if context
        .signatures
        .explicit_method("PartialEq", &method, &args, context.sources)?
        .is_some()
    {
        return Err(error(
            context.sources,
            site,
            format!("custom PartialEq for {ty:?} requires __hash__"),
        ));
    }
    if resolve_overload(&eq, &args, &[], Some(Type::Bool), context)?.is_some() {
        return Err(error(
            context.sources,
            site,
            format!("custom __eq__ for {ty:?} requires __hash__"),
        ));
    }
    if let Type::Enum(kind) = &ty {
        let arms = (0..kind.variants.len())
            .map(|index| MatchArm {
                pattern: Pattern::Literal(Box::new(Value::Variant {
                    kind: kind.clone(),
                    index,
                })),
                guard: None,
                body: Value::Int(index as i64),
            })
            .collect();
        return Ok(Value::Match {
            branches: Match {
                subject: Box::new(value),
                arms,
            },
            result: Type::Int,
        });
    }
    let Type::Record {
        definition,
        arguments,
    } = &ty
    else {
        unreachable!()
    };
    if definition.access != RecordAccess::Public {
        return Err(error(
            context.sources,
            site,
            format!("no __hash__ for {ty:?}"),
        ));
    }
    let bindings: Vec<_> = arguments.iter().cloned().map(Some).collect();
    let fields: Vec<_> = context.records.borrow()[definition.id]
        .iter()
        .map(|(_, pattern)| pattern.substitute(&bindings).expect("concrete field type"))
        .collect();
    let combine = |state: Value, item: Value, field: &Type| -> Result<Value, String> {
        Ok(Value::Call {
            call: Call {
                position,
                receiver: None,
                function: field_function(field, site, context)?,
                arguments: vec![Argument::Value(state), Argument::Value(item)],
            },
            result: Type::Int,
        })
    };
    if !definition.variants.is_empty() {
        let mut arms = Vec::new();
        for (index, field) in fields.into_iter().enumerate() {
            let element = field.option_element().expect("variant payload");
            let tag = Value::Int(index as i64);
            let (inner, body) = if element == Type::Unit {
                (Pattern::Wildcard, tag)
            } else {
                let id = LocalId(locals.len());
                locals.push(element.clone());
                (
                    Pattern::Bind(id),
                    combine(tag, Value::Local(id, None), &element)?,
                )
            };
            arms.push(MatchArm {
                pattern: Pattern::Variant {
                    index,
                    element,
                    inner: Box::new(inner),
                },
                guard: None,
                body,
            });
        }
        return Ok(Value::Match {
            branches: Match {
                subject: Box::new(value),
                arms,
            },
            result: Type::Int,
        });
    }
    let root = LocalId(locals.len());
    locals.push(ty);
    let state = LocalId(locals.len());
    locals.push(Type::Int);
    let mut statements = vec![
        Statement::Assign {
            destination: root,
            value,
        },
        Statement::Assign {
            destination: state,
            value: Value::Int(0),
        },
    ];
    for (index, field) in fields.into_iter().enumerate() {
        let item = Value::Field {
            receiver: Box::new(Value::Local(root, None)),
            index,
            ty: field.clone(),
        };
        statements.push(Statement::Assign {
            destination: state,
            value: combine(Value::Local(state, None), item, &field)?,
        });
    }
    Ok(Value::Block {
        statements,
        tail: Box::new(Value::Local(state, None)),
    })
}
