use super::*;

pub(super) fn lower_condition(
    condition: &ast::Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    truth(
        lower_expression(condition, bindings, locals, context)?,
        locals,
        condition,
        context,
    )
}

// A diverging operand still performs its effects, but supplies no value
// from which to select a conversion overload.
fn diverging_bool(value: Value) -> Value {
    Value::Block {
        statements: vec![Statement::Discard(value)],
        tail: Box::new(Value::Unreachable(Type::Bool)),
    }
}

pub(super) fn truth(
    value: Value,
    locals: &[Type],
    expression: &ast::Expression,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let site = ast::Lexeme {
        text: "condition".into(),
        position: expression.position(),
    };
    condition(value, locals, &site, false, context)
}

pub(super) fn negate(
    value: Value,
    locals: &[Type],
    operator: &ast::Lexeme,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    condition(value, locals, operator, true, context)
}

fn condition(
    value: Value,
    locals: &[Type],
    site: &ast::Lexeme,
    negate: bool,
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    if !crate::hir::value_flow(&value).next {
        return Ok(diverging_bool(value));
    }
    let ty = value.ty(locals);
    if ty.delayed() {
        let function = context
            .signatures
            .defer(calls::callable::Deferred::Condition {
                site: site.clone(),
                ty,
                negate,
            });
        let result = if negate {
            context.signatures.contracts.result_slot(function, site)
        } else {
            Type::Bool
        };

        return Ok(Value::Call {
            call: crate::hir::Call {
                position: site.position,
                receiver: None,
                function,
                arguments: vec![crate::hir::Argument::Value(value)],
            },
            result,
        });
    }
    Ok(Predicate::select(&ty, site, negate, context)?.apply(value))
}

pub(super) struct Predicate {
    conversion: Conversion,
    invert: bool,
}
enum Conversion {
    Bool,
    Scalar(Type),
    Length,
    Hook(crate::hir::FunctionId, Type, crate::source::Position),
}

impl Predicate {
    pub(super) fn result(&self) -> Type {
        match &self.conversion {
            Conversion::Hook(_, result, _) if !self.invert => result.clone(),
            _ => Type::Bool,
        }
    }

    pub(super) fn select(
        ty: &Type,
        site: &ast::Lexeme,
        negate: bool,
        context: &Lowering<'_, '_>,
    ) -> Result<Self, String> {
        let conversion = match ty {
            Type::Bool => Conversion::Bool,
            Type::Int | Type::Int128 | Type::Char => Conversion::Scalar(ty.clone()),
            Type::Vector(_) | Type::Option(_) | Type::Str => Conversion::Length,
            _ => {
                let contracts = &context.signatures.contracts;
                let sources = context.sources;
                let hook = |provider: &str, method: &str| -> Result<Conversion, String> {
                    contracts.require(provider, ty, site, sources)?;
                    let name = ast::Lexeme {
                        text: method.into(),
                        position: site.position,
                    };
                    let args = [generics::ArgumentType::known(ty.clone())];
                    let sig = context
                        .signatures
                        .trait_method(provider, true, &name, &args, sources)?
                        .ok_or_else(|| {
                            error(sources, site, format!("missing {provider}::{method}"))
                        })?;
                    let result = sig
                        .result
                        .clone()
                        .ok_or_else(|| error(sources, site, "condition requires a value"))?;
                    Ok(Conversion::Hook(sig.id, result, site.position))
                };
                let truth = || {
                    hook("Truth", "truth").map_err(|why| {
                        format!(
                            "{why}\n{}",
                            error(sources, site, format!("no truth conversion for {ty:?}"))
                        )
                    })
                };
                if negate {
                    match hook("Not", "not") {
                        Ok(conversion) => {
                            return Ok(Self {
                                conversion,
                                invert: false,
                            });
                        }
                        Err(why) => truth().map_err(|e| format!("{why}\n{e}"))?,
                    }
                } else {
                    truth()?
                }
            }
        };
        Ok(Self {
            conversion,
            invert: negate,
        })
    }

    pub(super) fn apply(&self, value: Value) -> Value {
        let condition = match &self.conversion {
            Conversion::Bool => value,
            Conversion::Scalar(ty) => match value {
                Value::Int(n) => Value::Bool(n != 0),
                Value::Int128(n) => Value::Bool(n != 0),
                Value::Char(c) => Value::Bool(c != 0),
                _ => nonzero(
                    value,
                    match ty {
                        Type::Int => Value::Int(0),
                        Type::Int128 => Value::Int128(0),
                        Type::Char => Value::Char(0),
                        _ => unreachable!(),
                    },
                ),
            },
            Conversion::Length => nonzero(Value::Length(Box::new(value)), Value::Int(0)),
            Conversion::Hook(id, result, position) => Value::Call {
                call: crate::hir::Call {
                    position: *position,
                    receiver: None,
                    function: *id,
                    arguments: vec![crate::hir::Argument::Value(value)],
                },
                result: result.clone(),
            },
        };
        if !self.invert {
            return condition;
        }
        if let Value::Bool(b) = condition {
            return Value::Bool(!b);
        }
        Value::If {
            condition: Box::new(condition),
            then_value: Box::new(Value::Bool(false)),
            else_value: Box::new(Value::Bool(true)),
            result: Type::Bool,
        }
    }
}

fn nonzero(value: Value, zero: Value) -> Value {
    Value::Compare {
        op: crate::hir::Relation::Native(ComparisonOp::NotEqual),
        rest: Vec::new(),
        left: Box::new(value),
        right: Box::new(zero),
    }
}
