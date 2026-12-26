use super::*;

pub(in crate::hir::thir) fn trait_operator<const N: usize>(
    (provider, method): (&str, &str),
    operator: &ast::Lexeme,
    operands: [&ast::Expression; N],
    values: [Value; N],
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let name = ast::Lexeme {
        text: method.into(),
        position: operator.position,
    };
    let types = values
        .each_ref()
        .map(|v| ArgumentType::from_value(v, locals));
    let signature = context
        .signatures
        .trait_method(provider, true, &name, &types, context.sources)?
        .ok_or_else(|| {
            error(
                context.sources,
                operator,
                format!("missing {provider}::{method}"),
            )
        })?;
    bind_operator(&name, &signature, operands, values, locals, context)
}

/// If only the RHS depends on a callback, a rigid receiver must still
/// declare the operation. A concrete implementation for the eventual type
/// argument cannot supply an extra overload absent from the definition.
pub(in crate::hir::thir) fn check_operands(
    op: crate::hir::IntegerOp,
    update: bool,
    site: &ast::Lexeme,
    left: &Type,
    right: &Type,
    context: &Lowering<'_, '_>,
) -> Result<(), String> {
    if !matches!(left, Type::Rigid(_)) || left.delayed() || !right.delayed() {
        return Ok(());
    }
    let method = if update {
        op.contract().update
    } else {
        op.contract().binary
    };
    let contracts = &context.signatures.contracts;
    let mut allowed = contracts.operands(method.0, left);
    if op.ordered_method(update).is_some()
        && contracts
            .require("PartialOrd", left, site, context.sources)
            .is_ok()
    {
        allowed.push(left.clone());
    }
    if allowed.is_empty() {
        return contracts.require_operation(method.0, left, Some(right), site, context.sources);
    }
    context.signatures.defer(callable::Deferred::Operand {
        site: site.clone(),
        actual: right.clone(),
        allowed,
    });
    Ok(())
}

pub(in crate::hir::thir) fn binary_method(
    op: crate::hir::IntegerOp,
    update: bool,
    operator: &ast::Lexeme,
    left: &Type,
    right: &Type,
    context: &Lowering<'_, '_>,
) -> Result<(&'static str, &'static str), String> {
    let contract = op.contract();
    let method = if update {
        contract.update
    } else {
        contract.binary
    };
    let contracts = &context.signatures.contracts;
    let fallback = op.ordered_method(update).filter(|_| left == right);
    match contracts.require_operation(method.0, left, Some(right), operator, context.sources) {
        Ok(()) => Ok(method),
        Err(primary) => {
            let Some(ordered) = fallback else {
                return Err(primary);
            };
            contracts
                .require("PartialOrd", left, operator, context.sources)
                .map_err(|why| format!("{primary}\n{why}"))?;
            Ok(("PartialOrd", ordered))
        }
    }
}

pub(in crate::hir::thir) fn builtin_update(
    op: crate::hir::IntegerOp,
    target: &Type,
    source: &Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> bool {
    op.updates(target, source.ty(locals), context.ordering)
}

pub(in crate::hir::thir) fn compound_hook(
    (op, position): (crate::hir::IntegerOp, crate::source::Position),
    (lhs, rhs): (&ast::Expression, &ast::Expression),
    (left, right): (LocalId, Value),
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let expected = locals[left.0].clone();
    let site = ast::Lexeme {
        text: format!("{}=", op.contract().symbol),
        position,
    };
    if expected.delayed() || right.ty(locals).delayed() {
        check_operands(op, true, &site, &expected, &right.ty(locals), context)?;
        let values = vec![Value::Local(left, None), right];
        let inv = callable::Invocation::new(
            callable::Operation::Update(op),
            &site,
            [lhs, rhs],
            &values,
            locals,
            Some(Type::Unit),
        );
        let (call, _) = inv.reserve(None, values, context);
        return Ok(Value::Block {
            statements: vec![super::super::Statement::Call(call)],
            tail: Box::new(Value::Local(left, None)),
        });
    }
    let (provider, method) = binary_method(op, true, &site, &expected, &right.ty(locals), context)?;
    let name = ast::Lexeme {
        text: method.into(),
        position,
    };
    let args = [
        ArgumentType::known(expected),
        ArgumentType::from_value(&right, locals),
    ];
    let signature = context
        .signatures
        .trait_method(provider, true, &name, &args, context.sources)?
        .ok_or_else(|| {
            error(
                context.sources,
                &site,
                format!("missing {provider}::{method}"),
            )
        })?;
    let call = bind_arguments(
        &name,
        [lhs, rhs].into_iter(),
        &signature,
        vec![Value::Local(left, None), right],
        locals,
        context,
    )?;
    context
        .signatures
        .mark_operator(call.function, super::super::contracts::Operator::Update(op));
    Ok(Value::Block {
        statements: vec![super::super::Statement::Call(call)],
        tail: Box::new(Value::Local(left, None)),
    })
}

pub(super) fn bind_operator<const N: usize>(
    name: &ast::Lexeme,
    signature: &Signature,
    operands: [&ast::Expression; N],
    values: [Value; N],
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let result = signature.result.clone().ok_or_else(|| {
        error(
            context.sources,
            name,
            format!("'{}' does not return a value", name.text),
        )
    })?;
    let call = bind_arguments(
        name,
        operands.into_iter(),
        signature,
        Vec::from(values),
        locals,
        context,
    )?;
    Ok(Value::Call { call, result })
}
