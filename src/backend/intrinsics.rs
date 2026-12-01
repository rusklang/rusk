//! Declaration-driven native expression lowering.
use super::{FunctionInfo, Locations};
use crate::{
    analysis::effects::{Effect, Summary},
    frontend::ast::Span,
    ir::{
        hir::{Call, Rvalue, ValueId},
        lir::{Operation, Program, ProgramFunction, Terminator},
    },
    native::lowering::Template,
};
use std::collections::{BTreeMap, VecDeque};

fn lowered_template(
    info: &FunctionInfo,
    select: impl FnOnce(
        &crate::native::lowering::Lowering,
    ) -> Option<&crate::native::lowering::Template>,
) -> Option<&Template> {
    if !info.trusted {
        return None;
    }
    select(info.lowering.as_ref()?)
}

pub(super) fn render(call: &Call, template: &Template, locations: &Locations) -> String {
    let args = call
        .args
        .iter()
        .map(|a| a.id.to_string())
        .collect::<Vec<_>>();
    template.render(&args, &locations.call(call))
}

pub(super) fn scalar(info: &FunctionInfo) -> Option<&Template> {
    lowered_template(info, |l| l.scalar.as_ref())
}

pub(super) fn has_scalar_lowering(info: &FunctionInfo) -> bool {
    !info.unit_object && !info.movable_assignment && scalar(info).is_some()
}

// Ownership and borrowed-slot selection still require the existing lifetime proof.
pub(super) fn owned(info: &FunctionInfo) -> Option<&Template> {
    lowered_template(info, |l| l.owned.as_ref())
}
pub(super) fn borrowed(info: &FunctionInfo) -> Option<&Template> {
    lowered_template(info, |l| l.borrowed.as_ref())
}

/// A Rusk wrapper that only returns a native value operation on its parameters.
pub(crate) struct ForwardedValue<'a> {
    location: Option<&'a Span>,
    template: &'a Template,
    arguments: Vec<Argument>,
}

impl ForwardedValue<'_> {
    pub(super) fn scalar_reads(&self, parameter: usize) -> Option<usize> {
        let mut reads = 0;
        for (index, arg) in self.arguments.iter().enumerate() {
            if arg.parameter == parameter {
                if !arg.fields.is_empty() {
                    return None;
                }
                reads += self.template.scalar_reads(index)?;
            }
        }
        Some(reads)
    }

    pub(super) fn render_with_args(
        &self,
        args: &[String],
        plain: &[bool],
        location: &str,
        locations: &Locations,
    ) -> String {
        let (args, plain): (Vec<_>, Vec<_>) = self
            .arguments
            .iter()
            .map(|arg| {
                let mut expression = args[arg.parameter].clone();
                for field in &arg.fields {
                    expression = format!("({expression}->field_{field})");
                }
                (expression, plain.get(arg.parameter) == Some(&true))
            })
            .unzip();
        if let Some(span) = self.location {
            self.template
                .render_values(&args, &locations.location(span), &plain)
        } else {
            self.template.render_values(&args, location, &plain)
        }
    }
}

#[derive(Clone)]
struct Argument {
    parameter: usize,
    fields: Vec<usize>,
}

pub(super) struct Wrapper<'a> {
    pub call: &'a Call,
    arguments: Vec<Argument>,
}

impl Wrapper<'_> {
    pub(super) fn plain_parameters(&self) -> Option<Vec<usize>> {
        self.arguments
            .iter()
            .map(|arg| arg.fields.is_empty().then_some(arg.parameter))
            .collect()
    }
}

pub(super) fn forwarded_values<'a>(
    program: &'a Program,
    functions: &'a [FunctionInfo],
    reachable: &[bool],
) -> BTreeMap<usize, ForwardedValue<'a>> {
    let mut pending = BTreeMap::<usize, Vec<(usize, Wrapper<'a>)>>::new();
    let mut ready = VecDeque::new();
    let mut values = BTreeMap::new();
    for function in program.functions.iter().filter(|f| reachable[f.id]) {
        let Some(wrapper) = wrapper(function) else {
            continue;
        };
        let call = wrapper.call;
        let target = &functions[call.function];
        if target.unit_object || !reads_fresh_result(&program.functions[call.function].effects) {
            continue;
        }
        if let Some(template) = target
            .lowering
            .as_ref()
            .filter(|_| target.trusted)
            .and_then(|lowering| lowering.scalar.as_ref())
        {
            values.insert(
                function.id,
                ForwardedValue {
                    location: (!call.inherit_location).then_some(&call.span),
                    template,
                    arguments: wrapper.arguments,
                },
            );
            ready.push_back(function.id);
        } else {
            pending
                .entry(call.function)
                .or_default()
                .push((function.id, wrapper));
        }
    }
    while let Some(id) = ready.pop_front() {
        for (caller, wrapper) in pending.remove(&id).into_iter().flatten() {
            let inner = &values[&id];
            let arguments: Option<Vec<_>> = inner
                .arguments
                .iter()
                .map(|arg| {
                    let mut outer = wrapper.arguments[arg.parameter].clone();
                    if outer.fields.len() + arg.fields.len() > 64 {
                        return None;
                    }
                    outer.fields.extend_from_slice(&arg.fields);
                    Some(outer)
                })
                .collect();
            if let Some(arguments) = arguments {
                values.insert(
                    caller,
                    ForwardedValue {
                        location: inner.location.or_else(|| {
                            (!wrapper.call.inherit_location).then_some(&wrapper.call.span)
                        }),
                        template: inner.template,
                        arguments,
                    },
                );
                ready.push_back(caller);
            }
        }
    }
    values
}

pub(super) fn reads_fresh_result(effects: &Summary) -> bool {
    effects.io == Effect::No
        && effects.external_write == Effect::No
        && effects.returned.fresh
        && !effects.returned.unknown
        && effects.returned.aliases.is_empty()
        && effects.parameters.iter().all(|p| {
            p.write == Effect::No
                && p.structural == Effect::No
                && p.escape == Effect::No
                && p.retained == Effect::No
        })
}

pub(super) fn wrapper(wrapper: &ProgramFunction) -> Option<Wrapper<'_>> {
    let [block] = wrapper.body.as_ref()?.blocks.as_slice() else {
        return None;
    };
    let Terminator::Return {
        value: Some(returned),
        ..
    } = &block.terminator
    else {
        return None;
    };
    let mut parameters: BTreeMap<_, _> = (0..wrapper.params.len())
        .map(|index| {
            (
                ValueId::Parameter(index),
                Argument {
                    parameter: index,
                    fields: vec![],
                },
            )
        })
        .collect();
    let mut native = None;
    for op in &block.instructions {
        match op {
            Operation::Declare {
                result,
                initial: Some(source),
            }
            | Operation::Object {
                result,
                expression: Rvalue::Share(source),
            } => {
                parameters.insert(result.id.clone(), parameters.get(&source.id)?.clone());
            }
            Operation::Object {
                result,
                expression: Rvalue::Field { owner, index },
            } => {
                let mut argument = parameters.get(&owner.id)?.clone();
                argument.fields.push(*index);
                parameters.insert(result.id.clone(), argument);
            }
            Operation::Call(call) if native.is_none() && call.result.id == returned.id => {
                native = Some(call);
            }
            Operation::Release(_)
            | Operation::DescribeBinding { .. }
            | Operation::AnnotateBinding { .. }
            | Operation::AnnotateAccess { .. }
            | Operation::AnnotateEscape { .. } => {}
            _ => return None,
        }
    }
    let call = native?;
    let arguments = call
        .args
        .iter()
        .map(|arg| parameters.get(&arg.id).cloned())
        .collect::<Option<_>>()?;
    Some(Wrapper { call, arguments })
}
