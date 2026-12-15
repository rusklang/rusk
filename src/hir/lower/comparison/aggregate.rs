//! Lower implicit equality through the same overloads as a source-level ==.
//! The backends cannot infer a field's logical equality from its storage.
use super::{ComparisonOp, Lowering, Type, Value, ast, resolve};
use crate::{
    hir::{Function, LocalId, Match, MatchArm, Pattern, Statement},
    source::Position,
    types::RecordAccess,
};

pub(super) fn derived(ty: &Type) -> bool {
    match ty {
        Type::Option(_) => true,
        Type::Record { definition, .. } => definition.access == RecordAccess::Public,
        _ => false,
    }
}

pub(super) fn native(ty: &Type) -> bool {
    // Buckets, insertion order and unused slots are not a hash collection's value.
    !matches!(ty, Type::Unit)
        && !matches!(ty, Type::Record { definition, .. }
            if definition.access == RecordAccess::Private && matches!(definition.name.as_str(), "Dict" | "Set"))
}

fn local(index: usize) -> Value {
    Value::Local(LocalId(index), None)
}

fn arm(pattern: Pattern, body: Value) -> MatchArm<Value> {
    MatchArm {
        pattern,
        guard: None,
        body,
    }
}

fn branch(index: usize, arms: Vec<MatchArm<Value>>) -> Value {
    Value::Match {
        branches: Match {
            subject: Box::new(local(index)),
            arms,
        },
        result: Type::Bool,
    }
}

pub(in crate::hir::lower) fn derive(
    ty: Type,
    site: Position,
    context: &Lowering<'_, '_>,
) -> Result<Function, String> {
    let operator = ast::Lexeme {
        text: "==".into(),
        position: site,
    };
    let compare = |field: &Type, left: Value, right: Value| -> Result<Value, String> {
        Ok(Value::Compare {
            op: resolve(
                ComparisonOp::Equal,
                &operator,
                [field.clone(), field.clone()],
                None,
                context,
            )?,
            left: Box::new(left),
            right: Box::new(right),
            rest: Vec::new(),
        })
    };
    let mut locals = vec![ty.clone(), ty.clone()];
    let mut statements = Vec::new();
    let mut payload = |element: &Type, variant: Option<usize>| -> Result<MatchArm<Value>, String> {
        let bind = |id| {
            let inner = Box::new(Pattern::Bind(LocalId(id)));
            match variant {
                Some(index) => Pattern::Variant {
                    index,
                    element: element.clone(),
                    inner,
                },
                None => Pattern::Some(inner),
            }
        };
        let id = locals.len();
        locals.extend([element.clone(), element.clone()]);
        let same = compare(element, local(id), local(id + 1))?;
        Ok(arm(
            bind(id),
            branch(
                1,
                vec![
                    arm(bind(id + 1), same),
                    arm(Pattern::Wildcard, Value::Bool(false)),
                ],
            ),
        ))
    };
    let result = match &ty {
        Type::Option(element) => branch(
            0,
            vec![
                arm(
                    Pattern::None,
                    Value::Matches {
                        subject: Box::new(local(1)),
                        pattern: Pattern::None,
                    },
                ),
                payload(element, None)?,
            ],
        ),
        Type::Record {
            definition,
            arguments,
        } => {
            let bindings: Vec<_> = arguments.iter().cloned().map(Some).collect();
            let fields: Vec<_> = context.records.borrow()[definition.id]
                .iter()
                .map(|(_, field)| field.substitute(&bindings).expect("concrete field"))
                .collect();
            if definition.variants.is_empty() {
                for (index, field) in fields.iter().enumerate() {
                    let get = |id| Value::Field {
                        receiver: Box::new(local(id)),
                        index,
                        ty: field.clone(),
                    };
                    statements.push(Statement::If {
                        condition: compare(field, get(0), get(1))?,
                        then_block: Vec::new(),
                        else_block: vec![Statement::Return(Some(Value::Bool(false)))],
                    });
                }
                Value::Bool(true)
            } else {
                let mut arms = Vec::new();
                for (index, field) in fields.iter().enumerate() {
                    let element = field.option_element().expect("variant payload");
                    if definition.variants[index].1 == 0 {
                        let tag = || Pattern::Variant {
                            index,
                            element: element.clone(),
                            inner: Box::new(Pattern::Wildcard),
                        };
                        arms.push(arm(
                            tag(),
                            Value::Matches {
                                subject: Box::new(local(1)),
                                pattern: tag(),
                            },
                        ));
                    } else {
                        arms.push(payload(&element, Some(index))?);
                    }
                }
                branch(0, arms)
            }
        }
        _ => unreachable!("expected a record or Option"),
    };
    statements.push(Statement::Return(Some(result)));
    Ok(Function {
        track_caller: false,
        locals,
        ref_parameters: vec![false, false],
        result: Some(Type::Bool),
        statements,
    })
}
