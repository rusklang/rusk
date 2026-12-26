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

    pub(in crate::hir::thir) fn prepare<'a>(
        &'a self,
        name: &ast::Lexeme,
        keywords: &[ast::Lexeme],
        count: usize,
        explicit: &'a [GenericArgument],
        sources: &crate::source::SourceFiles,
    ) -> Result<&'a [GenericArgument], String> {
        Ok(match self {
            Self::Family(family) if !family.arguments.is_empty() => {
                if !explicit.is_empty() {
                    return Err(error(
                        sources,
                        name,
                        "type arguments already supplied to this function value",
                    ));
                }
                &family.arguments
            }
            Self::Closure(signature) => {
                if let Some(key) = keywords.first() {
                    return Err(error(sources, key, "lambda does not take named arguments"));
                }
                if !explicit.is_empty() {
                    return Err(error(sources, name, "lambda does not take type arguments"));
                }
                if count != signature.parameters.len() {
                    return Err(error(
                        sources,
                        name,
                        format!(
                            "lambda expects {} arguments, got {}",
                            signature.parameters.len(),
                            count
                        ),
                    ));
                }
                explicit
            }
            _ => explicit,
        })
    }

    pub(in crate::hir::thir) fn select(
        &self,
        name: &ast::Lexeme,
        keywords: &[ast::Lexeme],
        types: &[ArgumentType],
        explicit: &[GenericArgument],
        expected: Option<Type>,
        context: &Lowering<'_, '_>,
    ) -> Result<Rc<Signature>, String> {
        Ok(match self {
            Self::Family(family) => {
                let family = context.signatures.family_name(family.declaration);
                resolve_at(
                    family,
                    Some(name),
                    keywords,
                    types,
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
            Self::Required => unreachable!("no signature before specialization"),
        })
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
        let explicit = self.prepare(name, keywords, arguments.len(), explicit, context.sources)?;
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
            (Self::Closure(signature), _) => signature
                .parameters
                .iter()
                .map(|(ty, _)| Some(ty.clone()))
                .collect(),
        };
        let values = match inputs {
            Inputs::Lowered(values) => values,
            Inputs::Source(bindings) => arguments
                .iter()
                .zip(hints)
                .map(|(arg, hint)| lower_expected(arg, bindings, locals, context, hint))
                .collect::<Result<Vec<_>, _>>()?,
        };
        if matches!(self, Self::Required) {
            let invocation = Invocation::new(
                Operation::Callback(receiver.ty(locals)),
                name,
                arguments.iter(),
                &values,
                locals,
                expected,
            )
            .with_call(keywords, explicit);
            return Ok(ResolvedCall::BuiltinValue(invocation.delay(
                Some(receiver),
                values,
                context,
            )));
        }
        let is_closure = matches!(self, Self::Closure(_));
        let types = if is_closure {
            Vec::new()
        } else {
            values
                .iter()
                .map(|v| ArgumentType::from_value(v, locals))
                .collect()
        };
        let signature = self.select(name, keywords, &types, explicit, expected, context)?;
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

pub(in crate::hir::thir) enum Component {
    Tuple(usize),
    // The expected type of an element in a literal or indexed write.
    // This is a hint only. The enclosing operation checks the final types.
    VectorElement,
    TupleHint(usize),
    IndexHint { key: Type, literal: Option<usize> },
    Element,
    Parameter(usize),
    Item(&'static str),
}

pub(in crate::hir::thir) enum Deferred {
    IntegerLiteral {
        site: Position,
        hint: Type,
        value: i128,
    },
    VectorHint {
        hint: Type,
        argument: ArgumentType,
        literal: Option<super::super::arrays::Literal>,
    },
    MutableField {
        site: ast::Lexeme,
        owner: Type,
    },
    ArrayLength {
        site: Position,
        expected: crate::hir::types::Constant,
        actual: crate::hir::types::Constant,
    },
    Component {
        site: ast::Lexeme,
        owner: Type,
        kind: Component,
    },
    Invoke(Invocation),
    Operand {
        site: ast::Lexeme,
        actual: Type,
        allowed: Vec<Type>,
    },
    Writer {
        ty: Type,
        site: Position,
        variable: bool,
    },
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

pub(in crate::hir::thir) enum Operation {
    Callback(Type),
    Map(Type),
    Update(IntegerOp),
    Named(super::overload::Lookup),
    Bound(Vec<(super::super::contracts::BoundCall, Signature)>),
    Sequence(super::overload::Lookup, Rc<super::SequenceSite>),
    Index(Option<ast::Lexeme>),
    Field,
    Unary,
    Iterate(&'static [(&'static str, &'static str)]),
}

pub(in crate::hir::thir) struct Invocation {
    pub(in crate::hir::thir) name: ast::Lexeme,
    pub(in crate::hir::thir) op: Operation,
    pub(in crate::hir::thir) keywords: Vec<ast::Lexeme>,
    pub(in crate::hir::thir) explicit: Vec<GenericArgument>,
    pub(in crate::hir::thir) arguments: Vec<ArgumentType>,
    pub(in crate::hir::thir) sites: Vec<(Position, Option<ast::Lexeme>)>,
    pub(in crate::hir::thir) expected: Option<Type>,
}

impl Invocation {
    pub(in crate::hir::thir) fn new<'a>(
        op: Operation,
        name: &ast::Lexeme,
        expressions: impl IntoIterator<Item = &'a ast::Expression>,
        values: &[Value],
        locals: &[Type],
        expected: Option<Type>,
    ) -> Self {
        Self {
            op,
            name: name.clone(),
            keywords: Vec::new(),
            explicit: Vec::new(),
            arguments: values
                .iter()
                .map(|v| ArgumentType::from_value(v, locals))
                .collect(),
            sites: expressions
                .into_iter()
                .map(|a| {
                    (
                        a.position(),
                        match a {
                            ast::Expression::Name(n) => Some(n.clone()),
                            _ => None,
                        },
                    )
                })
                .collect(),
            expected,
        }
    }

    pub(in crate::hir::thir) fn with_call(
        mut self,
        keywords: &[ast::Lexeme],
        explicit: &[GenericArgument],
    ) -> Self {
        self.keywords = keywords.to_vec();
        self.explicit = explicit.to_vec();
        self
    }

    pub(in crate::hir::thir) fn delay(
        self,
        receiver: Option<Value>,
        values: Vec<Value>,
        context: &Lowering<'_, '_>,
    ) -> Value {
        let (call, result) = self.reserve(receiver, values, context);
        Value::Call { call, result }
    }

    pub(in crate::hir::thir) fn reserve(
        self,
        receiver: Option<Value>,
        values: Vec<Value>,
        context: &Lowering<'_, '_>,
    ) -> (crate::hir::Call, Type) {
        let name = self.name.clone();
        let expected = self.expected.clone();
        let function = context.signatures.defer(Deferred::Invoke(self));
        let result =
            expected.unwrap_or_else(|| context.signatures.contracts.result_slot(function, &name));
        (
            crate::hir::Call {
                position: name.position,
                receiver: receiver.map(Box::new),
                function,
                arguments: values.into_iter().map(Argument::Value).collect(),
            },
            result,
        )
    }
}

impl Lowering<'_, '_> {
    pub(in crate::hir::thir) fn component(
        &self,
        site: &ast::Lexeme,
        owner: &Type,
        kind: Component,
    ) -> Type {
        let id = self.signatures.defer(Deferred::Component {
            site: site.clone(),
            owner: owner.clone(),
            kind,
        });
        self.signatures.contracts.result_slot(id, site)
    }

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
