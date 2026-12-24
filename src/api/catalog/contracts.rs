//! Present the source-level contract, including conditions that apply to
//! every method of an implementation.
use super::*;

pub(super) fn bounds(items: &[ast::TraitBound]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let parts = items
        .iter()
        .map(|b| {
            let mut args = b.arguments.iter().map(type_text).collect::<Vec<_>>();
            args.extend(
                b.bindings
                    .iter()
                    .map(|(k, t)| format!("{} = {}", k.text, type_text(t))),
            );
            format!("{}{}", b.name.text, generic_suffix(&args))
        })
        .collect::<Vec<_>>();
    format!(": {}", parts.join(" + "))
}

pub(super) fn predicates(predicates: &[ast::Predicate]) -> String {
    if predicates.is_empty() {
        return String::new();
    }
    let constraints = predicates
        .iter()
        .map(|p| format!("{}{}", type_text(&p.subject), bounds(&p.bounds)))
        .collect::<Vec<_>>();
    format!(" where {}", constraints.join(", "))
}

pub(super) fn header(origin: Origin, file: &str, decl: &ast::Contract) -> Entry {
    let params = generics(&decl.parameters);
    let suffix = generic_suffix(&params);
    let (name, kind, text) = match &decl.head {
        ast::ContractHead::Trait { name, parents } => (
            name,
            "trait",
            format!("trait {}{suffix}{}", name.text, bounds(parents)),
        ),
        ast::ContractHead::Impl {
            implemented,
            target,
        } => {
            let trait_name = implemented
                .as_ref()
                .map(|t| format!("{} for ", type_text(t)))
                .unwrap_or_default();
            (
                &target.name,
                "impl",
                format!("impl{suffix} {trait_name}{}", type_text(target)),
            )
        }
    };
    let mut e = entry(
        origin,
        file,
        name,
        kind,
        format!("{text}{}", predicates(&decl.predicates)),
        None,
    );
    e.position.line = decl.position.line;
    e.position.column = decl.position.column;
    e.type_parameters = params;
    e
}

pub(super) fn member(origin: Origin, file: &str, owner: &str, item: &ast::AssociatedItem) -> Entry {
    let mut e = match item {
        ast::AssociatedItem::Type {
            name,
            bounds: required,
            value,
        } => {
            let default = value
                .as_ref()
                .map(|t| format!(" = {}", type_text(t)))
                .unwrap_or_default();
            entry(
                origin,
                file,
                name,
                "associated type",
                format!("type {}{}{default}", name.text, bounds(required)),
                None,
            )
        }
        ast::AssociatedItem::Constant { name, ty, .. } => entry(
            origin,
            file,
            name,
            "associated constant",
            format!("const {}: {}", name.text, type_text(ty)),
            None,
        ),
        ast::AssociatedItem::Function { declaration: f, .. } => {
            let mut e = function(origin, file, f);
            e.kind = if f.parameters.first().is_some_and(|p| p.name.text == "self") {
                "method"
            } else {
                "associated function"
            };
            e
        }
    };
    e.owner = Some(owner.to_string());
    e
}
