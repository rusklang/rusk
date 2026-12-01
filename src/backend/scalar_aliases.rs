//! Closed fresh scalar aliases share inline storage; element aliases borrow one
//! owning Obj. Fresh groups stay in generated scalar operations, with mutation
//! and return promotion. Inferred non-escaping arguments can also borrow them.
//! Owned groups stay readonly. Foreign calls,
//! member storage and rebinding keep ordinary ownership. Stable borrowed scalar
//! parameters can also back local aliases across blocks for the whole call.
use super::{FunctionInfo, intrinsics, value_returns};
use crate::{
    analysis::effects::Effect,
    ir::hir::{Place, Rvalue, Type, ValueId},
    ir::lir::{Function, Operation, ProgramFunction, Terminator},
};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Copy)]
enum Source<'a> {
    Fresh {
        borrow_arguments: bool,
        values: &'a value_returns::Plan<'a>,
    },
    Element,
    Parameter(&'a BTreeSet<ValueId>),
}
impl Source<'_> {
    fn supports(self, ty: &Type) -> bool {
        match self {
            Self::Fresh {
                borrow_arguments: true,
                ..
            } => ty.leaf(),
            _ => ty.scalar_value(),
        }
    }
}
fn root(parents: &BTreeMap<ValueId, ValueId>, id: &ValueId) -> ValueId {
    let mut id = id.clone();
    while let Some(parent) = parents.get(&id) {
        if *parent == id {
            break;
        }
        id = parent.clone();
    }
    id
}
pub(super) fn plan(
    body: &Function,
    kinds: &BTreeMap<String, crate::ir::hir::Type>,
    functions: &[FunctionInfo],
    summaries: &[ProgramFunction],
    values: &value_returns::Plan<'_>,
    borrow_arguments: bool,
) -> BTreeMap<ValueId, ValueId> {
    groups(
        body,
        kinds,
        functions,
        summaries,
        Source::Fresh {
            borrow_arguments,
            values,
        },
    )
}
pub(super) fn owned_plan(
    body: &Function,
    kinds: &BTreeMap<String, crate::ir::hir::Type>,
    functions: &[FunctionInfo],
    summaries: &[ProgramFunction],
) -> BTreeMap<ValueId, ValueId> {
    groups(body, kinds, functions, summaries, Source::Element)
}
pub(super) fn parameter_plan(
    body: &Function,
    kinds: &BTreeMap<String, crate::ir::hir::Type>,
    functions: &[FunctionInfo],
    summaries: &[ProgramFunction],
    current: &ProgramFunction,
) -> BTreeMap<ValueId, ValueId> {
    let parameters: BTreeSet<_> = current
        .params
        .iter()
        .enumerate()
        .filter(|(index, ty)| {
            kinds
                .get(*ty)
                .is_some_and(crate::ir::hir::Type::scalar_value)
                && super::borrows_parameter(current, *index)
        })
        .map(|(index, _)| ValueId::Parameter(index))
        .collect();
    if parameters.is_empty() {
        return BTreeMap::new();
    }
    groups(
        body,
        kinds,
        functions,
        summaries,
        Source::Parameter(&parameters),
    )
}
fn groups(
    body: &Function,
    kinds: &BTreeMap<String, crate::ir::hir::Type>,
    functions: &[FunctionInfo],
    summaries: &[ProgramFunction],
    source: Source<'_>,
) -> BTreeMap<ValueId, ValueId> {
    let readonly = !matches!(source, Source::Fresh { .. });
    let scalar = |ty: &str| ty != "Unit" && kinds.get(ty).is_some_and(|ty| source.supports(ty));
    let mut parents = BTreeMap::new();
    let mut origins = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    // Parameter origins are caller-owned values, never fresh allocations.
    if let Source::Parameter(parameters) = source {
        for parameter in parameters {
            parents.insert(parameter.clone(), parameter.clone());
            origins.insert(parameter.clone());
        }
    }
    for slot in &body.slots {
        if scalar(&slot.ty) {
            parents.insert(slot.id.clone(), slot.id.clone());
        }
    }
    for block in &body.blocks {
        for op in &block.instructions {
            let pair = match op {
                Operation::Declare {
                    result,
                    initial: Some(value),
                } if scalar(&result.ty) => Some((result, value)),
                Operation::Object {
                    result,
                    expression: Rvalue::Share(value),
                } if scalar(&result.ty) => Some((result, value)),
                _ => None,
            };
            if let Some((result, value)) = pair {
                let a = root(&parents, &result.id);
                let b = root(&parents, &value.id);
                parents.entry(a.clone()).or_insert(a.clone());
                parents.entry(b.clone()).or_insert(b.clone());
                if a != b {
                    let (first, last) = if a < b { (a, b) } else { (b, a) };
                    parents.insert(last, first);
                }
                aliases.insert(result.id.clone());
            }
            match op {
                Operation::Literal { result, .. }
                | Operation::Object {
                    result,
                    expression: Rvalue::BoolCopy(_) | Rvalue::VariantTest { .. },
                } if !readonly && scalar(&result.ty) => {
                    origins.insert(result.id.clone());
                }
                Operation::Call(call)
                    if scalar(&call.result.ty)
                        && (match source {
                            Source::Element => {
                                intrinsics::owned(&functions[call.function]).is_some()
                            }
                            Source::Fresh { values, .. } => {
                                values.scalar_call(call, &functions[call.function])
                            }
                            Source::Parameter(_) => false,
                        }) =>
                {
                    origins.insert(call.result.id.clone());
                }
                _ => {}
            }
        }
    }
    let mut members = BTreeMap::<ValueId, Vec<ValueId>>::new();
    for id in parents.keys() {
        members
            .entry(root(&parents, id))
            .or_default()
            .push(id.clone());
    }
    let mut owners = BTreeMap::new();
    for (group, ids) in &members {
        let roots: Vec<_> = ids.iter().filter(|id| origins.contains(*id)).collect();
        if ids.len() > 1
            && roots.len() == 1
            && ids
                .iter()
                .all(|id| origins.contains(id) || aliases.contains(id))
        {
            owners.insert(group.clone(), roots[0].clone());
        }
    }
    let mut blocked = BTreeSet::new();
    let mut block_value = |id: &ValueId| {
        if parents.contains_key(id) {
            blocked.insert(root(&parents, id));
        }
    };
    for block in &body.blocks {
        for op in &block.instructions {
            match op {
                Operation::Call(call) => {
                    let lowered = intrinsics::scalar(&functions[call.function]).is_some();
                    for (index, arg) in call.args.iter().enumerate() {
                        let callee = &summaries[call.function];
                        let effect = &callee.effects.parameters[index];
                        let borrowed = match source {
                            Source::Fresh {
                                borrow_arguments, ..
                            } => borrow_arguments && super::borrows_inline_argument(callee, index),
                            _ => super::borrows_parameter(callee, index),
                        };
                        if !readonly && borrowed {
                            continue;
                        }
                        if (!lowered && !borrowed)
                            || (effect.write != Effect::No
                                && (readonly
                                    || functions[call.function]
                                        .lowering
                                        .as_ref()
                                        .is_none_or(|l| !l.assignment)
                                    || index != 0
                                    || effect.write != Effect::May))
                            || effect.structural != Effect::No
                            || effect.escape != Effect::No
                        {
                            block_value(&arg.id);
                        }
                    }
                }
                Operation::StoreBool { target, .. } if readonly => block_value(&target.id),
                Operation::Rebind { target, value, .. } => {
                    block_value(&value.id);
                    if let Place::Local(id) = target {
                        block_value(id);
                    }
                }
                Operation::Object {
                    expression: Rvalue::Aggregate(fields) | Rvalue::Variant { fields, .. },
                    ..
                } => {
                    for field in fields {
                        block_value(&field.id);
                    }
                }
                _ => {}
            }
        }
        if readonly
            && let Terminator::Return {
                value: Some(value), ..
            } = &block.terminator
        {
            block_value(&value.id);
        }
    }
    parents
        .keys()
        .filter_map(|id| {
            let group = root(&parents, id);
            if blocked.contains(&group) {
                None
            } else {
                owners.get(&group).map(|owner| (id.clone(), owner.clone()))
            }
        })
        .collect()
}
