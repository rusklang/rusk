//! Associated constants share their value domain with constant parameters.
use super::*;
use crate::hir::types::{Constant, ConstantKind};
use ast::{AssociatedItem, Expression};

pub(super) fn kind(ty: &TypeName, sources: &SourceFiles) -> Result<ConstantKind, String> {
    match ty.name.text.as_str() {
        "Int" if ty.arguments.is_empty() => Ok(ConstantKind::Int),
        "Bool" if ty.arguments.is_empty() => Ok(ConstantKind::Bool),
        _ => Err(error(
            sources,
            &ty.name,
            "associated constant requires Int or Bool",
        )),
    }
}

pub(super) fn collect(
    implementation: &Contract,
    definition: Option<&Contract>,
    types: &TypeBindings<'_>,
    sources: &SourceFiles,
) -> Result<HashMap<String, Term>, String> {
    let mut constants = HashMap::new();
    let defaults = definition.into_iter().flat_map(|d| &d.items).filter(|i| {
        !implementation
            .items
            .iter()
            .any(|other| other.name().text == i.name().text)
    });
    let substitution = substitution::Substitution::new(implementation, definition);
    for (item, from_trait) in implementation
        .items
        .iter()
        .map(|i| (i, false))
        .chain(defaults.map(|i| (i, true)))
    {
        let AssociatedItem::Constant {
            name,
            ty,
            value: Some(value),
        } = item
        else {
            continue;
        };
        let expected = kind(ty, sources)?;
        let invalid = || {
            value.position().diagnostic(
                sources,
                format!("expected a constant {} for '{}'", ty.name.text, name.text),
            )
        };
        let literal = match value.as_ref() {
            Expression::Number(number) => {
                Term::Constant(Constant::Int(number.text.parse().map_err(|_| invalid())?))
            }
            Expression::Bool { value, .. } => Term::Constant(Constant::Bool(*value)),
            Expression::Negate { operand, .. } => {
                let Expression::Number(number) = operand.as_ref() else {
                    return Err(invalid());
                };
                Term::Constant(Constant::Int(
                    format!("-{}", number.text).parse().map_err(|_| invalid())?,
                ))
            }
            Expression::Name(symbol) => {
                let actual = substitution.apply(
                    &TypeName {
                        name: symbol.clone(),
                        arguments: vec![],
                    },
                    from_trait,
                    sources,
                )?;
                if let Some(parameter) = implementation
                    .parameters
                    .iter()
                    .find(|p| p.name.text == actual.name.text)
                {
                    if generics::parameter_kinds(std::slice::from_ref(parameter), sources)?[0]
                        != Some(expected)
                    {
                        return Err(invalid());
                    }
                    Term::Variable(parameter.name.position)
                } else {
                    let crate::hir::types::GenericArgument::Constant(c) =
                        generics::resolve_argument(&actual, types, sources)?
                    else {
                        return Err(invalid());
                    };
                    Term::Constant(c)
                }
            }
            _ => return Err(invalid()),
        };
        if matches!(&literal,Term::Constant(c) if c.kind()!=expected) {
            return Err(invalid());
        }
        constants.insert(name.text.clone(), literal);
    }
    Ok(constants)
}

impl Contracts<'_> {
    pub(in crate::hir::thir) fn constant(
        &self,
        owner: &TypeName,
        member: &Lexeme,
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Option<Constant>, String> {
        if let Some(generics::TypeBinding::Constant(c)) =
            types.get(format!("{}::{}", owner.name.text, member.text).as_str())
        {
            return Ok(Some(c.clone()));
        }
        if let Some(c) = self.find_constant(
            self.inherent_constants.iter(),
            owner,
            member,
            types,
            sources,
        )? {
            return Ok(Some(c));
        }
        self.find_constant(
            self.implementations.values().flatten(),
            owner,
            member,
            types,
            sources,
        )
    }

    fn find_constant<'a, 'b: 'a>(
        &self,
        candidates: impl Iterator<Item = &'a Implementation<'b>>,
        owner: &TypeName,
        member: &Lexeme,
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Option<Constant>, String> {
        let mut result = None;
        let mut target = None;
        for i in candidates {
            if i.rule.head.len() != 1 {
                continue;
            }
            let Some(value) = i.rule.associated.get(&member.text) else {
                continue;
            };
            if target.is_none() {
                target = Some(Term::parse(owner, &[], types, sources)?);
            }
            let Some(bindings) = i.rule.matches(target.as_slice()) else {
                continue;
            };
            let Term::Constant(c) = value.substitute(&bindings) else {
                continue;
            };
            if !i.conditions.iter().all(|r| {
                self.prove(
                    r.apply(&bindings),
                    &mut Vec::new(),
                    &self.current.borrow().assumptions,
                    sources,
                )
                .is_ok()
            }) {
                continue;
            }
            if result.replace(c).is_some() {
                return Err(error(
                    sources,
                    member,
                    format!("ambiguous associated constant '{}'", member.text),
                ));
            }
        }
        Ok(result)
    }
}
