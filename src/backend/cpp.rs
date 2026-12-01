use super::{Context, intrinsics, value_returns};
use crate::{
    analysis::effects::Effect,
    ir::hir::{Call, Literal, Place, Rvalue, Value, ValueId},
    ir::lir::{Function, Operation as Instruction, Program, ProgramFunction, Terminator},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn emit(
    function: &Function,
    program: &Program,
    context: &Context,
    optimize: bool,
    current: Option<&ProgramFunction>,
    values: &value_returns::Plan<'_>,
    records: &super::inline_records::Plan,
) -> String {
    let types = &context.types;
    let kinds = &program.types;
    let functions = &context.functions;
    let summaries = &program.functions;
    let optimize_ownership = optimize && !context.observable_ownership;
    let compact = context.compact && optimize_ownership;
    let ranges = if compact {
        super::range_loops::Plan::new(function, functions)
    } else {
        super::range_loops::Plan::default()
    };
    let unused_units = if optimize_ownership {
        super::storage::unused_units(function, functions)
    } else {
        BTreeSet::new()
    };
    let record_values = records.private_values(function, program, context);
    let mut scalar = BTreeSet::new();
    if optimize {
        for block in &function.blocks {
            for instruction in &block.instructions {
                match instruction {
                    Instruction::Literal { result, .. }
                        if kinds
                            .get(&result.ty)
                            .is_some_and(crate::ir::hir::Type::leaf) =>
                    {
                        scalar.insert(result.id.clone());
                    }
                    Instruction::Object {
                        result,
                        expression: Rvalue::BoolCopy(_) | Rvalue::VariantTest { .. },
                    } => {
                        scalar.insert(result.id.clone());
                    }
                    Instruction::Call(call)
                        if !functions[call.function].unit_object
                            && (functions[call.function].result == "Unit"
                                || values.scalar_call(call, &functions[call.function])) =>
                    {
                        scalar.insert(call.result.id.clone());
                    }
                    _ => {}
                }
            }
        }
    }
    let scalar_aliases = if optimize {
        super::scalar_aliases::plan(
            function,
            kinds,
            functions,
            summaries,
            values,
            optimize_ownership,
        )
    } else {
        BTreeMap::new()
    };
    let mut parameter_aliases = if optimize {
        current.map_or_else(BTreeMap::new, |current| {
            super::scalar_aliases::parameter_plan(function, kinds, functions, summaries, current)
        })
    } else {
        BTreeMap::new()
    };
    let owned = if optimize {
        super::owned_aliases::plan(function, kinds, functions, summaries, &scalar_aliases)
    } else {
        super::owned_aliases::Plan::default()
    };
    let across_owner = |id: &ValueId| {
        owned
            .aliases
            .get(id)
            .filter(|owner| owned.across_blocks.contains(*owner))
    };
    let inline_storage = |id: &ValueId| {
        if scalar_aliases.contains_key(id) {
            "RuskInlineScalar"
        } else {
            "RuskTemporary"
        }
    };
    let mut persistent = super::storage::persistent(function);
    persistent.extend(scalar_aliases.values().cloned());
    persistent.extend(owned.across_blocks.iter().cloned());
    let field_copies = if optimize_ownership {
        super::owned_aliases::field_copies(function, &persistent, summaries, |id| {
            !owned.aliases.contains_key(id)
        })
    } else {
        BTreeSet::new()
    };
    let local_copies = if optimize_ownership {
        super::owned_aliases::local_copies(function, &persistent, |id| {
            matches!(id, ValueId::Local(_))
                && !record_values.contains(id)
                && !scalar.contains(id)
                && !scalar_aliases.contains_key(id)
                && !parameter_aliases.contains_key(id)
                && !owned.aliases.contains_key(id)
        })
    } else {
        BTreeMap::new()
    };
    // By-value parameters outlive their local bindings, including any
    // temporary references to them already selected by local_copies.
    if optimize_ownership && let Some(current) = current {
        parameter_aliases.extend(super::owned_aliases::parameter_copies(function, |index| {
            current
                .params
                .get(index)
                .is_some_and(|_| !super::borrows_parameter(current, index))
        }));
    }
    let value_return = current.is_some_and(|f| values.returns_value(f.id));
    // Reuse the same lifetime proofs as the C++ reference declarations.
    // Keep the original IDs in the analyses and release events.
    let boxed_alias = |id: &ValueId| {
        if !compact {
            return None;
        }
        parameter_aliases
            .get(id)
            .or_else(|| owned.aliases.get(id).filter(|owner| *owner != id))
            .or_else(|| {
                local_copies.get(id).map(|owner| {
                    // The local copy plan predates the by-value parameter plan.
                    parameter_aliases.get(owner).unwrap_or(owner)
                })
            })
    };
    let inline_alias = |id: &ValueId| {
        if compact {
            scalar_aliases.get(id).filter(|owner| *owner != id)
        } else {
            None
        }
    };
    let operand = |id: &ValueId| {
        inline_alias(id)
            .or_else(|| boxed_alias(id))
            .map_or_else(|| id.to_string(), ToString::to_string)
    };
    let native_operand = |id: &ValueId, dereferenced: &dyn Fn() -> bool| {
        if let Some(owner) = inline_alias(id) {
            // An inline alias is a mutable lvalue. For other native uses,
            // preserve that reference type even in decltype.
            return if dereferenced() {
                owner.to_string()
            } else {
                format!("({owner})")
            };
        }
        let Some(owner) = boxed_alias(id) else {
            return id.to_string();
        };
        let already_const = matches!(owner, ValueId::Parameter(index)
            if current.is_some_and(|function| super::borrows_parameter(function, *index)))
            || owned.elements.contains(owner);
        // Native expressions may overload or move an Obj. Preserve the
        // reference's const lvalue type unless only the pointee is accessed.
        if already_const || dereferenced() {
            owner.to_string()
        } else {
            format!("std::as_const({owner})")
        }
    };
    let direct_scalar_call = |call: &Call| {
        let info = &functions[call.function];
        !info.unit_object
            && !info.movable_assignment
            && info.array_access.is_none()
            && !owned.elements.contains(&call.result.id)
            && !record_values.contains(&call.result.id)
            && !call.args.iter().any(|v| record_values.contains(&v.id))
    };
    let native_reads = |call: &Call, index: usize| {
        if ranges.initializers.contains_key(&call.result.id) {
            return Some(1);
        }
        if !direct_scalar_call(call) {
            return None;
        }
        let effect = &summaries[call.function].effects.parameters[index];
        if effect.write != Effect::No
            || effect.structural != Effect::No
            || effect.retained != Effect::No
            || effect.escape != Effect::No
        {
            return None;
        }
        if let Some(template) = intrinsics::scalar(&functions[call.function]) {
            template.scalar_reads(index)
        } else {
            values.forwarded.get(&call.function)?.scalar_reads(index)
        }
    };
    let scalar_reads = if compact {
        let candidates = scalar
            .iter()
            .filter(|id| {
                !owned.aliases.contains_key(*id)
                    && !owned.releases.contains_key(*id)
                    && !record_values.contains(*id)
                    && !scalar_aliases.contains_key(*id)
            })
            .cloned()
            .map(|id| (id, 0))
            .collect();
        super::storage::scalar_reads(function, candidates, native_reads, value_return)
    } else {
        BTreeMap::new()
    };
    let plain_values: BTreeSet<_> = function
        .slots
        .iter()
        .filter(|value| {
            scalar_reads.contains_key(&value.id) && value.ty != "Unit" && kinds[&value.ty].leaf()
        })
        .map(|value| &value.id)
        .collect();
    let inline_calls = if compact {
        super::storage::adjacent_call_values(function, |producer, consumer| {
            let result = &producer.result.id;
            if scalar_reads.get(result) != Some(&1)
                || ranges.initializers.contains_key(&consumer.result.id)
                || persistent.contains(result)
                || !direct_scalar_call(producer)
                || (intrinsics::scalar(&functions[producer.function]).is_none()
                    && !values.forwarded.contains_key(&producer.function))
            {
                return false;
            }
            let producer_effects = &summaries[producer.function].effects;
            let consumer_effects = &summaries[consumer.function].effects;
            intrinsics::reads_fresh_result(producer_effects)
                && producer_effects.may_fail == Effect::No
                && producer_effects.may_diverge == Effect::No
                && consumer_effects.io == Effect::No
                && consumer_effects.external_write == Effect::No
                && consumer_effects
                    .parameters
                    .iter()
                    .all(|p| p.write == Effect::No && p.structural == Effect::No)
                && consumer.args.iter().enumerate().any(|(index, arg)| {
                    &arg.id == result && native_reads(consumer, index) == Some(1)
                })
        })
    } else {
        BTreeSet::new()
    };
    let literals: BTreeMap<_, _> = function
        .blocks
        .iter()
        .flat_map(|block| &block.instructions)
        .filter_map(|op| match op {
            Instruction::Literal { result, value }
                if scalar_reads.get(&result.id) == Some(&1) && !persistent.contains(&result.id) =>
            {
                Some((&result.id, literal_expression(value)))
            }
            _ => None,
        })
        .collect();
    let read_scalar = |value: &Value| {
        if let Some(literal) = literals.get(&value.id) {
            format!("({literal})")
        } else if plain_values.contains(&value.id) {
            operand(&value.id)
        } else {
            format!("*{}", operand(&value.id))
        }
    };
    let scalar_initializer = |value: &Value, constructor: &str, expression: String| {
        if plain_values.contains(&value.id) {
            expression
        } else {
            format!("{constructor}<{}>({expression})", types[&value.ty])
        }
    };
    let lower_object = |call: &Call, template: &crate::native::lowering::Template| {
        let args = call
            .args
            .iter()
            .enumerate()
            .map(|(index, arg)| native_operand(&arg.id, &|| template.scalar_reads(index).is_some()))
            .collect::<Vec<_>>();
        template.render(&args, &context.locations.call(call))
    };
    let lower_value = |call: &Call, expressions: &BTreeMap<ValueId, String>| {
        let template = intrinsics::scalar(&functions[call.function]);
        let forwarded = values.forwarded.get(&call.function);
        if template.is_none() && forwarded.is_none() {
            return None;
        }
        let (args, plain): (Vec<_>, Vec<_>) = call
            .args
            .iter()
            .enumerate()
            .map(
                |(index, arg)| match literals.get(&arg.id).or_else(|| expressions.get(&arg.id)) {
                    Some(literal) => (
                        format!("RuskInlineScalar<{}>({literal})", types[&arg.ty]),
                        false,
                    ),
                    None => (
                        native_operand(&arg.id, &|| {
                            template
                                .and_then(|t| t.scalar_reads(index))
                                .or_else(|| forwarded.and_then(|t| t.scalar_reads(index)))
                                .is_some()
                        }),
                        plain_values.contains(&arg.id),
                    ),
                },
            )
            .unzip();
        let location = context.locations.call(call);
        template
            .map(|t| t.render_values(&args, &location, &plain))
            .or_else(|| {
                forwarded.map(|t| t.render_with_args(&args, &plain, &location, &context.locations))
            })
    };
    let declaration = |value: &crate::ir::hir::Value| {
        if persistent.contains(&value.id) {
            String::new()
        } else if plain_values.contains(&value.id) {
            format!("{} ", types[&value.ty])
        } else if record_values.contains(&value.id) {
            format!("[[maybe_unused]] {} ", records.name(&value.ty, context))
        } else {
            let storage = if scalar.contains(&value.id) {
                inline_storage(&value.id)
            } else {
                "Obj"
            };
            format!("{storage}<{}> ", types[&value.ty])
        }
    };
    let exact_declaration = |value: &crate::ir::hir::Value| {
        if context.compact
            && !persistent.contains(&value.id)
            && !record_values.contains(&value.id)
            && !plain_values.contains(&value.id)
        {
            "auto ".into()
        } else {
            declaration(value)
        }
    };
    let mut out = String::new();
    for slot in &function.slots {
        if ranges.is_storage(&slot.id) {
            out += &format!("{} {}{{}};\n", types["Int"], slot.id);
            continue;
        }
        if unused_units.contains(&slot.id)
            || ranges.guards.contains_key(&slot.id)
            || parameter_aliases.contains_key(&slot.id)
            || across_owner(&slot.id).is_some_and(|owner| *owner != slot.id)
        {
            continue;
        }
        if scalar_aliases
            .get(&slot.id)
            .is_some_and(|owner| *owner != slot.id)
        {
            continue;
        }
        if persistent.contains(&slot.id) {
            if plain_values.contains(&slot.id) {
                out += &format!("{} {}{{}};\n", types[&slot.ty], slot.id);
                continue;
            }
            if record_values.contains(&slot.id) {
                out += &format!(
                    "[[maybe_unused]] {} {};\n",
                    records.name(&slot.ty, context),
                    slot.id
                );
                continue;
            }
            let storage = if scalar.contains(&slot.id) {
                inline_storage(&slot.id)
            } else {
                "Obj"
            };
            out += &format!("{storage}<{}> {};\n", types[&slot.ty], slot.id);
        }
    }
    for slot in &function.slots {
        if !compact
            && let Some(owner) = across_owner(&slot.id)
            && *owner != slot.id
        {
            out += &format!(
                "[[maybe_unused]] const Obj<{}>& {}={owner};\n",
                types[&slot.ty], slot.id
            );
        }
        if !compact && let Some(parameter) = parameter_aliases.get(&slot.id) {
            out += &format!(
                "[[maybe_unused]] const Obj<{}>& {}={parameter};\n",
                types[&slot.ty], slot.id
            );
        }
        if !compact
            && let Some(owner) = scalar_aliases.get(&slot.id)
            && slot.id != *owner
        {
            out += &format!(
                "[[maybe_unused]] RuskInlineScalar<{}>& {}={owner};\n",
                types[&slot.ty], slot.id
            );
        }
    }
    let release = |block: usize, position: usize, values: &[ValueId]| {
        values
            .iter()
            .enumerate()
            .filter(|(_, v)| !unused_units.contains(*v))
            .filter(|(_, v)| !scalar_reads.contains_key(*v))
            .filter(|(_, v)| !ranges.is_storage(v) && !ranges.guards.contains_key(*v))
            .filter(|(_, v)| !parameter_aliases.contains_key(*v))
            .filter(|(_, v)| !local_copies.contains_key(*v))
            .filter(|(_, v)| !field_copies.contains(*v))
            .filter(|(_, v)| !record_values.contains(*v))
            .filter(|(_, v)| {
                !scalar_aliases
                    .get(*v)
                    .is_some_and(|owner| compact || owner != *v)
            })
            .filter_map(|(event, v)| {
                if across_owner(v).is_some() {
                    return owned
                        .release_sites
                        .get(&(block, position, event))
                        .map(|owner| format!("{owner}.reset();\n"));
                }
                match owned.releases.get(v) {
                    Some(Some(owner)) if !owned.elements.contains(owner) => {
                        Some(format!("{owner}.reset();\n"))
                    }
                    Some(Some(_)) => None,
                    Some(None) => None,
                    None => Some(format!("{v}.reset();\n")),
                }
            })
            .collect::<String>()
    };
    let layout = super::control_flow::Layout::new(
        function,
        compact,
        |block, position, op| matches!(op, Instruction::Release(values) if release(block, position, values).is_empty()),
    );
    // Multiple basic blocks need separate scopes for their local values.
    let scoped_blocks = function.blocks.len() > 1 || layout.has_labels();
    let label = if context.compact { "rb" } else { "rusk_block_" };
    for (index, block) in function.blocks.iter().enumerate() {
        if layout.target(index) != index {
            continue;
        }
        let mut expressions = BTreeMap::new();
        if layout.has_label(index) {
            out += &format!("{label}{index}:");
        }
        if scoped_blocks {
            out += "{\n";
        }
        for (position, instruction) in block.instructions.iter().enumerate() {
            if let Instruction::Declare { result, .. }
            | Instruction::Object {
                result,
                expression: Rvalue::Share(_),
            } = instruction
                && (parameter_aliases.contains_key(&result.id)
                    || across_owner(&result.id).is_some_and(|owner| *owner != result.id)
                    || scalar_aliases
                        .get(&result.id)
                        .is_some_and(|owner| *owner != result.id))
            {
                continue;
            }
            if let Instruction::Declare { result, .. }
            | Instruction::Object {
                result,
                expression: Rvalue::Share(_),
            } = instruction
                && let Some(owner) = owned
                    .aliases
                    .get(&result.id)
                    .or_else(|| local_copies.get(&result.id))
                && *owner != result.id
            {
                if !compact {
                    let attribute = if local_copies.contains_key(&result.id) {
                        "[[maybe_unused]] "
                    } else {
                        ""
                    };
                    out += &format!(
                        "{attribute}const Obj<{}>& {}={owner};\n",
                        types[&result.ty], result.id
                    );
                }
                continue;
            }
            match instruction {
                Instruction::Literal { result, .. }
                    if unused_units.contains(&result.id) || literals.contains_key(&result.id) => {}
                Instruction::Literal { result, value } => {
                    let expression = literal_expression(value);
                    let constructor = if scalar.contains(&result.id) {
                        inline_storage(&result.id)
                    } else {
                        "make_obj"
                    };
                    let rhs = scalar_initializer(result, constructor, expression);
                    out += &format!("{}{}={rhs};\n", exact_declaration(result), result.id);
                }
                Instruction::Object { result, expression } => {
                    let native = &types[&result.ty];
                    let rhs = match expression {
                        Rvalue::Share(value) => operand(&value.id),
                        Rvalue::Field { owner, index } => {
                            format!("{}->field_{index}", operand(&owner.id))
                        }
                        Rvalue::Aggregate(fields) => format!(
                            "make_obj<{native}>({native}{{{}}})",
                            fields
                                .iter()
                                .map(|f| operand(&f.id))
                                .collect::<Vec<_>>()
                                .join(",")
                        ),
                        Rvalue::BoolCopy(value) => scalar_initializer(
                            result,
                            if scalar.contains(&result.id) {
                                inline_storage(&result.id)
                            } else {
                                "make_obj"
                            },
                            read_scalar(value),
                        ),
                        Rvalue::Variant { index, fields } => format!(
                            "rusk_enum_make<{native},{index}>({})",
                            fields
                                .iter()
                                .map(|v| operand(&v.id))
                                .collect::<Vec<_>>()
                                .join(",")
                        ),
                        Rvalue::VariantTest { owner, index } => scalar_initializer(
                            result,
                            if scalar.contains(&result.id) {
                                inline_storage(&result.id)
                            } else {
                                "make_obj"
                            },
                            format!(
                                "rusk_enum_index<{}>({}->value)=={index}",
                                types[&owner.ty],
                                operand(&owner.id)
                            ),
                        ),
                        Rvalue::VariantField {
                            owner,
                            variant,
                            index,
                        } => format!(
                            "rusk_enum_payload<{}, {variant}>({}->value).field_{index}",
                            types[&owner.ty],
                            operand(&owner.id)
                        ),
                    };
                    let storage = if field_copies.contains(&result.id) {
                        format!("[[maybe_unused]] const Obj<{native}>& ")
                    } else if matches!(
                        expression,
                        Rvalue::Aggregate(_)
                            | Rvalue::BoolCopy(_)
                            | Rvalue::Variant { .. }
                            | Rvalue::VariantTest { .. }
                    ) {
                        exact_declaration(result)
                    } else {
                        declaration(result)
                    };
                    out += &format!("{storage}{}={rhs};\n", result.id);
                }
                Instruction::Declare { result, initial } => {
                    if let Some(initial) = initial {
                        out += &format!(
                            "{}{}={};\n",
                            declaration(result),
                            result.id,
                            operand(&initial.id)
                        );
                    } else if !persistent.contains(&result.id) {
                        out += &format!("{}{};\n", declaration(result), result.id);
                    }
                }
                Instruction::Rebind { target, value, .. } => {
                    let target = match target {
                        Place::Local(id) => id.to_string(),
                        Place::Field { owner, index } => {
                            format!("{}->field_{index}", operand(&owner.id))
                        }
                    };
                    out += &format!("{target}={};\n", operand(&value.id));
                }
                Instruction::StoreBool { target, value } => {
                    out += &format!("*{}={};\n", operand(&target.id), read_scalar(value))
                }
                Instruction::DescribeBinding { .. }
                | Instruction::AnnotateBinding { .. }
                | Instruction::AnnotateAccess { .. }
                | Instruction::AnnotateEscape { .. } => {}
                Instruction::Release(values) => out += &release(index, position, values),
                Instruction::Call(call) => {
                    let result = &call.result.id;
                    if let Some(cursor) = ranges.initializers.get(result) {
                        // Read both objects where the range used to snapshot them.
                        out += &format!(
                            "{cursor}={};\n{result}={};\n",
                            read_scalar(&call.args[0]),
                            read_scalar(&call.args[1]),
                        );
                        continue;
                    }
                    if ranges.ends.contains_key(result) || ranges.guards.contains_key(result) {
                        continue;
                    }
                    let info = &functions[call.function];
                    let record_expression = records.call(
                        call,
                        &record_values,
                        context,
                        &block.instructions,
                        position,
                        &operand,
                    );
                    let direct = if ranges.steps.contains(result) {
                        // The guard ensures cursor < end <= INT64_MAX.
                        let cursor = &call.args[0].id;
                        if scalar_reads.get(result) == Some(&0) {
                            out += &format!("++{cursor};\n");
                            continue;
                        }
                        Some(format!("{cursor}++"))
                    } else if record_expression.is_some() {
                        record_expression
                    } else if optimize && !info.movable_assignment {
                        if owned.elements.contains(&call.result.id) {
                            intrinsics::borrowed(info).map(|template| lower_object(call, template))
                        } else if info.unit_object {
                            intrinsics::owned(info).map(|template| lower_object(call, template))
                        } else {
                            lower_value(call, &expressions).or_else(|| {
                                intrinsics::owned(info).map(|template| lower_object(call, template))
                            })
                        }
                    } else {
                        None
                    };
                    let expression = if let Some(direct) = direct {
                        direct
                    } else {
                        let callee = &summaries[call.function];
                        // If another argument promotes the same temporary, both
                        // positions must see the same object in either C++ evaluation order.
                        let owns_argument: BTreeSet<_> = if optimize_ownership
                            && callee.body.is_some()
                        {
                            call.args
                                .iter()
                                .enumerate()
                                .filter_map(|(i, v)| {
                                    (!super::borrows_inline_argument(callee, i)).then_some(&v.id)
                                })
                                .collect()
                        } else {
                            BTreeSet::new()
                        };
                        let mut args = call
                            .args
                            .iter()
                            .enumerate()
                            .map(|(index, v)| {
                                if record_values.contains(&v.id) {
                                    let record = records.name(&v.ty, context);
                                    format!("{record}::Borrowed{{{}}}.borrow_obj()", v.id)
                                } else if optimize_ownership
                                    && (scalar_aliases.contains_key(&v.id)
                                        || (scalar.contains(&v.id)
                                            && kinds
                                                .get(&v.ty)
                                                .is_some_and(crate::ir::hir::Type::leaf)))
                                    && super::borrows_inline_argument(callee, index)
                                    && !owns_argument.contains(&v.id)
                                {
                                    let storage = inline_alias(&v.id).unwrap_or(&v.id);
                                    format!("{storage}.borrow_obj()")
                                } else {
                                    native_operand(&v.id, &|| false)
                                }
                            })
                            .collect::<Vec<_>>();
                        args.push(context.locations.call(call));
                        let name = if values.returns_value(call.function) {
                            value_returns::name(call.function)
                        } else {
                            info.cpp.clone()
                        };
                        format!("{name}({})", args.join(","))
                    };
                    if inline_calls.contains(&call.result.id) {
                        expressions.insert(call.result.id.clone(), expression);
                    } else if unused_units.contains(&call.result.id) {
                        out += &format!("{expression};\n");
                    } else if call.result.ty == "Unit" && !info.unit_object {
                        let constructor = if scalar.contains(&call.result.id) {
                            "RuskTemporary"
                        } else {
                            "make_obj"
                        };
                        out += &format!(
                            "{expression};\n{}{}={constructor}<Unit>(Unit{{}});\n",
                            exact_declaration(&call.result),
                            call.result.id
                        );
                    } else if scalar.contains(&call.result.id) {
                        let result = &call.result;
                        let rhs =
                            scalar_initializer(result, inline_storage(&result.id), expression);
                        out += &format!("{}{}={rhs};\n", exact_declaration(result), result.id);
                    } else {
                        let storage = if owned.elements.contains(&call.result.id) {
                            format!("const Obj<{}>& ", types[&call.result.ty])
                        } else {
                            declaration(&call.result)
                        };
                        out += &format!("{}{}={expression};\n", storage, call.result.id);
                    }
                }
            }
        }
        match &block.terminator {
            Terminator::Jump(target) => {
                let target = layout.target(target.0);
                if !layout.falls_through(index, target) {
                    out += &format!("goto {label}{target};\n");
                }
            }
            Terminator::Branch { condition, yes, no } => {
                let yes = layout.target(yes.0);
                let no = layout.target(no.0);
                let test = |negate| {
                    if let Some(cursor) = ranges.guards.get(&condition.id) {
                        let end = ranges.ends[cursor];
                        let op = if negate { ">=" } else { "<" };
                        format!("{cursor}{op}{end}")
                    } else {
                        let expression = read_scalar(condition);
                        if negate {
                            format!("!({expression})")
                        } else {
                            expression
                        }
                    }
                };
                match (
                    layout.falls_through(index, yes),
                    layout.falls_through(index, no),
                ) {
                    (true, true) => out += &format!("(void)static_cast<bool>({});\n", test(false)),
                    (false, true) => out += &format!("if({})goto {label}{yes};\n", test(false)),
                    (true, false) => out += &format!("if({})goto {label}{no};\n", test(true)),
                    (false, false) => {
                        out += &format!(
                            "if({})goto {label}{yes};else goto {label}{no};\n",
                            test(false)
                        )
                    }
                }
            }
            Terminator::Return { value, cleanup, .. } => {
                if let Some(value) = value {
                    let id = &value.id;
                    // Moving the first released owner preserves the rest of cleanup.
                    let move_result = optimize_ownership
                        && cleanup.first() == Some(id)
                        && !scalar.contains(id)
                        && !parameter_aliases.contains_key(id)
                        && !scalar_aliases.contains_key(id)
                        && !owned.aliases.contains_key(id)
                        && !local_copies.contains_key(id)
                        && !field_copies.contains(id);
                    let (ty, expression) = if value_return {
                        (types[&value.ty].clone(), read_scalar(value))
                    } else if record_values.contains(id) {
                        (
                            format!("Obj<{}>", types[&value.ty]),
                            records.box_value(&value.ty, &id.to_string(), context),
                        )
                    } else {
                        (
                            format!("Obj<{}>", types[&value.ty]),
                            if move_result {
                                format!("std::move({id})")
                            } else {
                                operand(id)
                            },
                        )
                    };
                    let cleanup = release(index, block.instructions.len(), cleanup);
                    if compact && cleanup.is_empty() {
                        if value_return || move_result || record_values.contains(id) {
                            out += &format!("return {expression};\n");
                        } else {
                            // The original slot was copied into the result.
                            // Materialize that copy to avoid C++ implicit move.
                            out += &format!("return {ty}({expression});\n");
                        }
                    } else {
                        out += &format!(
                            "{{{ty} rusk_return={expression};\n{cleanup}return rusk_return;}}\n"
                        );
                    }
                } else {
                    out += &release(index, block.instructions.len(), cleanup);
                    out += if current.is_none() {
                        "return 0;\n"
                    } else {
                        "return;\n"
                    };
                }
            }
            Terminator::Unreachable => out += "std::abort();\n",
        }
        if scoped_blocks {
            out += "}\n";
        }
    }
    out
}

impl std::fmt::Display for ValueId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(id) => write!(f, "rusk_v{id}"),
            Self::Parameter(id) => write!(f, "rusk_p{id}"),
            Self::Probe => panic!("type-resolution probe cannot reach code generation"),
        }
    }
}

pub(super) fn literal_expression(value: &Literal) -> String {
    match value {
        Literal::Unit => "Unit{}".into(),
        Literal::Int(n) if *n == i64::MIN => "(-INT64_C(9223372036854775807)-1)".into(),
        Literal::Int(n) => format!("INT64_C({n})"),
        Literal::Int128(n) => {
            let bits = *n as u128;
            let (high, low) = (bits >> 64, bits as u64);
            format!(
                "std::bit_cast<__int128>((static_cast<unsigned __int128>(UINT64_C(0x{high:016x})) << 64) | UINT64_C(0x{low:016x}))"
            )
        }
        Literal::Float(bits) => format!("std::bit_cast<double>(UINT64_C(0x{bits:016x}))"),
        Literal::Bool(v) => v.to_string(),
        Literal::Char(v) => format!("static_cast<char>({v})"),
        Literal::Str(v) => format!("std::string({}, {})", quoted(v), v.len()),
    }
}

pub(super) fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for b in s.bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            32..=126 => out.push(char::from(b)),
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push('"');
    out
}
