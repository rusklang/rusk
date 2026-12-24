//! Expand explicit derives into ordinary implementations after all includes
//! and library declarations have been loaded. Coherence and obligations are
//! checked by HIR together with handwritten implementations.
use crate::{
    source::SourceFiles,
    syntax::ast::{
        AssociatedItem, Contract, ContractHead, FunctionOrigin, Lexeme, Predicate, Program,
        TraitBound, TypeDeclaration, TypeDefinition, TypeName,
    },
};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Default)]
struct Index<'a> {
    traits: HashMap<&'a str, &'a Contract>,
    custom_equality: HashSet<&'a str>,
    handwritten: HashSet<(&'a str, &'a str)>,
}

pub(super) fn expand(program: &mut Program, sources: &SourceFiles) -> Result<(), String> {
    let mut types = program
        .type_declarations
        .iter()
        .chain(&program.library_types)
        .filter(|decl| !decl.derives.is_empty())
        .peekable();
    if types.peek().is_none() {
        return Ok(());
    }
    let mut index = Index::default();
    for def in &program.contracts {
        match &def.head {
            ContractHead::Trait { name, .. } => {
                index.traits.insert(&name.text, def);
            }
            ContractHead::Impl {
                implemented: Some(tr),
                target,
            } => {
                if tr.name.text == "PartialEq" && def.items.iter().any(|item| {
                    matches!(item, AssociatedItem::Function { declaration, .. } if declaration.name.text == "eq")
                }) {
                    index.custom_equality.insert(&target.name.text);
                }
                index.handwritten.insert((&target.name.text, &tr.name.text));
            }
            _ => {}
        }
    }
    let mut generated = Vec::new();
    for decl in types {
        index.expand_type(decl, sources, &mut generated)?;
    }
    program.contracts.extend(generated);
    Ok(())
}

impl Index<'_> {
    fn expand_type(
        &self,
        decl: &TypeDeclaration,
        sources: &SourceFiles,
        generated: &mut Vec<Contract>,
    ) -> Result<(), String> {
        let parameters = match &decl.definition {
            TypeDefinition::Record { parameters, .. } | TypeDefinition::Enum { parameters, .. } => {
                parameters
            }
            TypeDefinition::Alias(_) => {
                return Err(decl
                    .name
                    .position
                    .diagnostic(sources, "cannot derive on a type alias"));
            }
        };
        let target = TypeName {
            name: decl.name.clone(),
            arguments: parameters
                .iter()
                .map(|p| TypeName {
                    name: p.name.clone(),
                    arguments: vec![],
                })
                .collect(),
        };
        // Queue explicit requests first, so an explicitly named parent is
        // checked for overlap even if another derive would have implied it.
        let mut queue = VecDeque::new();
        let mut seen = HashSet::new();
        for name in &decl.derives {
            if !seen.insert(name.text.as_str()) {
                return Err(name
                    .position
                    .diagnostic(sources, format!("duplicate derive '{}'", name.text)));
            }
            queue.push_back((name.text.as_str(), name.position));
        }
        while let Some((name, position)) = queue.pop_front() {
            let Some(def) = self.traits.get(name) else {
                return Err(
                    position.diagnostic(sources, format!("unknown trait '{name}' in derive"))
                );
            };
            if !def.parameters.is_empty() {
                return Err(position.diagnostic(
                    sources,
                    format!("cannot derive parameterized trait '{name}'"),
                ));
            }
            let ContractHead::Trait { parents, .. } = &def.head else {
                unreachable!()
            };
            for parent in parents {
                let base = parent.name.text.as_str();
                if seen.insert(base) && !self.handwritten.contains(&(decl.name.text.as_str(), base))
                {
                    queue.push_back((base, position));
                }
            }
            let implemented = TypeName {
                name: Lexeme {
                    text: name.to_owned(),
                    position,
                },
                arguments: vec![],
            };
            let predicates = match name {
                "PartialEq" | "Eq" | "Hash" | "PartialOrd" | "Ord" | "Default" => {
                    field_bounds(decl, &implemented.name)
                }
                _ => Vec::new(),
            };
            let mut items = Vec::new();
            let generated_method = match name {
                "Default" => {
                    if !matches!(decl.definition, TypeDefinition::Record { .. }) {
                        return Err(position.diagnostic(sources, "cannot derive Default for an enum; implement Default to choose a variant"));
                    }
                    Some(("default", FunctionOrigin::DerivedDefault))
                }
                "Hash" => Some(("hash", FunctionOrigin::DerivedHash)),
                "PartialOrd" => Some(("partial_cmp", FunctionOrigin::DerivedOrder)),
                "Ord" => Some(("cmp", FunctionOrigin::DerivedOrder)),
                _ => None,
            };
            if let Some((method, origin)) = generated_method {
                if name != "Default" && self.custom_equality.contains(decl.name.text.as_str()) {
                    return Err(position.diagnostic(
                        sources,
                        format!(
                            "custom PartialEq for {} requires a handwritten {name} implementation",
                            decl.name.text
                        ),
                    ));
                }
                if name == "Ord"
                    && self
                        .handwritten
                        .contains(&(decl.name.text.as_str(), "PartialOrd"))
                {
                    return Err(position.diagnostic(
                        sources,
                        format!(
                            "custom PartialOrd for {} requires a handwritten Ord implementation",
                            decl.name.text
                        ),
                    ));
                }
                // Carry the compiler-provided body by declaration identity.
                // No user-callable helper or reserved spelling is necessary.
                for item in &def.items {
                    if let AssociatedItem::Function { declaration, .. } = item
                        && declaration.name.text == method
                    {
                        let mut declaration = declaration.clone();
                        declaration.origin = origin;
                        declaration.name.position = position;
                        items.push(AssociatedItem::Function {
                            declaration,
                            has_body: true,
                        });
                    }
                }
            }
            generated.push(Contract {
                position,
                head: ContractHead::Impl {
                    implemented: Some(implemented),
                    target: target.clone(),
                },
                parameters: parameters.clone(),
                predicates,
                items,
            });
        }
        Ok(())
    }
}

// Derive only when the stored values support the same operation. Recurse
// through built-in containers to stop at references to the current type.
fn field_bounds(decl: &TypeDeclaration, provider: &Lexeme) -> Vec<Predicate> {
    let mut pending: Vec<_> = match &decl.definition {
        TypeDefinition::Record { fields, .. } => fields.iter().map(|(_, t)| t).collect(),
        TypeDefinition::Enum { variants, .. } => variants.iter().flat_map(|(_, ts)| ts).collect(),
        TypeDefinition::Alias(_) => Vec::new(),
    };
    let mut predicates = Vec::new();
    while let Some(ty) = pending.pop() {
        if ty.name.text == decl.name.text {
            continue;
        }
        if provider.text != "Default" && matches!(ty.name.text.as_str(), "Option" | "Vec") {
            pending.extend(&ty.arguments);
            continue;
        }
        predicates.push(Predicate {
            subject: ty.clone(),
            bounds: vec![TraitBound {
                name: Lexeme {
                    text: provider.text.clone(),
                    position: ty.name.position,
                },
                arguments: Vec::new(),
                bindings: Vec::new(),
            }],
        });
    }
    predicates
}
