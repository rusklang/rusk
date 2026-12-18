use super::*;

// Distinguish identically named nominal types from separate lexical scopes.
pub(super) fn argument_type_names(
    types: impl Iterator<Item = Type>,
    sources: &SourceFiles,
) -> String {
    let mut first = HashMap::new();
    let mut ambiguous = HashSet::new();
    let arguments = types
        .map(|ty| {
            let position = match &ty {
                Type::Record { definition, .. } => Some(definition.position),
                Type::Enum(definition) => Some(definition.declaration),
                _ => None,
            };
            let name = format!("{ty:?}");
            if let Some(pos) = position
                && first
                    .insert(name.clone(), pos)
                    .is_some_and(|prev| prev != pos)
            {
                ambiguous.insert(name.clone());
            }
            (name, position)
        })
        .collect::<Vec<_>>();
    arguments
        .into_iter()
        .map(|(name, position)| {
            if let Some(pos) = position
                && ambiguous.contains(&name)
            {
                format!(
                    "{name} (declared at {}:{}:{})",
                    sources.path(pos.file).display(),
                    pos.line,
                    pos.column
                )
            } else {
                name
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(in crate::hir::lower) fn resolve_overload(
    name: &ast::Lexeme,
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<std::rc::Rc<Signature>>, String> {
    resolve_at(name, None, &[], values, explicit, expected, context)
}

pub(in crate::hir::lower) fn resolve_at(
    name: &ast::Lexeme,
    call_site: Option<&ast::Lexeme>,
    keywords: &[ast::Lexeme],
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<std::rc::Rc<Signature>>, String> {
    let use_intrinsic_body =
        call_site.is_some() && matches!(name.text.as_str(), "__bool__" | "__not__");
    let site = call_site.unwrap_or(name);
    let sources = context.sources;
    let mut matches = Vec::new();
    let mut shape_error = None;
    let mut accepted_shape = false;
    let mut shapes = Vec::new();
    for decl in context.signatures.named(name) {
        match decl.argument_order(values.len(), keywords) {
            Ok(order) => {
                accepted_shape = true;
                if let Some(types) = decl.infer(values, &order, explicit, expected.clone()) {
                    matches.push((decl, types, order));
                } else {
                    shapes.push((decl, order));
                }
            }
            Err(super::super::generics::ArgumentShapeError::Missing(i)) => {
                shape_error.get_or_insert((&decl.function.parameters[i].name, false));
            }
            Err(super::super::generics::ArgumentShapeError::Unknown(i)) => {
                shape_error.get_or_insert((&keywords[i], true));
            }
            Err(super::super::generics::ArgumentShapeError::Arity) => {}
        }
    }
    if !accepted_shape && let Some((parameter, unknown)) = shape_error {
        let (kind, pos) = if unknown {
            ("unknown", parameter.position)
        } else {
            ("missing required", site.position)
        };
        return Err(pos.diagnostic(
            sources,
            format!("{kind} named argument '{}'", parameter.text),
        ));
    }
    if matches.is_empty() && explicit.is_empty() {
        for (decl, order) in shapes {
            if let Some(types) =
                iterators::infer(decl, values, &order, expected.clone(), site, context)?
            {
                matches.push((decl, types, order));
            }
        }
    }
    if name.text == "map" {
        matches.retain(|(decl, types, _)| {
            decl.function.origin != ast::FunctionOrigin::Library
                || !matches!(types.last(), Some(GenericArgument::Type(Type::Unit)))
        });
    }
    // Input reader overloads are selected by the requested result.
    if name.text == "__read__"
        && let Some(expected) = &expected
    {
        matches.retain(|(decl, types, _)| {
            let types: Vec<_> = types.iter().cloned().map(Some).collect();
            decl.result
                .as_ref()
                .and_then(|result| result.substitute(&types))
                .as_ref()
                == Some(expected)
        });
        if matches.iter().any(|(decl, _, _)| decl.concrete()) {
            matches.retain(|(decl, _, _)| decl.concrete());
        }
    }
    if matches
        .iter()
        .any(|(d, _, _)| d.function.origin != ast::FunctionOrigin::Derived)
    {
        matches.retain(|(d, _, _)| d.function.origin != ast::FunctionOrigin::Derived);
    }
    if let Some(rank) = matches.iter().map(|(d, _, _)| d.rank).min() {
        matches.retain(|(d, _, _)| d.rank == rank);
        if matches.len() > 1 {
            let kind = if matches.iter().all(|(d, _, _)| !d.concrete()) {
                "ambiguous generic call"
            } else {
                "ambiguous call"
            };
            return Err(error(sources, site, format!("{kind} to '{}'", name.text)));
        }
        let (decl, types, order) = matches.pop().unwrap();
        // Inline standard operations at operator sites. Direct calls and callbacks
        // to a truth hook can use its ordinary Rusk function body.
        if decl.function.origin == ast::FunctionOrigin::Intrinsic && !use_intrinsic_body {
            return Ok(None);
        }
        let signature =
            context
                .signatures
                .instantiate(decl, types, order, site.position, sources)?;
        return Ok(Some(signature));
    }

    Ok(None)
}
