//! Symbolic callback inputs come from the same standard declarations as
//! concrete lambda hints. The callback body is checked once, in its own scope.
use super::walk::{ResultType, Scope, bind};
use super::*;
use crate::hir::{Type, lower::calls::iterators::CallbackInputs};
use ast::Expression as E;

impl Body<'_> {
    pub(super) fn family_value(&mut self, name: &Lexeme, types: &[TypeName]) -> Option<Term> {
        self.signatures.named(name, self.sources).next()?;
        self.families
            .insert(name.position, (name.clone(), types.to_vec()));
        Some(Term::Lambda(name.position))
    }

    // A named function can be used at several different types. Resolve it
    // per invocation, keeping only a result common to all viable overloads.
    pub(super) fn invoke_known(
        &self,
        site: Position,
        name: &Lexeme,
        args: &[Option<Term>],
        call: Option<&ast::Call>,
    ) -> ResultType {
        if let Some((family, types)) = self.families.get(&site) {
            let (rank, result) = self.symbolic_call(
                name,
                call.map_or(&[], |c| &c.keywords),
                types,
                args,
                call.map(|c| c.arguments.as_slice()),
                self.signatures
                    .named(family, self.sources)
                    .map(|d| (d, None)),
            )?;
            if rank.is_none() && args.iter().all(Option::is_some) {
                return Err(self.no_matching_call(name, &family.text, args));
            }
            return Ok(result);
        }
        if let Some(expected) = self.lambda_parameters.get(&site) {
            if expected.len() != args.len() {
                return Err(error(
                    self.sources,
                    name,
                    format!(
                        "expected {} callback parameters, got {}",
                        expected.len(),
                        args.len()
                    ),
                ));
            }
            for (i, (want, got)) in expected.iter().zip(args).enumerate() {
                self.check_known_type(
                    call.map(|c| &c.arguments[i])
                        .unwrap_or(&E::Name(name.clone())),
                    want.as_ref(),
                    got.as_ref(),
                )?;
            }
        }
        Ok(self.lambda_results.get(&site).cloned())
    }

    pub(super) fn callback_argument(
        &mut self,
        callee: &Lexeme,
        e: &E,
        scope: &Scope,
        hints: Option<&[Term]>,
    ) -> ResultType {
        let (site, body, result) = if let E::Lambda {
            parameters, body, ..
        } = e
        {
            (
                e.position(),
                body.as_ref(),
                self.lambda_body(parameters, body, scope, hints)?,
            )
        } else {
            let arg = self.expr(e, scope)?;
            let (Some(Term::Lambda(site)), Some(inputs)) = (&arg, hints) else {
                return Ok(arg);
            };
            let args = inputs.iter().cloned().map(Some).collect::<Vec<_>>();
            (*site, e, self.invoke_known(*site, callee, &args, None)?)
        };
        self.check_callback(callee, body, hints, result.as_ref())?;
        if let Some(result) = result {
            self.lambda_results.insert(e.position(), result);
        }
        Ok(Some(Term::Lambda(site)))
    }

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
        let outer = std::mem::replace(&mut self.result, ReturnTarget::Lambda(None));
        let tail = self.expr(body, &inner)?;
        let ReturnTarget::Lambda(inferred) = std::mem::replace(&mut self.result, outer) else {
            unreachable!()
        };
        self.check_result(body, inferred.as_ref(), tail.as_ref())?;
        Ok(inferred.or(tail))
    }
}
