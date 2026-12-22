//! Implicit constraints depend only on the declaration. Cache the parameter
//! indices, never the cursor or element type resolved for a particular call.
use super::Declaration;
use crate::{hooks, syntax::ast};

impl Declaration<'_> {
    pub(in crate::hir::lower) fn iteration_constraints(&self) -> &[IterationConstraint] {
        if self.concrete() {
            return &[];
        }
        self.iteration
            .get_or_init(|| extract(self.function).into_boxed_slice())
    }
}

// Typed protocol calls establish the source -> cursor -> item relationship
// even in user declarations. Do not guess from names of generic parameters.
pub(in crate::hir::lower) struct IterationConstraint {
    pub(in crate::hir::lower) source: usize,
    pub(in crate::hir::lower) cursor: usize,
    pub(in crate::hir::lower) item: usize,
}

fn extract(f: &ast::Function) -> Vec<IterationConstraint> {
    fn binding<'a>(
        statement: &'a ast::Statement,
        hook: &str,
    ) -> Option<(&'a str, &'a str, &'a str)> {
        let ast::Statement::Let {
            pattern: ast::Pattern::Named(name, None),
            ty: Some(ty),
            value: ast::Expression::Call(call),
            failure: None,
        } = statement
        else {
            return None;
        };
        let [ast::Expression::Name(input)] = call.arguments.as_slice() else {
            return None;
        };
        if call.name.text != hook
            || call.callee.is_some()
            || !call.type_arguments.is_empty()
            || !ty.arguments.is_empty()
        {
            return None;
        }
        Some((&input.text, &name.text, &ty.name.text))
    }
    let parameter = |name: &str| {
        f.type_parameters
            .iter()
            .position(|p| p.kind.is_none() && p.name.text == name)
    };
    let mut constraints = Vec::new();
    let mut cursors = std::collections::HashMap::new();
    for statement in &f.body {
        if let Some((input, name, ty)) = binding(statement, hooks::ITER)
            && let Some(source) = f.parameters.iter().position(|p| p.name.text == input)
            && let Some(cursor) = parameter(ty)
        {
            cursors.insert(name, (source, cursor));
            continue;
        }
        if cursors.is_empty() {
            continue;
        }
        let steps = match statement {
            ast::Statement::While { body, .. } => body.as_slice(),
            other => std::slice::from_ref(other),
        };
        for step in steps {
            if let Some((receiver, _, ty)) = binding(step, hooks::NEXT)
                && let Some(&(source, cursor)) = cursors.get(receiver)
                && let Some(item) = parameter(ty)
            {
                constraints.push(IterationConstraint {
                    source,
                    cursor,
                    item,
                });
            }
        }
    }
    constraints
}
