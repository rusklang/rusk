use super::{Lowering, error, lower_expected};
use crate::hir::types::GenericArgument;
use crate::{
    hir::{LocalId, Type, Value},
    syntax::ast,
};
use std::{cell::RefCell, collections::HashMap};

pub(in crate::hir) type RecordFields = Vec<(String, super::generics::Pattern)>;
pub(super) type Records = RefCell<Vec<RecordFields>>;

pub(super) fn record_type(
    name: &ast::Lexeme,
    arguments: &[GenericArgument],
    context: &Lowering<'_, '_>,
) -> Result<Option<Type>, String> {
    use super::generics::TypeBinding;
    let Some(binding) = context.types.get(name.text.as_str()) else {
        return Ok(None);
    };
    match binding {
        TypeBinding::RecordTemplate(definition)
            if definition.parameter_kinds.len() == arguments.len() =>
        {
            if !definition
                .parameter_kinds
                .iter()
                .zip(arguments)
                .all(|(kind, arg)| *kind == arg.constant_kind())
            {
                return Err(error(
                    context.sources,
                    name,
                    "record generic argument kind mismatch",
                ));
            }
            Ok(Some(Type::Record {
                definition: definition.clone(),
                arguments: arguments.into(),
            }))
        }
        TypeBinding::RecordTemplate(definition) => Err(error(
            context.sources,
            name,
            format!(
                "type '{}' expects {} type arguments",
                name.text,
                definition.parameter_kinds.len()
            ),
        )),
        _ if matches!(binding.ty(), Some(Type::Record { .. })) && arguments.is_empty() => {
            Ok(binding.ty().cloned())
        }
        _ => Ok(None),
    }
}

impl crate::hir::Program {
    pub(crate) fn record_layout(&self, ty: &Type) -> Vec<Type> {
        concrete_layout(&self.records, ty)
    }
}

pub(super) fn concrete_layout(records: &[RecordFields], ty: &Type) -> Vec<Type> {
    match ty {
        Type::Tuple(items) => items.to_vec(),
        Type::Record {
            definition,
            arguments,
        } => {
            let bindings: Vec<_> = arguments.iter().cloned().map(Some).collect();
            records[definition.id]
                .iter()
                .map(|(_, p)| p.substitute(&bindings).expect("concrete record layout"))
                .collect()
        }
        _ => unreachable!("expected aggregate type"),
    }
}

pub(super) fn mutable_fields(
    owner: &Type,
    position: crate::source::Position,
    sources: &crate::source::SourceFiles,
) -> Result<(), String> {
    if let Type::Record { definition, .. } = owner
        && definition.access == crate::types::RecordAccess::Immutable
    {
        return Err(position.diagnostic(
            sources,
            format!("fields of '{}' are immutable", definition.name),
        ));
    }
    Ok(())
}

pub(super) fn check_access(
    definition: &crate::hir::types::RecordType,
    name: &ast::Lexeme,
    sources: &crate::source::SourceFiles,
) -> Result<(), String> {
    if definition.access != crate::types::RecordAccess::Public
        && definition.position.file != name.position.file
    {
        return Err(error(
            sources,
            name,
            format!("fields of '{}' are private", definition.name),
        ));
    }
    Ok(())
}

// Resolve field positions without retaining a borrow of the layout table while
// checking expressions, which may introduce new records or closures.
pub(super) fn initializer_indices(
    definition: &crate::hir::types::RecordType,
    layout: &RecordFields,
    name: &ast::Lexeme,
    fields: &[(ast::Lexeme, ast::Expression)],
    sources: &crate::source::SourceFiles,
) -> Result<Vec<usize>, String> {
    if !definition.variants.is_empty() {
        return Err(error(sources, name, "enum construction requires a variant"));
    }
    if definition.access != crate::types::RecordAccess::Public
        && definition.position.file != name.position.file
    {
        return Err(error(
            sources,
            name,
            format!(
                "cannot initialize opaque type '{}' with fields",
                definition.name
            ),
        ));
    }
    let mut seen = vec![false; layout.len()];
    let mut indices = Vec::with_capacity(fields.len());
    for (label, _) in fields {
        let Some(i) = layout.iter().position(|(field, _)| *field == label.text) else {
            return Err(error(
                sources,
                label,
                format!("unknown field '{}' of {}", label.text, definition.name),
            ));
        };
        if std::mem::replace(&mut seen[i], true) {
            return Err(error(
                sources,
                label,
                format!("duplicate initializer for '{}'", label.text),
            ));
        }
        indices.push(i);
    }
    if let Some(i) = seen.iter().position(|v| !v) {
        return Err(error(
            sources,
            name,
            format!("missing field '{}'", layout[i].0),
        ));
    }
    Ok(indices)
}

pub(super) fn field(
    owner: &Type,
    name: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<(usize, Type), String> {
    let Type::Record {
        definition,
        arguments,
    } = owner
    else {
        return Err(error(
            context.sources,
            name,
            format!("{owner:?} has no field '{}'", name.text),
        ));
    };
    check_access(definition, name, context.sources)?;
    context.records.borrow()[definition.id]
        .iter()
        .enumerate()
        .find(|(_, (field, _))| *field == name.text)
        .map(|(i, (_, pattern))| {
            let bindings: Vec<_> = arguments.iter().cloned().map(Some).collect();
            (
                i,
                pattern.substitute(&bindings).expect("concrete field type"),
            )
        })
        .ok_or_else(|| {
            error(
                context.sources,
                name,
                format!("unknown field '{}' of {owner:?}", name.text),
            )
        })
}

pub(super) fn construct(
    name: &ast::Lexeme,
    type_arguments: &[ast::TypeName],
    fields: &[(ast::Lexeme, ast::Expression)],
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let arguments = type_arguments
        .iter()
        .map(|t| super::generics::resolve_argument(t, context.types, context.sources))
        .collect::<Result<Vec<_>, _>>()?;
    let Some(ty) = record_type(name, &arguments, context)? else {
        return Err(error(
            context.sources,
            name,
            if context.types.contains_key(name.text.as_str()) {
                format!("expected struct type '{}'", name.text)
            } else {
                format!("unknown type '{}'", name.text)
            },
        ));
    };
    let Type::Record {
        definition,
        arguments,
    } = &ty
    else {
        unreachable!()
    };
    let indices = initializer_indices(
        definition,
        &context.records.borrow()[definition.id],
        name,
        fields,
        context.sources,
    )?;
    let bindings_by_type: Vec<_> = arguments.iter().cloned().map(Some).collect();
    let mut values = Vec::with_capacity(fields.len());
    for ((label, expr), i) in fields.iter().zip(indices) {
        let expected = context.records.borrow()[definition.id][i]
            .1
            .substitute(&bindings_by_type)
            .expect("concrete field type");
        let mut value = lower_expected(expr, bindings, locals, context, Some(expected.clone()))?;
        value.infer_vector_type(expected.clone());
        if !context.compatible(name.position, &expected, &value.ty(locals)) {
            return Err(error(
                context.sources,
                label,
                format!(
                    "field '{}' expects {expected:?}, got {:?}",
                    label.text,
                    value.ty(locals)
                ),
            ));
        }
        values.push((i, value));
    }
    Ok(Value::Record { ty, fields: values })
}

pub(super) fn pattern<'ast>(
    owner: &ast::TypeName,
    fields: &'ast [ast::PatternField],
    ty: &Type,
    context: &Lowering<'_, '_>,
    mut lower: impl FnMut(&'ast ast::Pattern, Type) -> Result<crate::hir::Pattern, String>,
) -> Result<crate::hir::Pattern, String> {
    use crate::hir::Pattern;
    super::type_declarations::check_qualifier(owner, ty, context)?;
    let Type::Record {
        definition,
        arguments,
    } = ty
    else {
        return Err(error(
            context.sources,
            &owner.name,
            "record pattern requires a struct",
        ));
    };
    if !definition.variants.is_empty() {
        return Err(error(
            context.sources,
            &owner.name,
            "record pattern requires a struct",
        ));
    }
    let args: Vec<_> = arguments.iter().cloned().map(Some).collect();
    let mut resolved: Vec<_> = context.records.borrow()[definition.id]
        .iter()
        .map(|(_, field)| {
            (
                field.substitute(&args).expect("concrete field type"),
                Pattern::Wildcard,
            )
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut rest = false;
    for field in fields {
        match field {
            ast::PatternField::Rest(pos) => {
                if rest {
                    return Err(pos.diagnostic(context.sources, "duplicate struct pattern rest"));
                }
                rest = true;
            }
            ast::PatternField::Field(name, inner) => {
                if rest {
                    return Err(error(
                        context.sources,
                        name,
                        "struct pattern rest must be last",
                    ));
                }
                let (i, field_type) = self::field(ty, name, context)?;
                if !seen.insert(i) {
                    return Err(error(
                        context.sources,
                        name,
                        "duplicate struct pattern field",
                    ));
                }
                resolved[i].1 = lower(inner, field_type)?;
            }
        }
    }
    if !rest && seen.len() != resolved.len() {
        return Err(error(
            context.sources,
            &owner.name,
            "missing struct pattern fields",
        ));
    }
    Ok(Pattern::Fields(resolved))
}
