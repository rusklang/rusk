//! Materialize an impl's methods once, before ordinary function indexing.
//! Static dispatch then shares the existing inference and ABI machinery.
use super::*;
use ast::{AssociatedItem, Function};

pub(in crate::hir::thir) struct Method {
    pub(in crate::hir::thir) function: Function,
    impl_parameters: usize,
    pub(in crate::hir::thir) trait_id: Option<Position>,
    pub(in crate::hir::thir) implementation: Option<Position>,
    pub(in crate::hir::thir) default_body: bool,
    pub(in crate::hir::thir) target: TypeName,
}

impl Method {
    pub(in crate::hir::thir) fn trait_declaration(&self) -> bool {
        self.trait_id.is_some() && self.implementation.is_none()
    }

    pub(in crate::hir::thir) fn prototype(&self) -> bool {
        self.trait_declaration() && !self.default_body
    }

    pub(in crate::hir::thir) fn needs_check(&self) -> bool {
        if self.prototype() {
            return self.function.parameters.iter().any(|p| p.default.is_some());
        }
        !self.default_body || self.trait_declaration()
    }
}

pub(in crate::hir::thir) fn methods(
    program: &ast::Program,
    contracts: &Contracts<'_>,
    sources: &SourceFiles,
) -> Result<Vec<Method>, String> {
    let mut methods = Vec::new();
    // Index each trait signature even without an implementation. Hints and
    // calls through a bound share it. Self has only the declaring bounds.
    for def in &program.contracts {
        let ContractHead::Trait { name, .. } = &def.head else {
            continue;
        };
        for item in &def.items {
            if let AssociatedItem::Function {
                declaration,
                has_body,
            } = item
            {
                let f = signature(def, declaration);
                methods.push(Method {
                    target: TypeName {
                        name: f.type_parameters[0].name.clone(),
                        arguments: vec![],
                    },
                    function: f,
                    impl_parameters: 0,
                    trait_id: Some(name.position),
                    implementation: None,
                    default_body: *has_body,
                });
            }
        }
    }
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
            .and_then(|tr| contracts.traits.get(tr.name.text.as_str()).copied());
        let defaults = definition
            .into_iter()
            .flat_map(|d| &d.items)
            .filter(|item| {
                item.has_definition()
                    && !imp.items.iter().any(|i| i.name().text == item.name().text)
            });
        let subst = contracts.substitution(imp, definition);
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
            if !default && let Some(def) = definition {
                inherit_defaults(&mut f, def);
            }
            // A library default instantiated on a user type must resolve the
            // substituted signature in the scope of the implementation.
            if default && !sources.is_standard_definition(target.name.position.file) {
                f.origin = ast::FunctionOrigin::User;
            }
            for p in &mut f.parameters {
                p.ty = subst.apply(&p.ty, default, sources)?;
            }
            if let Some(t) = &mut f.result {
                *t = subst.apply(t, default, sources)?;
            }
            f.type_parameters
                .splice(0..0, imp.parameters.iter().cloned());
            f.predicates.extend(imp.predicates.iter().cloned());
            methods.push(Method {
                function: f,
                impl_parameters: imp.parameters.len(),
                trait_id: definition.map(|d| trait_name(d).position),
                implementation: implemented.as_ref().map(|tr| tr.name.position),
                default_body: default,
                target: target.clone(),
            });
        }
    }
    Ok(methods)
}

// Parameters may be renamed by an impl. Evaluate omitted arguments in
// declaration order with the names visible at the original default.
fn inherit_defaults(f: &mut Function, definition: &Contract) {
    if !f.parameters.iter().any(|p| p.named && p.default.is_none()) {
        return;
    }
    let Some(source) = definition.items.iter().find_map(|item| match item {
        AssociatedItem::Function { declaration, .. } if declaration.name.text == f.name.text => {
            Some(declaration)
        }
        _ => None,
    }) else {
        return;
    };
    let names: std::sync::Arc<[String]> = source
        .parameters
        .iter()
        .map(|p| p.name.text.clone())
        .collect();
    for (param, original) in f.parameters.iter_mut().zip(&source.parameters) {
        if param.default.is_none() && original.default.is_some() {
            param.default.clone_from(&original.default);
            param.default_names = Some(names.clone());
        }
    }
}

// Give Self a bound so the regular signature parser resolves nested
// projections (including inherited ones) just as it does for a free function.
pub(super) fn parameters(def: &Contract) -> Vec<ast::GenericParameter> {
    let name = trait_name(def);
    let receiver = ast::GenericParameter {
        name: Lexeme {
            text: "Self".into(),
            position: name.position,
        },
        kind: None,
        bounds: vec![TraitBound {
            name: name.clone(),
            arguments: def
                .parameters
                .iter()
                .map(|p| TypeName {
                    name: p.name.clone(),
                    arguments: vec![],
                })
                .collect(),
            bindings: vec![],
        }],
    };
    std::iter::once(receiver)
        .chain(def.parameters.iter().cloned())
        .collect()
}

pub(super) fn signature(def: &Contract, f: &ast::Function) -> ast::Function {
    let mut params = parameters(def);
    params.extend(f.type_parameters.iter().cloned());
    ast::Function {
        name: f.name.clone(),
        origin: f.origin,
        type_parameters: params,
        predicates: f.predicates.clone(),
        parameters: f.parameters.clone(),
        result: f.result.clone(),
        body: f.body.clone(),
    }
}

impl Contracts<'_> {
    /// Convert the selected impl's parameters into the default declaration's
    /// [Self, trait arguments..., method arguments...] substitution.
    pub(in crate::hir::thir) fn default_arguments(
        &self,
        method: &Method,
        args: &[GenericArgument],
        sources: &SourceFiles,
    ) -> Result<Vec<GenericArgument>, String> {
        let trait_id = method.trait_id.expect("trait default");
        let rule = &self.implementations[&trait_id]
            .iter()
            .find(|imp| Some(imp.name.position) == method.implementation)
            .expect("implementation of default")
            .rule;
        let bindings = method
            .function
            .type_parameters
            .iter()
            .zip(args)
            .map(|(p, t)| (p.name.position, Term::argument(t)))
            .collect();
        let mut result = Vec::with_capacity(rule.head.len() + args.len() - method.impl_parameters);
        for arg in &rule.head {
            let mut term = arg.substitute(&bindings);
            self.normalize_term(&mut term, &[], sources)?;
            result.push(term.as_argument().ok_or_else(|| {
                error(sources, &method.function.name, "unresolved trait argument")
            })?);
        }
        result.extend_from_slice(&args[method.impl_parameters..]);
        Ok(result)
    }
}
