//! Select a writer for a single output item without consulting ordinary
//! functions or inherent methods. Separators belong to the outer statement.
use super::super::contracts::Target;
use super::*;

#[cold]
fn missing_writer(mut ty: &Type, site: &ast::Lexeme, context: &Lowering<'_, '_>) -> String {
    let mut path = String::new();
    loop {
        match ty {
            Type::Vector(item) => {
                path.push_str("[]");
                ty = item;
            }
            Type::Tuple(items) => {
                let Some((index, item)) = items.iter().enumerate().find(|(_, t)| {
                    context
                        .signatures
                        .contracts
                        .require("Writable", t, site, context.sources)
                        .is_err()
                }) else {
                    break;
                };
                path.push_str(&format!("[{index}]"));
                ty = item;
            }
            _ => break,
        }
    }
    let mut reason = format!("no output writer for {ty:?}");
    if !path.is_empty() {
        reason.push_str(&format!(" at item{path} (requires Writable)"));
    }
    reason
}

pub(in crate::hir::lower) fn output_value(
    expression: &ast::Expression,
    value: Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<crate::hir::OutputValue, String> {
    use crate::hir::OutputValue;
    let ty = value.ty(locals);
    if ty.has_builtin_writer() {
        return Ok(OutputValue {
            value,
            writer: None,
        });
    }
    let contracts = &context.signatures.contracts;
    let position = expression.position();
    let site = ast::Lexeme {
        text: "write".into(),
        position,
    };
    let mutable = matches!(
        context.dispatch.get(&position),
        Some(Target::Trait(id)) if Some(*id) == contracts.trait_id("WritableMut")
    );
    let (provider, method) = if mutable {
        ("WritableMut", "write_mut")
    } else if let Err(primary) = contracts.require("Writable", &ty, &site, context.sources) {
        contracts
            .require("WritableMut", &ty, &site, context.sources)
            .map_err(|why| {
                format!(
                    "{primary}\n{why}\n{}",
                    error(context.sources, &site, missing_writer(&ty, &site, context))
                )
            })?;
        ("WritableMut", "write_mut")
    } else {
        ("Writable", "write")
    };
    let name = ast::Lexeme {
        text: method.into(),
        position,
    };
    let signature = context
        .signatures
        .trait_method(
            provider,
            true,
            &name,
            &[ArgumentType::known(ty.clone())],
            context.sources,
        )?
        .ok_or_else(|| {
            error(
                context.sources,
                &name,
                format!("missing {provider}::{method} for {ty:?}"),
            )
        })?;
    let by_ref = signature.parameters[0].1;
    if by_ref
        && !matches!(
            (expression, &value),
            (ast::Expression::Name(_), Value::Local(_, _))
        )
    {
        return Err(error(
            context.sources,
            &name,
            "ref output writer requires a variable",
        ));
    }
    Ok(OutputValue {
        value,
        writer: Some((signature.id, by_ref, expression.position())),
    })
}
