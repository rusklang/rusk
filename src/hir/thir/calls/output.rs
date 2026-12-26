//! Select a writer for a single output item without consulting ordinary
//! functions or inherent methods. Separators belong to the outer statement.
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

pub(in crate::hir::thir) fn output_value(
    expression: &ast::Expression,
    value: Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<crate::hir::OutputValue, String> {
    use crate::hir::OutputValue;
    let ty = value.ty(locals);
    let position = expression.position();
    let variable = matches!(
        (expression, &value),
        (ast::Expression::Name(_), Value::Local(_, _))
    );
    let writer = if context.signatures.contracts.checking() && ty.contains_result() {
        check_items(
            &ty,
            &ast::Lexeme {
                text: "write".into(),
                position,
            },
            context,
        )?;
        let placeholder = context.signatures.defer(callable::Deferred::Writer {
            ty,
            site: position,
            variable,
        });
        Some((placeholder, false, position))
    } else {
        writer(&ty, position, variable, context)?.map(|(f, by_ref)| (f, by_ref, position))
    };
    Ok(OutputValue { value, writer })
}

fn check_items(ty: &Type, site: &ast::Lexeme, context: &Lowering<'_, '_>) -> Result<(), String> {
    match ty {
        Type::Tuple(fields) => {
            for field in fields.iter() {
                check_items(field, site, context)?;
            }
        }
        Type::Vector(element) => check_items(element, site, context)?,
        _ if !ty.contains_result() => {
            context
                .signatures
                .contracts
                .require("Writable", ty, site, context.sources)?
        }
        _ => {}
    }
    Ok(())
}

pub(in crate::hir::thir) fn writer(
    ty: &Type,
    position: crate::source::Position,
    variable: bool,
    context: &Lowering<'_, '_>,
) -> Result<Option<(crate::hir::FunctionId, bool)>, String> {
    if ty.has_builtin_writer() {
        return Ok(None);
    }
    let contracts = &context.signatures.contracts;
    let site = ast::Lexeme {
        text: "write".into(),
        position,
    };
    let (provider, method) =
        if let Err(primary) = contracts.require("Writable", ty, &site, context.sources) {
            contracts
                .require("WritableMut", ty, &site, context.sources)
                .map_err(|why| {
                    format!(
                        "{primary}\n{why}\n{}",
                        error(context.sources, &site, missing_writer(ty, &site, context))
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
    if by_ref && !variable {
        return Err(error(
            context.sources,
            &name,
            "ref output writer requires a variable",
        ));
    }
    Ok(Some((signature.id, by_ref)))
}
