//! Check a builtin only after overload resolution has declined the call.
use super::*;
use crate::hir::Type;
use terms::Constructor;

impl Body<'_> {
    // No specializing substitution can change a declaration's parameter
    // count. Keep type-dependent choices open when their shape is valid.
    pub(super) fn check_call_shape(
        &self,
        call: &ast::Call,
        args: &[Option<Term>],
        include_methods: bool,
    ) -> Result<(), String> {
        use crate::hir::lower::coalescing::{OptionOperation, is_constructor};
        let site = &call.name;
        let name = site.text.as_str();
        let mut candidates = Vec::new();
        for decl in include_methods
            .then(|| self.signatures.methods(site))
            .into_iter()
            .flatten()
            .chain(self.signatures.named(site, self.sources))
        {
            let f = decl.function;
            if (call.type_arguments.is_empty()
                || self.accepts_specialization(decl, &call.type_arguments))
                && decl.argument_order(args.len(), &call.keywords).is_ok()
            {
                return Ok(());
            }
            candidates.push(error(
                self.sources,
                &f.name,
                format!(
                    "candidate '{}' has {} type parameters and {} parameters",
                    name,
                    f.type_parameters.len(),
                    f.parameters.len()
                ),
            ));
        }
        if is_constructor(name) || OptionOperation::named(name).is_some() {
            let count = usize::from(name == "Some" || !is_constructor(name));
            if call.type_arguments.len() <= 1 && args.len() == count && call.keywords.is_empty() {
                return Ok(());
            }
            return Err(error(
                self.sources,
                site,
                format!(
                    "invalid arguments to '{name}': expected at most one type argument and {count} positional arguments"
                ),
            ));
        }
        if self.aliases.contains_key(name)
            || self.bounds.contains_key(name)
            || generics::builtin_type(name).is_some()
            || matches!(name, "assert" | "read_line")
            || crate::hir::lower::calls::is_sequence_builtin(name)
            || (self.sources.is_standard_definition(site.position.file) && name.starts_with("__"))
            || (call.method
                && matches!(args.first(), Some(Some(Term::Composite(Constructor::Record(def),_)))
                if self.records[def.id].iter().any(|(field,_)| field == name)))
        {
            return Ok(());
        }
        let reason = if candidates.is_empty() {
            format!("undefined function '{name}'")
        } else if !call.type_arguments.is_empty() {
            format!(
                "no matching specialization of '{name}'; got {} type arguments",
                call.type_arguments.len()
            )
        } else {
            format!(
                "no matching overload of '{name}' for {} arguments",
                args.len()
            )
        };
        candidates.insert(0, error(self.sources, site, reason));
        Err(candidates.join("\n"))
    }

    pub(super) fn sequence_fallback(
        &self,
        call: &ast::Call,
        args: &[Option<Term>],
    ) -> Result<Option<Term>, String> {
        let name = call.name.text.as_str();
        let text = matches!(args.first(), Some(Some(Term::Atom(Type::Str))));
        let arity = if matches!(name, "contains" | "push" | "push_back") {
            2
        } else {
            1
        };
        if args.len() != arity || !call.keywords.is_empty() {
            return Err(error(
                self.sources,
                &call.name,
                format!("'{name}' expects {arity} positional arguments"),
            ));
        }
        if name == "contains" {
            if !call.type_arguments.is_empty() {
                return Err(error(
                    self.sources,
                    &call.name,
                    "no matching specialization of 'contains'; use contains(values, needle) or contains::<S, T>(values, needle)",
                ));
            }
            if !text {
                return Err(error(
                    self.sources,
                    &call.name,
                    "no matching 'contains' overload; sequence search requires Sequence<Item = T> and T: PartialEq",
                ));
            }
            if let Some(ty) = &args[1]
                && !matches!(ty, Term::Atom(Type::Str | Type::Char))
            {
                return Err(call.arguments[1].position().diagnostic(
                    self.sources,
                    format!(
                        "string search expects Char or Str, got {}",
                        self.operand_name(ty)
                    ),
                ));
            }
            return Ok(Some(Term::Atom(Type::Bool)));
        }
        let item = match &args[0] {
            Some(Term::Composite(Constructor::Vector, fields)) => fields.first().cloned(),
            Some(Term::Atom(Type::Str)) => Some(Term::Atom(Type::Char)),
            _ => None,
        };
        match call.type_arguments.as_slice() {
            [] => (),
            [arg] if !text => self.check_known_type(
                &call.arguments[0],
                self.annotation(arg).as_ref(),
                item.as_ref(),
            )?,
            _ => {
                return Err(error(
                    self.sources,
                    &call.name,
                    format!("no matching specialization of '{name}'"),
                ));
            }
        }
        Ok(match name {
            "len" => Some(Term::Atom(Type::Int)),
            "is_empty" => Some(Term::Atom(Type::Bool)),
            "pop" | "pop_back" => item,
            "push" | "push_back" => {
                self.check_known_type(&call.arguments[1], item.as_ref(), args[1].as_ref())?;
                None
            }
            _ => unreachable!("unrecognized sequence builtin"),
        })
    }
}
