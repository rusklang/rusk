use super::*;

pub(super) fn lower_condition(
    condition: &ast::Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    truth(
        lower_expression(condition, bindings, locals, context)?,
        locals,
        condition,
        context,
    )
}

// A diverging operand still performs its effects, but supplies no value
// from which to select a conversion overload.
fn diverging_bool(value: Value) -> Value {
    Value::Block {
        statements: vec![Statement::Discard(value)],
        tail: Box::new(Value::Unreachable(Type::Bool)),
    }
}

pub(super) fn truth(
    value: Value,
    locals: &[Type],
    expression: &ast::Expression,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    if !crate::hir::value_flow(&value).next {
        return Ok(diverging_bool(value));
    }
    let ty = value.ty(locals);
    let zero = match ty {
        Type::Bool => return Ok(value),
        Type::Int => Value::Int(0),
        Type::Char => Value::Char(0),
        Type::Int128 => Value::Int128(0),
        Type::Vector(_) | Type::Option(_) | Type::Str => {
            return Ok(nonzero(Value::Length(Box::new(value)), Value::Int(0)));
        }
        _ => return custom_truth(value, &ty, expression, locals, context),
    };
    Ok(match value {
        Value::Int(n) => Value::Bool(n != 0),
        Value::Char(c) => Value::Bool(c != 0),
        _ => nonzero(value, zero),
    })
}

fn custom_truth(
    value: Value,
    ty: &Type,
    expression: &ast::Expression,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let position = expression.position();
    let sources = context.sources;
    let site = ast::Lexeme {
        text: "condition".into(),
        position,
    };
    context
        .signatures
        .contracts
        .require("Truth", ty, &site, sources)
        .map_err(|why| {
            format!(
                "{why}\n{}",
                position.diagnostic(sources, format!("no truth conversion for {ty:?}"))
            )
        })?;
    calls::trait_operator(
        ("Truth", "truth"),
        &site,
        [expression],
        [value],
        locals,
        context,
    )
}

fn builtin(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Bool
            | Type::Char
            | Type::Int
            | Type::Int128
            | Type::Str
            | Type::Vector(_)
            | Type::Option(_)
    )
}

pub(super) fn negate(
    value: Value,
    locals: &[Type],
    operand: &ast::Expression,
    operator: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    if !crate::hir::value_flow(&value).next {
        return Ok(diverging_bool(value));
    }
    let ty = value.ty(locals);
    let contracts = &context.signatures.contracts;
    let via_truth = matches!(context.dispatch.get(&operator.position),
        Some(contracts::Target::Trait(id)) if Some(*id) == contracts.trait_id("Truth"));
    let condition = if builtin(&ty) || via_truth {
        truth(value, locals, operand, context)?
    } else {
        match contracts.require("Not", &ty, operator, context.sources) {
            Ok(()) => {
                return calls::trait_operator(
                    ("Not", "not"),
                    operator,
                    [operand],
                    [value],
                    locals,
                    context,
                );
            }
            Err(primary) => {
                truth(value, locals, operand, context).map_err(|why| format!("{primary}\n{why}"))?
            }
        }
    };
    Ok(Value::If {
        condition: Box::new(condition),
        then_value: Box::new(Value::Bool(false)),
        else_value: Box::new(Value::Bool(true)),
        result: Type::Bool,
    })
}

fn nonzero(value: Value, zero: Value) -> Value {
    Value::Compare {
        op: crate::hir::Relation::Native(ComparisonOp::NotEqual),
        rest: Vec::new(),
        left: Box::new(value),
        right: Box::new(zero),
    }
}
