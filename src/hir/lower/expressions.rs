use super::*;
use crate::hooks;

pub(super) fn lower_integer_op(op: ast::IntegerOp) -> IntegerOp {
    match op {
        ast::IntegerOp::Add => IntegerOp::Add,
        ast::IntegerOp::Subtract => IntegerOp::Subtract,
        ast::IntegerOp::Multiply => IntegerOp::Multiply,
        ast::IntegerOp::Divide => IntegerOp::Divide,
        ast::IntegerOp::Remainder => IntegerOp::Remainder,
        ast::IntegerOp::BitAnd => IntegerOp::BitAnd,
        ast::IntegerOp::BitOr => IntegerOp::BitOr,
        ast::IntegerOp::BitXor => IntegerOp::BitXor,
        ast::IntegerOp::ShiftLeft => IntegerOp::ShiftLeft,
        ast::IntegerOp::ShiftRight => IntegerOp::ShiftRight,
        ast::IntegerOp::Power => IntegerOp::Power,
        ast::IntegerOp::Minimum => IntegerOp::Minimum,
        ast::IntegerOp::Maximum => IntegerOp::Maximum,
    }
}

fn numeric_literal(
    token: &ast::Lexeme,
    minus: Option<&ast::Lexeme>,
    expected: Option<&Type>,
    sources: &SourceFiles,
) -> Result<Value, String> {
    let suffix = token.text.strip_suffix("i128");
    let digits = suffix.unwrap_or(&token.text);
    let sign = if minus.is_some() { "-" } else { "" };
    let text = format!("{sign}{digits}");
    if digits.contains(['.', 'e', 'E']) {
        let value = text.parse::<f64>().ok().filter(|n| n.is_finite());
        let nonzero = digits
            .split(['e', 'E'])
            .next()
            .unwrap()
            .bytes()
            .any(|b| matches!(b, b'1'..=b'9'));
        return value
            .filter(|n| *n != 0.0 || !nonzero)
            .map(Value::Float)
            .ok_or_else(|| {
                error(
                    sources,
                    minus.unwrap_or(token),
                    "Float literal out of range",
                )
            });
    }
    if suffix.is_some() || expected == Some(&Type::Int128) {
        text.parse().map(Value::Int128).map_err(|_| {
            error(
                sources,
                minus.unwrap_or(token),
                "Int128 literal out of range",
            )
        })
    } else {
        text.parse().map(Value::Int).map_err(|_| {
            error(
                sources,
                minus.unwrap_or(token),
                "integer literal out of range for Int",
            )
        })
    }
}

pub(super) fn tuple_index(
    items: &[Type],
    expr: &ast::Expression,
    sources: &SourceFiles,
) -> Result<(usize, Type), String> {
    let ast::Expression::Number(token) = expr else {
        return Err(expr
            .position()
            .diagnostic(sources, "tuple index must be a nonnegative integer literal"));
    };
    token
        .text
        .parse::<usize>()
        .ok()
        .and_then(|i| items.get(i).map(|ty| (i, ty.clone())))
        .ok_or_else(|| error(sources, token, "tuple index out of range"))
}

pub(super) fn lower_expression(
    expression: &ast::Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    lower_expected(expression, bindings, locals, context, None)
}

pub(super) fn lower_expected(
    expression: &ast::Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
    expected: Option<Type>,
) -> Result<Value, String> {
    let sources = context.sources;
    match expression {
        ast::Expression::Assignment { target, .. } => {
            let mut statements = Vec::new();
            let value =
                assignment::lower(target, bindings, locals, context, &mut statements, true)?;
            Ok(Value::Block {
                statements,
                tail: Box::new(value),
            })
        }
        ast::Expression::Unit(_) => Ok(Value::Unit),
        ast::Expression::Block {
            statements, tail, ..
        } => {
            let (statements, value) = lower_block_items(
                statements,
                Some((tail, expected.clone())),
                &mut bindings.clone(),
                locals,
                context,
            )?;
            let tail = if crate::hir::flow(&statements).next {
                value.expect("a block expression has a tail")
            } else {
                Value::Unreachable(expected.unwrap_or(Type::Int))
            };
            Ok(Value::Block {
                statements,
                tail: Box::new(tail),
            })
        }
        ast::Expression::Match(m) => {
            matches::lower_match_value(m, bindings, locals, context, expected)
        }
        ast::Expression::Lambda {
            position,
            parameters,
            body,
        } => lambdas::lower(*position, parameters, body, bindings, locals, context),
        ast::Expression::Tuple { elements, .. } => {
            let expected_fields = match &expected {
                Some(Type::Tuple(items)) => Some(items),
                _ => None,
            };
            let mut fields = Vec::new();
            let mut types = Vec::new();
            for (i, expr) in elements.iter().enumerate() {
                let hint = expected_fields.and_then(|items| items.get(i)).cloned();
                let mut value = lower_expected(expr, bindings, locals, context, hint.clone())?;
                if let Some(hint) = hint {
                    value.infer_vector_type(hint);
                }
                types.push(value.ty(locals));
                fields.push((i, value));
            }
            Ok(Value::Record {
                ty: Type::Tuple(types.into()),
                fields,
            })
        }
        ast::Expression::Record {
            name,
            type_arguments,
            fields,
        } => records::construct(name, type_arguments, fields, bindings, locals, context),
        ast::Expression::Field { receiver, name } => {
            let receiver = lower_expression(receiver, bindings, locals, context)?;
            let (index, ty) = records::field(&receiver.ty(locals), name, context)?;
            Ok(Value::Field {
                receiver: Box::new(receiver),
                index,
                ty,
            })
        }
        ast::Expression::Variant {
            owner,
            variant,
            payload,
            invocation,
        } => {
            if let Some(keys) = invocation {
                if let Some(v) = super::calls::qualified(
                    (owner, variant),
                    payload,
                    keys,
                    expected.clone(),
                    bindings,
                    locals,
                    context,
                )? {
                    return Ok(v);
                }
                if let Some(key) = keys.first() {
                    return Err(error(sources, key, "variant fields are positional"));
                }
            } else if let Some(value) =
                context
                    .signatures
                    .contracts
                    .constant(owner, variant, context.types, sources)?
            {
                return Ok(match value {
                    crate::hir::types::Constant::Int(n) => Value::Int(n),
                    crate::hir::types::Constant::Bool(b) => Value::Bool(b),
                });
            }
            enums::construct(owner, variant, payload, expected, locals, bindings, context)
        }
        ast::Expression::Number(token) => numeric_literal(token, None, expected.as_ref(), sources),
        ast::Expression::Char(token) => decode_char(&token.text)
            .map(Value::Char)
            .map_err(|message| error(sources, token, message)),
        ast::Expression::Str(token) => {
            let bytes =
                decode_str(&token.text).map_err(|message| error(sources, token, message))?;
            Ok(Value::Str {
                bytes,
                position: token.position,
            })
        }
        ast::Expression::Bool { value, .. } => Ok(Value::Bool(*value)),
        ast::Expression::Name(name) if name.text == "None" && !bindings.contains_key("None") => {
            let element = expected
                .and_then(|ty| ty.option_element())
                .ok_or_else(|| error(sources, name, "cannot infer the element type of None"))?;
            Ok(Value::Optional {
                element,
                value: None,
                position: name.position,
            })
        }
        ast::Expression::Coalesce {
            position,
            option,
            fallback,
        } => coalescing::lower(
            *position, option, fallback, bindings, locals, context, expected,
        ),
        ast::Expression::SpecializedFunction(name, arguments) => {
            let arguments = arguments
                .iter()
                .map(|arg| generics::resolve_argument(arg, context.types, sources))
                .collect::<Result<Vec<_>, _>>()?;
            let declaration = context
                .signatures
                .named(name)
                .find(|decl| decl.accepts_explicit(&arguments))
                .ok_or_else(|| {
                    error(
                        sources,
                        name,
                        format!("no matching function specialization for '{}'", name.text),
                    )
                })?;
            Ok(Value::Function(std::rc::Rc::new(
                crate::hir::types::FunctionFamily {
                    declaration: declaration.index,
                    arguments,
                },
            )))
        }
        ast::Expression::Name(name) => {
            if !bindings.contains_key(name.text.as_str())
                && let Some(generics::TypeBinding::Constant(value)) =
                    context.types.get(name.text.as_str())
            {
                return Ok(match value {
                    crate::hir::types::Constant::Int(n) => Value::Int(*n),
                    crate::hir::types::Constant::Bool(b) => Value::Bool(*b),
                });
            }
            if !bindings.contains_key(name.text.as_str())
                && let Some(declaration) = context.signatures.named(name).next()
            {
                return Ok(Value::Function(std::rc::Rc::new(
                    crate::hir::types::FunctionFamily {
                        declaration: declaration.index,
                        arguments: Vec::new(),
                    },
                )));
            }
            resolve(name, bindings, sources).map(|id| lambdas::local(id, name.position, context))
        }
        ast::Expression::Vector { position, elements } => {
            let mut values = Vec::with_capacity(elements.len());
            for element in elements {
                values.push(lower_expected(
                    element,
                    bindings,
                    locals,
                    context,
                    expected
                        .clone()
                        .filter(|t| t.is_vector())
                        .and_then(|ty| ty.sequence_element()),
                )?);
            }
            let element_type = values
                .iter()
                .find(|v| !v.needs_vector_type())
                .or_else(|| values.iter().max_by_key(|v| v.ty(locals).vector_depth()))
                .map_or(Type::Int, |v| v.ty(locals));
            for (value, element) in values.iter_mut().zip(elements) {
                value.infer_vector_type(element_type.clone());
                if value.ty(locals) != element_type {
                    return Err(element
                        .position()
                        .diagnostic(sources, format!("expected {element_type:?}")));
                }
            }
            let ty = Type::vector_of(element_type);
            Ok(Value::Vector {
                inferable: true,
                position: *position,
                elements: values,
                ty,
            })
        }
        ast::Expression::RepeatVector {
            position,
            value,
            length,
        } => {
            let value = lower_expected(
                value,
                bindings,
                locals,
                context,
                expected
                    .filter(|t| t.is_vector())
                    .and_then(|ty| ty.sequence_element()),
            )?;
            let ty = Type::vector_of(value.ty(locals));
            Ok(Value::RepeatVector {
                ty,
                position: *position,
                value: Box::new(value),
                length: Box::new(lower_int(length, bindings, locals, context)?),
            })
        }
        ast::Expression::Index {
            position,
            vector,
            index,
        } => {
            let operand = lower_expression(vector, bindings, locals, context)?;
            if let Type::Tuple(items) = operand.ty(locals) {
                let (index, ty) = tuple_index(&items, index, sources)?;
                return Ok(Value::Field {
                    receiver: Box::new(operand),
                    index,
                    ty,
                });
            }
            let Some(element) = operand.ty(locals).sequence_element() else {
                let (call, result) = calls::index_hook(
                    ast::Lexeme {
                        text: hooks::GET_ITEM.into(),
                        position: *position,
                    },
                    [vector.as_ref(), index.as_ref()],
                    operand,
                    bindings,
                    locals,
                    context,
                    expected,
                )?;
                let result = result.ok_or_else(|| {
                    position.diagnostic(sources, "'__getitem__' does not return a value")
                })?;
                return Ok(Value::Call { call, result });
            };
            let index = lower_int(index, bindings, locals, context)?;
            Ok(Value::Index {
                position: *position,
                vector: Box::new(operand),
                index: Box::new(index),
                element,
            })
        }
        ast::Expression::If {
            origin,
            condition,
            then_value,
            else_value,
        } => {
            let matched = lower_test(condition, bindings, locals, context)?;
            let expected = expected.filter(|_| matches!(origin, ast::IfOrigin::Written(_)));
            let mut consequent = lower_expected(
                then_value,
                matched.scope.as_ref().unwrap_or(bindings),
                locals,
                context,
                expected.clone(),
            )?;
            let mut alternative = lower_expected(else_value, bindings, locals, context, expected)?;
            if matches!(origin, ast::IfOrigin::Logical(_)) {
                consequent = truth(consequent, locals, then_value, context)?;
                alternative = truth(alternative, locals, else_value, context)?;
            } else {
                consequent.infer_vector_type(alternative.ty(locals));
                alternative.infer_vector_type(consequent.ty(locals));
            }
            let result = consequent.ty(locals);
            let other_type = alternative.ty(locals);
            if result != other_type {
                return Err(else_value.position().diagnostic(
                    sources,
                    format!(
                        "if branches must have the same type, got {result:?} and {other_type:?}"
                    ),
                ));
            }
            Ok(Value::If {
                condition: Box::new(matched.test),
                then_value: Box::new(consequent),
                else_value: Box::new(alternative),
                result,
            })
        }
        ast::Expression::Call(call) | ast::Expression::ThreeWay(call) => {
            let three_way = matches!(expression, ast::Expression::ThreeWay(_));
            let expected = if three_way {
                Some(context.ordering.clone())
            } else {
                expected
            };
            let lowered = lower_call(call, bindings, locals, context, expected)?;
            if three_way
                && !matches!(&lowered, ResolvedCall::Function {result: Some(ty), ..} if ty == context.ordering)
            {
                return Err(error(
                    sources,
                    &call.name,
                    "'<=>' expects Ordering from '__cmp__'",
                ));
            }
            match lowered {
                ResolvedCall::BuiltinValue(value) => Ok(value),
                ResolvedCall::Statement(statement) => Ok(Value::after(*statement)),
                ResolvedCall::Function {
                    call,
                    result: Some(result),
                } => Ok(Value::Call { call, result }),
                ResolvedCall::Function { call, result: None } => {
                    Ok(Value::after(Statement::Call(call)))
                }
            }
        }
        ast::Expression::LogicalNot { operator, operand } => {
            let value = lower_expression(operand, bindings, locals, context)?;
            if !crate::hir::value_flow(&value).next {
                return Ok(diverging_bool(value));
            }
            let name = ast::Lexeme {
                text: hooks::NOT.into(),
                position: operator.position,
            };
            let types = [generics::ArgumentType::from_value(&value, locals)];
            if let Some(signature) = calls::resolve_overload(&name, &types, &[], expected, context)?
            {
                return calls::bind_operator(
                    &name,
                    &signature,
                    [operand.as_ref()],
                    [value],
                    locals,
                    context,
                );
            }
            // A standard negation does not call an overloaded truth conversion.
            let condition = match value.ty(locals) {
                Type::Bool
                | Type::Int
                | Type::Int128
                | Type::Char
                | Type::Str
                | Type::Vector(_)
                | Type::Option(_) => builtin_truth(value, locals, operand.position(), sources)?,
                _ => truth(value, locals, operand, context)?,
            };
            Ok(Value::If {
                condition: Box::new(condition),
                then_value: Box::new(Value::Bool(false)),
                else_value: Box::new(Value::Bool(true)),
                result: Type::Bool,
            })
        }
        ast::Expression::Positive { operator, operand }
        | ast::Expression::BitNot { operator, operand } => {
            let value = lower_expected(operand, bindings, locals, context, expected.clone())?;
            let ty = value.ty(locals);
            if !matches!(ty, Type::Int | Type::Int128) {
                let hook = if matches!(expression, ast::Expression::Positive { .. }) {
                    "__pos__"
                } else {
                    "__bitnot__"
                };
                return calls::operator_hook(
                    (hook, operator.position),
                    [operand.as_ref()],
                    [value],
                    locals,
                    context,
                    expected,
                    format!("unary '{}' requires an Int operand", operator.text),
                );
            }
            if matches!(expression, ast::Expression::Positive { .. }) {
                return Ok(value);
            }
            Ok(Value::Binary {
                result: ty.clone(),
                op: IntegerOp::BitXor,
                position: operator.position,
                left: Box::new(value),
                right: Box::new(if ty == Type::Int128 {
                    Value::Int128(-1)
                } else {
                    Value::Int(-1)
                }),
            })
        }
        ast::Expression::Negate { operator, operand } => {
            if let ast::Expression::Number(token) = operand.as_ref() {
                // Parse the sign together with the digits so Int::MIN is representable.
                return numeric_literal(token, Some(operator), expected.as_ref(), sources);
            }
            let value = lower_expression(operand, bindings, locals, context)?;
            let ty = value.ty(locals);
            if !matches!(ty, Type::Int | Type::Int128) {
                return calls::operator_hook(
                    ("__neg__", operator.position),
                    [operand.as_ref()],
                    [value],
                    locals,
                    context,
                    expected,
                    "unary '-' requires an Int operand".into(),
                );
            }
            Ok(Value::Binary {
                result: ty.clone(),
                op: IntegerOp::Subtract,
                position: operator.position,
                left: Box::new(if ty == Type::Int128 {
                    Value::Int128(0)
                } else {
                    Value::Int(0)
                }),
                right: Box::new(value),
            })
        }
        ast::Expression::Compare { left, first, rest } => {
            comparison::lower(left, first, rest, bindings, locals, context)
        }
        ast::Expression::Binary {
            op,
            operator,
            left: left_expr,
            right: right_expr,
        } => {
            let mut left = lower_expression(left_expr, bindings, locals, context)?;
            let mut right = lower_expression(right_expr, bindings, locals, context)?;
            let op = lower_integer_op(*op);
            if matches!(op, IntegerOp::Add | IntegerOp::Minimum | IntegerOp::Maximum) {
                left.infer_vector_type(right.ty(locals));
                right.infer_vector_type(left.ty(locals));
            }
            let Some(result) = op.result(left.ty(locals), right.ty(locals), context.ordering)
            else {
                let message = match op {
                    IntegerOp::Minimum | IntegerOp::Maximum => format!(
                        "'{}' requires ordered operands of the same type",
                        operator.text
                    ),
                    IntegerOp::Add | IntegerOp::Subtract => format!(
                        "unsupported operand types for '{}': {:?} and {:?}",
                        operator.text,
                        left.ty(locals),
                        right.ty(locals)
                    ),
                    _ => format!("'{}' requires Int operands", operator.text),
                };
                return calls::operator_hook(
                    (op.hook(), operator.position),
                    [left_expr.as_ref(), right_expr.as_ref()],
                    [left, right],
                    locals,
                    context,
                    expected,
                    message,
                );
            };
            Ok(Value::Binary {
                result,
                op,
                position: operator.position,
                left: Box::new(left),
                right: Box::new(right),
            })
        }
    }
}

pub(super) fn lower_int(
    expression: &ast::Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let value = lower_expression(expression, bindings, locals, context)?;
    require_type(
        value,
        Type::Int,
        locals,
        expression.position(),
        context.sources,
        "expected Int",
    )
}
