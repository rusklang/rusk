//! Hook names used across syntax lowering, library registration and HIR.
//! A name alone does not imply a builtin: user overloads still participate.

pub(crate) const READ: &str = "__read__";
pub(crate) const WRITE: &str = "__write__";
pub(crate) const ITER: &str = "__iter__";
pub(crate) const HAS_NEXT: &str = "__iter_has_next__";
pub(crate) const NEXT: &str = "__iter_next__";
pub(crate) const GET_ITEM: &str = "__getitem__";
pub(crate) const SET_ITEM: &str = "__setitem__";
pub(crate) const ASSIGN: &str = "__assign__";
pub(crate) const EQUAL: &str = "__eq__";
pub(crate) const COMPARE: &str = "__cmp__";
pub(crate) const BOOL: &str = "__bool__";
pub(crate) const NOT: &str = "__not__";
pub(crate) const COALESCE_TEST: &str = "__coalesce_test__";
pub(crate) const COALESCE_VALUE: &str = "__coalesce_value__";
pub(crate) const UNWRAP: &str = "__unwrap__";

pub(crate) fn result_directed(name: &str) -> bool {
    matches!(name, READ | UNWRAP | COALESCE_VALUE | COALESCE_TEST)
}
