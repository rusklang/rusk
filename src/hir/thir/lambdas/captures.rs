//! Candidate locals let the normal resolver handle lexical shadowing. Only
//! actual reads allocate fields. Mutually recursive function references use
//! sibling slots so their environments never contain a cycle of copies.
use super::*;
use std::cell::RefCell;

pub(in crate::hir::thir) struct Captures {
    first: usize,
    types: Vec<Type>,
    fields: RefCell<HashMap<LocalId, usize>>,
    siblings: HashMap<LocalId, LocalId>,
    used_siblings: RefCell<HashMap<LocalId, LocalId>>,
}

pub(in crate::hir::thir) fn local(
    id: LocalId,
    position: Position,
    context: &Lowering<'_, '_>,
) -> Value {
    if let Some(captures) = context.captures
        && let Some(offset) = id.0.checked_sub(captures.first)
        && let Some(ty) = captures.types.get(offset)
    {
        if let Some(&outer) = captures.siblings.get(&id) {
            captures.used_siblings.borrow_mut().insert(id, outer);
            return Value::Local(id, Some(position));
        }
        let mut fields = captures.fields.borrow_mut();
        let next = fields.len();
        return Value::Field {
            receiver: Box::new(Value::Local(LocalId(0), Some(position))),
            index: *fields.entry(id).or_insert(next),
            ty: ty.clone(),
        };
    }
    Value::Local(id, Some(position))
}

pub(super) struct Candidates<'a> {
    names: Vec<(&'a str, LocalId)>,
    pub(super) captures: Captures,
}

pub(super) struct Environment {
    pub(super) fields: Vec<(usize, Value)>,
    pub(super) siblings: Vec<(LocalId, LocalId)>,
}

impl<'a> Candidates<'a> {
    pub(super) fn bind(
        outer: &HashMap<&'a str, LocalId>,
        outer_locals: &[Type],
        bindings: &mut HashMap<&'a str, LocalId>,
        locals: &mut Vec<Type>,
        group: Option<&HashMap<LocalId, Reserved>>,
    ) -> Self {
        let mut candidates: Vec<_> = outer
            .iter()
            .filter(|(name, _)| !bindings.contains_key(**name))
            .map(|(&name, &id)| (name, id))
            .collect();
        candidates.sort_unstable_by_key(|(_, id)| id.0);
        let first = locals.len();
        for &(name, id) in &candidates {
            bindings.insert(name, LocalId(locals.len()));
            locals.push(outer_locals[id.0].clone());
        }
        let mut siblings = HashMap::new();
        if let Some(group) = group {
            for (offset, (_, outer)) in candidates.iter().enumerate() {
                if group.contains_key(outer) {
                    siblings.insert(LocalId(first + offset), *outer);
                }
            }
        }
        let captures = Captures {
            siblings,
            used_siblings: RefCell::default(),
            first,
            types: locals[first..].to_vec(),
            fields: RefCell::default(),
        };
        Self {
            names: candidates,
            captures,
        }
    }

    pub(super) fn finish(
        self,
        id: usize,
        locals: &mut [Type],
        statements: &[Statement],
        position: Position,
        context: &Lowering<'_, '_>,
    ) -> Result<Environment, String> {
        let Self {
            names: candidates,
            captures,
        } = self;
        let first = captures.first;
        for (offset, (name, _)) in candidates.iter().enumerate() {
            if crate::hir::borrowing::writes(statements, LocalId(first + offset)) {
                return Err(position.diagnostic(
                    context.sources,
                    format!("captured variable '{name}' is read-only"),
                ));
            }
        }
        let mut used: Vec<_> = captures.fields.into_inner().into_iter().collect();
        used.sort_unstable_by_key(|&(_, field)| field);
        let mut fields = Vec::new();
        let mut layout = Vec::new();
        for (inner, index) in used {
            let (name, outer_id) = candidates[inner.0 - first];
            if context.diverging_bindings.borrow().contains(&outer_id) {
                return Err(position.diagnostic(
                    context.sources,
                    format!("variable used before initialization: '{name}'"),
                ));
            }
            fields.push((index, local(outer_id, position, context)));
            layout.push((
                format!("$capture{index}"),
                generics::Pattern::Concrete(locals[inner.0].clone()),
            ));
        }
        // Candidate IDs are used for lexical lookup only. Later temporaries keep
        // their original IDs, while captured aggregates live in the environment.
        locals[first..first + candidates.len()].fill(Type::Bool);
        context.records.borrow_mut()[id] = layout;
        let mut siblings: Vec<_> = captures.used_siblings.into_inner().into_iter().collect();
        siblings.sort_unstable_by_key(|(inner, _)| inner.0);
        for &(inner, _) in &siblings {
            locals[inner.0] = captures.types[inner.0 - first].clone();
        }
        Ok(Environment { fields, siblings })
    }
}
