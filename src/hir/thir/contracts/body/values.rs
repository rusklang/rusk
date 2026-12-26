//! Compare associated results against their destination before specializing.
//! The same projection can occur under a vector, tuple, or user-defined type.
use super::*;
use crate::hir::{Type, types::Constant};
use ast::Expression as E;
use terms::Constructor;

fn projected(term: &Term) -> bool {
    match term {
        Term::Composite(Constructor::Associated(..), _) => true,
        Term::Composite(_, args) => args.iter().any(projected),
        _ => false,
    }
}

// The abstract walk defaults unsuffixed integers to Int. Once an associated
// type is known, use the same literal hints as ordinary HIR lowering.
pub(super) fn compatible(expr: &E, want: &Term, got: &Term) -> bool {
    if want == got {
        return true;
    }
    match (expr, want, got) {
        (E::Number(_), Term::Atom(Type::Int128), Term::Atom(Type::Int)) => true,
        (E::Block { tail, .. }, _, _) => compatible(tail, want, got),
        (
            E::If {
                then_value,
                else_value,
                origin: ast::IfOrigin::Written(_),
                ..
            },
            _,
            _,
        ) => compatible(then_value, want, got) && compatible(else_value, want, got),
        (E::Match(m), _, _) => m.arms.iter().all(|(_, value)| compatible(value, want, got)),
        (
            E::Tuple { elements, .. },
            Term::Composite(Constructor::Tuple, expected),
            Term::Composite(Constructor::Tuple, actual),
        ) => {
            elements.len() == expected.len()
                && expected.len() == actual.len()
                && elements
                    .iter()
                    .zip(expected)
                    .zip(actual)
                    .all(|((e, w), g)| compatible(e, w, g))
        }
        (
            E::Vector { .. } | E::RepeatVector { .. },
            Term::Composite(kind, expected),
            Term::Composite(Constructor::Vector, actual),
        ) if matches!(kind, Constructor::Vector)
            || matches!(kind, Constructor::Record(def) if matches!(def.name.as_str(), "Array" | "StaticArray")) =>
        {
            let Some(element) = expected.first() else {
                return false;
            };
            match expr {
                E::Vector { elements, .. } => {
                    elements.iter().all(|e| compatible(e, element, &actual[0]))
                }
                E::RepeatVector { value, .. } => compatible(value, element, &actual[0]),
                _ => unreachable!(),
            }
        }
        _ => false,
    }
}

impl Body<'_> {
    pub(super) fn operand_name(&self, term: &Term) -> String {
        let join = |args: &[Term]| {
            args.iter()
                .map(|t| self.operand_name(t))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match term {
            Term::Atom(ty) => format!("{ty:?}"),
            Term::Constant(Constant::Symbol(s, _)) => s.name.clone(),
            Term::Constant(Constant::Int(n)) => n.to_string(),
            Term::Constant(Constant::Bool(b)) => b.to_string(),
            Term::Composite(Constructor::Vector, args) => format!("Vec<{}>", join(args)),
            Term::Composite(Constructor::Option, args) => format!("Option<{}>", join(args)),
            Term::Composite(Constructor::Tuple, args) => format!("({})", join(args)),
            Term::Composite(Constructor::Record(r), args) if args.is_empty() => r.name.clone(),
            Term::Composite(Constructor::Record(r), args) => format!("{}<{}>", r.name, join(args)),
            _ => self.owner_name(term).unwrap_or_else(|| "_".into()),
        }
    }

    pub(super) fn field_type(
        &self,
        receiver: Option<&Term>,
        field: &Lexeme,
    ) -> Result<Option<Term>, String> {
        let Some(receiver) = receiver else {
            return Ok(None);
        };
        let mut normalized;
        let receiver = if matches!(receiver, Term::Composite(Constructor::Associated(..), _)) {
            normalized = receiver.clone();
            self.signatures.contracts.normalize_term(
                &mut normalized,
                &self.decl.requirements,
                self.sources,
            )?;
            &normalized
        } else {
            receiver
        };
        let Term::Composite(Constructor::Record(def), args) = receiver else {
            return Err(error(
                self.sources,
                field,
                format!(
                    "{} has no field '{}'",
                    self.operand_name(receiver),
                    field.text
                ),
            ));
        };
        crate::hir::thir::records::check_access(def, field, self.sources)?;
        let fields = &self.records[def.id];
        let Some((_, pattern)) = fields.iter().find(|(name, _)| *name == field.text) else {
            return Err(error(
                self.sources,
                field,
                format!("unknown field '{}' of {}", field.text, def.name),
            ));
        };
        Ok(Some(Term::instantiate_pattern(pattern, &|i| {
            args[i].clone()
        })))
    }

    pub(super) fn check_result(
        &self,
        expr: &E,
        expected: Option<&Term>,
        actual: Option<&Term>,
    ) -> Result<(), String> {
        if let E::Call(c) = expr
            && self.inferred_reads.contains(&c.name.position)
            && let Some(Term::Composite(Constructor::Option, elements)) = expected
        {
            self.check_reader(&c.name, &elements[0], 0)?;
        }
        self.check_known_type(expr, expected, actual)
    }

    pub(super) fn check_known_type(
        &self,
        expr: &E,
        expected: Option<&Term>,
        actual: Option<&Term>,
    ) -> Result<(), String> {
        let (Some(expected), Some(actual)) = (expected, actual) else {
            return Ok(());
        };
        if expected == actual {
            return Ok(());
        }
        let contracts = &self.signatures.contracts;
        let normalize = |ty: &Term| -> Result<Term, String> {
            // Default bodies retain a symbolic Self for method dispatch.
            // Their parameter and result annotations already use the impl target.
            let mut result = if let Some(method) = self.method.filter(|m| m.default_body)
                && let Some(target) = self.annotation(&method.target)
            {
                ty.substitute(&HashMap::from([(self.decl.function.name.position, target)]))
            } else {
                ty.clone()
            };
            contracts.normalize_term(&mut result, &self.decl.requirements, self.sources)?;
            Ok(result)
        };
        let want = normalize(expected)?;
        let got = normalize(actual)?;
        if compatible(expr, &want, &got) {
            return Ok(());
        }
        let mut message = format!(
            "generic function '{}' expects {}, got {}",
            self.decl.function.name.text,
            self.operand_name(&want),
            self.operand_name(&got)
        );
        let (projection, other) = if projected(&got) {
            (&got, &want)
        } else {
            (&want, &got)
        };
        if let Term::Composite(Constructor::Associated(id, member), args) = projection
            && let Some(req) = self
                .decl
                .requirements
                .iter()
                .find(|r| r.goal.trait_id == *id && r.goal.arguments == *args)
            && let Some((receiver, params)) = args.split_first()
        {
            let mut parts = params
                .iter()
                .map(|t| self.operand_name(t))
                .collect::<Vec<_>>();
            parts.push(format!("{member} = {}", self.operand_name(other)));
            message.push_str(&format!(
                ". Require {}: {}<{}>\n{}",
                self.operand_name(receiver),
                req.at.text,
                parts.join(", "),
                error(
                    self.sources,
                    &req.at,
                    "associated type declared by this bound"
                )
            ));
        }
        Err(expr.position().diagnostic(self.sources, message))
    }
}
