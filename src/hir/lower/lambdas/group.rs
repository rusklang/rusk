use super::super::{declare, error, generics::Pattern};
use super::{Body, Lowered, Lowering, Reserved, lower_callable, reserve};
use crate::{
    hir::{LocalId, Statement, Type, Value},
    source::Position,
    syntax::ast,
};
use std::collections::HashMap;

struct Definition {
    destination: LocalId,
    name: String,
    position: Position,
    lowered: Lowered,
    snapshots: Vec<LocalId>,
    ready: usize,
}

pub(in crate::hir::lower) struct Group {
    reserved: HashMap<LocalId, Reserved>,
    definitions: Vec<Definition>,
}

impl Group {
    pub(in crate::hir::lower) fn reserve<'a>(
        block: &'a [ast::Statement],
        bindings: &mut HashMap<&'a str, LocalId>,
        locals: &mut Vec<Type>,
        declared: &mut HashMap<&'a str, Option<LocalId>>,
        context: &Lowering<'_, '_>,
    ) -> Result<Self, String> {
        let mut reserved = HashMap::new();
        for statement in block {
            if let ast::Statement::Function(function) = statement {
                let name = &function.name;
                if declared.contains_key(name.text.as_str()) {
                    return Err(error(
                        context.sources,
                        name,
                        format!("duplicate local function '{}'", name.text),
                    ));
                }
                let entry = reserve(function, context)?;
                let id = declare(name, entry.ty.clone(), bindings, locals, declared);
                reserved.insert(id, entry);
            }
        }
        Ok(Self {
            reserved,
            definitions: Vec::new(),
        })
    }

    pub(in crate::hir::lower) fn lower(
        &mut self,
        function: &ast::Function,
        bindings: &HashMap<&str, LocalId>,
        locals: &mut Vec<Type>,
        statements: &mut Vec<Statement>,
        context: &Lowering<'_, '_>,
    ) -> Result<(), String> {
        let destination = bindings[function.name.text.as_str()];
        let mut lowered = lower_callable(
            Body::Function(function, &self.reserved[&destination], &self.reserved),
            bindings,
            locals,
            context,
        )?;
        // Each declaration snapshots its own reads here. Two functions can
        // capture the same variable on opposite sides of an assignment.
        let mut snapshots = Vec::new();
        for (index, value) in lowered.fields.drain(..) {
            debug_assert_eq!(index, snapshots.len());
            let slot = LocalId(locals.len());
            locals.push(value.ty(locals));
            statements.push(Statement::Assign {
                destination: slot,
                value,
            });
            snapshots.push(slot);
        }
        self.definitions.push(Definition {
            destination,
            name: function.name.text.clone(),
            position: function.name.position,
            lowered,
            snapshots,
            ready: statements.len(),
        });
        Ok(())
    }

    pub(in crate::hir::lower) fn finish(
        mut self,
        statements: &mut Vec<Statement>,
        locals: &[Type],
        context: &Lowering<'_, '_>,
    ) {
        if self.definitions.is_empty() {
            return;
        }
        let indices: HashMap<_, _> = self
            .definitions
            .iter()
            .enumerate()
            .map(|(index, d)| (d.destination, index))
            .collect();
        // Propagate only reachable snapshots. Keeping the direct fields first
        // preserves the indices already used in each function body.
        loop {
            let mut changed = false;
            for i in 0..self.definitions.len() {
                for edge in 0..self.definitions[i].lowered.siblings.len() {
                    let j = indices[&self.definitions[i].lowered.siblings[edge].1];
                    if self.definitions[j].snapshots.is_empty() {
                        continue;
                    }
                    for n in 0..self.definitions[j].snapshots.len() {
                        let slot = self.definitions[j].snapshots[n];
                        if !self.definitions[i].snapshots.contains(&slot) {
                            self.definitions[i].snapshots.push(slot);
                            changed = true;
                        }
                    }
                    if self.definitions[i].ready < self.definitions[j].ready {
                        self.definitions[i].ready = self.definitions[j].ready;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }

        let mut prologue = Vec::new();
        let mut inserts = Vec::new();
        for d in &self.definitions {
            let id = self.reserved[&d.destination].id;
            let mut records = context.records.borrow_mut();
            for (index, slot) in d.snapshots.iter().enumerate().skip(records[id].len()) {
                records[id].push((
                    format!("$capture{index}"),
                    Pattern::Concrete(locals[slot.0].clone()),
                ));
            }
        }
        // Reconstruct siblings from fields of slot zero, never from a copy of
        // a sibling closure. This keeps mutually recursive layouts finite.
        for i in 0..self.definitions.len() {
            let d = &self.definitions[i];
            let mut setup = Vec::new();
            for &(inner, outer) in &d.lowered.siblings {
                let target = &self.definitions[indices[&outer]];
                let fields = target
                    .snapshots
                    .iter()
                    .enumerate()
                    .map(|(field, slot)| {
                        let index = d.snapshots.iter().position(|s| s == slot).unwrap();
                        (
                            field,
                            Value::Field {
                                receiver: Box::new(Value::Local(LocalId(0), Some(d.position))),
                                index,
                                ty: locals[slot.0].clone(),
                            },
                        )
                    })
                    .collect();
                setup.push(Statement::Assign {
                    destination: inner,
                    value: Value::Record {
                        ty: target.lowered.ty.clone(),
                        fields,
                    },
                });
            }
            if !setup.is_empty() {
                let body = &mut self.definitions[i].lowered.body.statements;
                setup.append(body);
                *body = setup;
            }
        }
        for d in self.definitions {
            context
                .signatures
                .finish_lambda(d.lowered.function_id, d.lowered.body);
            let fields = d
                .snapshots
                .iter()
                .enumerate()
                .map(|(index, &slot)| (index, Value::Local(slot, Some(d.position))))
                .collect();
            let init = Statement::Assign {
                destination: d.destination,
                value: Value::Record {
                    ty: d.lowered.ty,
                    fields,
                },
            };
            if d.snapshots.is_empty() {
                prologue.push(init);
            } else {
                prologue.push(Statement::Uninitialized {
                    can_have_hook: false,
                    local: d.destination,
                    name: d.name,
                    position: d.position,
                });
                inserts.push((d.ready, init));
            }
        }
        inserts.sort_by_key(|(at, _)| *at);
        let mut original = std::mem::take(statements).into_iter();
        let mut previous = 0;
        for (at, init) in inserts {
            prologue.extend(original.by_ref().take(at - previous));
            prologue.push(init);
            previous = at;
        }
        prologue.extend(original);
        *statements = prologue;
    }
}
