use super::*;

pub(super) fn bind_call(
    expression: &ast::Call,
    signature: &Signature,
    lowered: impl IntoIterator<Item = Value>,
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

pub(in crate::hir::thir) fn bind_arguments<'a>(
    name: &ast::Lexeme,
    arguments: impl ExactSizeIterator<Item = &'a ast::Expression>,
    signature: &Signature,
    lowered: impl IntoIterator<Item = Value>,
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
        if !context.compatible(argument.position(), expected, &actual) {
            return Err(diagnostics::argument_mismatch(
                argument, name, index, expected, &actual, sources,
            ));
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

pub(in crate::hir::thir) fn reference_argument(
    argument: &ast::Expression,
    value: &Value,
    name: &str,
    index: usize,
    references: &mut HashSet<LocalId>,
    sources: &SourceFiles,
) -> Result<LocalId, String> {
    let variable = if let ast::Expression::Name(n) = argument {
        Some(n)
    } else {
        None
    };
    reference(
        (argument.position(), variable),
        value,
        name,
        index,
        references,
        sources,
    )
}

pub(in crate::hir::thir) fn reference(
    (position, variable): (crate::source::Position, Option<&ast::Lexeme>),
    value: &Value,
    name: &str,
    index: usize,
    references: &mut HashSet<LocalId>,
    sources: &SourceFiles,
) -> Result<LocalId, String> {
    let (Some(variable), Value::Local(local, _)) = (variable, value) else {
        return Err(position.diagnostic(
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

// The base name and projection positions distinguish writable paths from
// temporaries. In a template an index can turn into either a tuple field
// or a vector index, so validate the path against the final typed operands.
pub(in crate::hir::thir) struct SequenceSite {
    name: Option<ast::Lexeme>,
    steps: Vec<crate::source::Position>,
    position: crate::source::Position,
}

impl SequenceSite {
    pub(in crate::hir::thir) fn new(mut target: &ast::Expression) -> Self {
        let position = target.position();
        let mut steps = Vec::new();
        let name = loop {
            let parent = match target {
                ast::Expression::Name(name) => break Some(name.clone()),
                ast::Expression::Field { receiver, .. } => receiver,
                ast::Expression::Index { vector, .. } => vector,
                _ => break None,
            };
            steps.push(target.position());
            target = parent;
        };
        Self {
            name,
            steps,
            position,
        }
    }

    pub(in crate::hir::thir) fn target(
        &self,
        mut value: Value,
        locals: &[Type],
        sources: &SourceFiles,
        allow_string: bool,
    ) -> Result<crate::hir::SequenceTarget, String> {
        let message = if allow_string {
            "expected a vector or Str variable"
        } else {
            "expected a vector variable"
        };
        let invalid = || self.position.diagnostic(sources, message);
        let name = self.name.as_ref().ok_or_else(invalid)?;
        let ty = value.ty(locals);
        if !(matches!(ty, Type::Vector(_)) || allow_string && ty == Type::Str) {
            return Err(invalid());
        }
        let mut path = Vec::with_capacity(self.steps.len());
        for &at in &self.steps {
            value = match value {
                Value::Field {
                    receiver,
                    index,
                    ty,
                } => {
                    super::super::records::mutable_fields(&receiver.ty(locals), at, sources)?;
                    path.push(crate::hir::Projection::Field { index, ty });
                    *receiver
                }
                Value::Index {
                    vector,
                    index,
                    position,
                    ..
                } => {
                    path.push(crate::hir::Projection::Index(position, *index));
                    *vector
                }
                _ => return Err(invalid()),
            };
        }
        let root = match value {
            Value::Local(id, _) => id,
            // A captured name is a field of the callable environment.
            Value::Field { receiver, .. } if matches!(*receiver, Value::Local(LocalId(0), _)) => {
                return Err(error(
                    sources,
                    name,
                    format!("captured variable '{}' is read-only", name.text),
                ));
            }
            _ => return Err(invalid()),
        };
        path.reverse();
        Ok(crate::hir::SequenceTarget { root, path, ty })
    }
}
