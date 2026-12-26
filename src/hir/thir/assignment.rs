use super::{
    Lowering, calls, indexed_update, lower_expected, lower_int, lower_integer_op, records, resolve,
    tuple_index,
};
use crate::{
    hir::{Argument, IndexedWrite, LocalId, Statement, Type, Value},
    syntax::ast,
};
use std::collections::HashMap;

pub(super) fn lower(
    assignment: &ast::Assignment,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
    statements: &mut Vec<Statement>,
    capture: bool,
) -> Result<Value, String> {
    let sources = context.sources;
    let ast::Assignment {
        name,
        indices,
        compound,
        value,
    } = assignment;
    if indices.is_empty() {
        let destination = resolve(name, bindings, sources)?;
        let expected = locals[destination.0].clone();
        let rhs_expression = value;
        let mut value = lower_expected(
            value,
            bindings,
            locals,
            context,
            rhs_hint(&expected, *compound, value),
        )?;
        super::expressions::infer_vector(
            &mut value,
            &expected,
            rhs_expression.position(),
            locals,
            context,
        );
        let actual = value.ty(locals);
        let store = if let Some((op, position)) = compound {
            let op = lower_integer_op(*op);
            if calls::builtin_update(op, &expected, &value, locals, context) {
                Statement::Update {
                    destination,
                    op,
                    position: *position,
                    value,
                }
            } else {
                let rhs = calls::compound_hook(
                    (op, *position),
                    (&ast::Expression::Name(name.clone()), rhs_expression),
                    (destination, value),
                    locals,
                    context,
                )?;
                Statement::Assign {
                    destination,
                    value: rhs,
                }
            }
        } else {
            if !context.compatible(name.position, &expected, &actual) {
                return Err(context.mismatch(
                    name.position,
                    &expected,
                    &actual,
                    format!(
                        "cannot assign {actual:?} to '{}' of type {expected:?}",
                        name.text
                    ),
                ));
            }
            Statement::Assign { destination, value }
        };
        statements.push(store);
        Ok(Value::Local(destination, None))
    } else {
        Place {
            vector: resolve(name, bindings, sources)?,
            assignment,
            indices,
            capture,
        }
        .lower(bindings, locals, context, statements)
    }
}

struct Place<'a> {
    vector: LocalId,
    assignment: &'a ast::Assignment,
    indices: &'a [ast::Projection],
    capture: bool,
}

impl Place<'_> {
    fn lower(
        self,
        bindings: &HashMap<&str, LocalId>,
        locals: &mut Vec<Type>,
        context: &Lowering<'_, '_>,
        statements: &mut Vec<Statement>,
    ) -> Result<Value, String> {
        let Self {
            vector,
            assignment,
            indices,
            capture,
        } = self;
        let ast::Assignment {
            name,
            value,
            compound,
            ..
        } = assignment;
        let sources = context.sources;
        let mut element = locals[vector.0].clone();
        if let [ast::Projection::Index(position, key), rest @ ..] = indices
            && matches!(
                element,
                Type::Record { .. } | Type::Enum(_) | Type::Rigid(_)
            )
        {
            let receiver = ast::Expression::Name(ast::Lexeme {
                text: name.text.clone(),
                position: name.position,
            });
            let site = ast::Lexeme {
                text: "index_set".into(),
                position: *position,
            };
            let arguments = [&receiver, key, value];
            let place = indexed_update::IndexedPlace {
                site,
                args: arguments,
                receiver: vector,
            };
            let mut inner = Vec::new();
            let mut nested = Value::Unit;
            let (read, mut call) = if !rest.is_empty() {
                let read = place.read(bindings, locals, context)?;
                let child = read.old;
                let setter = place.setter(read.key, Value::Local(child, None), locals, context)?;
                nested = Self {
                    vector: child,
                    indices: rest,
                    ..self
                }
                .lower(bindings, locals, context, &mut inner)?;
                (Some(read), setter)
            } else if let Some((op, position)) = compound {
                let (read, setter) = place.compound(
                    (lower_integer_op(*op), *position),
                    bindings,
                    locals,
                    context,
                )?;
                (Some(read), setter)
            } else {
                let setter = calls::index_method(
                    place.site,
                    arguments,
                    Value::Local(vector, None),
                    bindings,
                    locals,
                    context,
                    None,
                )?
                .0;
                (None, setter)
            };
            let result = if !rest.is_empty() {
                nested
            } else if capture {
                // The assigned value is the final argument. Save it at its normal
                // evaluation point so a key expression can still change the RHS.
                match call.arguments.last_mut().unwrap() {
                    Argument::Value(value) => {
                        let slot = LocalId(locals.len());
                        locals.push(value.ty(locals));
                        let rhs = std::mem::replace(value, Value::Unit);
                        *value = Value::WithLocal {
                            local: slot,
                            value: Box::new(rhs),
                            body: Box::new(Value::Local(slot, None)),
                        };
                        Value::Local(slot, None)
                    }
                    Argument::Ref(slot) => Value::Local(*slot, None),
                    Argument::FieldRef { .. } => {
                        unreachable!("only the receiver can be a field reference")
                    }
                }
            } else {
                Value::Unit
            };
            let update = IndexedWrite {
                vector,
                read,
                inner,
                setter: call,
            };
            if element.delayed() {
                statements.push(Statement::PendingIndex(Box::new(update)));
            } else {
                update.emit(locals, context, statements)?;
            }
            return Ok(result);
        }
        let mut path = Vec::new();
        for (depth, projection) in indices.iter().enumerate() {
            let ast::Projection::Index(position, index) = projection else {
                let ast::Projection::Field(field) = projection else {
                    unreachable!()
                };
                if element.delayed() {
                    let pending =
                        context
                            .signatures
                            .defer(calls::callable::Deferred::MutableField {
                                site: field.clone(),
                                owner: element,
                            });
                    element = context.signatures.contracts.result_slot(pending, field);
                    path.push(crate::hir::Projection::PendingField(pending));
                    continue;
                }
                let (index, ty) = records::field(&element, field, context)?;
                records::mutable_fields(&element, field.position, sources)?;
                element = ty.clone();
                path.push(crate::hir::Projection::Field { index, ty });
                continue;
            };
            if let Type::Tuple(items) = &element {
                let (index, ty) = tuple_index(items, index, sources)?;
                element = ty.clone();
                path.push(crate::hir::Projection::Field { index, ty });
                continue;
            }
            if matches!(
                element,
                Type::Record { .. } | Type::Enum(_) | Type::Rigid(_)
            ) {
                // Native projections keep their checked path until store.
                // Treat the remaining trait operations as one update.
                let child = LocalId(locals.len());
                locals.push(element);
                let mut inner = Vec::new();
                let result = Self {
                    vector: child,
                    indices: &indices[depth..],
                    ..self
                }
                .lower(bindings, locals, context, &mut inner)?;
                statements.push(Statement::SetIndex {
                    position: name.position,
                    result: None,
                    vector,
                    indices: path,
                    compound: Some(crate::hir::IndexUpdate::Nested(child)),
                    value: Value::Block {
                        statements: inner,
                        tail: Box::new(Value::Local(child, None)),
                    },
                });
                return Ok(result);
            }
            element = element.sequence_element().ok_or_else(|| {
                position.diagnostic(
                    sources,
                    format!("indexed assignment requires IndexSet for {element:?}"),
                )
            })?;
            path.push(crate::hir::Projection::Index(
                *position,
                lower_int(index, bindings, locals, context)?,
            ));
        }
        let position_of_value = value.position();
        let rhs_expression = value;
        let mut value = lower_expected(
            value,
            bindings,
            locals,
            context,
            rhs_hint(&element, *compound, value),
        )?;
        super::expressions::infer_vector(&mut value, &element, position_of_value, locals, context);
        let actual = value.ty(locals);
        let update = if let Some((op, position)) = compound {
            let op = lower_integer_op(*op);
            if calls::builtin_update(op, &element, &value, locals, context) {
                Some(crate::hir::IndexUpdate::Builtin(op, *position))
            } else {
                let previous = LocalId(locals.len());
                locals.push(element.clone());
                value = calls::compound_hook(
                    (op, *position),
                    (&ast::Expression::Name(name.clone()), rhs_expression),
                    (previous, value),
                    locals,
                    context,
                )?;
                Some(crate::hir::IndexUpdate::Capture(previous))
            }
        } else {
            if !context.compatible(position_of_value, &element, &actual) {
                return Err(context.mismatch(
                    position_of_value,
                    &element,
                    &actual,
                    format!("expected {element:?}"),
                ));
            }
            None
        };
        let result = capture.then(|| {
            let slot = LocalId(locals.len());
            locals.push(element);
            slot
        });
        statements.push(Statement::SetIndex {
            position: name.position,
            result,
            vector,
            indices: path,
            compound: update,
            value,
        });
        Ok(result.map_or(Value::Unit, |id| Value::Local(id, Some(name.position))))
    }
}

fn rhs_hint(
    target: &Type,
    compound: Option<(ast::IntegerOp, crate::source::Position)>,
    value: &ast::Expression,
) -> Option<Type> {
    match compound {
        Some((op, _)) => compound_hint(target, lower_integer_op(op), value),
        None => Some(target.clone()),
    }
}

pub(super) fn compound_hint(
    target: &Type,
    op: crate::hir::IntegerOp,
    value: &ast::Expression,
) -> Option<Type> {
    use crate::hir::IntegerOp::{Power, ShiftLeft, ShiftRight};
    // A compound operator may accept a different type on the right.
    // Only a numeric literal should inherit the eventual integer width.
    let literal = matches!(value, ast::Expression::Number(_))
        || matches!(value, ast::Expression::Negate {operand, ..} if matches!(operand.as_ref(), ast::Expression::Number(_)));
    ((*target == Type::Int128 || target.delayed() && literal)
        && !matches!(op, Power | ShiftLeft | ShiftRight))
    .then(|| target.clone())
}
