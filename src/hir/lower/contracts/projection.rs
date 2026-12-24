//! Associated types in generic signatures. A projection may consume known
//! arguments, but cannot infer the receiver from a result type.
use super::*;
use crate::hir::{Type, types::GenericArgument};
use std::rc::Rc;
use terms::Constructor;

pub(in crate::hir::lower) type Projections = HashMap<String, Option<Rc<Projection>>>;

pub(in crate::hir) struct Projection {
    trait_id: Position,
    parameters: Rc<[Position]>,
    arguments: Vec<Term>,
    member: String,
    pub(in crate::hir::lower) constant: Option<crate::hir::types::ConstantKind>,
    candidates: Vec<Rc<Rule>>,
}

pub(super) struct Rule {
    pub(super) head: Vec<Term>,
    pub(super) associated: HashMap<String, Term>,
}

impl Rule {
    pub(super) fn matches(&self, arguments: &[Term]) -> Option<HashMap<Position, Term>> {
        let mut bindings = HashMap::new();
        (arguments.len() == self.head.len()
            && self
                .head
                .iter()
                .zip(arguments)
                .all(|(pattern, actual)| pattern.matches(actual, &mut bindings)))
        .then_some(bindings)
    }
}

impl Term {
    pub(super) fn as_argument(&self) -> Option<GenericArgument> {
        let ty = match self {
            Self::Variable(_) | Self::Lambda(_) => return None,
            Self::Constant(value) => return Some(GenericArgument::Constant(*value)),
            Self::Atom(ty) => ty.clone(),
            Self::Composite(kind, fields) => match kind {
                Constructor::Associated(..) => return None,
                Constructor::Tuple => {
                    Type::Tuple(fields.iter().map(Self::as_type).collect::<Option<_>>()?)
                }
                Constructor::Record(definition) => Type::Record {
                    definition: definition.clone(),
                    arguments: fields
                        .iter()
                        .map(Self::as_argument)
                        .collect::<Option<_>>()?,
                },
                Constructor::Vector => Type::vector_of(fields.first()?.as_type()?),
                Constructor::Option => Type::option_of(fields.first()?.as_type()?),
            },
        };
        Some(GenericArgument::Type(ty))
    }

    fn as_type(&self) -> Option<Type> {
        match self.as_argument()? {
            GenericArgument::Type(ty) => Some(ty),
            _ => None,
        }
    }
}

impl Projection {
    pub(super) fn symbolic(&self) -> Term {
        Term::Composite(
            Constructor::Associated(self.trait_id, self.member.clone()),
            self.arguments.clone(),
        )
    }

    pub(in crate::hir::lower) fn resolve(
        &self,
        args: &[Option<GenericArgument>],
    ) -> Option<GenericArgument> {
        let values = self
            .parameters
            .iter()
            .zip(args)
            .filter_map(|(id, arg)| Some((*id, Term::argument(arg.as_ref()?))))
            .collect();
        self.project(&values)?.as_argument()
    }

    pub(super) fn project(&self, values: &HashMap<Position, Term>) -> Option<Term> {
        let args: Vec<_> = self
            .arguments
            .iter()
            .map(|arg| arg.substitute(values))
            .collect();
        self.candidates.iter().find_map(|rule| {
            let bindings = rule.matches(&args)?;
            Some(rule.associated.get(&self.member)?.substitute(&bindings))
        })
    }
}

impl Contracts<'_> {
    pub(in crate::hir::lower) fn projections(
        &self,
        params: &[ast::GenericParameter],
        requirements: &[Requirement<'_>],
    ) -> Projections {
        let mut available = Projections::new();
        if requirements.is_empty() {
            return available;
        }
        let mut parameters: Option<Rc<[_]>> = None;
        for req in requirements {
            let Some(Term::Variable(receiver)) = req.goal.arguments.first() else {
                continue;
            };
            let Some(parameter) = params.iter().find(|p| p.name.position == *receiver) else {
                continue;
            };
            let definition = self.traits[req.at.text.as_str()];
            for item in &definition.items {
                let (name, constant) = match item {
                    ast::AssociatedItem::Type { name, .. } => (name, None),
                    ast::AssociatedItem::Constant { name, ty, .. } => (
                        name,
                        Some(if ty.name.text == "Int" {
                            crate::hir::types::ConstantKind::Int
                        } else {
                            crate::hir::types::ConstantKind::Bool
                        }),
                    ),
                    _ => continue,
                };
                let path = format!("{}::{}", parameter.name.text, name.text);
                let candidate = Projection {
                    trait_id: req.goal.trait_id,
                    parameters: parameters
                        .get_or_insert_with(|| params.iter().map(|p| p.name.position).collect())
                        .clone(),
                    arguments: req.goal.arguments.clone(),
                    member: name.text.clone(),
                    constant,
                    candidates: self
                        .implementations
                        .get(&req.goal.trait_id)
                        .into_iter()
                        .flatten()
                        .map(|i| i.rule.clone())
                        .collect(),
                };
                available
                    .entry(path)
                    .and_modify(|entry| {
                        if entry.as_ref().is_some_and(|old| {
                            old.arguments != candidate.arguments
                                || old.trait_id != candidate.trait_id
                        }) {
                            *entry = None;
                        }
                    })
                    .or_insert_with(|| Some(Rc::new(candidate)));
            }
        }
        available
    }
}

impl Contracts<'_> {
    pub(in crate::hir::lower) fn callback_item(
        &self,
        source: &Type,
        provider: &str,
        sources: &SourceFiles,
    ) -> Option<Type> {
        let mut item = self.item_projection(Term::concrete(source), provider)?;
        self.normalize_term(&mut item, &[], sources).ok()?;
        item.as_type()
    }

    pub(super) fn item_projection(&self, mut source: Term, provider: &str) -> Option<Term> {
        let path: &[_] = match provider {
            "Sequence" => &[("Sequence", "Item")],
            _ => &[(provider, "IntoIter"), ("Iterator", "Item")],
        };
        for &(owner, member) in path {
            source = Term::Composite(
                Constructor::Associated(self.trait_id(owner)?, member.into()),
                vec![source],
            );
        }
        Some(source)
    }
}
