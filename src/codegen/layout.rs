//! Small aggregates with no owned fields can be copied directly, including
//! inside vectors. Discover children first so recursive types stay indirect.
use crate::lir::{Program, Type};
use std::collections::BTreeMap;

// Inline records use the scalar width as the conservative alignment.
// Strings, vectors and boxed records have separate ownership rules.
pub(super) fn scalar_width(ty: Type) -> Option<usize> {
    match ty {
        Type::Int | Type::Float => Some(8),
        Type::Char | Type::Bool => Some(1),
        Type::Int128 => Some(16),
        Type::Record(_) | Type::Vector { .. } | Type::Str => None,
    }
}

#[derive(Default)]
pub(super) struct InlineRecords {
    pub order: Vec<usize>,
    sizes: BTreeMap<usize, (usize, usize)>,
}

impl InlineRecords {
    pub fn new(program: &Program) -> Self {
        Self::discover(
            program
                .records
                .iter()
                .filter(|(_, r)| !r.immutable)
                .map(|(&id, r)| (id, r.fields.as_slice())),
        )
    }

    fn discover<'a>(records: impl Iterator<Item = (usize, &'a [Type])> + Clone) -> Self {
        let mut layouts = Self::default();
        // Bound both stack use per temporary and expansion of nested layouts.
        for _ in 0..16 {
            let mut next = Vec::new();
            for (id, fields) in records.clone() {
                if !layouts.contains(id)
                    && let Some(size) = layouts.layout(fields)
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
            let (width, align) = if let Type::Record(id) = field {
                *self.sizes.get(&id)?
            } else {
                let bytes = scalar_width(field)?;
                (bytes, bytes)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_budget_accounts_for_padding_and_owned_fields() {
        let records: &[&[Type]] = &[
            &[],
            &[Type::Int128; 4],
            &[Type::Int128; 5],
            &[Type::Char, Type::Int128, Type::Char],
            &[Type::Record(3), Type::Int128],
            &[Type::Record(3), Type::Int128, Type::Char],
            &[Type::Str],
            &[Type::vector_of(Type::Int)],
        ];
        let inline = InlineRecords::discover(records.iter().copied().enumerate());
        assert_eq!(inline.order, [0, 1, 3, 4]);
        assert_eq!(inline.sizes[&0], (1, 1));
        assert_eq!(inline.sizes[&3], (48, 16));
        assert_eq!(inline.sizes[&4], (64, 16));
        for id in [2, 5, 6, 7] {
            assert!(inline.owns_heap(Type::Record(id)));
        }
    }

    #[test]
    fn recursive_records_stay_indirect_and_depth_is_bounded() {
        let mut records = vec![[Type::Record(1)], [Type::Record(0)], [Type::Int]];
        records.extend((2..18).map(|id| [Type::Record(id)]));
        let inline = InlineRecords::discover(records.iter().map(|r| r.as_slice()).enumerate());
        assert_eq!(inline.order, (2..18).collect::<Vec<_>>());
        assert!(!inline.contains(18));
    }
}
