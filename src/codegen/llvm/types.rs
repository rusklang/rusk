use super::{InlineRecords, Type};

pub(super) fn llvm_type(inline: &InlineRecords, ty: Type) -> String {
    match ty {
        Type::Int => "i64",
        Type::Int128 => "i128",
        Type::Float => "double",
        Type::Char => "i8",
        Type::Bool => "i1",
        Type::Record(id) if inline.contains(id) => return format!("%record.{id}"),
        Type::Vector { .. } | Type::Str | Type::Record(_) => "ptr",
    }
    .into()
}

pub(super) fn sequence_width(inline: &InlineRecords, ty: Type) -> String {
    match ty.sequence_element() {
        Some(Type::Float | Type::Int) => 8.to_string(),
        Some(Type::Int128) => 16.to_string(),
        Some(Type::Char | Type::Bool) => 1.to_string(),
        Some(Type::Record(id)) if inline.contains(id) => record_width(id),
        Some(_) => size_of::<usize>().to_string(),
        None => unreachable!("expected a sequence type"),
    }
}

// Ask LLVM for the actual stride, including target-specific padding.
pub(super) fn record_width(id: usize) -> String {
    format!("ptrtoint (ptr getelementptr (%record.{id}, ptr null, i64 1) to i64)")
}

pub(super) fn sequence_layout(inline: &InlineRecords, mut ty: Type) -> (usize, String) {
    let mut levels = 0;
    while let Some(child) = ty.sequence_element() {
        if child.sequence_element().is_none() {
            break;
        }
        levels += 1;
        ty = child;
    }
    (levels, sequence_width(inline, ty))
}
