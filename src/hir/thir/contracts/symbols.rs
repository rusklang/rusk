//! Rigid parameters and unreduced projections in a single definition.
//! The solver uses terms for unification. The checker uses the same ordinary
//! type constructors for Vec, tuples, records and functions in every body.
use super::super::interner::ParamId;
use super::{generics, solve::Requirement, terms::Constructor, *};
use crate::hir::{
    Type,
    types::{Constant, ConstantKind, GenericArgument},
};
use std::{cell::RefCell, rc::Rc};

#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Symbol {
    pub(in crate::hir) name: String,
    pub(super) term: Term,
}

#[derive(Default)]
pub(super) struct Symbols {
    params: HashMap<ParamId, GenericArgument>,
    associated: HashMap<Term, GenericArgument>,
    equalities: HashMap<Term, Term>,
}

pub(super) type SharedSymbols = Rc<RefCell<Symbols>>;

fn symbol(term: Term, name: String, kind: Option<ConstantKind>) -> GenericArgument {
    let s = Rc::new(Symbol { name, term });
    match kind {
        Some(kind) => GenericArgument::Constant(Constant::Symbol(s, kind)),
        None => GenericArgument::Type(Type::Rigid(s)),
    }
}

impl Symbols {
    fn bind(&mut self, parameter: &Lexeme, kind: Option<ConstantKind>) -> GenericArgument {
        self.params
            .entry(ParamId(parameter.position))
            .or_insert_with(|| {
                symbol(
                    Term::Variable(parameter.position),
                    parameter.text.clone(),
                    kind,
                )
            })
            .clone()
    }

    fn record(&mut self, bounds: &[Requirement]) {
        for req in bounds {
            for (member, ty) in &req.goal.associated {
                let key = Term::Composite(
                    Constructor::Associated(req.goal.trait_id, member.clone()),
                    req.goal.arguments.clone(),
                );
                self.equalities.insert(key, ty.clone());
            }
        }
    }

    pub(super) fn argument(
        &mut self,
        term: &Term,
        kind: Option<ConstantKind>,
    ) -> Option<GenericArgument> {
        self.convert(term, kind, 0)
    }

    fn convert(
        &mut self,
        term: &Term,
        kind: Option<ConstantKind>,
        depth: usize,
    ) -> Option<GenericArgument> {
        if depth > 128 {
            return None;
        }
        let arg = match term {
            Term::Variable(p) => self.params.get(&ParamId(*p))?.clone(),
            Term::Lambda(_) => return None,
            Term::Composite(Constructor::Associated(_, member), args) => {
                if let Some(known) = self.equalities.get(term).cloned() {
                    return self.convert(&known, kind, depth + 1);
                }
                if let Some(known) = self.associated.get(term) {
                    return Some(known.clone());
                }
                let owner = self.convert(args.first()?, None, depth + 1)?;
                let projected = symbol(term.clone(), format!("{owner:?}::{member}"), kind);
                self.associated.insert(term.clone(), projected.clone());
                projected
            }
            Term::Composite(Constructor::Record(definition), args) => {
                let arguments = args
                    .iter()
                    .zip(&definition.parameter_kinds)
                    .map(|(arg, k)| self.convert(arg, *k, depth + 1))
                    .collect::<Option<_>>()?;
                GenericArgument::Type(Type::Record {
                    definition: definition.clone(),
                    arguments,
                })
            }
            Term::Composite(op, args) => {
                let mut fields = args
                    .iter()
                    .map(|field| self.convert(field, None, depth + 1)?.ty().cloned());
                GenericArgument::Type(match op {
                    Constructor::Vector => Type::vector_of(fields.next()??),
                    Constructor::Option => Type::option_of(fields.next()??),
                    Constructor::Tuple => Type::Tuple(fields.collect::<Option<_>>()?),
                    _ => unreachable!(),
                })
            }
            _ => term.as_argument()?,
        };
        Some(arg)
    }
}

#[derive(Default)]
pub(super) struct Environment {
    pub(super) name: Option<Lexeme>,
    pub(super) assumptions: Vec<Requirement>,
}

pub(in crate::hir::thir) struct Substitution(HashMap<Position, Term>);

impl Substitution {
    pub(in crate::hir::thir) fn new(
        params: &[ast::GenericParameter],
        args: &[GenericArgument],
    ) -> Self {
        Self(
            params
                .iter()
                .zip(args)
                .map(|(p, arg)| (p.name.position, Term::argument(arg)))
                .collect(),
        )
    }
}

impl<'a> Contracts<'a> {
    pub(in crate::hir::thir) fn enter(
        &self,
        decl: &generics::Declaration<'a>,
    ) -> Vec<GenericArgument> {
        let mut symbols = self.symbols.borrow_mut();
        let mut current = self.current.borrow_mut();
        debug_assert!(current.name.is_none());
        current.name = Some(decl.function.name.clone());
        current.assumptions.clone_from(&decl.requirements);
        symbols.record(&decl.requirements);
        decl.function
            .type_parameters
            .iter()
            .zip(&decl.kinds)
            .map(|(p, k)| symbols.bind(&p.name, *k))
            .collect()
    }

    pub(in crate::hir::thir) fn leave(&self) {
        *self.symbols.borrow_mut() = Symbols::default();
        *self.current.borrow_mut() = Environment::default();
    }

    pub(super) fn describe(&self, goal: &solve::Goal, provider: &str) -> String {
        let mut table = self.symbols.borrow_mut();
        let mut operands = goal.arguments.iter().map(|term| {
            table
                .argument(term, None)
                .map_or_else(|| "_".into(), |t| format!("{t:?}"))
        });
        let receiver = operands.next().unwrap_or_default();
        let args = operands.collect::<Vec<_>>().join(", ");
        if args.is_empty() {
            format!("{receiver}: {provider}")
        } else {
            format!("{receiver}: {provider}<{args}>")
        }
    }

    pub(in crate::hir::thir) fn checking(&self) -> bool {
        self.current.borrow().name.is_some()
    }

    pub(in crate::hir::thir) fn substitute(
        &self,
        symbol: &Symbol,
        args: &Substitution,
        sources: &SourceFiles,
    ) -> Result<GenericArgument, String> {
        let mut term = symbol.term.substitute(&args.0);
        self.normalize_term(&mut term, &[], sources)?;
        term.as_argument()
            .ok_or_else(|| format!("cannot specialize '{}'", symbol.name))
    }
}
