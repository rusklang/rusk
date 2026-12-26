use crate::{hir, lir::Type, source::SourceFiles};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
};

#[derive(Default)]
struct Layouts {
    ids: HashMap<hir::Type, usize>,
    types: Vec<hir::Type>,
}

pub(super) struct Storage<'a> {
    hir: &'a hir::Program,
    layouts: RefCell<Layouts>,
    pub(super) borrowed: Vec<Vec<bool>>,
}

impl<'a> Storage<'a> {
    pub(super) fn new(hir: &'a hir::Program) -> Self {
        Self {
            hir,
            layouts: Default::default(),
            borrowed: hir
                .functions
                .iter()
                .map(hir::Function::borrowed_parameters)
                .collect(),
        }
    }

    pub(super) fn ty(&self, ty: &hir::Type) -> Type {
        use hir::Type as H;
        match ty {
            // Immutable records are always shared boxes. Reserve the null box
            // for None, but keep the outer tag of Option<Option<Record>>.
            H::Option(child) if Self::shared(child) => self.ty(child),
            H::Option(child) if !self.small_value(ty, &mut 8) => Type::vector_of(self.ty(child)),
            H::Tuple(_) | H::Record { .. } | H::Option(_) => {
                let mut layouts = self.layouts.borrow_mut();
                if let Some(id) = layouts.ids.get(ty) {
                    return Type::Record(*id);
                }
                let id = layouts.types.len();
                layouts.ids.insert(ty.clone(), id);
                layouts.types.push(ty.clone());
                Type::Record(id)
            }
            H::Rigid(_) => unreachable!("unresolved type in HIR"),
            H::Enum(_) | H::Int => Type::Int,
            H::Int128 => Type::Int128,
            H::Float => Type::Float,
            H::Char => Type::Char,
            H::Unit | H::Function(_) | H::Bool => Type::Bool,
            H::Str => Type::Str,
            H::Vector(child) => Type::vector_of(self.ty(child)),
        }
    }

    fn shared(ty: &hir::Type) -> bool {
        matches!(ty, hir::Type::Record { definition, .. } if definition.access == crate::types::RecordAccess::Immutable)
    }

    pub(super) fn nullable_payload(&self, id: usize) -> bool {
        Self::shared(&self.layouts.borrow().types[id])
    }

    // None must have a canonical payload without constructing a user value.
    // Use a bounded structural walk, even for recursive or expanding types.
    fn small_value(&self, ty: &hir::Type, budget: &mut usize) -> bool {
        use hir::Type as H;
        if *budget == 0 || !ty.within_specialization_limit() {
            return false;
        }
        *budget -= 1;
        match ty {
            H::Str | H::Vector(_) => false,
            _ if Self::shared(ty) => false,
            H::Option(child) => self.small_value(child, budget),
            H::Tuple(_) | H::Record { .. } => self
                .hir
                .record_layout(ty)
                .iter()
                .all(|field| self.small_value(field, budget)),
            H::Int128 => {
                if *budget == 0 {
                    return false;
                }
                *budget -= 1;
                true
            }
            _ => true,
        }
    }

    fn field_types(&self, ty: &hir::Type) -> Vec<hir::Type> {
        if let hir::Type::Option(child) = ty {
            vec![hir::Type::Int, child.as_ref().clone()]
        } else {
            self.hir.record_layout(ty)
        }
    }

    pub(super) fn fields(&self, id: usize) -> Vec<Type> {
        let ty = self.layouts.borrow().types[id].clone();
        self.field_types(&ty).iter().map(|t| self.ty(t)).collect()
    }

    pub(super) fn finish(
        self,
        sources: &SourceFiles,
    ) -> Result<BTreeMap<usize, crate::lir::ir::RecordLayout>, String> {
        // Library declarations also enter HIR. Emit layouts only for reachable types,
        // including records reachable solely through another record's fields.
        let mut records = BTreeMap::new();
        let mut depth = 0;
        let mut start = 0;
        let mut specialized = 0;
        loop {
            let end = self.layouts.borrow().types.len();
            if start == end {
                break;
            }
            for id in start..end {
                let ty = self.layouts.borrow().types[id].clone();
                let fields = self.field_types(&ty);
                if let hir::Type::Record {
                    definition,
                    arguments,
                } = &ty
                    && !arguments.is_empty()
                {
                    specialized += 1;
                    if depth >= 64
                        || specialized > hir::MAX_SPECIALIZATIONS
                        || fields.iter().any(|t| !t.within_specialization_limit())
                    {
                        return Err(definition
                            .position
                            .diagnostic(sources, "struct specialization limit exceeded"));
                    }
                }
                let immutable = Self::shared(&ty);
                records.insert(
                    id,
                    crate::lir::ir::RecordLayout {
                        fields: fields.iter().map(|t| self.ty(t)).collect(),
                        immutable,
                    },
                );
            }
            start = end;
            depth += 1;
        }
        Ok(records)
    }
}
