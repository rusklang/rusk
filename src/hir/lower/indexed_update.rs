use super::{Lowering, calls, lower_expression};
use crate::{
    hir::{Argument, Call, IntegerOp, LocalId, Statement, Type, Value},
    source::Position,
    syntax::ast,
};
use std::collections::HashMap;

pub(super) struct IndexedUpdate<'a> {
    pub(super) site: ast::Lexeme,
    pub(super) args: [&'a ast::Expression; 3],
    pub(super) receiver: LocalId,
    pub(super) op: IntegerOp,
    pub(super) position: Position,
}

impl IndexedUpdate<'_> {
    pub(super) fn lower(
        self,
        bindings: &HashMap<&str, LocalId>,
        locals: &mut Vec<Type>,
        context: &Lowering<'_, '_>,
        statements: &mut Vec<Statement>,
    ) -> Result<Call, String> {
        let Self {
            site,
            args,
            receiver,
            op,
            position,
        } = self;
        let name = ast::Lexeme {
            text: "index".into(),
            position: site.position,
        };
        let (mut getter, result) = calls::index_method(
            name,
            [args[0], args[1]],
            Value::Local(receiver, None),
            bindings,
            locals,
            context,
            None,
        )?;
        let result = result
            .ok_or_else(|| position.diagnostic(context.sources, "'index' must return a value"))?;

        // Evaluate the key and getter before the RHS, even when the RHS changes
        // the receiver or the variable originally used as the key.
        let mut rhs = lower_expression(args[2], bindings, locals, context)?;
        if rhs.may_write(receiver) {
            freeze_position(
                receiver,
                &mut getter.arguments[1],
                &site,
                args[0],
                locals,
                context,
            )?;
        }
        let Argument::Value(value) = &mut getter.arguments[1] else {
            return Err(position.diagnostic(context.sources, "index keys must be passed by value"));
        };
        let key = LocalId(locals.len());
        locals.push(value.ty(locals));
        statements.push(Statement::Assign {
            destination: key,
            value: std::mem::replace(value, Value::Local(key, None)),
        });
        let old = LocalId(locals.len());
        locals.push(result.clone());
        statements.push(Statement::Assign {
            destination: old,
            value: Value::Call {
                call: getter,
                result: result.clone(),
            },
        });
        rhs.infer_vector_type(result.clone());
        let updated = if calls::builtin_update(op, &result, &rhs, locals, context) {
            Value::Binary {
                op,
                position,
                result,
                left: Box::new(Value::Local(old, None)),
                right: Box::new(rhs),
            }
        } else {
            calls::compound_hook(
                (op, position),
                (args[0], args[2]),
                (old, rhs),
                locals,
                context,
            )?
        };
        let (setter, _) = calls::bind_index_method(
            site,
            args,
            vec![
                Value::Local(receiver, None),
                Value::Local(key, None),
                updated,
            ],
            locals,
            context,
            None,
        )?;
        Ok(setter)
    }
}

// Positional library setters normally normalize their own keys. When the
// RHS can replace the receiver, freeze the position before evaluating it.
// Dictionary keys and user-defined integer keys are never offsets.
pub(super) fn freeze_position(
    receiver: LocalId,
    key: &mut Argument,
    site: &ast::Lexeme,
    expression: &ast::Expression,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<(), String> {
    let Type::Record { definition, .. } = &locals[receiver.0] else {
        return Ok(());
    };
    if !context
        .sources
        .is_standard_definition(definition.position.file)
        || !matches!(
            definition.name.as_str(),
            "Array"
                | "StaticArray"
                | "SparseArray"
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
                | "LazyFoldableDynamicSequence"
        )
    {
        return Ok(());
    }
    let Argument::Value(raw) = key else {
        return Ok(());
    };
    if raw.ty(locals) != Type::Int {
        return Ok(());
    }
    let length = calls::trait_operator(
        ("HasLen", "len"),
        site,
        [expression],
        [Value::Local(receiver, None)],
        locals,
        context,
    )?;
    *raw = Value::CheckedIndex {
        index: Box::new(std::mem::replace(raw, Value::Unit)),
        length: Box::new(length),
        position: site.position,
    };
    Ok(())
}
