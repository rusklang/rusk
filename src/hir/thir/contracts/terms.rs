//! A first-order representation of implementation heads. Each parameter is
//! identified by its declaration site, even across two identically named impls.
use super::*;
use crate::hir::{
    Type,
    types::{Constant, GenericArgument},
};
use generics::{ArgumentPattern, Layer, Pattern, TypeBindings};

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Term {
    Variable(Position),
    // Index in a definition's pending operations. Several implicit operations
    // (e.g. the cursor and next element of a for loop) can share one location.
    Result(crate::hir::FunctionId),
    // A distinct closure identity before the capture record is materialized.
    Lambda(Position),
    Constant(Constant),
    Atom(Type),
    Composite(Constructor, Vec<Term>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Constructor {
    Associated(Position, String),
    Vector,
    Option,
    Record(std::rc::Rc<crate::hir::types::RecordType>),
    Tuple,
}

impl Term {
    pub(super) fn argument(arg: &GenericArgument) -> Self {
        match arg {
            GenericArgument::Type(ty) => Self::concrete(ty),
            GenericArgument::Constant(Constant::Symbol(s, _)) => s.term.clone(),
            GenericArgument::Constant(c) => Self::Constant(c.clone()),
        }
    }

    pub(super) fn concrete(ty: &Type) -> Self {
        match ty {
            Type::Rigid(symbol) => symbol.term.clone(),
            Type::Vector(t) => Self::Composite(Constructor::Vector, vec![Self::concrete(t)]),
            Type::Option(t) => Self::Composite(Constructor::Option, vec![Self::concrete(t)]),
            Type::Tuple(fields) => Self::Composite(
                Constructor::Tuple,
                fields.iter().map(Self::concrete).collect(),
            ),
            Type::Record {
                definition,
                arguments,
            } => Self::Composite(
                Constructor::Record(definition.clone()),
                arguments.iter().map(Self::argument).collect(),
            ),
            _ => Self::Atom(ty.clone()),
        }
    }

    pub(super) fn pattern(pattern: &Pattern, parameters: &[ast::GenericParameter]) -> Self {
        Self::instantiate_pattern(pattern, &|i| Self::Variable(parameters[i].name.position))
    }

    pub(super) fn instantiate_pattern(pattern: &Pattern, var: &impl Fn(usize) -> Self) -> Self {
        let (inner, layers) = match pattern {
            Pattern::Concrete(ty) => return Self::concrete(ty),
            Pattern::Projected { projection, layers } => (projection.symbolic(), layers),
            Pattern::Parameter { index, layers } => (var(*index), layers),
            Pattern::Aggregate {
                fields,
                record,
                layers,
            } => {
                let constructor = record
                    .as_ref()
                    .map_or(Constructor::Tuple, |r| Constructor::Record(r.clone()));
                let children = fields
                    .iter()
                    .map(|arg| match arg {
                        ArgumentPattern::Parameter(i) => var(*i),
                        ArgumentPattern::Projected(p) => p.symbolic(),
                        ArgumentPattern::Type(ty) => Self::instantiate_pattern(ty, var),
                        ArgumentPattern::Constant(Constant::Symbol(s, _)) => s.term.clone(),
                        ArgumentPattern::Constant(c) => Self::Constant(c.clone()),
                    })
                    .collect();
                (Self::Composite(constructor, children), layers)
            }
        };
        layers.iter().rev().fold(inner, |inner, layer| {
            let op = match layer {
                Layer::Vector => Constructor::Vector,
                Layer::Option => Constructor::Option,
            };
            Self::Composite(op, vec![inner])
        })
    }

    pub(super) fn parse(
        ty: &TypeName,
        params: &[ast::GenericParameter],
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Self, String> {
        let pattern = Pattern::parse(ty, params, types, sources)?;
        Ok(Self::pattern(&pattern, params))
    }

    pub(super) fn args(
        args: &[TypeName],
        definition: &Contract,
        params: &[ast::GenericParameter],
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Vec<Self>, String> {
        let kinds = generics::parameter_kinds(&definition.parameters, sources)?;
        args.iter()
            .zip(kinds)
            .map(|(arg, kind)| {
                let Some(expected) = kind else {
                    return Self::parse(arg, params, types, sources);
                };
                if let Some(p) = params.iter().find(|p| p.name.text == arg.name.text) {
                    if generics::parameter_kinds(std::slice::from_ref(p), sources)?[0] == kind
                        && arg.arguments.is_empty()
                    {
                        return Ok(Self::Variable(p.name.position));
                    }
                } else if let GenericArgument::Constant(c) =
                    generics::resolve_argument(arg, types, sources)?
                    && c.kind() == expected
                {
                    return Ok(Self::Constant(c));
                }
                Err(error(
                    sources,
                    &arg.name,
                    "wrong constant argument for trait",
                ))
            })
            .collect()
    }
}

// Predicates can further restrict an impl, but a negative assumption about
// another trait must not be used to claim two heads are disjoint.
pub(super) fn overlap(left: &[Term], right: &[Term]) -> bool {
    let mut bindings = HashMap::new();
    let mut pending: Vec<_> = left.iter().zip(right).collect();
    while let Some((a, b)) = pending.pop() {
        let a = resolve(a, &bindings);
        let b = resolve(b, &bindings);
        match (a, b) {
            (Term::Variable(i), Term::Variable(j)) if i == j => {}
            (Term::Variable(id), value) | (value, Term::Variable(id)) => {
                if occurs(*id, value, &bindings) {
                    return false;
                }
                bindings.insert(*id, value);
            }
            (Term::Composite(x, l), Term::Composite(y, r)) if x == y && l.len() == r.len() => {
                pending.extend(l.iter().zip(r))
            }
            _ if a != b => return false,
            _ => {}
        }
    }
    true
}

fn resolve<'a>(mut t: &'a Term, bindings: &HashMap<Position, &'a Term>) -> &'a Term {
    while let Term::Variable(id) = t
        && let Some(other) = bindings.get(id)
    {
        t = other;
    }
    t
}

fn occurs(id: Position, value: &Term, bindings: &HashMap<Position, &Term>) -> bool {
    let mut pending = vec![value];
    let mut seen = HashSet::new();
    while let Some(t) = pending.pop() {
        match t {
            Term::Variable(i) if *i == id => return true,
            Term::Variable(i) if seen.insert(i) => {
                if let Some(other) = bindings.get(i) {
                    pending.push(*other);
                }
            }
            Term::Composite(_, fields) => pending.extend(fields),
            _ => {}
        }
    }
    false
}
