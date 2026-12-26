//! Resolve names in generic definitions before concrete types are available.
//! A declared local can have an unknown type. Missing names still produce diagnostics.
use super::walk::{ResultType, Scope};
use super::*;

impl Body<'_> {
    pub(super) fn owner_term(&self, name: &str) -> Option<Term> {
        if name == "Self" && self.bounds.contains_key(name) {
            return Some(Term::Variable(self.decl.function.name.position));
        }
        if let Some(p) = self
            .decl
            .function
            .type_parameters
            .iter()
            .find(|p| p.name.text == name)
        {
            return Some(Term::Variable(p.name.position));
        }
        self.decl
            .projections
            .get(name)?
            .as_ref()
            .map(|p| p.symbolic())
    }

    pub(super) fn owner_name(&self, t: &Term) -> Option<String> {
        match t {
            Term::Variable(id) => {
                if *id == self.decl.function.name.position {
                    return Some("Self".into());
                }
                self.decl
                    .function
                    .type_parameters
                    .iter()
                    .find(|p| p.name.position == *id)
                    .map(|p| p.name.text.clone())
            }
            Term::Composite(terms::Constructor::Associated(_, member), args) => {
                Some(format!("{}::{member}", self.owner_name(args.first()?)?))
            }
            _ => None,
        }
    }

    fn uses_local_type(&self, t: &TypeName) -> bool {
        self.local_types.contains(&t.name.text)
            || t.arguments.iter().any(|arg| self.uses_local_type(arg))
    }

    pub(super) fn check_local_declaration(
        &mut self,
        decl: &ast::TypeDeclaration,
    ) -> Result<(), String> {
        use ast::TypeDefinition::*;
        let base = self.local_types.len();
        let params = match &decl.definition {
            Alias(ty) => {
                self.checked_annotation(ty)?;
                return Ok(());
            }
            Record { parameters, .. } | Enum { parameters, .. } => parameters,
        };
        self.local_types
            .extend(params.iter().map(|p| p.name.text.clone()));
        match &decl.definition {
            Record { fields, .. } => {
                for (_, ty) in fields {
                    self.checked_annotation(ty)?;
                }
            }
            Enum { variants, .. } => {
                for ty in variants.iter().flat_map(|(_, fields)| fields) {
                    self.checked_annotation(ty)?;
                }
            }
            Alias(_) => unreachable!(),
        }
        self.local_types.truncate(base);
        Ok(())
    }

    pub(super) fn annotation(&self, t: &TypeName) -> Option<Term> {
        self.checked_annotation(t).ok().flatten()
    }

    pub(super) fn checked_annotation(&self, t: &TypeName) -> Result<Option<Term>, String> {
        // Local declarations acquire fresh identities during specialization.
        if self.uses_local_type(t) {
            // A local type has no nominal identity yet, but other names in
            // the same annotation must still resolve.
            if !self.local_types.contains(&t.name.text)
                && !matches!(t.name.text.as_str(), "Vec" | "Option" | "Tuple")
                && !self.aliases.contains_key(t.name.text.as_str())
                && self.owner_term(&t.name.text).is_none()
            {
                return Err(error(
                    self.sources,
                    &t.name,
                    format!("unknown type '{}'", t.name.text),
                ));
            }
            self.check_type_arguments(&t.arguments)?;
            return Ok(None);
        }
        if t.arguments.is_empty()
            && t.name.text == "Self"
            && let Some(term) = self.owner_term("Self")
        {
            return Ok(Some(term));
        }
        if generics::constant(t, self.aliases, self.sources)?.is_some() {
            return Err(error(
                self.sources,
                &t.name,
                "expected a type argument, found a constant",
            ));
        }
        let params = &self.decl.function.type_parameters;
        let pattern = generics::Pattern::parse_with(
            t,
            params,
            self.aliases,
            self.sources,
            Some(&self.decl.projections),
        )?;
        Ok(Some(Term::pattern(&pattern, params)))
    }

    pub(super) fn check_type_arguments(&self, types: &[TypeName]) -> Result<(), String> {
        for t in types {
            if self.uses_local_type(t) || self.explicit_argument(t).is_none() {
                self.checked_annotation(t)?;
            }
        }
        Ok(())
    }

    pub(super) fn explicit_argument(&self, arg: &TypeName) -> Option<Term> {
        if arg.arguments.is_empty()
            && !self.uses_local_type(arg)
            && let Some(term) = self.owner_term(&arg.name.text)
        {
            return Some(term);
        }
        self.annotation(arg).or_else(|| {
            generics::resolve_argument(arg, self.aliases, self.sources)
                .ok()
                .map(|a| Term::argument(&a))
        })
    }

    pub(super) fn binding(&self, scope: &Scope, name: &Lexeme) -> ResultType {
        scope.get(&name.text).cloned().ok_or_else(|| {
            error(
                self.sources,
                name,
                format!("undefined variable '{}'", name.text),
            )
        })
    }

    pub(super) fn value_name(&mut self, n: &Lexeme, scope: &Scope) -> ResultType {
        if let Some(ty) = scope.get(&n.text) {
            return Ok(ty.clone());
        }
        if n.text == "None"
            || matches!(
                self.aliases.get(n.text.as_str()),
                Some(generics::TypeBinding::Constant(_))
            )
            || self
                .decl
                .function
                .type_parameters
                .iter()
                .any(|p| p.kind.is_some() && p.name.text == n.text)
        {
            return Ok(None);
        }
        if let Some(value) = self.family_value(n, &[]) {
            return Ok(Some(value));
        }
        self.binding(scope, n)
    }
}
