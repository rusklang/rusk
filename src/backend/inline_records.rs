//! Value representations for private groups of records with independent leaf fields.
//! Every operation on a group must only copy/read its values. A field reference
//! or any use with unknown sharing keeps the entire group boxed.
use super::{ArrayAccess, Context, intrinsics};
use crate::ir::{
    hir::{Call, Place, Rvalue, Type, Value, ValueId},
    lir::{Function, Operation, Program, ProgramFunction, Terminator},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

enum Entry {
    Copy,
    ArrayGet,
    Body(String),
    Forward {
        function: usize,
        parameters: Vec<usize>,
        location: Option<String>,
    },
}

#[derive(Default)]
pub(crate) struct Plan {
    types: BTreeSet<String>,
    reusable_fields: BTreeSet<String>,
    entries: BTreeMap<usize, Entry>,
    fresh_returns: BTreeSet<usize>,
}

impl Plan {
    pub(super) fn new(program: &Program, context: &Context) -> Self {
        let mut plan = Self {
            fresh_returns: super::record_moves::fresh_returns(
                program,
                &context.functions,
                &context.reachable,
            ),
            ..Self::default()
        };
        let assigned: BTreeSet<_> = program
            .functions
            .iter()
            .filter(|f| context.functions[f.id].movable_assignment)
            .map(|f| f.params[0].as_str())
            .collect();
        for f in &program.functions {
            if context.functions[f.id].value_record_copy
                && let Some(Type::Record(fields)) = program.types.get(&f.result)
                && fields
                    .iter()
                    .all(|(_, ty)| program.types.get(ty).is_some_and(Type::leaf))
            {
                plan.types.insert(f.result.clone());
                plan.entries.insert(f.id, Entry::Copy);
                if assigned.contains(f.result.as_str()) {
                    plan.reusable_fields.insert(f.result.clone());
                }
            }
        }
        for f in &program.functions {
            if context.functions[f.id].array_access == Some(ArrayAccess::Get)
                && f.params
                    .first()
                    .and_then(|ty| context.packed_arrays.get(ty))
                    == Some(&f.result)
                && plan.types.contains(&f.result)
            {
                plan.entries.insert(f.id, Entry::ArrayGet);
            }
        }
        let mut ready: VecDeque<_> = plan.entries.keys().copied().collect();
        let mut callers = BTreeMap::<usize, Vec<(usize, Entry)>>::new();
        for f in program.functions.iter().filter(|f| {
            context.reachable[f.id]
                && plan.types.contains(&f.result)
                && intrinsics::reads_fresh_result(&f.effects)
        }) {
            if let Some(body) = plan.body(f, program, context) {
                plan.entries.insert(f.id, Entry::Body(body));
                ready.push_back(f.id);
            } else if let Some(wrapper) = intrinsics::wrapper(f)
                && let Some(parameters) = wrapper.plain_parameters()
            {
                let call = wrapper.call;
                let location =
                    (!call.inherit_location).then(|| context.locations.location(&call.span));
                callers.entry(call.function).or_default().push((
                    f.id,
                    Entry::Forward {
                        function: call.function,
                        parameters,
                        location,
                    },
                ));
            }
        }
        while let Some(id) = ready.pop_front() {
            for (caller, entry) in callers.remove(&id).into_iter().flatten() {
                plan.entries.insert(caller, entry);
                ready.push_back(caller);
            }
        }
        plan
    }

    pub(super) fn name(&self, ty: &str, context: &Context) -> String {
        format!("RuskValue_{}", context.types[ty])
    }

    pub(super) fn declarations(&self, program: &Program, context: &Context) -> String {
        let mut out = String::new();
        for ty in &self.types {
            let Type::Record(fields) = &program.types[ty] else {
                unreachable!()
            };
            let native = &context.types[ty];
            let name = self.name(ty, context);
            out += &format!("struct {name} {{\n");
            for (index, (_, field)) in fields.iter().enumerate() {
                out += &format!("{} field_{index}{{}};\n", context.types[field]);
            }
            let loads = fields
                .iter()
                .enumerate()
                .map(|(i, _)| format!("*value->field_{i}"))
                .collect::<Vec<_>>();
            let stores = fields
                .iter()
                .enumerate()
                .map(|(i, (_, ty))| format!("make_obj<{}>(field_{i})", context.types[ty]))
                .collect::<Vec<_>>();
            out += &format!(
                "static {name} load([[maybe_unused]] const Obj<{native}>& value) {{return {{{}}};}}\n{native} fields() const {{return {{{}}};}}\n",
                loads.join(","),
                stores.join(","),
            );
            let packed = context.packed_arrays.values().any(|element| element == ty);
            if packed {
                out += &format!(
                    "using value_type={name};\nstruct Borrowed;\nstatic Obj<{native}> box(const {name}& value) {{return make_obj<{native}>(value.fields());}}\n"
                );
            }
            if self.reusable_fields.contains(ty) {
                out += &format!("void store_into([[maybe_unused]] {native}& target) const {{\n");
                // Live aliases to fields that cross a write own their Obj.
                // Prepare any replacement objects before changing the target.
                for (i, (_, field)) in fields.iter().enumerate() {
                    let scalar = &context.types[field];
                    out += &format!(
                        "Obj<{scalar}> replacement_{i};\nif(target.field_{i}.use_count()!=1)replacement_{i}=make_obj<{scalar}>(field_{i});\n"
                    );
                }
                for i in 0..fields.len() {
                    out += &format!(
                        "if(replacement_{i})target.field_{i}=std::move(replacement_{i});\nelse *target.field_{i}=field_{i};\n"
                    );
                }
                out += "}\n";
            }
            out += "};\n";
            if packed {
                let borrowed = fields
                    .iter()
                    .enumerate()
                    .map(|(i, (_, field))| {
                        let scalar = &context.types[field];
                        format!("Obj<{scalar}>(Obj<{scalar}>{{}},&value.field_{i})")
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                out += &format!(
                    "struct {name}::Borrowed {{\n{name} value;\n{native} object;\nexplicit Borrowed({name} snapshot):value(snapshot),object{{{borrowed}}}{{}}\nBorrowed(const Borrowed&)=delete;\nObj<{native}> borrow_obj() {{return Obj<{native}>(Obj<{native}>{{}},&object);}}\n}};\n"
                );
            }
        }
        for (id, entry) in &self.entries {
            if !matches!(entry, Entry::Copy | Entry::ArrayGet) {
                out += &self.signature(&program.functions[*id], context);
                out += ";\n";
            }
        }
        out
    }

    fn signature(&self, f: &ProgramFunction, context: &Context) -> String {
        let mut params = f
            .params
            .iter()
            .enumerate()
            .map(|(index, ty)| {
                let ty = if self.types.contains(ty) {
                    self.name(ty, context)
                } else {
                    format!("const Obj<{}>&", context.types[ty])
                };
                format!("[[maybe_unused]] {ty} rusk_p{index}")
            })
            .collect::<Vec<_>>();
        params.push("[[maybe_unused]] Loc rusk_call_loc".into());
        format!(
            "[[maybe_unused]] static {} rusk_value_record_{}({})",
            self.name(&f.result, context),
            f.id,
            params.join(",")
        )
    }

    pub(super) fn definitions(&self, program: &Program, context: &Context) -> String {
        let mut out = String::new();
        for (id, entry) in &self.entries {
            let body = match entry {
                Entry::Copy | Entry::ArrayGet => continue,
                Entry::Body(body) => body.clone(),
                Entry::Forward {
                    function,
                    parameters,
                    location,
                } => {
                    let args = parameters
                        .iter()
                        .map(|index| format!("rusk_p{index}"))
                        .collect::<Vec<_>>();
                    let expression = self.expression(
                        *function,
                        args,
                        location.as_deref().unwrap_or("rusk_call_loc"),
                    );
                    format!("return {expression};\n")
                }
            };
            out += &format!(
                "{} {{\n{body}}}\n",
                self.signature(&program.functions[*id], context)
            );
        }
        out
    }

    fn body(&self, f: &ProgramFunction, program: &Program, context: &Context) -> Option<String> {
        if !super::record_moves::constructs_fresh_record(f, program, &context.functions) {
            return None;
        }
        let [block] = f.body.as_ref()?.blocks.as_slice() else {
            return None;
        };
        let Terminator::Return {
            value: Some(returned),
            ..
        } = &block.terminator
        else {
            return None;
        };
        let mut out = String::new();
        let mut fields = None;
        for op in &block.instructions {
            if fields.is_some() && !annotation_or_release(op) {
                return None;
            }
            let (result, expression) = match op {
                Operation::Declare {
                    result,
                    initial: Some(source),
                }
                | Operation::Object {
                    result,
                    expression: Rvalue::Share(source),
                } => {
                    out += &format!(
                        "[[maybe_unused]] const auto& {}={};\n",
                        result.id, source.id
                    );
                    continue;
                }
                Operation::Object {
                    result,
                    expression: Rvalue::Field { owner, index },
                } if self.types.contains(&owner.ty)
                    && program.types.get(&result.ty).is_some_and(Type::leaf) =>
                {
                    (result, format!("{}.field_{index}", owner.id))
                }
                Operation::Literal { result, value } => {
                    (result, super::cpp::literal_expression(value))
                }
                Operation::Call(call)
                    if call
                        .args
                        .iter()
                        .all(|v| program.types.get(&v.ty).is_some_and(Type::leaf))
                        && program.types.get(&call.result.ty).is_some_and(Type::leaf)
                        && intrinsics::reads_fresh_result(
                            &program.functions[call.function].effects,
                        ) =>
                {
                    (
                        &call.result,
                        intrinsics::render(
                            call,
                            intrinsics::scalar(&context.functions[call.function])?,
                            &context.locations,
                        ),
                    )
                }
                Operation::Object {
                    result,
                    expression: Rvalue::Aggregate(values),
                } if result.id == returned.id
                    && values
                        .iter()
                        .all(|v| program.types.get(&v.ty).is_some_and(Type::leaf)) =>
                {
                    fields = Some(
                        values
                            .iter()
                            .map(|v| format!("*{}", v.id))
                            .collect::<Vec<_>>(),
                    );
                    continue;
                }
                op if annotation_or_release(op) => continue,
                _ => return None,
            };
            out += &format!(
                "[[maybe_unused]] RuskInlineScalar<{}> {}({expression});\n",
                context.types[&result.ty], result.id
            );
        }
        Some(out + &format!("return {{{}}};\n", fields?.join(",")))
    }

    pub(super) fn private_values(
        &self,
        body: &Function,
        program: &Program,
        context: &Context,
    ) -> BTreeSet<ValueId> {
        if self.entries.is_empty() {
            return BTreeSet::new();
        }
        let mut candidates: BTreeSet<_> = body
            .slots
            .iter()
            .filter(|v| matches!(v.id, ValueId::Local(_)) && self.types.contains(&v.ty))
            .map(|v| v.id.clone())
            .collect();
        let mut blocked = BTreeSet::new();
        let mut links = BTreeMap::<ValueId, Vec<ValueId>>::new();
        let mut block_value = |id: &ValueId| {
            if candidates.contains(id) {
                blocked.insert(id.clone());
            }
        };
        for block in &body.blocks {
            for (position, op) in block.instructions.iter().enumerate() {
                let pair = match op {
                    Operation::Declare {
                        result,
                        initial: Some(value),
                    }
                    | Operation::Object {
                        result,
                        expression: Rvalue::Share(value),
                    } => Some((&result.id, &value.id)),
                    Operation::Rebind {
                        target: Place::Local(id),
                        value,
                        ..
                    } => Some((id, &value.id)),
                    Operation::Declare { .. } => None,
                    Operation::Object { result, expression } => {
                        block_value(&result.id);
                        match expression {
                            Rvalue::Field { owner, .. }
                            | Rvalue::VariantField { owner, .. }
                            | Rvalue::VariantTest { owner, .. }
                            | Rvalue::BoolCopy(owner) => {
                                block_value(&owner.id);
                            }
                            Rvalue::Aggregate(fields) | Rvalue::Variant { fields, .. } => {
                                for field in fields {
                                    block_value(&field.id);
                                }
                            }
                            Rvalue::Share(_) => unreachable!(),
                        }
                        None
                    }
                    Operation::Call(call)
                        if self.entries.contains_key(&call.function)
                            || self.is_packed_set(call, context) =>
                    {
                        None
                    }
                    Operation::Call(call)
                        if context.functions[call.function].movable_assignment =>
                    {
                        block_value(&call.args[0].id);
                        None
                    }
                    Operation::Call(call) => {
                        block_value(&call.result.id);
                        for (index, argument) in call.args.iter().enumerate() {
                            if !self.borrows_array_argument(
                                call,
                                index,
                                &block.instructions,
                                position,
                                program,
                            ) {
                                block_value(&argument.id);
                            }
                        }
                        None
                    }
                    Operation::Rebind {
                        target: Place::Field { owner, .. },
                        value,
                        ..
                    } => {
                        block_value(&owner.id);
                        block_value(&value.id);
                        None
                    }
                    _ => None,
                };
                if let Some((a, b)) = pair {
                    match (candidates.contains(a), candidates.contains(b)) {
                        (true, true) => {
                            links.entry(a.clone()).or_default().push(b.clone());
                            links.entry(b.clone()).or_default().push(a.clone());
                        }
                        (true, false) => block_value(a),
                        (false, true) => block_value(b),
                        (false, false) => {}
                    }
                }
            }
        }
        let mut queue: VecDeque<_> = blocked.into_iter().collect();
        while let Some(id) = queue.pop_front() {
            if candidates.remove(&id)
                && let Some(neighbours) = links.remove(&id)
            {
                queue.extend(neighbours);
            }
        }
        candidates
    }

    /// A value freshly read from packed storage can be borrowed for a
    /// non-escaping call at its only use, even if the callee changes its copy.
    fn borrows_array_argument(
        &self,
        call: &Call,
        index: usize,
        instructions: &[Operation],
        position: usize,
        program: &Program,
    ) -> bool {
        let arg = &call.args[index];
        if !self.types.contains(&arg.ty)
            || !super::borrows_inline_argument(&program.functions[call.function], index)
            || call.args.iter().filter(|v| v.id == arg.id).count() != 1
            || !matches!(instructions.get(position + 1), Some(Operation::Release(ids)) if ids.contains(&arg.id))
        {
            return false;
        }
        for op in instructions[..position].iter().rev() {
            match op {
                Operation::Call(producer) if producer.result.id == arg.id => {
                    let mut function = producer.function;
                    loop {
                        match self.entries.get(&function) {
                            Some(Entry::ArrayGet) => return true,
                            Some(Entry::Forward { function: next, .. }) => function = *next,
                            _ => return false,
                        }
                    }
                }
                Operation::Object {
                    expression: Rvalue::Share(source),
                    ..
                }
                | Operation::Declare {
                    initial: Some(source),
                    ..
                } if source.id != arg.id => {}
                _ if annotation_or_release(op) => {}
                _ => return false,
            }
        }
        false
    }

    fn expression(&self, id: usize, mut args: Vec<String>, location: &str) -> String {
        match self.entries[&id] {
            Entry::Copy => return args.remove(0),
            Entry::ArrayGet => {
                let index = Self::array_index(&args[0], &args[1], location);
                return format!("{}->at({index})", args[0]);
            }
            _ => {}
        }
        args.push(location.into());
        format!("rusk_value_record_{id}({})", args.join(","))
    }

    pub(super) fn call(
        &self,
        call: &Call,
        values: &BTreeSet<ValueId>,
        context: &Context,
        instructions: &[Operation],
        position: usize,
        operand: &impl Fn(&ValueId) -> String,
    ) -> Option<String> {
        let raw = |v: &Value| values.contains(&v.id);
        if self.is_packed_set(call, context)
            && let [array, index, source] = call.args.as_slice()
        {
            let array = operand(&array.id);
            let index =
                Self::array_index(&array, &operand(&index.id), &context.locations.call(call));
            let value = if raw(source) {
                operand(&source.id)
            } else {
                let name = self.name(&source.ty, context);
                format!("{name}::load({})", operand(&source.id))
            };
            return Some(format!("{array}->set_value({index},{value})"));
        }
        if context.functions[call.function].movable_assignment {
            let [target, source] = call.args.as_slice() else {
                return None;
            };
            let reusable = self.reusable_fields.contains(&source.ty);
            if raw(source) {
                return Some(if reusable {
                    format!(
                        "{}.store_into(*{})",
                        operand(&source.id),
                        operand(&target.id)
                    )
                } else {
                    format!("*{}={}.fields()", operand(&target.id), operand(&source.id))
                });
            }
            // An already boxed, private result can still move its fields at
            // its last use. Other boxed sources are read before any writes.
            return super::record_moves::assignment(
                call,
                instructions,
                position,
                &self.fresh_returns,
                operand,
            )
            .or_else(|| {
                reusable.then(|| {
                    let name = self.name(&source.ty, context);
                    format!(
                        "{name}::load({}).store_into(*{})",
                        operand(&source.id),
                        operand(&target.id)
                    )
                })
            });
        }
        if !self.entries.contains_key(&call.function)
            || !(raw(&call.result) || call.args.iter().any(raw))
        {
            return None;
        }
        let args = call
            .args
            .iter()
            .map(|v| {
                if self.types.contains(&v.ty) && !raw(v) {
                    format!("{}::load({})", self.name(&v.ty, context), operand(&v.id))
                } else {
                    operand(&v.id)
                }
            })
            .collect();
        let expression = self.expression(call.function, args, &context.locations.call(call));
        if raw(&call.result) {
            Some(expression)
        } else {
            Some(self.box_value(&call.result.ty, &expression, context))
        }
    }

    pub(super) fn box_value(&self, ty: &str, expression: &str, context: &Context) -> String {
        format!("make_obj<{}>(({expression}).fields())", context.types[ty])
    }

    fn is_packed_set(&self, call: &Call, context: &Context) -> bool {
        context.functions[call.function].array_access == Some(ArrayAccess::Set)
            && context
                .packed_arrays
                .get(&call.args[0].ty)
                .is_some_and(|element| self.types.contains(element) && *element == call.args[2].ty)
    }

    fn array_index(array: &str, index: &str, location: &str) -> String {
        format!("checked_index({array}->size(),*{index},{location})")
    }
}

fn annotation_or_release(op: &Operation) -> bool {
    matches!(
        op,
        Operation::Release(_)
            | Operation::DescribeBinding { .. }
            | Operation::AnnotateAccess { .. }
            | Operation::AnnotateBinding { .. }
            | Operation::AnnotateEscape { .. }
    )
}
