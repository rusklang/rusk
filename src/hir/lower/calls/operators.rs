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

pub(in crate::hir::lower) fn binary_method(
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
    if let Some(ordered) = fallback
        && let Some(super::super::contracts::Target::Trait(id)) =
            context.dispatch.get(&operator.position)
        && Some(*id) == contracts.trait_id("PartialOrd")
    {
        return Ok(("PartialOrd", ordered));
    }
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

pub(in crate::hir::lower) fn builtin_update(
    op: crate::hir::IntegerOp,
    target: &Type,
    source: &Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> bool {
    op.result(target.clone(), source.ty(locals), context.ordering)
        .as_ref()
        == Some(target)
}

pub(in crate::hir::lower) fn compound_hook(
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
    MutationHook { name, signature }.apply((lhs, rhs), left, right, locals, context)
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
