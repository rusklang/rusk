use super::{
    Argument, ArgumentType, HashMap, LocalId, Lowering, ResolvedCall, Signature, Type, Value,
    argument_hints, ast, bind_arguments, error, lower_expected, resolve_at,
};
use std::rc::Rc;

pub(super) struct Site<'a> {
    pub(super) name: &'a ast::Lexeme,
    pub(super) keywords: &'a [ast::Lexeme],
    pub(super) arguments: &'a [ast::Expression],
    pub(super) explicit: &'a [crate::hir::types::GenericArgument],
    pub(super) expected: Option<Type>,
}

pub(super) enum Inputs<'a> {
    Source(&'a HashMap<&'a str, LocalId>),
    Lowered(Vec<Value>),
}

pub(in crate::hir::thir) enum Callee {
    Required,
    Family(Rc<crate::hir::types::FunctionFamily>),
    Closure(Rc<Signature>),
}

impl Callee {
    pub(in crate::hir::thir) fn resolve(ty: &Type, context: &Lowering<'_, '_>) -> Option<Self> {
        match ty {
            Type::Rigid(_) if context.signatures.contracts.checking() => Some(Self::Required),
            Type::Function(family) => Some(Self::Family(family.clone())),
            _ => context.signatures.lambda(ty).map(Self::Closure),
        }
    }

    pub(super) fn invoke(
        self,
        receiver: Value,
        site: Site<'_>,
        inputs: Inputs<'_>,
        locals: &mut Vec<Type>,
        context: &Lowering<'_, '_>,
    ) -> Result<ResolvedCall, String> {
        let Site {
            keywords,
            name,
            arguments,
            explicit,
            expected,
        } = site;
        if let Self::Required = self {
            let ty = receiver.ty(locals);
            if !ty.delayed() {
                context
                    .signatures
                    .contracts
                    .require("Callable", &ty, name, context.sources)?;
            }
        }
        let explicit = match &self {
            Self::Family(family) if !family.arguments.is_empty() => {
                if !explicit.is_empty() {
                    return Err(error(
                        context.sources,
                        name,
                        "type arguments already supplied to this function value",
                    ));
                }
                &family.arguments
            }
            _ => explicit,
        };
        let hints = match (&self, &inputs) {
            (Self::Required, _) => vec![None; arguments.len()],
            (Self::Family(_), Inputs::Lowered(_)) => Vec::new(),
            (Self::Family(family), Inputs::Source(bindings)) => {
                argument_hints(
                    (context.signatures.family_name(family.declaration), keywords),
                    arguments,
                    bindings,
                    locals,
                    explicit,
                    expected.clone(),
                    context,
                )
                .1
            }
            (Self::Closure(signature), _) => {
                if let Some(key) = keywords.first() {
                    return Err(error(
                        context.sources,
                        key,
                        "lambda does not take named arguments",
                    ));
                }
                if !explicit.is_empty() {
                    return Err(error(
                        context.sources,
                        name,
                        "lambda does not take type arguments",
                    ));
                }
                if arguments.len() != signature.parameters.len() {
                    return Err(error(
                        context.sources,
                        name,
                        format!(
                            "lambda expects {} arguments, got {}",
                            signature.parameters.len(),
                            arguments.len()
                        ),
                    ));
                }
                signature
                    .parameters
                    .iter()
                    .map(|(ty, _)| Some(ty.clone()))
                    .collect()
            }
        };
        let values = match inputs {
            Inputs::Lowered(values) => values,
            Inputs::Source(bindings) => arguments
                .iter()
                .zip(hints)
                .map(|(arg, hint)| lower_expected(arg, bindings, locals, context, hint))
                .collect::<Result<Vec<_>, _>>()?,
        };
        let is_closure = matches!(self, Self::Closure(_));
        let signature = match &self {
            Self::Family(family) => {
                let family = context.signatures.family_name(family.declaration);
                let types: Vec<_> = values
                    .iter()
                    .map(|v| ArgumentType::from_value(v, locals))
                    .collect();
                resolve_at(
                    family,
                    Some(name),
                    keywords,
                    &types,
                    explicit,
                    expected,
                    context,
                )?
                .ok_or_else(|| {
                    error(
                        context.sources,
                        name,
                        format!(
                            "no matching overload of '{}' for callback '{}'",
                            family.text, name.text
                        ),
                    )
                })?
            }
            Self::Closure(signature) => signature.clone(),
            Self::Required => {
                let result = expected
                    .clone()
                    .unwrap_or_else(|| context.signatures.contracts.result_slot(name));
                let op = Deferred::Invoke(Invocation {
                    name: name.clone(),
                    keywords: keywords.to_vec(),
                    explicit: explicit.to_vec(),
                    receiver: receiver.ty(locals),
                    arguments: values
                        .iter()
                        .map(|v| ArgumentType::from_value(v, locals))
                        .collect(),
                    sites: arguments
                        .iter()
                        .map(|a| {
                            (
                                a.position(),
                                if let ast::Expression::Name(n) = a {
                                    Some(n.clone())
                                } else {
                                    None
                                },
                            )
                        })
                        .collect(),
                    expected,
                });
                let function = context.signatures.defer(op);
                return Ok(ResolvedCall::Function {
                    call: crate::hir::Call {
                        position: name.position,
                        receiver: Some(Box::new(receiver)),
                        function,
                        arguments: values.into_iter().map(Argument::Value).collect(),
                    },
                    result: Some(result),
                });
            }
        };
        let mut call = bind_arguments(name, arguments.iter(), &signature, values, locals, context)?;
        // The closure environment is its first ABI argument. A named family has
        // no environment, but evaluating its receiver can still have effects.
        if is_closure {
            call.arguments.insert(0, Argument::Value(receiver));
        } else {
            call.receiver = Some(Box::new(receiver));
        }
        Ok(ResolvedCall::Function {
            call,
            result: signature.result.clone(),
        })
    }
}

use crate::{
    hir::{IntegerOp, types::GenericArgument},
    source::Position,
};

pub(in crate::hir::thir) enum Deferred {
    Invoke(Invocation),
    Position {
        site: ast::Lexeme,
        owner: Type,
        key: Type,
    },
    Comparison {
        site: ast::Lexeme,
        op: crate::hir::ComparisonOp,
        types: [Type; 2],
    },
    Equal {
        site: Position,
        expected: Type,
        actual: Type,
    },
    Condition {
        site: ast::Lexeme,
        ty: Type,
        negate: bool,
    },
    Binary {
        name: ast::Lexeme,
        op: IntegerOp,
        left: Type,
        right: Type,
        expected: Option<Type>,
    },
}

pub(in crate::hir::thir) struct Invocation {
    pub(in crate::hir::thir) name: ast::Lexeme,
    pub(in crate::hir::thir) receiver: Type,
    pub(in crate::hir::thir) keywords: Vec<ast::Lexeme>,
    pub(in crate::hir::thir) explicit: Vec<GenericArgument>,
    pub(in crate::hir::thir) arguments: Vec<ArgumentType>,
    pub(in crate::hir::thir) sites: Vec<(Position, Option<ast::Lexeme>)>,
    pub(in crate::hir::thir) expected: Option<Type>,
}

impl Lowering<'_, '_> {
    // Defer only the unknown leaves. Mismatched tuple lengths, nominal
    // identities and all independent arguments fail at definition time.
    pub(in crate::hir::thir) fn compatible(
        &self,
        site: Position,
        expected: &Type,
        actual: &Type,
    ) -> bool {
        if expected == actual {
            return true;
        }
        if !self.signatures.contracts.checking() {
            return false;
        }
        if expected.delayed() || actual.delayed() {
            self.signatures.defer(Deferred::Equal {
                site,
                expected: expected.clone(),
                actual: actual.clone(),
            });
            return true;
        }
        let same = |a: &Type, b: &Type| self.compatible(site, a, b);
        match (expected, actual) {
            (Type::Tuple(a), Type::Tuple(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same(a, b))
            }
            (Type::Vector(a), Type::Vector(b)) | (Type::Option(a), Type::Option(b)) => same(a, b),
            (
                Type::Record {
                    definition: d,
                    arguments: a,
                },
                Type::Record {
                    definition: e,
                    arguments: b,
                },
            ) => {
                d == e
                    && a.len() == b.len()
                    && a.iter().zip(b.iter()).all(|(a, b)| match (a, b) {
                        (GenericArgument::Type(a), GenericArgument::Type(b)) => same(a, b),
                        _ => a == b,
                    })
            }
            _ => false,
        }
    }
}
