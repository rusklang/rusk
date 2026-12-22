use super::*;

pub(in crate::hir::lower) fn trait_operator<const N: usize>(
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

pub(in crate::hir::lower) fn operator_hook<const N: usize>(
    (hook, position): (&str, crate::source::Position),
    operands: [&ast::Expression; N],
    values: [Value; N],
    locals: &[Type],
    context: &Lowering<'_, '_>,
    expected: Option<Type>,
    missing: String,
) -> Result<Value, String> {
    let name = ast::Lexeme {
        text: hook.into(),
        position,
    };
    let types = values
        .each_ref()
        .map(|v| ArgumentType::from_value(v, locals));
    let signature = resolve_overload(&name, &types, &[], expected, context)?
        .ok_or_else(|| position.diagnostic(context.sources, missing))?;
    bind_operator(&name, &signature, operands, values, locals, context)
}

pub(in crate::hir::lower) struct MutationHook {
    name: ast::Lexeme,
    signature: std::rc::Rc<Signature>,
}

impl MutationHook {
    pub(in crate::hir::lower) fn assignment(
        position: crate::source::Position,
        ty: &Type,
        context: &Lowering<'_, '_>,
    ) -> Result<Option<Self>, String> {
        if !matches!(ty, Type::Record { .. } | Type::Enum(_)) {
            return Ok(None);
        }
        let name = ast::Lexeme {
            text: "assign".into(),
            position,
        };
        let args = [
            ArgumentType::known(ty.clone()),
            ArgumentType::known(ty.clone()),
        ];
        let signature =
            context
                .signatures
                .trait_method("Assign", true, &name, &args, context.sources)?;
        Ok(signature.map(|signature| Self { name, signature }))
    }

    pub(in crate::hir::lower) fn resolve(
        name: ast::Lexeme,
        target: &Type,
        source: &Value,
        locals: &[Type],
        context: &Lowering<'_, '_>,
    ) -> Result<Option<Self>, String> {
        let args = [
            ArgumentType::known(target.clone()),
            ArgumentType::from_value(source, locals),
        ];
        let Some(signature) = resolve_overload(&name, &args, &[], None, context)? else {
            return Ok(None);
        };
        if !signature.parameters[0].1 || !matches!(signature.result, None | Some(Type::Unit)) {
            return Err(error(
                context.sources,
                &name,
                format!(
                    "'{}' requires a ref receiver and must return Unit",
                    name.text
                ),
            ));
        }
        Ok(Some(Self { name, signature }))
    }

    pub(in crate::hir::lower) fn bind(
        self,
        (lhs, rhs): (&ast::Expression, &ast::Expression),
        left: LocalId,
        right: Value,
        locals: &[Type],
        context: &Lowering<'_, '_>,
    ) -> Result<Call, String> {
        bind_arguments(
            &self.name,
            [lhs, rhs].into_iter(),
            &self.signature,
            vec![Value::Local(left, None), right],
            locals,
            context,
        )
    }

    pub(in crate::hir::lower) fn apply(
        self,
        (lhs, rhs): (&ast::Expression, &ast::Expression),
        left: LocalId,
        right: Value,
        locals: &[Type],
        context: &Lowering<'_, '_>,
    ) -> Result<Value, String> {
        let call = self.bind((lhs, rhs), left, right, locals, context)?;
        Ok(Value::Block {
            statements: vec![super::super::Statement::Call(call)],
            tail: Box::new(Value::Local(left, None)),
        })
    }
}

fn compound_name(op: crate::hir::IntegerOp, position: crate::source::Position) -> ast::Lexeme {
    ast::Lexeme {
        text: format!("__i{}", &op.hook()[2..]),
        position,
    }
}

pub(in crate::hir::lower) fn builtin_update(
    op: crate::hir::IntegerOp,
    position: crate::source::Position,
    target: &Type,
    source: &Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> bool {
    if op
        .result(target.clone(), source.ty(locals), context.ordering)
        .as_ref()
        != Some(target)
    {
        return false;
    }
    // An explicit in-place overload can override primitive updates in user code.
    // Library loops must keep their own arithmetic even when Int is overloaded.
    if context.standard_library || op.contract().is_some() {
        return true;
    }
    let name = compound_name(op, position);
    !context.signatures.named(&name).any(|decl| {
        decl.function.origin == ast::FunctionOrigin::User
            && decl.argument_order(2, &[]).is_ok_and(|order| {
                let args = [
                    ArgumentType::known(target.clone()),
                    ArgumentType::from_value(source, locals),
                ];
                decl.infer(&args, &order, &[], None).is_some()
            })
    })
}

pub(in crate::hir::lower) fn compound_hook(
    (op, position): (crate::hir::IntegerOp, crate::source::Position),
    (lhs, rhs): (&ast::Expression, &ast::Expression),
    (left, right): (LocalId, Value),
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let expected = locals[left.0].clone();
    let message = "invalid operand types for compound assignment";
    if let Some(contract) = op.contract() {
        let (provider, method) = contract.update;
        let site = ast::Lexeme {
            text: format!("{}=", contract.symbol),
            position,
        };
        context.signatures.contracts.require_operation(
            provider,
            &expected,
            Some(&right.ty(locals)),
            &site,
            context.sources,
        )?;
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
        return MutationHook { name, signature }.apply((lhs, rhs), left, right, locals, context);
    }
    let name = compound_name(op, position);
    if let Some(hook) = MutationHook::resolve(name, &expected, &right, locals, context)? {
        return hook.apply((lhs, rhs), left, right, locals, context);
    }
    if !matches!(
        op,
        crate::hir::IntegerOp::Minimum | crate::hir::IntegerOp::Maximum
    ) && !matches!(expected, Type::Record { .. } | Type::Enum(_))
        && !matches!(right.ty(locals), Type::Record { .. } | Type::Enum(_))
    {
        return Err(position.diagnostic(context.sources, message));
    }
    let result = operator_hook(
        (op.hook(), position),
        [lhs, rhs],
        [Value::Local(left, None), right],
        locals,
        context,
        Some(expected.clone()),
        message.into(),
    )?;
    let result = require_type(
        result,
        expected.clone(),
        locals,
        position,
        context.sources,
        message,
    )?;
    if let Some(hook) = MutationHook::assignment(position, &expected, context)? {
        hook.apply((lhs, rhs), left, result, locals, context)
    } else {
        Ok(result)
    }
}

pub(in crate::hir::lower) fn bind_operator<const N: usize>(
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
