//! Elide the boxed return ABI when every possible result is a private scalar.
use super::{Context, intrinsics};
use crate::{
    analysis::effects::{Effect, SummarySource},
    ir::{
        hir::{Call, Place, Rvalue, ValueId},
        lir::{Function, Operation, Program, Terminator},
    },
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Plan<'a> {
    pub forwarded: BTreeMap<usize, intrinsics::ForwardedValue<'a>>,
    functions: BTreeSet<usize>,
}

impl<'a> Plan<'a> {
    pub(super) fn new(program: &'a Program, context: &'a Context) -> Self {
        let forwarded =
            intrinsics::forwarded_values(program, &context.functions, &context.reachable);
        let functions = plan(program, context, &forwarded);
        Self {
            forwarded,
            functions,
        }
    }

    pub(super) fn returns_value(&self, id: usize) -> bool {
        self.functions.contains(&id)
    }

    pub(super) fn scalar_call(&self, call: &Call, info: &super::FunctionInfo) -> bool {
        self.returns_value(call.function)
            || self.forwarded.contains_key(&call.function)
            || intrinsics::has_scalar_lowering(info)
    }
}

pub(super) fn name(id: usize) -> String {
    format!("rusk_value_return_{id}")
}

fn plan(
    program: &Program,
    context: &Context,
    forwarded: &BTreeMap<usize, intrinsics::ForwardedValue<'_>>,
) -> BTreeSet<usize> {
    let candidates: BTreeSet<_> = program
        .functions
        .iter()
        .filter(|f| {
            context.reachable[f.id]
                && f.body.is_some()
                && f.result != "Unit"
                && program.types[&f.result].leaf()
        })
        .map(|f| f.id)
        .collect();
    let mut callers = BTreeMap::<usize, Vec<usize>>::new();
    let mut rejected = Vec::new();
    for &id in &candidates {
        let function = &program.functions[id];
        if let Some(dependencies) = dependencies(
            function.body.as_ref().unwrap(),
            program,
            context,
            forwarded,
            &candidates,
        ) {
            for callee in dependencies {
                callers.entry(callee).or_default().push(id);
            }
        } else {
            rejected.push(id);
        }
    }
    // Invalidate callers of any unproven result. Recursive cycles can remain
    // eligible because every terminating path must obtain a private result.
    let mut proven = candidates;
    while let Some(id) = rejected.pop() {
        if proven.remove(&id) {
            rejected.extend(callers.remove(&id).into_iter().flatten());
        }
    }
    proven
}

fn dependencies(
    body: &Function,
    program: &Program,
    context: &Context,
    forwarded: &BTreeMap<usize, intrinsics::ForwardedValue<'_>>,
    candidates: &BTreeSet<usize>,
) -> Option<BTreeSet<usize>> {
    let mut aliases = BTreeMap::<&ValueId, Vec<&ValueId>>::new();
    let mut origins = BTreeMap::new();
    let mut exposed = BTreeSet::new();
    let mut pending = Vec::new();
    for block in &body.blocks {
        for op in &block.instructions {
            let alias = match op {
                Operation::Declare {
                    result,
                    initial: Some(value),
                }
                | Operation::Object {
                    result,
                    expression: Rvalue::Share(value),
                } => Some((&result.id, value)),
                Operation::Rebind {
                    target: Place::Local(id),
                    value,
                    ..
                } => Some((id, value)),
                _ => None,
            };
            if let Some((id, source)) = alias
                && program.types[&source.ty].leaf()
            {
                aliases.entry(id).or_default().push(&source.id);
                aliases.entry(&source.id).or_default().push(id);
            }
            match op {
                Operation::Literal { result, .. }
                | Operation::Object {
                    result,
                    expression: Rvalue::BoolCopy(_) | Rvalue::VariantTest { .. },
                } => {
                    origins.insert(&result.id, None);
                }
                Operation::Object {
                    result,
                    expression: Rvalue::Field { .. } | Rvalue::VariantField { .. },
                } => {
                    exposed.insert(&result.id);
                }
                Operation::Rebind {
                    target: Place::Field { .. },
                    value,
                    ..
                } => {
                    exposed.insert(&value.id);
                }
                Operation::Object {
                    expression: Rvalue::Aggregate(fields) | Rvalue::Variant { fields, .. },
                    ..
                } => exposed.extend(fields.iter().map(|field| &field.id)),
                Operation::Call(call) => {
                    let callee = &program.functions[call.function];
                    let info = &context.functions[call.function];
                    if program.types[&call.result.ty].leaf() {
                        if forwarded.contains_key(&call.function)
                            || (intrinsics::has_scalar_lowering(info)
                                && intrinsics::reads_fresh_result(&callee.effects))
                        {
                            origins.insert(&call.result.id, None);
                        } else if candidates.contains(&call.function) {
                            origins.insert(&call.result.id, Some(call.function));
                        } else {
                            exposed.insert(&call.result.id);
                        }
                    }
                    let trusted_native = info.trusted
                        && callee.effects.source == SummarySource::NativeContract
                        && callee.effects.external_write == Effect::No;
                    for (index, arg) in call.args.iter().enumerate() {
                        if !program.types[&arg.ty].leaf() {
                            continue;
                        }
                        let effect = &callee.effects.parameters[index];
                        if !(super::borrows_inline_argument(callee, index)
                            || (trusted_native
                                && effect.escape == Effect::No
                                && effect.retained == Effect::No))
                        {
                            exposed.insert(&arg.id);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Terminator::Return {
            value: Some(value), ..
        } = &block.terminator
        {
            pending.push(&value.id);
        }
    }
    let mut visited = BTreeSet::new();
    let mut dependencies = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !visited.insert(id) {
            continue;
        }
        if !matches!(id, ValueId::Local(_)) || exposed.contains(id) {
            return None;
        }
        if let Some(origin) = origins.get(id) {
            dependencies.extend(origin);
        } else if !aliases.contains_key(id) {
            return None;
        }
        pending.extend(aliases.get(id).into_iter().flatten().copied());
    }
    Some(dependencies)
}
