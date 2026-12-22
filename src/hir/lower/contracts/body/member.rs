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

// Give Self a bound so the regular signature parser resolves nested
// projections (including inherited ones) just as it does for a free function.
fn signature(def: &Contract, f: &ast::Function) -> ast::Function {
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
    ast::Function {
        name: f.name.clone(),
        origin: f.origin,
        type_parameters: std::iter::once(receiver)
            .chain(def.parameters.iter().chain(&f.type_parameters).cloned())
            .collect(),
        predicates: f.predicates.clone(),
        parameters: f.parameters.clone(),
        result: f.result.clone(),
        body: vec![],
    }
}

impl Body<'_> {
    pub(super) fn check_method_arguments(
        &self,
        owner: &str,
        call: &MemberCall<'_>,
        function: &ast::Function,
        order: Vec<usize>,
    ) -> Result<Option<Term>, String> {
        let Some(index) = self.dispatch.requirements.get(&call.name.position) else {
            return Ok(function.result.as_ref().and_then(|t| {
                if let Some(rest) = t.name.text.strip_prefix("Self::") {
                    self.owner_term(&format!("{owner}::{rest}"))
                } else if t.name.text == "Self" {
                    self.owner_term(owner)
                } else {
                    None
                }
            }));
        };
        let req = &self.decl.requirements[*index];
        let contracts = &self.signatures.contracts;
        let def = contracts.traits[req.at.text.as_str()];
        let f = signature(def, function);
        let decl = generics::Declaration::parse(&f, 0, self.aliases, contracts, self.sources)?;
        let params = &f.type_parameters;
        let mut bindings: HashMap<_, _> = params
            .iter()
            .zip(&req.goal.arguments)
            .map(|(p, t)| (p.name.position, t.clone()))
            .collect();
        if !call.type_arguments.is_empty() {
            self.bind_explicit_arguments(call, function, &mut bindings)?;
        }
        for ((index, expr), actual) in order
            .into_iter()
            .zip(call.expressions)
            .zip(call.args)
            .skip(usize::from(call.dot))
        {
            let Some(actual) = actual else { continue };
            let pattern = Term::pattern(&decl.parameters[index].0, params);
            if !pattern.bound_by(&bindings) && pattern.matches(actual, &mut bindings) {
                continue;
            }
            let want = pattern.substitute(&bindings);
            self.check_known_type(expr, Some(&want), Some(actual))?;
        }
        contracts.infer_equalities(&decl, &mut bindings, &self.decl.requirements, self.sources);
        self.check_call_bounds(call.name, &decl.requirements, &bindings)?;
        Ok(decl.result.as_ref().and_then(|p| {
            let t = Term::pattern(p, params);
            t.bound_by(&bindings).then(|| t.substitute(&bindings))
        }))
    }

    fn bind_explicit_arguments(
        &self,
        call: &MemberCall<'_>,
        function: &ast::Function,
        bindings: &mut HashMap<Position, Term>,
    ) -> Result<(), String> {
        if call.type_arguments.len() != function.type_parameters.len() {
            return Err(error(
                self.sources,
                call.name,
                format!(
                    "expected {} generic arguments, got {}",
                    function.type_parameters.len(),
                    call.type_arguments.len()
                ),
            ));
        }
        let kinds = generics::parameter_kinds(&function.type_parameters, self.sources)?;
        for ((param, arg), expected) in function
            .type_parameters
            .iter()
            .zip(call.type_arguments)
            .zip(kinds)
        {
            let Some(value) = self.explicit_argument(arg) else {
                return Err(error(
                    self.sources,
                    &arg.name,
                    "invalid generic method argument",
                ));
            };
            let kind = match &value {
                Term::Constant(c) => Some(c.kind()),
                Term::Variable(pos) => {
                    let caller = &self.decl.function.type_parameters;
                    let kinds = generics::parameter_kinds(caller, self.sources)?;
                    caller
                        .iter()
                        .zip(kinds)
                        .find(|(p, _)| p.name.position == *pos)
                        .and_then(|(_, k)| k)
                }
                _ => None,
            };
            if kind != expected {
                return Err(error(
                    self.sources,
                    &arg.name,
                    format!("wrong argument kind for '{}'", param.name.text),
                ));
            }
            bindings.insert(param.name.position, value);
        }
        Ok(())
    }
}
