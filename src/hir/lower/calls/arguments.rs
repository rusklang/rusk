use super::*;

pub(super) fn bind_call(
    expression: &ast::Call,
    signature: &Signature,
    lowered: Vec<Value>,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<ResolvedCall, String> {
    Ok(ResolvedCall::Function {
        call: bind_arguments(
            &expression.name,
            expression.arguments.iter(),
            signature,
            lowered,
            locals,
            context,
        )?,
        result: signature.result.clone(),
    })
}

pub(in crate::hir::lower) fn bind_arguments<'a>(
    name: &ast::Lexeme,
    arguments: impl ExactSizeIterator<Item = &'a ast::Expression>,
    signature: &Signature,
    lowered: Vec<Value>,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Call, String> {
    let sources = context.sources;
    if arguments.len() != signature.parameters.len() {
        return Err(error(
            sources,
            name,
            format!(
                "'{}' expects {} arguments, got {}",
                name.text,
                signature.parameters.len(),
                arguments.len()
            ),
        ));
    }
    let mut values = Vec::with_capacity(arguments.len());
    let mut references = HashSet::new();
    for (index, ((argument, mut value), (expected, by_ref))) in arguments
        .zip(lowered)
        .zip(&signature.parameters)
        .enumerate()
    {
        value.infer_vector_type(expected.clone());
        let actual = value.ty(locals);
        if &actual != expected {
            let mut diagnostic = argument.position().diagnostic(
                sources,
                format!(
                    "argument {} of '{}' expects {expected:?}, got {actual:?}",
                    index + 1,
                    name.text
                ),
            );
            if let (
                Type::Record {
                    definition: expected,
                    ..
                },
                Type::Record {
                    definition: actual, ..
                },
            ) = (expected, &actual)
                && expected.name == actual.name
                && expected.id != actual.id
            {
                diagnostic.push_str(&format!(
                    "\n{}\n{}",
                    expected
                        .position
                        .diagnostic(sources, "expected struct declared here"),
                    actual
                        .position
                        .diagnostic(sources, "argument struct declared here")
                ));
            }
            return Err(diagnostic);
        }
        if *by_ref {
            // Bundled adapters may delegate their sole mutable receiver to a
            // direct record field. Its owner cannot also be passed by ref.
            if context.standard_library
                && index == 0
                && signature
                    .parameters
                    .iter()
                    .skip(1)
                    .all(|(_, by_ref)| !by_ref)
                && matches!(argument, ast::Expression::Field { .. })
                && let Value::Field {
                    receiver,
                    index,
                    ty,
                } = &value
                && let Value::Local(root, _) = **receiver
            {
                super::super::records::mutable_fields(
                    &locals[root.0],
                    argument.position(),
                    sources,
                )?;
                values.push(Argument::FieldRef {
                    root,
                    index: *index,
                    ty: ty.clone(),
                });
                continue;
            }
            let local = reference_argument(
                argument,
                &value,
                &name.text,
                index,
                &mut references,
                sources,
            )?;
            values.push(Argument::Ref(local));
        } else {
            values.push(Argument::Value(value));
        }
    }
    Ok(Call {
        position: name.position,
        receiver: None,
        function: signature.id,
        arguments: values,
    })
}

pub(in crate::hir::lower) fn reference_argument(
    argument: &ast::Expression,
    value: &Value,
    name: &str,
    index: usize,
    references: &mut HashSet<LocalId>,
    sources: &SourceFiles,
) -> Result<LocalId, String> {
    let (ast::Expression::Name(variable), Value::Local(local, _)) = (argument, value) else {
        return Err(argument.position().diagnostic(
            sources,
            format!(
                "argument {} of '{}' must be a variable for a 'ref' parameter",
                index + 1,
                name
            ),
        ));
    };
    if !references.insert(*local) {
        return Err(error(
            sources,
            variable,
            format!(
                "variable '{}' is passed by ref more than once in this call",
                variable.text
            ),
        ));
    }
    Ok(*local)
}

pub(in crate::hir::lower) fn sequence_target(
    target: &ast::Expression,
    mut value: Value,
    locals: &[Type],
    context: &Lowering<'_, '_>,
    allow_string: bool,
) -> Result<crate::hir::SequenceTarget, String> {
    let message = if allow_string {
        "expected a vector or Str variable"
    } else {
        "expected a vector variable"
    };
    let invalid = || target.position().diagnostic(context.sources, message);
    let ty = value.ty(locals);
    if !(matches!(ty, Type::Vector(_)) || allow_string && ty == Type::Str) {
        return Err(invalid());
    }
    let mut path = Vec::new();
    let mut syntax = target;
    let root = loop {
        match (syntax, value) {
            // A captured name is a field of the callable environment. Walk
            // nested projections back to that name before reporting the write.
            (ast::Expression::Name(name), Value::Field { receiver, .. })
                if context.captures.is_some()
                    && matches!(*receiver, Value::Local(LocalId(0), _)) =>
            {
                return Err(error(
                    context.sources,
                    name,
                    format!("captured variable '{}' is read-only", name.text),
                ));
            }
            (ast::Expression::Name(_), Value::Local(id, _)) => break id,
            (
                ast::Expression::Field {
                    receiver: parent, ..
                }
                | ast::Expression::Index { vector: parent, .. },
                Value::Field {
                    receiver,
                    index,
                    ty,
                },
            ) => {
                super::super::records::mutable_fields(
                    &receiver.ty(locals),
                    syntax.position(),
                    context.sources,
                )?;
                path.push(crate::hir::Projection::Field { index, ty });
                syntax = parent;
                value = *receiver;
            }
            (
                ast::Expression::Index { vector: parent, .. },
                Value::Index {
                    vector,
                    index,
                    position,
                    ..
                },
            ) => {
                path.push(crate::hir::Projection::Index(position, *index));
                syntax = parent;
                value = *vector;
            }
            _ => return Err(invalid()),
        }
    };
    path.reverse();
    Ok(crate::hir::SequenceTarget { root, path, ty })
}
