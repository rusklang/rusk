use crate::hooks;
mod aggregate;
use super::calls::{reference_argument, resolve_overload};
use super::generics::ArgumentType;
use super::{Lowering, error, lower_expression};
use crate::{
    hir::{ComparisonOp, ComparisonResult, LocalId, Relation, Type, Value},
    syntax::ast,
};
pub(super) use aggregate::derive;
use std::collections::{HashMap, HashSet};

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
    for value in &mut values {
        value.infer_vector_type(hint.clone());
    }
    let methods = parts
        .enumerate()
        .map(|(i, part)| {
            resolve(
                part.op,
                &part.operator,
                [values[i].ty(locals), values[i + 1].ty(locals)],
                Some([
                    (expressions[i], &values[i]),
                    (expressions[i + 1], &values[i + 1]),
                ]),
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

fn resolve(
    op: ComparisonOp,
    operator: &ast::Lexeme,
    [left, right]: [Type; 2],
    operands: Option<[(&ast::Expression, &Value); 2]>,
    context: &Lowering<'_, '_>,
) -> Result<Relation, String> {
    use ComparisonOp::*;
    let direct = match op {
        Equal => hooks::EQUAL,
        NotEqual => "__ne__",
        Less => "__lt__",
        LessEqual => "__le__",
        Greater => "__gt__",
        GreaterEqual => "__ge__",
    };
    let name = |text: &str| ast::Lexeme {
        text: text.into(),
        position: operator.position,
    };
    // One chain shares the element type inferred from its operands.
    let argument_types = [
        ArgumentType::known(left.clone()),
        ArgumentType::known(right.clone()),
    ];
    let equality = matches!(op, Equal | NotEqual);
    let (signature, hook, result) = if equality
        && left == right
        && let Some(signature) = context.signatures.explicit_method(
            "PartialEq",
            &name("eq"),
            &argument_types,
            context.sources,
        )? {
        (
            signature,
            "PartialEq::eq",
            if matches!(op, Equal) {
                ComparisonResult::Predicate
            } else {
                ComparisonResult::NegatedPredicate
            },
        )
    } else if let Some(signature) = resolve_overload(
        &name(direct),
        &argument_types,
        &[],
        Some(Type::Bool),
        context,
    )? {
        (signature, direct, ComparisonResult::Predicate)
    } else if matches!(op, NotEqual)
        && matches!(left, Type::Unit | Type::Record { .. })
        && left == right
        && let Some(signature) = resolve_overload(
            &name(hooks::EQUAL),
            &argument_types,
            &[],
            Some(Type::Bool),
            context,
        )?
    {
        (signature, hooks::EQUAL, ComparisonResult::NegatedPredicate)
    } else if equality && left == right && aggregate::derived(&left) {
        return Ok(Relation::Hook {
            position: operator.position,
            function: context
                .signatures
                .equality(&left, operator.position, context.sources)?,
            references: [None; 2],
            result: if matches!(op, Equal) {
                ComparisonResult::Predicate
            } else {
                ComparisonResult::NegatedPredicate
            },
        });
    } else if left == right
        && ((equality && aggregate::native(&left))
            || (!equality && left.supports_order(context.ordering)))
    {
        return Ok(Relation::Native(op));
    } else if !equality
        && let Some(signature) = resolve_overload(
            &name(hooks::COMPARE),
            &argument_types,
            &[],
            Some(context.ordering.clone()),
            context,
        )?
    {
        (signature, hooks::COMPARE, ComparisonResult::Ordering(op))
    } else {
        let message = if left != right {
            format!("'{}' requires operands of the same type", operator.text)
        } else if equality {
            format!("{left:?} values do not support equality")
        } else {
            format!("{left:?} values do not support ordering")
        };
        return Err(error(context.sources, operator, message));
    };
    let expected = if matches!(result, ComparisonResult::Ordering(_)) {
        context.ordering
    } else {
        &Type::Bool
    };
    if signature.result.as_ref() != Some(expected) {
        return Err(error(
            context.sources,
            operator,
            format!(
                "'{}' expects {expected:?} from '{hook}', got {:?}",
                operator.text,
                signature.result.as_ref().unwrap_or(&Type::Unit)
            ),
        ));
    }
    let mut references = [None; 2];
    let mut seen = HashSet::new();
    for (i, (_, by_ref)) in signature.parameters.iter().enumerate() {
        if *by_ref {
            let Some(arguments) = operands else {
                return Err(error(
                    context.sources,
                    operator,
                    "derived equality cannot pass a field by ref",
                ));
            };
            references[i] = Some(reference_argument(
                arguments[i].0,
                arguments[i].1,
                hook,
                i,
                &mut seen,
                context.sources,
            )?);
        }
    }
    Ok(Relation::Hook {
        position: operator.position,
        function: signature.id,
        references,
        result,
    })
}
