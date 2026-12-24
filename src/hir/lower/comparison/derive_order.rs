//! Lexicographic derives short-circuit on the first unequal or unordered
//! field. Each field goes through a normal static trait specialization.
use super::*;
use crate::hir::{Argument, Call, Pattern, Statement};

use super::aggregate::{arm, branch, local};
pub(in crate::hir::lower) fn derive_order(
    method: &ast::Lexeme,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Vec<Statement>, String> {
    let partial = method.text == "partial_cmp";
    let provider = if partial { "PartialOrd" } else { "Ord" };
    let position = method.position;
    let result = if partial {
        Type::option_of(context.ordering.clone())
    } else {
        context.ordering.clone()
    };
    let Type::Enum(ordering) = context.ordering else {
        return Err(error(context.sources, method, "missing Ordering enum"));
    };
    let equal_tag = || Value::Variant {
        kind: ordering.clone(),
        index: 1,
    };
    let equal = || {
        if partial {
            Value::Optional {
                element: context.ordering.clone(),
                value: Some(Box::new(equal_tag())),
                position,
            }
        } else {
            equal_tag()
        }
    };
    let compare = |ty: &Type, a: Value, b: Value| -> Result<Value, String> {
        let args = [
            ArgumentType::known(ty.clone()),
            ArgumentType::known(ty.clone()),
        ];
        let signature = context
            .signatures
            .trait_method(provider, true, method, &args, context.sources)?
            .ok_or_else(|| {
                error(
                    context.sources,
                    method,
                    format!("cannot derive {provider}: {ty:?} has no {}", method.text),
                )
            })?;
        Ok(Value::Call {
            call: Call {
                position,
                receiver: None,
                function: signature.id,
                arguments: vec![Argument::Value(a), Argument::Value(b)],
            },
            result: result.clone(),
        })
    };
    let mut statements = Vec::new();
    let temp = LocalId(locals.len());
    locals.push(result.clone());
    let mut step = |value| {
        statements.push(Statement::Assign {
            destination: temp,
            value,
        });
        let tag = Pattern::Literal(Box::new(equal_tag()));
        statements.push(Statement::If {
            condition: Value::Matches {
                subject: Box::new(local(temp.0)),
                pattern: if partial {
                    Pattern::Some(Box::new(tag))
                } else {
                    tag
                },
            },
            then_block: vec![],
            else_block: vec![Statement::Return(Some(local(temp.0)))],
        });
    };
    let tail = match &locals[0] {
        Type::Enum(kind) => {
            let tag = |id| {
                branch(
                    id,
                    (0..kind.variants.len())
                        .map(|index| {
                            arm(
                                Pattern::Literal(Box::new(Value::Variant {
                                    kind: kind.clone(),
                                    index,
                                })),
                                Value::Int(index as i64),
                            )
                        })
                        .collect(),
                    Type::Int,
                )
            };
            compare(&Type::Int, tag(0), tag(1))?
        }
        Type::Record { definition, .. } => {
            let fields =
                super::super::records::concrete_layout(&context.records.borrow(), &locals[0]);
            if definition.variants.is_empty() {
                for (index, field) in fields.iter().enumerate() {
                    let get = |id| Value::Field {
                        receiver: Box::new(local(id)),
                        index,
                        ty: field.clone(),
                    };
                    step(compare(field, get(0), get(1))?);
                }
                equal()
            } else {
                // Compare discriminants before unpacking payloads. Separate tag
                // matches avoid a quadratic cross-product of variant patterns.
                let variant = |index: usize, inner| Pattern::Variant {
                    index,
                    element: fields[index].option_element().expect("variant payload"),
                    inner: Box::new(inner),
                };
                let tag = |id| {
                    branch(
                        id,
                        (0..fields.len())
                            .map(|i| arm(variant(i, Pattern::Wildcard), Value::Int(i as i64)))
                            .collect(),
                        Type::Int,
                    )
                };
                step(compare(&Type::Int, tag(0), tag(1))?);
                let mut arms = Vec::new();
                for (index, field) in fields.iter().enumerate() {
                    let element = field.option_element().expect("variant payload");
                    if element == Type::Unit {
                        arms.push(arm(variant(index, Pattern::Wildcard), equal()));
                        continue;
                    }
                    let i = locals.len();
                    locals.extend([element.clone(), element.clone()]);
                    let bind = |id| variant(index, Pattern::Bind(LocalId(id)));
                    let payload = compare(&element, local(i), local(i + 1))?;
                    arms.push(arm(
                        bind(i),
                        branch(
                            1,
                            vec![arm(bind(i + 1), payload), arm(Pattern::Wildcard, equal())],
                            result.clone(),
                        ),
                    ));
                }
                branch(0, arms, result)
            }
        }
        ty => {
            return Err(error(
                context.sources,
                method,
                format!("cannot derive {provider} for {ty:?}"),
            ));
        }
    };
    statements.push(Statement::Return(Some(tail)));
    Ok(statements)
}
