//! Substitute trait arguments independently of implementation variables.
//! In particular impl<T> A<T> must not repeatedly substitute T for itself.
use super::*;
use ast::AssociatedItem;

pub(super) struct Substitution<'a> {
    receiver: &'a TypeName,
    pub(super) inherited: Option<&'a inherited::Members>,
    parameters: HashMap<&'a str, &'a TypeName>,
    associated: HashMap<&'a str, (&'a TypeName, bool)>,
}

impl<'a> Substitution<'a> {
    pub(super) fn new(implementation: &'a Contract, definition: Option<&'a Contract>) -> Self {
        let ContractHead::Impl {
            target,
            implemented,
        } = &implementation.head
        else {
            unreachable!()
        };
        let mut parameters = HashMap::new();
        if let (Some(tr), Some(def)) = (implemented, definition) {
            for (p, v) in def.parameters.iter().zip(&tr.arguments) {
                parameters.insert(p.name.text.as_str(), v);
            }
        }
        let mut associated = HashMap::new();
        for (item, from_trait) in implementation.items.iter().map(|i| (i, false)).chain(
            definition
                .into_iter()
                .flat_map(|d| &d.items)
                .map(|i| (i, true)),
        ) {
            if let AssociatedItem::Type {
                name,
                value: Some(value),
                ..
            } = item
            {
                associated
                    .entry(name.text.as_str())
                    .or_insert((value, from_trait));
            }
        }
        Self {
            receiver: target,
            inherited: None,
            parameters,
            associated,
        }
    }

    pub(super) fn apply(
        &self,
        ty: &TypeName,
        from_trait: bool,
        sources: &SourceFiles,
    ) -> Result<TypeName, String> {
        self.expand(ty, from_trait, sources, &mut Vec::new(), &mut 16384)
    }

    fn expand(
        &self,
        ty: &TypeName,
        from_trait: bool,
        sources: &SourceFiles,
        path: &mut Vec<Position>,
        budget: &mut usize,
    ) -> Result<TypeName, String> {
        if *budget == 0 || path.len() >= 64 {
            return Err(error(
                sources,
                &ty.name,
                "associated type expansion limit exceeded",
            ));
        }
        *budget -= 1;
        let name = ty.name.text.as_str();
        let replacement = if name == "Self" {
            Some(self.receiver)
        } else if from_trait {
            self.parameters.get(name).copied()
        } else {
            None
        };
        if let Some(value) = replacement {
            if !ty.arguments.is_empty() {
                return Err(error(
                    sources,
                    &ty.name,
                    "type parameter does not take type arguments",
                ));
            }
            return Ok(value.clone());
        }
        if let Some(member) = name.strip_prefix("Self::") {
            if !ty.arguments.is_empty() {
                return Err(error(
                    sources,
                    &ty.name,
                    "associated type does not take type arguments",
                ));
            }
            let Some(&(value, origin)) = self.associated.get(member) else {
                if let Some(value) = self.inherited.and_then(|m| m.get(member)) {
                    return value.clone().ok_or_else(|| {
                        error(
                            sources,
                            &ty.name,
                            format!("ambiguous associated type '{name}'"),
                        )
                    });
                }
                return Err(error(
                    sources,
                    &ty.name,
                    format!("unresolved associated type '{name}'"),
                ));
            };
            if path.contains(&value.name.position) {
                return Err(error(
                    sources,
                    &ty.name,
                    format!("cyclic associated type '{name}'"),
                ));
            }
            path.push(value.name.position);
            let ty = self.expand(value, origin, sources, path, budget)?;
            path.pop();
            return Ok(ty);
        }
        let arguments = ty
            .arguments
            .iter()
            .map(|arg| self.expand(arg, from_trait, sources, path, budget))
            .collect::<Result<_, _>>()?;
        Ok(TypeName {
            name: ty.name.clone(),
            arguments,
        })
    }
}
