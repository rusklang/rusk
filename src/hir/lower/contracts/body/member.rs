//! Check the argument shape and known types at abstract method and associated
//! function calls before specialization. Keep expressions in evaluation order.
use super::*;
use generics::ArgumentShapeError;

pub(super) struct MemberCall<'a> {
    pub(super) name: &'a Lexeme,
    pub(super) dot: bool,
    pub(super) keywords: &'a [Lexeme],
    pub(super) type_arguments: &'a [TypeName],
    pub(super) expressions: &'a [ast::Expression],
    pub(super) args: &'a [Option<Term>],
}

impl MemberCall<'_> {
    pub(super) fn order(&self, f: &ast::Function) -> Result<Vec<usize>, ArgumentShapeError> {
        generics::argument_order(&f.parameters, self.args.len(), self.keywords)
    }
    pub(super) fn shape_error(
        &self,
        shape: ArgumentShapeError,
        function: &ast::Function,
        sources: &SourceFiles,
    ) -> String {
        use generics::ArgumentShapeError::*;
        let (at, reason) = match shape {
            Arity => (
                self.name,
                format!(
                    "wrong number of positional arguments to '{}'",
                    self.name.text
                ),
            ),
            Unknown(i) => (
                &self.keywords[i],
                format!("unknown named argument '{}'", self.keywords[i].text),
            ),
            Missing(i) => (
                self.name,
                format!(
                    "missing required named argument '{}'",
                    function.parameters[i].name.text
                ),
            ),
        };
        format!(
            "{}\n{}",
            error(sources, at, reason),
            error(sources, &function.name, "declared here")
        )
    }
}
impl Body<'_> {
    pub(super) fn check_method_arguments(
        &self,
        call: &MemberCall<'_>,
        function: &ast::Function,
        order: Vec<usize>,
    ) -> Result<(), String> {
        let Some(index) = self.dispatch.requirements.get(&call.name.position) else {
            return Ok(());
        };
        let req = &self.decl.requirements[*index];
        let def = self.signatures.contracts.traits[req.at.text.as_str()];
        let bindings = def
            .parameters
            .iter()
            .zip(&req.goal.arguments[1..])
            .map(|(p, t)| (p.name.position, t.clone()))
            .collect();
        if !function.type_parameters.is_empty() {
            return Ok(());
        }
        for ((index, expr), actual) in order
            .into_iter()
            .zip(call.expressions)
            .zip(call.args)
            .skip(usize::from(call.dot))
        {
            let param = &function.parameters[index];
            let ty = &param.ty;
            let want = if ty.name.text == "Self" {
                req.goal.arguments[0].clone()
            } else if let Some(member) = ty.name.text.strip_prefix("Self::") {
                // A method on Child may use an associated type declared on
                // Parent. Use the same projection as the caller's T::Item.
                let projection = self
                    .owner_name(&req.goal.arguments[0])
                    .map(|owner| format!("{owner}::{member}"))
                    .and_then(|path| self.owner_term(&path));
                projection.unwrap_or_else(|| {
                    Term::Composite(
                        terms::Constructor::Associated(req.goal.trait_id, member.to_owned()),
                        req.goal.arguments.clone(),
                    )
                })
            } else if let Ok(t) = Term::parse(ty, &def.parameters, self.aliases, self.sources) {
                t.substitute(&bindings)
            } else {
                continue;
            };
            self.check_known_type(expr, Some(&want), actual.as_ref())?;
        }
        Ok(())
    }
}
