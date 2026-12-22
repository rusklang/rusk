use super::*;
use crate::hooks;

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
pub(super) fn diverging_bool(value: Value) -> Value {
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
    let position = expression.position();
    let sources = context.sources;
    let hook = ast::Lexeme {
        text: hooks::BOOL.into(),
        position,
    };
    let types = [generics::ArgumentType::from_value(&value, locals)];
    if let Some(signature) = calls::resolve_overload(&hook, &types, &[], Some(Type::Bool), context)?
    {
        if signature.result != Some(Type::Bool) {
            return Err(position.diagnostic(sources, "'__bool__' must return Bool"));
        }
        return calls::bind_operator(&hook, &signature, [expression], [value], locals, context);
    }
    builtin_truth(value, locals, position, sources)
}

pub(super) fn builtin_truth(
    value: Value,
    locals: &[Type],
    position: Position,
    sources: &SourceFiles,
) -> Result<Value, String> {
    let zero = match value {
        Value::Int(value) => return Ok(Value::Bool(value != 0)),
        Value::Char(value) => return Ok(Value::Bool(value != 0)),
        _ => match value.ty(locals) {
            Type::Function(_) => {
                return Err(position.diagnostic(sources, "no truth conversion for function"));
            }
            Type::Tuple(_) => {
                return Err(position.diagnostic(sources, "no truth conversion for tuple"));
            }
            ty @ (Type::Record { .. } | Type::Enum(_) | Type::Unit) => {
                return Err(position.diagnostic(sources, format!("no truth conversion for {ty:?}")));
            }
            Type::Bool => return Ok(value),
            Type::Int => Value::Int(0),
            Type::Int128 => Value::Int128(0),
            Type::Float => {
                return Err(position.diagnostic(sources, "no truth conversion for Float"));
            }
            Type::Char => Value::Char(0),
            Type::Vector(_) | Type::Option(_) | Type::Str => {
                return Ok(Value::Compare {
                    op: crate::hir::Relation::Native(ComparisonOp::NotEqual),
                    rest: Vec::new(),
                    left: Box::new(Value::Length(Box::new(value))),
                    right: Box::new(Value::Int(0)),
                });
            }
        },
    };
    Ok(Value::Compare {
        op: crate::hir::Relation::Native(ComparisonOp::NotEqual),
        rest: Vec::new(),
        left: Box::new(value),
        right: Box::new(zero),
    })
}
