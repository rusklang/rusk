use super::{Lowering, calls, generics::ArgumentType, lower_expression};
use crate::{
    hir::{ForSource, LocalId, Statement, Type, Value},
    syntax::ast,
};
use std::collections::HashMap;

pub(super) enum Loop {
    Builtin(ForSource),
    Cursor { condition: Value, next: Value },
}

impl Loop {
    pub(super) fn finish(
        self,
        destination: LocalId,
        mut body: Vec<Statement>,
        else_block: Vec<Statement>,
    ) -> Statement {
        match self {
            Self::Builtin(source) => Statement::For {
                destination,
                source,
                body,
                else_block,
            },
            Self::Cursor { condition, next } => {
                body.insert(
                    0,
                    Statement::Assign {
                        destination,
                        value: next,
                    },
                );
                Statement::While {
                    test_after_body: false,
                    condition,
                    body,
                    else_block,
                }
            }
        }
    }
}

pub(super) fn lower(
    source: &ast::ForSource,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
    statements: &mut Vec<Statement>,
) -> Result<(Loop, Type), String> {
    let sources = context.sources;
    Ok(match source {
        ast::ForSource::Range {
            start,
            end,
            step,
            reverse,
        } => {
            let mut bound = |expr: &ast::Expression, message| {
                let value = lower_expression(expr, bindings, locals, context)?;
                if value.ty(locals) != Type::Int {
                    return Err(expr.position().diagnostic(sources, message));
                }
                Ok(value)
            };
            let start = bound(start, "range start must be Int")?;
            let end = bound(end, "range end must be Int")?;
            let step = step
                .as_ref()
                .map(|expr| {
                    bound(expr, "range step must be Int")
                        .map(|value| (Box::new(value), expr.position()))
                })
                .transpose()?;
            (
                Loop::Builtin(ForSource::Range {
                    start,
                    end,
                    step,
                    reverse: *reverse,
                }),
                Type::Int,
            )
        }

        ast::ForSource::Sequence(expr) => {
            let value = lower_expression(expr, bindings, locals, context)?;
            if let Some(element) = value.ty(locals).sequence_element() {
                return Ok((Loop::Builtin(ForSource::Sequence(value)), element));
            }
            // The bound chosen for a generic variable must still win when
            // its concrete type implements both ways to start iteration.
            let by_ref = matches!(context.dispatch.get(&expr.position()),
                Some(super::contracts::Target::Trait(id)) if Some(*id) == context.signatures.contracts.trait_id("IntoIteratorMut"));
            let candidates = [
                ("IntoIterator", "into_iter"),
                ("IntoIteratorMut", "into_iter_mut"),
            ];
            let cursor = method(
                &candidates[usize::from(by_ref)..],
                expr,
                value,
                locals,
                context,
            )?;
            let local = LocalId(locals.len());
            locals.push(cursor.ty(locals));
            statements.push(Statement::Assign {
                destination: local,
                value: cursor,
            });

            // The loop owns the cursor. A ref method advances the same slot on each call.
            let position = expr.position();
            let slot = ast::Expression::Name(ast::Lexeme {
                text: "__cursor".into(),
                position,
            });
            let step = |name| {
                method(
                    &[("Iterator", name)],
                    &slot,
                    Value::Local(local, None),
                    locals,
                    context,
                )
            };
            let condition = step("has_next")?;
            let next = step("next")?;
            let element = next.ty(locals);
            (Loop::Cursor { condition, next }, element)
        }
    })
}

fn method(
    candidates: &[(&str, &str)],
    expr: &ast::Expression,
    value: Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let position = expr.position();
    let ty = value.ty(locals);
    let args = [ArgumentType::known(ty.clone())];
    for &(provider, member) in candidates {
        let name = ast::Lexeme {
            text: member.into(),
            position,
        };
        let Some(signature) =
            context
                .signatures
                .trait_method(provider, true, &name, &args, context.sources)?
        else {
            continue;
        };
        let result = signature.result.clone().ok_or_else(|| {
            position.diagnostic(
                context.sources,
                format!("'{provider}::{member}' must return a value"),
            )
        })?;
        let call = calls::bind_arguments(
            &name,
            std::iter::once(expr),
            &signature,
            vec![value],
            locals,
            context,
        )?;
        return Ok(Value::Call { call, result });
    }
    if matches!(ty, Type::Rigid(_)) {
        return Err(position.diagnostic(
            context.sources,
            format!("for requires {ty:?}: IntoIterator or {ty:?}: IntoIteratorMut"),
        ));
    }
    let required = candidates
        .iter()
        .map(|(provider, _)| *provider)
        .collect::<Vec<_>>()
        .join(" or ");
    Err(position.diagnostic(
        context.sources,
        format!("for requires {required} for {ty:?}"),
    ))
}
