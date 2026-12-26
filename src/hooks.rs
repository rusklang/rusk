//! Hook names used across syntax lowering, library registration and HIR.
//! A name alone does not imply a builtin: user overloads still participate.

pub(crate) const COALESCE_TEST: &str = "__coalesce_test__";
pub(crate) const COALESCE_VALUE: &str = "__coalesce_value__";
pub(crate) const UNWRAP: &str = "__unwrap__";

pub(crate) fn result_directed(name: &str) -> bool {
    matches!(name, UNWRAP | COALESCE_VALUE | COALESCE_TEST)
}

/// These record hooks apply only to definitions from the bundled sources
/// (including an exact explicit include). Aliases have already been expanded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RecordHook {
    Array,
    StaticArray,
    Positional,
    SliceKey,
}

pub(crate) fn record(
    name: &str,
    position: crate::source::Position,
    sources: &crate::source::SourceFiles,
) -> Option<RecordHook> {
    if !sources.is_standard_definition(position.file) {
        return None;
    }
    Some(match name {
        "Array" => RecordHook::Array,
        "StaticArray" => RecordHook::StaticArray,
        "Range" | "RangeInclusive" | "RangeFrom" => RecordHook::SliceKey,
        "SparseArray"
        | "Deque"
        | "BitVec"
        | "Bits"
        | "Slice"
        | "FoldableArray"
        | "LazyFoldableArray"
        | "SparseFoldableArray"
        | "SparseLazyFoldableArray"
        | "DynamicSequence"
        | "FoldableDynamicSequence"
        | "LazyFoldableDynamicSequence" => RecordHook::Positional,
        _ => return None,
    })
}
