use super::*;

fn loop_labels<'a>(
    label: Option<&'a ast::Lexeme>,
    context: &'a Lowering<'_, '_>,
) -> Result<Vec<Option<&'a str>>, String> {
    let mut labels = context.loop_labels.to_vec();
    if let Some(label) = label
        && labels.contains(&Some(label.text.as_str()))
    {
        return Err(label
            .position
            .diagnostic(context.sources, "duplicate active loop label"));
    }
    labels.push(label.map(|name| name.text.as_str()));
    Ok(labels)
}

fn jump_depth(
    context: &Lowering<'_, '_>,
    position: crate::source::Position,
    label: Option<&ast::Lexeme>,
    keyword: &str,
) -> Result<usize, String> {
    if let Some(label) = label {
        return context
            .loop_labels
            .iter()
            .rev()
            .position(|name| *name == Some(label.text.as_str()))
            .ok_or_else(|| {
                label.position.diagnostic(
                    context.sources,
                    format!("unknown loop label '{}'", label.text),
                )
            });
    }
    if context.loop_labels.is_empty() {
        return Err(position.diagnostic(
            context.sources,
            format!("'{keyword}' is only allowed inside a loop"),
        ));
    }
    Ok(0)
}

pub(super) fn lower_block<'ast>(
    block: &'ast [ast::Statement],
    bindings: &mut HashMap<&'ast str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Vec<Statement>, String> {
    lower_block_items(block, None, bindings, locals, context).map(|(items, _)| items)
}

pub(super) fn lower_block_items<'ast>(
    block: &'ast [ast::Statement],
    tail: Option<(&'ast ast::Expression, Option<Type>)>,
    bindings: &mut HashMap<&'ast str, LocalId>,
    locals: &mut Vec<Type>,
    context: &Lowering<'_, '_>,
) -> Result<(Vec<Statement>, Option<Value>), String> {
    let sources = context.sources;
    let mut declarations = block
        .iter()
        .filter_map(|stmt| match stmt {
            ast::Statement::TypeDeclaration(alias) => Some(alias),
            _ => None,
        })
        .peekable();
    let local_types;
    let nested;
    let context = if declarations.peek().is_some() {
        local_types =
            type_declarations::scope(context.types, declarations, context.records, sources)?;
        nested = Lowering {
            types: &local_types,
            ..context.clone()
        };
        &nested
    } else {
        context
    };
    let mut declared = HashMap::new();
    let mut group = lambdas::Group::reserve(block, bindings, locals, &mut declared, context)?;
    let mut statements = Vec::with_capacity(block.len());
    for statement in block {
        let lowered = match statement {
            ast::Statement::TypeDeclaration(_) => continue,
            ast::Statement::Function(function) => {
                group.lower(function, bindings, locals, &mut statements, context)?;
                continue;
            }
            ast::Statement::Match(m) => Statement::Match(matches::lower_match(
                m,
                bindings,
                locals,
                context,
                |body, scope, locals| lower_block(body, scope, locals, context),
            )?),
            ast::Statement::Block(body) => {
                statements.extend(lower_block(body, bindings, locals, context)?);
                continue;
            }
            ast::Statement::Uninitialized {
                pattern,
                annotation,
            } => {
                let ast::Pattern::Named(name, None) = pattern else {
                    return Err(pattern.position().diagnostic(
                        sources,
                        "a declaration without an initializer requires a variable name",
                    ));
                };
                check_new_binding(name, bindings, sources)?;
                let ty = annotation.as_ref().ok_or_else(|| {
                    error(
                        sources,
                        name,
                        "a declaration without an initializer requires a type annotation",
                    )
                })?;
                let local = declare(
                    name,
                    resolve_type(ty, context.types, sources)?,
                    bindings,
                    locals,
                    &mut declared,
                );
                Statement::Uninitialized {
                    can_have_hook: matches!(locals[local.0], Type::Record { .. } | Type::Enum(_)),
                    local,
                    name: name.text.clone(),
                    position: name.position,
                }
            }
            ast::Statement::Let {
                pattern,
                ty,
                value,
                failure,
            } => {
                let expected = ty
                    .as_ref()
                    .map(|ty| resolve_type(ty, context.types, sources))
                    .transpose()?;
                if failure.is_none()
                    && let ast::Pattern::Named(name, None) = pattern
                {
                    check_new_binding(name, bindings, sources)?;
                }
                let mut value = lower_expected(value, bindings, locals, context, expected.clone())?;
                if let Some(expected) = expected {
                    value.infer_vector_type(expected.clone());
                    if value.ty(locals) != expected {
                        return Err(pattern.position().diagnostic(
                            sources,
                            format!("expected {expected:?}, got {:?}", value.ty(locals)),
                        ));
                    }
                }
                let diverges = !crate::hir::value_flow(&value).next;
                if failure.is_some() || !matches!(pattern, ast::Pattern::Named(_, None)) {
                    let (test, names) =
                        patterns::match_subject(pattern, value, bindings, locals, context)?;
                    let failure = if let Some((position, failure)) = failure {
                        let block = lower_block(failure, bindings, locals, context)?;
                        if crate::hir::flow(&block).next {
                            return Err(
                                position.diagnostic(sources, "let ... else block must exit")
                            );
                        }
                        block
                    } else {
                        let Value::Matches {
                            pattern: typed,
                            subject,
                        } = &test
                        else {
                            unreachable!()
                        };
                        if !matches::irrefutable(typed, &subject.ty(locals))
                            .map_err(|e| pattern.position().diagnostic(sources, e))?
                        {
                            return Err(pattern.position().diagnostic(
                                sources,
                                "refutable declaration pattern requires else",
                            ));
                        }
                        for b in &names {
                            check_new_binding(b.name, bindings, sources)?;
                        }
                        Vec::new()
                    };
                    for binding in names {
                        let name = binding.name.text.as_str();
                        if declared.contains_key(name) {
                            return Err(error(
                                sources,
                                binding.name,
                                format!("duplicate variable '{name}'"),
                            ));
                        }
                        if diverges {
                            context.diverging_bindings.borrow_mut().push(binding.local);
                        }
                        declared.insert(name, bindings.insert(name, binding.local));
                    }
                    Statement::If {
                        condition: test,
                        then_block: Vec::new(),
                        else_block: failure,
                    }
                } else if let ast::Pattern::Named(name, None) = pattern {
                    let destination =
                        declare(name, value.ty(locals), bindings, locals, &mut declared);
                    if diverges {
                        context.diverging_bindings.borrow_mut().push(destination);
                    }
                    Statement::Assign { destination, value }
                } else {
                    return Err(pattern
                        .position()
                        .diagnostic(sources, "refutable declaration pattern requires else"));
                }
            }
            ast::Statement::Discard(ast::Expression::Assignment { target, .. }) => {
                assignment::lower(target, bindings, locals, context, &mut statements, false)?;
                continue;
            }
            ast::Statement::Discard(expr) => {
                Statement::Discard(lower_expression(expr, bindings, locals, context)?)
            }
            ast::Statement::Assign(assignment) => {
                assignment::lower(
                    assignment,
                    bindings,
                    locals,
                    context,
                    &mut statements,
                    false,
                )?;
                continue;
            }
            ast::Statement::Read(inputs) => {
                for input in inputs {
                    let (ty, existing) = if let Some(annotation) = &input.ty {
                        check_new_binding(&input.name, bindings, sources)?;
                        (resolve_type(annotation, context.types, sources)?, None)
                    } else {
                        let local = resolve(&input.name, bindings, sources)?;
                        (locals[local.0].clone(), Some(local))
                    };
                    let position = input.name.position;
                    let read = readers::lower_input(input, &ty, bindings, locals, context)?;
                    let destination = existing.unwrap_or_else(|| {
                        declare(&input.name, ty, bindings, locals, &mut declared)
                    });
                    statements.push(match read {
                        readers::Input::Call(value) => Statement::Assign { destination, value },
                        readers::Input::Tokens { reader, lengths } if lengths.is_empty() => {
                            Statement::ReadScalar {
                                reader,
                                destination,
                                position,
                            }
                        }
                        readers::Input::Tokens { reader, lengths } => Statement::ReadVector {
                            reader,
                            destination,
                            lengths,
                            position,
                        },
                    });
                }
                continue;
            }
            ast::Statement::Return {
                keyword,
                value: expression,
            } => {
                if let ReturnContext::Lambda(inferred) = &context.result {
                    let hint = inferred.borrow().clone();
                    let mut value = match expression {
                        Some(expr) => {
                            lower_expected(expr, bindings, locals, context, hint.clone())?
                        }
                        None => Value::Unit,
                    };
                    if let Some(ty) = hint {
                        value.infer_vector_type(ty.clone());
                        value = require_type(
                            value,
                            ty,
                            locals,
                            keyword.position,
                            sources,
                            "lambda return values must have the same type",
                        )?;
                    } else if crate::hir::value_flow(&value).next {
                        inferred.replace(Some(value.ty(locals)));
                    }
                    statements.push(Statement::Return(Some(value)));
                    continue;
                }
                let ReturnContext::Function(result) = context.result.clone() else {
                    return Err(error(
                        sources,
                        keyword,
                        "'return' is only allowed inside a function",
                    ));
                };
                let value = match (result, expression) {
                    (None, None) => None,
                    (Some(Type::Unit), None) => Some(Value::Unit),
                    (None, Some(expr)) => {
                        let value =
                            lower_expected(expr, bindings, locals, context, Some(Type::Unit))?;
                        if value.ty(locals) == Type::Unit {
                            statements.push(Statement::Discard(value));
                            statements.push(Statement::Return(None));
                            continue;
                        }
                        return Err(error(
                            sources,
                            keyword,
                            "this function does not return a value",
                        ));
                    }
                    (Some(_), None) => {
                        return Err(error(sources, keyword, "'return' requires a value"));
                    }
                    (Some(expected), Some(expression)) => {
                        let mut value = lower_expected(
                            expression,
                            bindings,
                            locals,
                            context,
                            Some(expected.clone()),
                        )?;
                        value.infer_vector_type(expected.clone());
                        let actual = value.ty(locals);
                        if actual != expected {
                            return Err(expression.position().diagnostic(
                                sources,
                                format!("return expects {expected:?}, got {actual:?}"),
                            ));
                        }
                        Some(value)
                    }
                };
                Statement::Return(value)
            }
            ast::Statement::Call(call) => {
                match lower_call(call, bindings, locals, context, None)? {
                    ResolvedCall::BuiltinValue(value) => Statement::Discard(value),
                    ResolvedCall::Statement(statement) => *statement,
                    ResolvedCall::Function { call, .. } => Statement::Call(call),
                }
            }
            ast::Statement::Write(expressions, mode) => Statement::Write(
                expressions
                    .iter()
                    .map(|expression| {
                        let value = lower_expression(expression, bindings, locals, context)?;
                        calls::output_value(expression, value, locals, context)
                    })
                    .collect::<Result<_, _>>()?,
                *mode,
            ),
            ast::Statement::While {
                label,
                test_after_body,
                condition,
                body,
                else_block,
            } => {
                let labels = loop_labels(label.as_ref(), context)?;
                let inner = Lowering {
                    loop_labels: &labels,
                    ..context.clone()
                };
                let mut matched = lower_test(condition, bindings, locals, &inner)?;
                let body = lower_block(
                    body,
                    matched.scope.as_mut().unwrap_or(bindings),
                    locals,
                    &inner,
                )?;
                Statement::While {
                    test_after_body: *test_after_body,
                    condition: matched.test,
                    body,
                    else_block: lower_block(else_block, bindings, locals, context)?,
                }
            }
            ast::Statement::For {
                label,
                binding,
                source,
                body,
                else_block,
            } => {
                let (iteration, element) =
                    iteration::lower(source, bindings, locals, context, &mut statements)?;
                let destination = LocalId(locals.len());
                locals.push(element);
                // The iterator expression is outside the loop, but a for-let guard
                // runs on each iteration and shares the body's jump targets.
                let labels = loop_labels(label.as_ref(), context)?;
                let inner = Lowering {
                    loop_labels: &labels,
                    ..context.clone()
                };
                let body = match binding {
                    ast::ForBinding::Name(name) => {
                        if let Some(name) = name {
                            check_new_binding(name, bindings, sources)?;
                            bindings.insert(name.text.as_str(), destination);
                        }
                        let body = lower_block(body, bindings, locals, &inner)?;
                        if let Some(name) = name {
                            bindings.remove(name.text.as_str());
                        }
                        body
                    }
                    ast::ForBinding::Pattern(pattern) => {
                        let mut matched = lower_pattern(
                            pattern,
                            Value::Local(destination, None),
                            bindings,
                            locals,
                            &inner,
                        )?;
                        let then_block = lower_block(
                            body,
                            matched.scope.as_mut().unwrap_or(bindings),
                            locals,
                            &inner,
                        )?;
                        vec![Statement::If {
                            condition: matched.test,
                            then_block,
                            else_block: Vec::new(),
                        }]
                    }
                };
                iteration.finish(
                    destination,
                    body,
                    lower_block(else_block, bindings, locals, context)?,
                )
            }
            ast::Statement::Break(position, label) => {
                Statement::Break(jump_depth(context, *position, label.as_ref(), "break")?)
            }
            ast::Statement::Continue(position, label) => {
                Statement::Continue(jump_depth(context, *position, label.as_ref(), "continue")?)
            }
            ast::Statement::If {
                condition,
                then_block,
                else_block,
            } => {
                let mut matched = lower_test(condition, bindings, locals, context)?;
                let then_block = lower_block(
                    then_block,
                    matched.scope.as_mut().unwrap_or(bindings),
                    locals,
                    context,
                )?;
                Statement::If {
                    condition: matched.test,
                    then_block,
                    else_block: lower_block(else_block, bindings, locals, context)?,
                }
            }
        };
        statements.push(lowered);
    }
    let value = tail
        .map(|(expr, hint)| lower_expected(expr, bindings, locals, context, hint))
        .transpose()?;
    for (name, previous) in declared {
        if let Some(local) = previous {
            bindings.insert(name, local);
        } else {
            bindings.remove(name);
        }
    }
    group.finish(&mut statements, locals, context);
    Ok((statements, value))
}
