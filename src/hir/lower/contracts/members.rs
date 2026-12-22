use super::*;
use ast::AssociatedItem;

impl Contracts<'_> {
    pub(super) fn check_members(
        &self,
        decl: &Contract,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let mut names = HashMap::new();
        for item in &decl.items {
            let name = item.name();
            if let Some(first) = names.insert(&name.text, name) {
                return Err(duplicate(sources, "associated item", name, first));
            }
            if matches!(decl.head, ContractHead::Impl { .. }) && !item.has_definition() {
                return Err(error(
                    sources,
                    name,
                    format!("implementation of '{}' requires a definition", name.text),
                ));
            }
            match item {
                AssociatedItem::Type { bounds, .. } => self.check_bounds(bounds, sources)?,
                AssociatedItem::Function { declaration: f, .. } => {
                    self.check_parameters(&f.type_parameters, &f.predicates, sources)?
                }
                AssociatedItem::Constant { .. } => {}
            }
        }
        Ok(())
    }
}

pub(super) fn compare(
    implementation: &Contract,
    definition: &Contract,
    name: &Lexeme,
    sources: &SourceFiles,
) -> Result<(), String> {
    for item in &implementation.items {
        let Some(required) = definition
            .items
            .iter()
            .find(|r| r.name().text == item.name().text)
        else {
            return Err(error(
                sources,
                item.name(),
                format!(
                    "'{}' is not a member of trait '{}'",
                    item.name().text,
                    name.text
                ),
            ));
        };
        let compatible = match (required, item) {
            (AssociatedItem::Type { .. }, AssociatedItem::Type { .. }) => true,
            (AssociatedItem::Constant { ty, .. }, AssociatedItem::Constant { ty: actual, .. }) => {
                ty.name.text == actual.name.text
                    || ty.name.text.starts_with("Self")
                    || definition
                        .parameters
                        .iter()
                        .any(|p| p.name.text == ty.name.text)
            }
            (
                AssociatedItem::Function { declaration: a, .. },
                AssociatedItem::Function { declaration: b, .. },
            ) => {
                a.type_parameters.len() == b.type_parameters.len()
                    && a.parameters.len() == b.parameters.len()
                    && a.result.is_some() == b.result.is_some()
                    && a.parameters.iter().zip(&b.parameters).all(|(x, y)| {
                        x.by_ref == y.by_ref
                            && x.named == y.named
                            && (!x.named || x.name.text == y.name.text)
                            && (x.name.text == "self") == (y.name.text == "self")
                    })
            }
            _ => false,
        };
        if !compatible {
            return Err(format!(
                "{}\n{}",
                error(
                    sources,
                    item.name(),
                    format!(
                        "incompatible declaration of '{}' for trait '{}'",
                        item.name().text,
                        name.text
                    )
                ),
                error(sources, required.name(), "required by this declaration")
            ));
        }
    }
    for required in &definition.items {
        if !required.has_definition()
            && !implementation
                .items
                .iter()
                .any(|i| i.name().text == required.name().text)
        {
            return Err(format!(
                "{}\n{}",
                error(
                    sources,
                    name,
                    format!(
                        "missing required item '{}' for trait '{}'",
                        required.name().text,
                        name.text
                    )
                ),
                error(sources, required.name(), "required here")
            ));
        }
    }
    Ok(())
}
