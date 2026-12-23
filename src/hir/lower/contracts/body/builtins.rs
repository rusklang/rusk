//! Check a builtin only after overload resolution has declined the call.
use super::*;
use crate::hir::Type;
use terms::Constructor;

impl Body<'_> {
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
