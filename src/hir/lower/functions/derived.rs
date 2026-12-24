//! Synthesize the field initializers of a Default implementation. Resolve
//! each field through the trait, even if its type has an inherent default().
use super::*;
use crate::hir::{Call, Statement, Value};

pub(super) fn default_body(
    site: &ast::Lexeme,
    result: Option<&Type>,
    context: &Lowering<'_, '_>,
) -> Result<Vec<Statement>, String> {
    let Some(ty @ Type::Record { .. }) = result else {
        return Err(error(context.sources, site, "Default requires a struct"));
    };
    let types = super::super::records::concrete_layout(&context.records.borrow(), ty);
    let mut fields = Vec::with_capacity(types.len());
    let signatures = context.signatures;
    let provider = signatures
        .contracts
        .trait_id("Default")
        .ok_or_else(|| error(context.sources, site, "missing Default trait"))?;
    for (index, field) in types.into_iter().enumerate() {
        let selected = signatures.associated("default").find_map(|(decl, owner)| {
            if signatures.method_info[&decl.index].trait_id != Some(provider) {
                return None;
            }
            let mut initial = decl.initial_types(&[])?;
            if !owner.matches_owner(&field, &mut initial) {
                return None;
            }
            let types = decl.infer_with_bindings(&[], &[], initial, Some(field.clone()))?;
            Some((decl, types))
        });
        let Some((decl, args)) = selected else {
            return Err(error(
                context.sources,
                site,
                format!("cannot derive Default for field of type {field:?}"),
            ));
        };
        signatures
            .contracts
            .check_call(decl, &args, site.position, context.sources)?;
        let signature =
            signatures.instantiate(decl, args, vec![], site.position, context.sources)?;
        fields.push((
            index,
            Value::Call {
                call: Call {
                    position: site.position,
                    receiver: None,
                    function: signature.id,
                    arguments: vec![],
                },
                result: field,
            },
        ));
    }
    Ok(vec![Statement::Return(Some(Value::Record {
        ty: ty.clone(),
        fields,
    }))])
}
