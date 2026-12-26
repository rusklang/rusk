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
            let candidates = &[
                ("IntoIterator", "into_iter"),
                ("IntoIteratorMut", "into_iter_mut"),
            ];
            let cursor = method(candidates, expr, value, locals, context)?;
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
            let step =
                |candidate| method(candidate, &slot, Value::Local(local, None), locals, context);
            let condition = step(&[("Iterator", "has_next")])?;
            let next = step(&[("Iterator", "next")])?;
            let element = next.ty(locals);
            (Loop::Cursor { condition, next }, element)
        }
    })
}

fn method(
    candidates: &'static [(&'static str, &'static str)],
    expr: &ast::Expression,
    value: Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let position = expr.position();
    let ty = value.ty(locals);
    if ty.delayed() {
        let site = ast::Lexeme {
            text: candidates[0].1.into(),
            position,
        };
        let values = vec![value];
        let expected = (site.text == "has_next").then_some(Type::Bool);
        return Ok(calls::callable::Invocation::new(
            calls::callable::Operation::Iterate(candidates),
            &site,
            [expr],
            &values,
            locals,
            expected,
        )
        .delay(None, values, context));
    }
    let (name, signature) = select(candidates, &ty, position, context)?;
    let result = signature
        .result
        .clone()
        .ok_or_else(|| position.diagnostic(context.sources, "iterator must return a value"))?;
    let call = calls::bind_arguments(
        &name,
        [expr].into_iter(),
        &signature,
        vec![value],
        locals,
        context,
    )?;
    Ok(Value::Call { call, result })
}

pub(super) fn select(
    candidates: &[(&str, &str)],
    ty: &Type,
    position: crate::source::Position,
    context: &Lowering<'_, '_>,
) -> Result<(ast::Lexeme, std::rc::Rc<super::functions::Signature>), String> {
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
        return Ok((name, signature));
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
