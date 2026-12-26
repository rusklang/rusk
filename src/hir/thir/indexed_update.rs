use super::{Lowering, calls, generics::ArgumentType, lower_expected};
use crate::{
    hir::{Argument, Call, IndexRead, IndexedWrite, IntegerOp, LocalId, Statement, Type, Value},
    source::Position,
    syntax::ast,
};
use std::collections::HashMap;

pub(super) struct IndexedPlace<'a> {
    pub(super) site: ast::Lexeme,
    pub(super) args: [&'a ast::Expression; 3],
    pub(super) receiver: LocalId,
}

impl IndexedPlace<'_> {
    // Reuse the same key and intermediate value for both the read and
    // write, even if evaluating the rest of the path changes the owner.
    pub(super) fn read(
        &self,
        bindings: &HashMap<&str, LocalId>,
        locals: &mut Vec<Type>,
        context: &Lowering<'_, '_>,
    ) -> Result<IndexRead, String> {
        let Self {
            ref site,
            args,
            receiver,
        } = *self;
        let position = site.position;
        let name = ast::Lexeme {
            text: "index".into(),
            position: site.position,
        };
        let (getter, result) = calls::index_method(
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

        let Argument::Value(value) = &getter.arguments[1] else {
            return Err(position.diagnostic(context.sources, "index keys must be passed by value"));
        };
        let key = LocalId(locals.len());
        locals.push(value.ty(locals));
        let old = LocalId(locals.len());
        locals.push(result.clone());
        Ok(IndexRead {
            getter,
            key,
            old,
            result,
        })
    }

    pub(super) fn compound(
        self,
        (op, position): (IntegerOp, Position),
        bindings: &HashMap<&str, LocalId>,
        locals: &mut Vec<Type>,
        context: &Lowering<'_, '_>,
    ) -> Result<(IndexRead, Call), String> {
        let args = self.args;
        let read = self.read(bindings, locals, context)?;
        let IndexRead { key, old, .. } = read;
        let result = locals[old.0].clone();
        let hint = super::assignment::compound_hint(&result, op, args[2]);
        let mut rhs = lower_expected(args[2], bindings, locals, context, hint)?;
        super::expressions::infer_vector(&mut rhs, &result, args[2].position(), locals, context);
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
        Ok((read, self.setter(key, updated, locals, context)?))
    }

    pub(super) fn setter(
        self,
        key: LocalId,
        updated: Value,
        locals: &[Type],
        context: &Lowering<'_, '_>,
    ) -> Result<Call, String> {
        let Self {
            site,
            args,
            receiver,
        } = self;
        let at = site.position;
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
        )
        .map_err(|e| {
            if context.signatures.contracts.checking() {
                format!(
                    "{}\n{e}",
                    at.diagnostic(
                        context.sources,
                        "indexed update requires matching read and write types"
                    )
                )
            } else {
                e
            }
        })?;
        Ok(setter)
    }
}

impl IndexedWrite {
    pub(in crate::hir::thir) fn emit(
        mut self,
        locals: &[Type],
        context: &Lowering<'_, '_>,
        statements: &mut Vec<Statement>,
    ) -> Result<(), String> {
        let site = ast::Lexeme {
            text: "index_set".into(),
            position: self.setter.position,
        };
        let call = self
            .read
            .as_mut()
            .map_or(&mut self.setter, |read| &mut read.getter);
        freeze_position(self.vector, &mut call.arguments[1], &site, locals, context)?;
        if let Some(IndexRead {
            mut getter,
            key,
            old,
            result,
        }) = self.read
        {
            let Argument::Value(value) = &mut getter.arguments[1] else {
                unreachable!()
            };
            statements.push(Statement::Assign {
                destination: key,
                value: std::mem::replace(value, Value::Local(key, None)),
            });
            statements.push(Statement::Assign {
                destination: old,
                value: Value::Call {
                    call: getter,
                    result,
                },
            });
        }
        statements.extend(self.inner);
        if let Some(local) = self.result {
            // Capture a trait setter's value at its original argument position.
            // Native assignments capture the result at the final place instead.
            let Some(Argument::Value(value)) = self.setter.arguments.last_mut() else {
                unreachable!()
            };
            *value = Value::WithLocal {
                local,
                value: Box::new(std::mem::replace(value, Value::Unit)),
                body: Box::new(Value::Local(local, None)),
            };
        }
        statements.push(Statement::Call(self.setter));
        Ok(())
    }
}

// IndexSet is also implemented by dictionaries and by user code. Only the
// positional implementations supplied by the library interpret negative keys.
fn freeze_position(
    receiver: LocalId,
    key: &mut Argument,
    site: &ast::Lexeme,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<(), String> {
    let Argument::Value(raw) = key else {
        return Ok(());
    };
    if matches!(raw, Value::Int(n) if *n >= 0) || raw.ty(locals) != Type::Int {
        return Ok(());
    }
    let ty = &locals[receiver.0];
    let Type::Record { definition, .. } = ty else {
        return Ok(());
    };
    use crate::hooks::RecordHook;
    if !matches!(
        definition.hook(context.sources),
        Some(RecordHook::Array | RecordHook::StaticArray | RecordHook::Positional)
    ) {
        return Ok(());
    }
    let name = ast::Lexeme {
        text: "len".into(),
        position: site.position,
    };
    let args = [ArgumentType::known(ty.clone())];
    let sig = context
        .signatures
        .trait_method("HasLen", true, &name, &args, context.sources)?
        .ok_or_else(|| {
            super::error(
                context.sources,
                site,
                format!("missing HasLen::len for {ty:?}"),
            )
        })?;
    let length = Value::Call {
        call: Call {
            position: site.position,
            receiver: None,
            function: sig.id,
            arguments: vec![Argument::Value(Value::Local(receiver, None))],
        },
        result: Type::Int,
    };
    *raw = Value::NormalizedIndex {
        index: Box::new(std::mem::replace(raw, Value::Unit)),
        length: Box::new(length),
    };
    Ok(())
}
