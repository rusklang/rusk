use super::*;
use ast::AssociatedItem;

impl Contracts<'_> {
    pub(super) fn check_members(
        &self,
        decl: &Contract,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let inherent = matches!(
            decl.head,
            ContractHead::Impl {
                implemented: None,
                ..
            }
        );
        let mut names: HashMap<_, Vec<&AssociatedItem>> = HashMap::new();
        for item in &decl.items {
            let name = item.name();
            let previous = names.entry(&name.text).or_default();
            for first in previous.iter() {
                if !inherent || !distinct_overload(first, item) {
                    return Err(duplicate(sources, "associated item", name, first.name()));
                }
            }
            previous.push(item);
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
                AssociatedItem::Constant { ty, .. } => {
                    constants::kind(ty, sources)?;
                }
            }
        }
        Ok(())
    }
}

fn distinct_overload(a: &AssociatedItem, b: &AssociatedItem) -> bool {
    let (
        AssociatedItem::Function { declaration: a, .. },
        AssociatedItem::Function { declaration: b, .. },
    ) = (a, b)
    else {
        return false;
    };
    a.type_parameters.len() != b.type_parameters.len()
        || a.parameters.len() != b.parameters.len()
        || a.parameters.iter().zip(&b.parameters).any(|(x, y)| {
            let mut ty = x.ty.clone();
            rename(&mut ty, &a.type_parameters, &b.type_parameters);
            x.named != y.named
                || (x.named && x.name.text != y.name.text)
                || display(&ty) != display(&y.ty)
        })
}

pub(super) fn compare(
    implementation: &Contract,
    definition: &Contract,
    name: &Lexeme,
    types: &TypeBindings<'_>,
    sources: &SourceFiles,
    subst: &substitution::Substitution<'_>,
) -> Result<(), String> {
    let compare_type = |expected: &TypeName,
                        actual: &TypeName,
                        params: &[ast::GenericParameter]|
     -> Result<(), String> {
        let want = subst.apply(expected, true, sources)?;
        let got = subst.apply(actual, false, sources)?;
        if Term::parse(&want, params, types, sources)? != Term::parse(&got, params, types, sources)?
        {
            return Err(format!(
                "{}\n{}",
                error(
                    sources,
                    &actual.name,
                    format!(
                        "trait '{}' expects {}, got {}",
                        name.text,
                        display(&want),
                        display(&got)
                    )
                ),
                error(sources, &expected.name, "required here")
            ));
        }
        Ok(())
    };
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
            (
                AssociatedItem::Type { .. },
                AssociatedItem::Type {
                    value: Some(value), ..
                },
            ) => {
                let ty = subst.apply(value, false, sources)?;
                Term::parse(&ty, &implementation.parameters, types, sources)?;
                true
            }
            (AssociatedItem::Constant { ty, .. }, AssociatedItem::Constant { ty: actual, .. }) => {
                compare_type(ty, actual, &implementation.parameters)?;
                true
            }
            (
                AssociatedItem::Function { declaration: a, .. },
                AssociatedItem::Function { declaration: b, .. },
            ) => {
                let same_shape = generics::parameter_kinds(&a.type_parameters, sources)?
                    == generics::parameter_kinds(&b.type_parameters, sources)?
                    && a.parameters.len() == b.parameters.len()
                    && a.parameters.iter().zip(&b.parameters).all(|(x, y)| {
                        x.by_ref == y.by_ref
                            && x.named == y.named
                            && (!x.named || x.name.text == y.name.text)
                            && (x.name.text == "self") == (y.name.text == "self")
                    });
                if same_shape {
                    let mut params = implementation.parameters.clone();
                    params.extend(b.type_parameters.iter().cloned());
                    let check = |expected: &TypeName, actual: &TypeName| {
                        let mut want = expected.clone();
                        rename(&mut want, &a.type_parameters, &b.type_parameters);
                        compare_type(&want, actual, &params)
                    };
                    for (want, got) in a.parameters.iter().zip(&b.parameters) {
                        check(&want.ty, &got.ty)?;
                    }
                    // An omitted result is Unit, including when the other side
                    // spells it through an alias or an associated type.
                    match (&a.result, &b.result) {
                        (None, None) => {}
                        (Some(want), Some(got)) => check(want, got)?,
                        (None, Some(got)) => check(&unit(a.name.position), got)?,
                        (Some(want), None) => check(want, &unit(b.name.position))?,
                    }
                }
                same_shape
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

fn rename(ty: &mut TypeName, from: &[ast::GenericParameter], to: &[ast::GenericParameter]) {
    if let Some(i) = from.iter().position(|p| p.name.text == ty.name.text) {
        ty.name.text.clone_from(&to[i].name.text);
    }
    for t in &mut ty.arguments {
        rename(t, from, to);
    }
}

fn display(ty: &TypeName) -> String {
    if ty.arguments.is_empty() {
        return ty.name.text.clone();
    }
    format!(
        "{}<{}>",
        ty.name.text,
        ty.arguments
            .iter()
            .map(display)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn unit(position: Position) -> TypeName {
    TypeName {
        name: Lexeme {
            text: "Unit".into(),
            position,
        },
        arguments: vec![],
    }
}

// A caller using the trait signature must be able to select the same method
// after specialization. Check this after registering every conditional impl.
impl Contracts<'_> {
    pub(super) fn check_method_bounds(
        &self,
        block: &Contract,
        imp: &Implementation<'_>,
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<(), String> {
        let def = self.traits[imp.name.text.as_str()];
        for item in &block.items {
            let AssociatedItem::Function {
                declaration: actual,
                ..
            } = item
            else {
                continue;
            };
            if actual.predicates.is_empty()
                && actual.type_parameters.iter().all(|p| p.bounds.is_empty())
            {
                continue;
            }
            let Some(expected) = def.items.iter().find_map(|item| match item {
                AssociatedItem::Function { declaration, .. }
                    if declaration.name.text == actual.name.text =>
                {
                    Some(declaration)
                }
                _ => None,
            }) else {
                continue;
            };
            let signature = methods::signature(def, expected);
            let bindings = signature
                .type_parameters
                .iter()
                .map(|p| p.name.position)
                .zip(
                    imp.rule.head.iter().cloned().chain(
                        actual
                            .type_parameters
                            .iter()
                            .map(|p| Term::Variable(p.name.position)),
                    ),
                )
                .collect();
            let declared = self.requirements(
                &signature.type_parameters,
                &signature.predicates,
                types,
                sources,
            )?;
            let assumptions: Vec<_> = declared
                .iter()
                .map(|req| Requirement {
                    at: req.at.clone(),
                    goal: req.apply(&bindings),
                })
                .chain(imp.conditions.iter().map(|req| Requirement {
                    at: req.at.clone(),
                    goal: req.goal.clone(),
                }))
                .collect();
            let mut params = block.parameters.clone();
            params.extend(actual.type_parameters.iter().cloned());
            for required in self.requirements(&params, &actual.predicates, types, sources)? {
                self.prove(required.goal, &mut vec![], &assumptions, sources)
                    .map_err(|why| {
                        format!(
                            "{}\n{}\n{why}",
                            error(
                                sources,
                                &required.at,
                                format!(
                                    "implementation of '{}' adds requirement '{}'",
                                    actual.name.text, required.at.text
                                )
                            ),
                            error(sources, &expected.name, "trait method declared here")
                        )
                    })?;
            }
        }
        Ok(())
    }
}
