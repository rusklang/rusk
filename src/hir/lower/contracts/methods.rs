//! Materialize an impl's methods once, before ordinary function indexing.
//! Static dispatch then shares the existing inference and ABI machinery.
use super::*;
use ast::{AssociatedItem, Function};

pub(in crate::hir::lower) struct Method {
    pub(in crate::hir::lower) function: Function,
    pub(in crate::hir::lower) inherent: bool,
    pub(in crate::hir::lower) target: TypeName,
}

pub(in crate::hir::lower) fn methods(
    program: &ast::Program,
    sources: &SourceFiles,
) -> Result<Vec<Method>, String> {
    let mut methods = Vec::new();
    let traits: HashMap<_, _> = program
        .contracts
        .iter()
        .filter_map(|c| match &c.head {
            ContractHead::Trait { name, .. } => Some((&name.text, c)),
            _ => None,
        })
        .collect();
    for imp in &program.contracts {
        let ContractHead::Impl {
            target,
            implemented,
        } = &imp.head
        else {
            continue;
        };
        let definition = implemented
            .as_ref()
            .and_then(|tr| traits.get(&tr.name.text).copied());
        let defaults = definition
            .into_iter()
            .flat_map(|d| &d.items)
            .filter(|item| {
                item.has_definition()
                    && !imp.items.iter().any(|i| i.name().text == item.name().text)
            });
        let mut substitutions = HashMap::from([("Self".to_owned(), target)]);
        for i in imp
            .items
            .iter()
            .chain(definition.into_iter().flat_map(|d| &d.items))
        {
            if let AssociatedItem::Type {
                name,
                value: Some(ty),
                ..
            } = i
            {
                substitutions
                    .entry(format!("Self::{}", name.text))
                    .or_insert(ty);
            }
        }
        for (item, default) in imp
            .items
            .iter()
            .map(|i| (i, false))
            .chain(defaults.map(|i| (i, true)))
        {
            let AssociatedItem::Function { declaration, .. } = item else {
                continue;
            };
            let mut f = declaration.as_ref().clone();
            let mut bindings = substitutions.clone();
            if default && let (Some(tr), Some(def)) = (implemented, definition) {
                for (p, v) in def.parameters.iter().zip(&tr.arguments) {
                    bindings.insert(p.name.text.clone(), v);
                }
            }
            for p in &mut f.parameters {
                p.ty = replace(&p.ty, &bindings, sources)?;
            }
            if let Some(t) = &mut f.result {
                *t = replace(t, &bindings, sources)?;
            }
            f.type_parameters
                .splice(0..0, imp.parameters.iter().cloned());
            f.predicates.extend(imp.predicates.iter().cloned());
            methods.push(Method {
                function: f,
                inherent: implemented.is_none(),
                target: target.clone(),
            });
        }
    }
    Ok(methods)
}

fn replace(
    ty: &TypeName,
    bindings: &HashMap<String, &TypeName>,
    sources: &SourceFiles,
) -> Result<TypeName, String> {
    if let Some(value) = bindings.get(&ty.name.text) {
        if !ty.arguments.is_empty() {
            return Err(error(
                sources,
                &ty.name,
                "associated type does not take type arguments",
            ));
        }
        return Ok((*value).clone());
    }
    let arguments = ty
        .arguments
        .iter()
        .map(|arg| replace(arg, bindings, sources))
        .collect::<Result<_, _>>()?;
    Ok(TypeName {
        name: ty.name.clone(),
        arguments,
    })
}
