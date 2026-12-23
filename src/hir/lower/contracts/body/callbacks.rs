//! Symbolic callback inputs come from the same standard declarations as
//! concrete lambda hints. The callback body is checked once, in its own scope.
use super::walk::{ResultType, Scope, bind};
use super::*;
use crate::hir::{Type, lower::calls::iterators::CallbackInputs};
use ast::Expression as E;

impl Body<'_> {
    pub(super) fn callback_hints(
        &self,
        inputs: CallbackInputs,
        args: &[Option<Term>],
    ) -> Option<Vec<Term>> {
        let contracts = &self.signatures.contracts;
        inputs.bind(
            |provider| {
                let source = args.first().cloned().flatten()?;
                let mut item = contracts.item_projection(source, provider)?;
                contracts
                    .normalize_term(&mut item, &self.decl.requirements, self.sources)
                    .ok()?;
                Some(item)
            },
            || args.get(1).cloned().flatten(),
            Term::Atom(Type::Int),
        )
    }

    pub(super) fn check_callback(
        &self,
        callee: &Lexeme,
        body: &E,
        inputs: Option<&[Term]>,
        result: Option<&Term>,
    ) -> Result<(), String> {
        let boolean = Term::Atom(Type::Bool);
        let expected = match callee.text.as_str() {
            "fold" | "scan" | "reduce" => inputs.and_then(|ts| ts.first()),
            "all"
            | "any"
            | "partition"
            | "sort_by_comp"
            | "next_permutation_by_comp"
            | "prev_permutation_by_comp"
            | "first_true" => Some(&boolean),
            "filter" | "min_by_comp" | "max_by_comp" | "argmin_by_comp" | "argmax_by_comp" => {
                return self.condition_type(body, result);
            }
            "sort_by_key" => {
                if let Some(ty) = result
                    && !ty.bound_by(&HashMap::new())
                {
                    self.check_operator(ty, callee, "Ord")?;
                }
                None
            }
            _ => None,
        };
        self.check_result(body, expected, result)
    }

    pub(super) fn lambda_body(
        &mut self,
        parameters: &ast::LambdaParameters,
        body: &E,
        scope: &Scope,
        hints: Option<&[Term]>,
    ) -> ResultType {
        let mut inner = scope.clone();
        if let Some(inputs) = hints {
            let count = match parameters {
                ast::LambdaParameters::Typed(params) => params.len(),
                ast::LambdaParameters::Inferred(names) => names.len(),
            };
            if count != inputs.len() {
                return Err(body.position().diagnostic(
                    self.sources,
                    format!("expected {} callback parameters, got {count}", inputs.len()),
                ));
            }
            if let ast::LambdaParameters::Typed(params) = parameters {
                for (param, expected) in params.iter().zip(inputs) {
                    self.check_known_type(
                        &E::Name(param.name.clone()),
                        Some(expected),
                        self.annotation(&param.ty).as_ref(),
                    )?;
                }
            }
        }
        match parameters {
            ast::LambdaParameters::Typed(params) => self.parameters(params, &mut inner)?,
            ast::LambdaParameters::Inferred(names) => {
                for (index, name) in names.iter().enumerate() {
                    bind(&mut inner, name, hints.and_then(|h| h.get(index)).cloned());
                }
            }
        }
        let outer_result = self.result.take();
        let result = self.expr(body, &inner);
        self.result = outer_result;
        result
    }
}
