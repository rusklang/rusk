use super::calls::callable::{Invocation, Operation};
use super::*;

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
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let sources = context.sources;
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
    if suffix.is_none()
        && let Some(hint) = expected.filter(|ty| ty.delayed())
    {
        let token = minus.unwrap_or(token);
        let value = text
            .parse()
            .map_err(|_| error(sources, token, "Int128 literal out of range"))?;
        let function = context
            .signatures
            .defer(calls::callable::Deferred::IntegerLiteral {
                site: token.position,
                hint: hint.clone(),
                value,
            });
        return Ok(Value::Call {
            call: crate::hir::Call {
                position: token.position,
                receiver: None,
                function,
                arguments: vec![],
            },
            result: context.signatures.contracts.result_slot(function, token),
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

// [] has a default element type, but a callback can supply a more
// specific one. Keep the literal and all its effects in evaluation order.
pub(super) fn infer_vector(
    value: &mut Value,
    hint: &Type,
    position: crate::source::Position,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) {
    if !hint.delayed() || !value.needs_vector_type() {
        value.infer_vector_type(hint.clone());
        return;
    }
    defer_vector(value, hint, position, None, locals, context);
}

fn defer_vector(
    value: &mut Value,
    hint: &Type,
    position: crate::source::Position,
    literal: Option<arrays::Literal>,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) {
    let function = context
        .signatures
        .defer(calls::callable::Deferred::VectorHint {
            hint: hint.clone(),
            argument: generics::ArgumentType::from_value(value, locals),
            literal,
        });
    let name = ast::Lexeme {
        text: "[]".into(),
        position,
    };
    *value = Value::Call {
        call: crate::hir::Call {
            position,
            receiver: None,
            function,
            arguments: vec![crate::hir::Argument::Value(std::mem::replace(
                value,
                Value::Unit,
            ))],
        },
        result: context.signatures.contracts.result_slot(function, &name),
    };
}

pub(super) fn tuple_index<T: Clone>(
    items: &[T],
    expr: &ast::Expression,
    sources: &SourceFiles,
) -> Result<(usize, T), String> {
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

fn vector_element_hint(expected: Option<&Type>) -> Option<Type> {
    expected
        .filter(|t| t.is_vector())
        .and_then(Type::sequence_element)
}

pub(super) fn lower_expected(
    expression: &ast::Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
    expected: Option<Type>,
) -> Result<Value, String> {
    let sources = context.sources;
    if matches!(
        expression,
        ast::Expression::Vector { .. } | ast::Expression::RepeatVector { .. }
    ) && let Some(ty) = expected.as_ref()
    {
        if ty.delayed() {
            let position = expression.position();
            let site = ast::Lexeme {
                text: "[]".into(),
                position,
            };
            let element = context.component(&site, ty, calls::callable::Component::VectorElement);
            let mut value = lower_expected(
                expression,
                bindings,
                locals,
                context,
                Some(Type::vector_of(element)),
            )?;
            let literal = arrays::Literal::new(position, &value);
            defer_vector(&mut value, ty, position, Some(literal), locals, context);
            return Ok(value);
        }
        if let Some(value) = arrays::literal(expression, bindings, locals, context, ty)? {
            return Ok(value);
        }
    }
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
        } => {
            let ast::LambdaParameters::Typed(params) = parameters else {
                return Err(position.diagnostic(
                    context.sources,
                    "cannot infer lambda parameters here; add type annotations",
                ));
            };
            lambdas::lower(
                *position,
                lambdas::Parameters::Typed(params),
                body,
                bindings,
                locals,
                context,
            )
        }
        ast::Expression::Tuple { elements, .. } => {
            let mut fields = Vec::new();
            let mut types = Vec::new();
            for (i, expr) in elements.iter().enumerate() {
                let hint = match &expected {
                    Some(Type::Tuple(items)) => items.get(i).cloned(),
                    Some(ty) if ty.delayed() => {
                        let site = ast::Lexeme {
                            text: "tuple".into(),
                            position: expr.position(),
                        };
                        Some(context.component(&site, ty, calls::callable::Component::TupleHint(i)))
                    }
                    _ => None,
                };
                let mut value = lower_expected(expr, bindings, locals, context, hint.clone())?;
                if let Some(hint) = hint {
                    infer_vector(&mut value, &hint, expr.position(), locals, context);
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
            let source = receiver.as_ref();
            let receiver = lower_expression(source, bindings, locals, context)?;
            if receiver.ty(locals).delayed() {
                let values = vec![receiver];
                return Ok(Invocation::new(
                    Operation::Field,
                    name,
                    [source],
                    &values,
                    locals,
                    expected,
                )
                .delay(None, values, context));
            }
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
                    c => Value::Constant(c),
                });
            }
            enums::construct(owner, variant, payload, expected, locals, bindings, context)
        }
        ast::Expression::Number(token) => numeric_literal(token, None, expected.as_ref(), context),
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
                .and_then(|ty| {
                    if ty.delayed() {
                        Some(context.component(name, &ty, calls::callable::Component::Element))
                    } else {
                        ty.option_element()
                    }
                })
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
                .named(name, context.sources)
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
                    name: name.text.clone(),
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
                    c => Value::Constant(c.clone()),
                });
            }
            if !bindings.contains_key(name.text.as_str())
                && let Some(declaration) = context.signatures.named(name, context.sources).next()
            {
                return Ok(Value::Function(std::rc::Rc::new(
                    crate::hir::types::FunctionFamily {
                        declaration: declaration.index,
                        name: name.text.clone(),
                        arguments: Vec::new(),
                    },
                )));
            }
            resolve(name, bindings, sources).map(|id| lambdas::local(id, name.position, context))
        }
        ast::Expression::Vector { position, elements } => {
            let mut values = Vec::with_capacity(elements.len());
            let hint = vector_element_hint(expected.as_ref());
            for element in elements {
                values.push(lower_expected(
                    element,
                    bindings,
                    locals,
                    context,
                    hint.clone(),
                )?);
            }
            let element_type = values
                .iter()
                .find(|v| !v.needs_vector_type())
                .or_else(|| values.iter().max_by_key(|v| v.ty(locals).vector_depth()))
                .map_or(Type::Int, |v| v.ty(locals));
            for (value, element) in values.iter_mut().zip(elements) {
                infer_vector(value, &element_type, element.position(), locals, context);
                if !context.compatible(element.position(), &element_type, &value.ty(locals)) {
                    return Err(context.mismatch(
                        element.position(),
                        &element_type,
                        &value.ty(locals),
                        format!("expected {element_type:?}"),
                    ));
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
                vector_element_hint(expected.as_ref()),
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
            let name = ast::Lexeme {
                text: "index".into(),
                position: *position,
            };
            let args = [vector.as_ref(), index.as_ref()];
            if operand.ty(locals).delayed() {
                let literal = match index.as_ref() {
                    ast::Expression::Number(n) => Some(n.clone()),
                    _ => None,
                };
                let key = lower_expression(index, bindings, locals, context)?;
                let values = vec![operand, key];
                return Ok(Invocation::new(
                    Operation::Index(literal),
                    &name,
                    args,
                    &values,
                    locals,
                    expected,
                )
                .delay(None, values, context));
            }
            let (call, result) = if let Some(element) = operand.ty(locals).sequence_element() {
                let key = lower_expression(index, bindings, locals, context)?;
                if !matches!(key.ty(locals),Type::Record {definition,..} if definition.hook(sources)==Some(crate::hooks::RecordHook::SliceKey))
                {
                    let index = require_type(
                        key,
                        Type::Int,
                        locals,
                        index.position(),
                        context,
                        "expected Int",
                    )?;
                    return Ok(Value::Index {
                        position: *position,
                        vector: Box::new(operand),
                        index: Box::new(index),
                        element,
                    });
                }
                calls::bind_index_method(name, args, vec![operand, key], locals, context, expected)?
            } else {
                calls::index_method(name, args, operand, bindings, locals, context, expected)?
            };
            let result = result
                .ok_or_else(|| position.diagnostic(sources, "'index' does not return a value"))?;
            Ok(Value::Call { call, result })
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
            let mut other = context.clone();
            if !matches!(matched.test, Value::Bool(_)) {
                other.return_hint(locals, || crate::hir::value_flow(&consequent));
            }
            let mut alternative = lower_expected(else_value, bindings, locals, &other, expected)?;
            if matches!(origin, ast::IfOrigin::Logical(_)) {
                consequent = truth(consequent, locals, then_value, context)?;
                alternative = truth(alternative, locals, else_value, context)?;
            } else {
                infer_vector(
                    &mut consequent,
                    &alternative.ty(locals),
                    then_value.position(),
                    locals,
                    context,
                );
                infer_vector(
                    &mut alternative,
                    &consequent.ty(locals),
                    else_value.position(),
                    locals,
                    context,
                );
            }
            let result = consequent.ty(locals);
            let other_type = alternative.ty(locals);
            if !context.compatible(else_value.position(), &result, &other_type) {
                return Err(context.mismatch(
                    else_value.position(),
                    &result,
                    &other_type,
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
        ast::Expression::ThreeWay(call) => comparison::three_way(call, bindings, locals, context),
        ast::Expression::Call(call) => {
            let lowered = lower_call(call, bindings, locals, context, expected)?;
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
            conditions::negate(value, locals, operator, context)
        }
        ast::Expression::Positive { operator, operand }
        | ast::Expression::BitNot { operator, operand }
        | ast::Expression::Negate { operator, operand } => {
            let negative = matches!(expression, ast::Expression::Negate { .. });
            if negative && let ast::Expression::Number(token) = operand.as_ref() {
                // Parse the sign together with the digits so Int::MIN is representable.
                return numeric_literal(token, Some(operator), expected.as_ref(), context);
            }
            let value = if negative {
                lower_expression(operand, bindings, locals, context)?
            } else {
                lower_expected(operand, bindings, locals, context, expected)?
            };
            let ty = value.ty(locals);
            if ty.delayed() {
                let values = vec![value];
                return Ok(Invocation::new(
                    Operation::Unary,
                    operator,
                    [operand.as_ref()],
                    &values,
                    locals,
                    None,
                )
                .delay(None, values, context));
            }
            let (provider, method) = unary_trait(operator);
            context
                .signatures
                .contracts
                .require(provider, &ty, operator, sources)?;
            if !matches!(ty, Type::Int | Type::Int128) {
                return calls::trait_operator(
                    (provider, method),
                    operator,
                    [operand.as_ref()],
                    [value],
                    locals,
                    context,
                );
            }
            Ok(native_unary(value, ty, operator))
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
                infer_vector(
                    &mut left,
                    &right.ty(locals),
                    left_expr.position(),
                    locals,
                    context,
                );
                infer_vector(
                    &mut right,
                    &left.ty(locals),
                    right_expr.position(),
                    locals,
                    context,
                );
            }
            if left.ty(locals).delayed() || right.ty(locals).delayed() {
                calls::check_operands(
                    op,
                    false,
                    operator,
                    &left.ty(locals),
                    &right.ty(locals),
                    context,
                )?;
                let function = context.signatures.defer(calls::callable::Deferred::Binary {
                    name: operator.clone(),
                    op,
                    left: left.ty(locals),
                    right: right.ty(locals),
                    expected: expected.clone(),
                });
                let result = expected.clone().unwrap_or_else(|| {
                    context.signatures.contracts.result_slot(function, operator)
                });

                return Ok(Value::Call {
                    call: crate::hir::Call {
                        position: operator.position,
                        receiver: None,
                        function,
                        arguments: vec![
                            crate::hir::Argument::Value(left),
                            crate::hir::Argument::Value(right),
                        ],
                    },
                    result,
                });
            }
            let Some(result) = op.result(left.ty(locals), right.ty(locals), context.ordering)
            else {
                let method = calls::binary_method(
                    op,
                    false,
                    operator,
                    &left.ty(locals),
                    &right.ty(locals),
                    context,
                )?;
                let value = calls::trait_operator(
                    method,
                    operator,
                    [left_expr.as_ref(), right_expr.as_ref()],
                    [left, right],
                    locals,
                    context,
                )?;
                if let Value::Call { call, .. } = &value {
                    context
                        .signatures
                        .mark_operator(call.function, contracts::Operator::Binary(op));
                }
                return Ok(value);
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
        context,
        "expected Int",
    )
}

pub(super) fn unary_trait(operator: &ast::Lexeme) -> (&'static str, &'static str) {
    match operator.text.as_str() {
        "+" => ("Pos", "pos"),
        "-" => ("Neg", "neg"),
        "~" => ("BitNot", "bitnot"),
        _ => unreachable!("invalid unary arithmetic operator"),
    }
}

pub(super) fn native_unary(value: Value, ty: Type, operator: &ast::Lexeme) -> Value {
    if operator.text == "+" {
        return value;
    }
    let literal = |n: i64| {
        if ty == Type::Int128 {
            Value::Int128(n.into())
        } else {
            Value::Int(n)
        }
    };
    let (op, left, right) = if operator.text == "-" {
        (IntegerOp::Subtract, literal(0), value)
    } else {
        (IntegerOp::BitXor, value, literal(-1))
    };
    Value::Binary {
        result: ty,
        op,
        position: operator.position,
        left: Box::new(left),
        right: Box::new(right),
    }
}
