//! Small aggregates with no owned fields can be copied directly, including
//! inside vectors. Discover children first so recursive types stay indirect.
use crate::lir::{Program, Type};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct InlineRecords {
    pub order: Vec<usize>,
    sizes: BTreeMap<usize, (usize, usize)>,
}

impl InlineRecords {
    pub fn new(program: &Program) -> Self {
        let mut layouts = Self::default();
        // Bound both stack use per temporary and expansion of nested layouts.
        for _ in 0..16 {
            let mut next = Vec::new();
            for (&id, record) in &program.records {
                if !layouts.contains(id)
                    && let Some(size) = layouts.layout(&record.fields)
                {
                    next.push((id, size));
                }
            }
            if next.is_empty() {
                break;
            }
            for (id, size) in next {
                layouts.sizes.insert(id, size);
                layouts.order.push(id);
            }
        }
        layouts
    }

    pub fn contains(&self, id: usize) -> bool {
        self.sizes.contains_key(&id)
    }

    pub fn is_inline(&self, ty: Type) -> bool {
        matches!(ty, Type::Record(id) if self.contains(id))
    }

    pub fn owns_heap(&self, ty: Type) -> bool {
        ty.owned() && !self.is_inline(ty)
    }

    fn layout(&self, fields: &[Type]) -> Option<(usize, usize)> {
        let (mut size, mut alignment) = (0usize, 1usize);
        for &field in fields {
            let (width, align) = match field {
                Type::Int | Type::Float => (8, 8),
                Type::Char | Type::Bool => (1, 1),
                Type::Int128 => (16, 16),
                Type::Record(id) => *self.sizes.get(&id)?,
                Type::Vector { .. } | Type::Str => return None,
            };
            size = size.next_multiple_of(align) + width;
            alignment = alignment.max(align);
            if size > 64 {
                return None;
            }
        }
        Some((size.max(1).next_multiple_of(alignment), alignment))
    }
}
