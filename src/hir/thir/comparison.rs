mod aggregate;
mod derive_order;
use super::generics::ArgumentType;
use super::{Lowering, error, lower_expression};
use crate::{
    hir::{ComparisonOp, LocalId, Relation, Type, Value},
    syntax::ast,
};
pub(super) use aggregate::derive;
pub(super) use derive_order::derive_order;
use std::collections::HashMap;

pub(super) fn lower(
    left: &ast::Expression,
    first: &ast::Comparison,
    rest: &[ast::Comparison],
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let parts = std::iter::once(first).chain(rest);
    let expressions: Vec<_> = std::iter::once(left)
        .chain(parts.clone().map(|part| &part.right))
        .collect();
    let mut values = expressions
        .iter()
        .map(|expression| lower_expression(expression, bindings, locals, context))
        .collect::<Result<Vec<_>, _>>()?;
    infer_operands(&mut values, locals);
    let methods = parts
        .enumerate()
        .map(|(i, part)| {
            resolve(
                part.op,
                &part.operator,
                [values[i].ty(locals), values[i + 1].ty(locals)],
                context,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut values = values.into_iter();
    let left = values.next().unwrap();
    let mut pairs = methods.into_iter().zip(values);
    let (op, right) = pairs.next().unwrap();
    Ok(Value::Compare {
        op,
        left: Box::new(left),
        right: Box::new(right),
        rest: pairs.collect(),
    })
}

pub(super) fn resolve(
    op: ComparisonOp,
    operator: &ast::Lexeme,
    [left, right]: [Type; 2],
    context: &Lowering<'_, '_>,
) -> Result<Relation, String> {
    use ComparisonOp::*;
    let (provider, method) = match op {
        Equal | NotEqual => ("PartialEq", "eq"),
        Less => ("PartialOrd", "lt"),
        LessEqual => ("PartialOrd", "le"),
        Greater => ("PartialOrd", "gt"),
        GreaterEqual => ("PartialOrd", "ge"),
    };
    if left.delayed() || right.delayed() {
        for ty in [&left, &right].into_iter().filter(|t| !t.delayed()) {
            context
                .signatures
                .contracts
                .require(provider, ty, operator, context.sources)?;
        }
        let function = context
            .signatures
            .defer(super::calls::callable::Deferred::Comparison {
                site: operator.clone(),
                op,
                types: [left, right],
            });
        return Ok(Relation::Hook {
            position: operator.position,
            function,
            op,
        });
    }
    if left != right {
        if let Some(rigid) = [&left, &right]
            .into_iter()
            .find(|ty| matches!(ty, Type::Rigid(_)))
        {
            context
                .signatures
                .contracts
                .require(provider, rigid, operator, context.sources)?;
        }
        return Err(error(
            context.sources,
            operator,
            format!("'{}' requires operands of the same type", operator.text),
        ));
    }
    let equality = matches!(op, Equal | NotEqual);
    context
        .signatures
        .contracts
        .require(provider, &left, operator, context.sources)?;
    if !equality && !left.is_vector() && left.supports_order(context.ordering) {
        return Ok(Relation::Native(op));
    }
    let name = ast::Lexeme {
        text: method.into(),
        position: operator.position,
    };
    let args = [
        ArgumentType::known(left.clone()),
        ArgumentType::known(right),
    ];
    // The default PartialEq body delegates to structural equality. Selecting it
    // as an ordinary call here would recurse on the same operator.
    let function = if let Some(signature) =
        context
            .signatures
            .trait_method(provider, !equality, &name, &args, context.sources)?
    {
        signature.id
    } else if equality && aggregate::derived(&left) {
        context
            .signatures
            .equality(&left, operator.position, context.sources)?
    } else if equality && aggregate::native(&left) {
        return Ok(Relation::Native(op));
    } else {
        return Err(error(
            context.sources,
            operator,
            format!("missing {provider}::{method} for {left:?}"),
        ));
    };
    Ok(Relation::Hook {
        position: operator.position,
        function,
        op,
    })
}

fn infer_operands(values: &mut [Value], locals: &[Type]) {
    let hint = values
        .iter()
        .find(|value| !value.needs_vector_type())
        .or_else(|| {
            values
                .iter()
                .max_by_key(|value| value.ty(locals).vector_depth())
        })
        .unwrap()
        .ty(locals);
    for value in values {
        value.infer_vector_type(hint.clone());
    }
}

// Resolve the operator by trait identity, regardless of same-named local
// functions or inherent methods. Arguments are evaluated once, left to right.
pub(super) fn three_way(
    call: &ast::Call,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let mut values = call
        .arguments
        .iter()
        .map(|expr| lower_expression(expr, bindings, locals, context))
        .collect::<Result<Vec<_>, _>>()?;
    infer_operands(&mut values, locals);
    let ty = values[0].ty(locals);
    if ty != values[1].ty(locals) {
        return Err(error(
            context.sources,
            &call.name,
            "'<=>' requires operands of the same type",
        ));
    }
    context
        .signatures
        .contracts
        .require("Ord", &ty, &call.name, context.sources)?;
    let name = ast::Lexeme {
        text: "cmp".into(),
        position: call.name.position,
    };
    let args = [ArgumentType::known(ty.clone()), ArgumentType::known(ty)];
    let signature = context
        .signatures
        .trait_method("Ord", true, &name, &args, context.sources)?
        .ok_or_else(|| {
            error(
                context.sources,
                &call.name,
                "missing Ord::cmp implementation",
            )
        })?;
    Ok(Value::Call {
        call: crate::hir::Call {
            function: signature.id,
            receiver: None,
            position: call.name.position,
            arguments: values
                .into_iter()
                .map(crate::hir::Argument::Value)
                .collect(),
        },
        result: context.ordering.clone(),
    })
}
