//! Identities live for one compilation. The same normalized argument, whether
//! obtained from an annotation, alias or inference, has one key in the instance
//! cache. Nominal identity is independent of the spelling of a declaration.
use crate::hir::{Type, types::GenericArgument};
use crate::source::Position;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct TypeId(u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct DefId(pub(super) usize);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ParamId(pub(super) Position);

#[derive(Default)]
struct Storage {
    ids: HashMap<GenericArgument, TypeId>,
    entries: Vec<GenericArgument>,
}

#[derive(Default)]
pub(super) struct Interner {
    storage: RefCell<Storage>,
    empty: Rc<[TypeId]>,
}

impl Interner {
    #[cfg(test)]
    pub(super) fn intern(&self, arg: &GenericArgument) -> TypeId {
        let mut storage = self.storage.borrow_mut();
        storage.intern(arg)
    }

    pub(super) fn arguments(&self, ids: &[TypeId]) -> Vec<GenericArgument> {
        #[cfg(all(test, feature = "profile-hir"))]
        let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Intern);
        let storage = self.storage.borrow();
        ids.iter()
            .map(|i| storage.entries[i.0 as usize].clone())
            .collect()
    }

    pub(super) fn ids(&self, arguments: &[GenericArgument]) -> Rc<[TypeId]> {
        #[cfg(all(test, feature = "profile-hir"))]
        let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Intern);
        if arguments.is_empty() {
            return self.empty.clone();
        }
        let mut storage = self.storage.borrow_mut();
        arguments.iter().map(|arg| storage.intern(arg)).collect()
    }
}

impl Storage {
    fn canonical(&mut self, ty: &Type) -> Type {
        let id = self.intern(&GenericArgument::Type(ty.clone()));
        self.entries[id.0 as usize].ty().unwrap().clone()
    }

    fn intern(&mut self, arg: &GenericArgument) -> TypeId {
        if let Some(id) = self.ids.get(arg) {
            #[cfg(all(test, feature = "profile-hir"))]
            crate::compiler::profile::count_event(crate::compiler::profile::Metric::TypeHit, 1);
            return *id;
        }
        #[cfg(all(test, feature = "profile-hir"))]
        crate::compiler::profile::count_event(crate::compiler::profile::Metric::TypeMiss, 1);
        let canonical = match arg {
            GenericArgument::Type(ty) => GenericArgument::Type(match ty {
                Type::Vector(t) => Type::vector_of(self.canonical(t)),
                Type::Option(t) => Type::option_of(self.canonical(t)),
                Type::Tuple(items) => {
                    Type::Tuple(items.iter().map(|t| self.canonical(t)).collect())
                }
                Type::Record {
                    definition,
                    arguments,
                } => Type::Record {
                    definition: definition.clone(),
                    arguments: arguments
                        .iter()
                        .map(|a| {
                            let id = self.intern(a);
                            self.entries[id.0 as usize].clone()
                        })
                        .collect(),
                },
                _ => ty.clone(),
            }),
            _ => arg.clone(),
        };
        let id = TypeId(
            self.entries
                .len()
                .try_into()
                .expect("too many distinct types"),
        );
        self.entries.push(canonical.clone());
        self.ids.insert(canonical, id);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::types::{Constant, EnumType};

    #[test]
    fn shares_normalized_children_and_separates_nominal_types_and_constants() {
        let pool = Interner::default();
        let vector = || GenericArgument::Type(Type::vector_of(Type::Int));
        let id = pool.intern(&vector());
        assert_eq!(id, pool.intern(&vector()));
        let args = pool.arguments(&[id, id]);
        let (Some(Type::Vector(x)), Some(Type::Vector(y))) = (args[0].ty(), args[1].ty()) else {
            panic!()
        };
        assert!(Rc::ptr_eq(x, y));
        assert_ne!(
            id,
            pool.intern(&GenericArgument::Constant(Constant::Int(1)))
        );
        let mut sources = crate::source::SourceFiles::default();
        let file = sources.add("types.rusk".into(), Some(String::new()));
        let nominal = |line| {
            GenericArgument::Type(Type::Enum(Rc::new(EnumType {
                name: "Local".into(),
                declaration: Position {
                    file,
                    line,
                    column: 1,
                },
                variants: vec!["A".into()],
            })))
        };
        assert_ne!(pool.intern(&nominal(1)), pool.intern(&nominal(2)));
    }
}
