//! Rigid parameters and unreduced projections in a single definition.
//! The solver uses terms for unification. The checker uses the same ordinary
//! type constructors for Vec, tuples, records and functions in every body.
use super::super::interner::ParamId;
use super::{generics, solve::Requirement, terms::Constructor, *};
use crate::hir::{
    FunctionId, Type,
    types::{Constant, ConstantKind, GenericArgument},
};
use std::{cell::RefCell, rc::Rc};

#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Symbol {
    pub(in crate::hir) name: String,
    pub(super) term: Term,
    delayed: bool,
}

#[derive(Default)]
pub(super) struct Symbols {
    params: HashMap<ParamId, GenericArgument>,
    results: HashMap<FunctionId, GenericArgument>,
    associated: HashMap<Term, GenericArgument>,
    equalities: HashMap<Term, Term>,
}

pub(super) type SharedSymbols = Rc<RefCell<Symbols>>;

fn symbol(term: Term, name: String, kind: Option<ConstantKind>) -> GenericArgument {
    let s = Rc::new(Symbol {
        name,
        term,
        delayed: false,
    });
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

    pub(super) fn equality(&self, key: &Term) -> Option<Term> {
        self.equalities.get(key).cloned()
    }

    pub(super) fn argument(
        &mut self,
        term: &Term,
        kind: Option<ConstantKind>,
    ) -> Option<GenericArgument> {
        let mut remaining = 16_384;
        self.convert(term, kind, 0, &mut remaining)
    }

    fn convert(
        &mut self,
        term: &Term,
        kind: Option<ConstantKind>,
        depth: usize,
        remaining: &mut usize,
    ) -> Option<GenericArgument> {
        if depth > 128 || *remaining == 0 {
            return None;
        }
        *remaining -= 1;
        let arg = match term {
            Term::Variable(p) => self.params.get(&ParamId(*p))?.clone(),
            Term::Lambda(_) => return None,
            Term::Result(id) => self.results.get(id)?.clone(),
            Term::Composite(Constructor::Associated(_, member), args) => {
                if let Some(known) = self.equalities.get(term).cloned() {
                    return self.convert(&known, kind, depth + 1, remaining);
                }
                if let Some(known) = self.associated.get(term) {
                    return Some(known.clone());
                }
                let owner = self.convert(args.first()?, None, depth + 1, remaining)?;
                let projected = symbol(term.clone(), format!("{owner:?}::{member}"), kind);
                self.associated.insert(term.clone(), projected.clone());
                projected
            }
            Term::Composite(Constructor::Record(definition), args) => {
                let arguments = args
                    .iter()
                    .zip(&definition.parameter_kinds)
                    .map(|(arg, k)| self.convert(arg, *k, depth + 1, remaining))
                    .collect::<Option<_>>()?;
                GenericArgument::Type(Type::Record {
                    definition: definition.clone(),
                    arguments,
                })
            }
            Term::Composite(op, args) => {
                let mut fields = args.iter().map(|field| {
                    self.convert(field, None, depth + 1, remaining)?
                        .ty()
                        .cloned()
                });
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
    pub(super) assumptions: Rc<[Requirement]>,
}

pub(in crate::hir::thir) struct Substitution(HashMap<Position, Term>, HashMap<FunctionId, Term>);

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
            HashMap::new(),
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
        // Reuse the tables across definitions, never their bindings.
        let mut symbols = self.symbols.borrow_mut();
        symbols.params.clear();
        symbols.results.clear();
        symbols.associated.clear();
        symbols.equalities.clear();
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
        if !args.1.is_empty() {
            args.fill_results(&mut term);
        }
        self.normalize_term(&mut term, &[], sources)?;
        term.as_argument()
            .ok_or_else(|| format!("cannot specialize '{}'", symbol.name))
    }
}

impl Type {
    pub(in crate::hir::thir) fn contains_result(&self) -> bool {
        let has = |a: &GenericArgument| a.ty().is_some_and(Self::contains_result);
        match self {
            Self::Option(t) | Self::Vector(t) => t.contains_result(),
            Self::Tuple(items) => items.iter().any(Self::contains_result),
            Self::Record { arguments, .. } => arguments.iter().any(has),
            Self::Function(f) => f.arguments.iter().any(has),
            _ => self.delayed(),
        }
    }

    pub(in crate::hir::thir) fn delayed(&self) -> bool {
        matches!(self, Type::Rigid(s) if s.delayed)
    }
}

impl Contracts<'_> {
    // Unlike a rigid type parameter, the result of a Callable invocation
    // is not declared. A later obligation may depend on this exact result.
    pub(in crate::hir::thir) fn result_slot(&self, id: FunctionId, at: &Lexeme) -> Type {
        let ty = Type::Rigid(Rc::new(Symbol {
            name: format!("result of '{}'", at.text),
            term: Term::Result(id),
            delayed: true,
        }));
        self.symbols
            .borrow_mut()
            .results
            .insert(id, GenericArgument::Type(ty.clone()));
        ty
    }
}

impl Substitution {
    pub(in crate::hir::thir) fn result(&mut self, id: FunctionId, ty: &Type) {
        self.1.insert(id, Term::concrete(ty));
    }

    fn fill_results(&self, term: &mut Term) {
        match term {
            Term::Result(id) => {
                if let Some(t) = self.1.get(id) {
                    *term = t.clone();
                }
            }
            Term::Composite(_, args) => {
                for arg in args {
                    self.fill_results(arg);
                }
            }
            _ => {}
        }
    }
}

use super::super::diagnostic::Diagnostic;

impl Contracts<'_> {
    pub(in crate::hir::thir) fn mismatch(
        &self,
        position: Position,
        expected: &Type,
        actual: &Type,
    ) -> Option<Diagnostic> {
        let current = self.current.borrow();
        let name = &current.name.as_ref()?.text;
        let mut d = Diagnostic::mismatch(
            position,
            format!("generic function '{name}'"),
            expected,
            actual,
        );
        for (candidate, other) in [(actual, expected), (expected, actual)] {
            let Type::Rigid(s) = candidate else { continue };
            let Term::Composite(Constructor::Associated(id, member), args) = &s.term else {
                continue;
            };
            let Some(req) = current
                .assumptions
                .iter()
                .find(|r| r.goal.trait_id == *id && r.goal.arguments == *args)
            else {
                continue;
            };
            let mut bound = self.describe(&req.goal, &req.at.text);
            if bound.ends_with('>') {
                bound.pop();
                bound.push_str(", ")
            } else {
                bound.push('<')
            }
            d.suggest(format!("Require {bound}{member} = {other:?}>"));
            d.note(req.at.position, "associated type declared by this bound");
            break;
        }
        Some(d)
    }
}

impl Symbols {
    pub(super) fn depends_on_invocation(&self, term: &Term) -> bool {
        match term {
            Term::Result(_) => true,
            Term::Composite(_, args) => args.iter().any(|t| self.depends_on_invocation(t)),
            _ => false,
        }
    }
}
