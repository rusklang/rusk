//! Built-in fallback after user overload and constructor lookup.
mod conversion;
mod intrinsics;

use super::*;

pub(in crate::hir::thir) fn is_sequence_builtin(name: &str) -> bool {
    matches!(
        name,
        "contains" | "len" | "is_empty" | "push" | "push_back" | "pop" | "pop_back"
    )
}

pub(in crate::hir::thir) fn string_search(name: &str, receiver: Option<&Type>) -> bool {
    name == "contains" && receiver == Some(&Type::Str)
}

pub(super) struct CallTypes<'a> {
    pub(super) explicit: &'a [GenericArgument],
    pub(super) arguments: &'a [ArgumentType],
    pub(super) expected: Option<Type>,
    pub(super) element_hint: Option<Type>,
}

pub(super) fn resolve(
    expression: &ast::Call,
    types: CallTypes<'_>,
    mut values: Vec<Value>,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<ResolvedCall, String> {
    let ast::Call {
        name, arguments, ..
    } = expression;
    let sources = context.sources;
    let CallTypes {
        explicit,
        arguments: argument_types,
        expected,
        element_hint,
    } = types;
    let no_match = |message| {
        diagnostics::no_match(
            expression,
            argument_types,
            explicit,
            expected.as_ref(),
            context,
            message,
        )
    };
    let option_constructor = super::super::coalescing::is_constructor(&name.text);
    if !expression.keywords.is_empty() {
        return Err(no_match(format!(
            "no matching overload of '{}' for named arguments",
            name.text
        )));
    }
    if values.is_empty()
        && let Some(ty) = super::super::records::record_type(name, explicit, context)?
        && let Type::Record { definition, .. } = &ty
    {
        if !context.records.borrow()[definition.id].is_empty() {
            return Err(error(
                sources,
                name,
                format!("no zero-argument constructor for {ty:?}"),
            ));
        }
        return Ok(ResolvedCall::BuiltinValue(Value::Record {
            ty,
            fields: Vec::new(),
        }));
    }
    // Built-in type constructors and sequence methods take only type arguments.
    let explicit = explicit
        .iter()
        .map(|a| {
            a.ty().cloned().ok_or_else(|| {
                error(
                    sources,
                    name,
                    format!(
                        "no matching specialization of '{}'; expected a type argument",
                        name.text
                    ),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    if option_constructor {
        if explicit.len() > 1 || arguments.len() != usize::from(name.text == "Some") {
            return Err(error(
                sources,
                name,
                format!("invalid arguments to '{}'", name.text),
            ));
        }
        let mut value = values.pop();
        let element = element_hint
            .or_else(|| value.as_ref().map(|v| v.ty(locals)))
            .or_else(|| {
                if matches!(name.text.as_str(), "None" | "Option")
                    && let Some(ty) = expected.as_ref().filter(|ty| ty.delayed())
                {
                    Some(context.component(name, ty, callable::Component::Element))
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                error(
                    sources,
                    name,
                    format!("cannot infer the element type of {}", name.text),
                )
            })?;
        if let Some(value) = &mut value {
            value.infer_vector_type(element.clone());
            if value.ty(locals) != element {
                return Err(error(
                    sources,
                    name,
                    format!(
                        "expected {element:?}; '{}' expects {element:?}, got {:?}",
                        name.text,
                        value.ty(locals)
                    ),
                ));
            }
        }
        let position = name.position;
        let result = if name.text == "try_read" {
            let reader = super::super::readers::resolve(&element, position, context)?;
            Value::TryRead {
                element,
                position,
                reader,
            }
        } else {
            Value::Optional {
                element,
                value: value.map(Box::new),
                position,
            }
        };
        return Ok(ResolvedCall::BuiltinValue(result));
    }
    if OptionOperation::named(&name.text).is_some() && (explicit.len() > 1 || values.len() != 1) {
        return Err(error(
            sources,
            name,
            format!("invalid arguments to '{}'", name.text),
        ));
    }
    if let Some(operation) = OptionOperation::named(&name.text)
        && values.len() == 1
        && let Some(element) = values[0].ty(locals).option_element()
    {
        if !explicit.is_empty() && explicit.as_slice() != std::slice::from_ref(&element) {
            return Err(error(
                sources,
                name,
                format!(
                    "expected Option<{:?}>; '{}' expects {:?}, got {element:?}",
                    explicit[0], name.text, explicit[0]
                ),
            ));
        }
        let result = operation.lower(name.position, values.pop().unwrap(), element);
        return Ok(ResolvedCall::BuiltinValue(result));
    }
    if context.signatures.contracts.checking()
        && OptionOperation::named(&name.text).is_some()
        && values.len() == 1
    {
        return Err(error(
            sources,
            name,
            format!(
                "{}expected Option, got {:?}",
                match name.text.as_str() {
                    crate::hooks::UNWRAP => "operator '?!': ",
                    crate::hooks::COALESCE_TEST | crate::hooks::COALESCE_VALUE => "operator '??': ",
                    _ => "",
                },
                values[0].ty(locals)
            ),
        ));
    }
    if !explicit.is_empty() {
        // Vector membership is a library operation with a PartialEq bound.
        // Never let a rejected specialization fall through to raw equality.
        let is_vec_builtin = name.text != "contains" && is_sequence_builtin(&name.text);
        if let ([element], Some(first), true) =
            (explicit.as_slice(), values.first_mut(), is_vec_builtin)
        {
            let vector = Type::vector_of(element.clone());
            first.infer_vector_type(vector.clone());
            if first.ty(locals) != vector {
                return Err(error(
                    sources,
                    name,
                    format!(
                        "expected {vector:?} for '{}'; element expects {element:?}, got {:?}",
                        name.text,
                        first
                            .ty(locals)
                            .sequence_element()
                            .unwrap_or_else(|| first.ty(locals))
                    ),
                ));
            }
        } else {
            return Err(no_match(format!(
                "no matching specialization of '{}'",
                name.text
            )));
        }
    }
    let builtin = match context
        .types
        .get(name.text.as_str())
        .and_then(super::super::generics::TypeBinding::parameter)
    {
        Some(ty) if arguments.len() == 1 => {
            return conversion::via_into(ty, expression, values.pop().unwrap(), locals, context)
                .map(ResolvedCall::BuiltinValue);
        }
        Some(Type::Rigid(_)) if arguments.is_empty() => {
            let ty = &name.text;
            return Err(error(
                sources,
                name,
                format!(
                    "cannot construct type parameter '{ty}' with {ty}(); use {ty}::default() with {ty}: Default"
                ),
            ));
        }
        Some(Type::Int) => "Int",
        Some(Type::Int128) => "Int128",
        Some(Type::Float) => "Float",
        Some(Type::Char) => "Char",
        Some(Type::Bool) => "Bool",
        Some(Type::Str) => "Str",
        Some(Type::Option(child)) if arguments.is_empty() => {
            return Ok(ResolvedCall::BuiltinValue(Value::Optional {
                element: child.as_ref().clone(),
                value: None,
                position: name.position,
            }));
        }
        Some(ty @ Type::Vector(_)) if arguments.is_empty() => {
            return Ok(ResolvedCall::BuiltinValue(Value::Vector {
                ty: ty.clone(),
                position: name.position,
                elements: Vec::new(),
                inferable: false,
            }));
        }
        _ => name.text.as_str(),
    };
    // A user declaration may extend a built-in with different argument types.
    // Consume each lowered expression only after selecting its implementation.
    let mut lowered = values.into_iter();
    if matches!(name.text.as_str(), "len" | "is_empty") {
        let [argument] = arguments.as_slice() else {
            return Err(error(
                sources,
                name,
                format!("'{}' expects one argument", name.text),
            ));
        };
        let value = lowered.next().expect("arity checked");
        if value.ty(locals).sequence_element().is_none() {
            return Err(argument
                .position()
                .diagnostic(sources, format!("'{}' expects a vector or Str", name.text)));
        }
        let result = length(value, name.text == "is_empty");
        return Ok(ResolvedCall::BuiltinValue(result));
    }
    if context.standard_library
        && let Some(value) = intrinsics::lower(builtin, expression, &mut lowered, locals, context)?
    {
        return Ok(ResolvedCall::BuiltinValue(value));
    }
    match (builtin, arguments.as_slice()) {
        ("contains", [sequence, needle]) => {
            let collection = lowered.next().expect("arity checked");
            let sought = lowered.next().expect("arity checked");
            if collection.ty(locals) != Type::Str {
                return Err(sequence.position().diagnostic(
                    sources, "no matching 'contains' overload; sequence search requires Sequence<Item = T> and T: PartialEq",
                ));
            }
            if !matches!(sought.ty(locals), Type::Char | Type::Str) {
                return Err(needle.position().diagnostic(
                    sources,
                    if context.signatures.contracts.checking() {
                        format!(
                            "string search expects Char or Str, got {:?}",
                            sought.ty(locals)
                        )
                    } else {
                        "string search expects Char or Str".into()
                    },
                ));
            }
            return Ok(ResolvedCall::BuiltinValue(Value::Contains {
                sequence: Box::new(collection),
                needle: Box::new(sought),
            }));
        }
        ("contains", _) => {
            let reason = if context.signatures.contracts.checking() {
                "'contains' expects 2 positional arguments"
            } else {
                "'contains' expects two arguments"
            };
            return Err(error(sources, name, reason));
        }
        ("assert", [argument]) => {
            let value = lowered.next().expect("arity checked");
            let condition = require_type(
                value,
                Type::Bool,
                locals,
                argument.position(),
                context,
                "'assert' expects Bool",
            )?;
            return Ok(ResolvedCall::Statement(Box::new(
                super::super::Statement::Assert(
                    condition,
                    name.position,
                    "assertion failed".into(),
                ),
            )));
        }
        ("assert", _) => return Err(error(sources, name, "'assert' expects one argument")),
        ("read_line", []) => {
            return Ok(ResolvedCall::BuiltinValue(Value::ReadLine(name.position)));
        }
        ("read_line", _) => {
            return Err(error(sources, name, "'read_line' expects no arguments"));
        }
        ("Float" | "Int128" | "Int" | "Char" | "Bool" | "Str", _) => {
            return conversion::lower(builtin, expression, lowered, locals, context)
                .map(ResolvedCall::BuiltinValue);
        }
        ("push" | "push_back", [target, value]) => {
            let vector =
                SequenceSite::new(target).target(lowered.next().unwrap(), locals, sources, true)?;
            let ty = vector
                .ty
                .sequence_element()
                .expect("validated sequence target");
            let mut lowered = lowered.next().expect("arity checked");
            lowered.infer_vector_type(ty.clone());
            let value = require_type(
                lowered,
                ty.clone(),
                locals,
                value.position(),
                context,
                &format!("expected {ty:?}"),
            )?;
            return Ok(ResolvedCall::Statement(Box::new(
                super::super::Statement::Push {
                    vector,
                    value,
                    position: name.position,
                },
            )));
        }
        ("pop" | "pop_back", [target]) => {
            let vector = SequenceSite::new(target).target(
                lowered.next().unwrap(),
                locals,
                sources,
                false,
            )?;
            return Ok(ResolvedCall::BuiltinValue(Value::Pop {
                vector,
                position: name.position,
            }));
        }
        ("push" | "push_back", _) => {
            return Err(error(
                sources,
                name,
                format!("'{}' expects two arguments", name.text),
            ));
        }
        ("pop" | "pop_back", _) => {
            return Err(error(
                sources,
                name,
                format!("'{}' expects one argument", name.text),
            ));
        }
        _ => {}
    }
    if expression.method
        && let Some(ArgumentType {
            ty: ty @ Type::Rigid(_),
            ..
        }) = argument_types.first()
    {
        return Err(context
            .signatures
            .contracts
            .unknown_member(ty, name, None, sources));
    }
    let mut declarations = context.signatures.named(name, context.sources);
    let first = declarations
        .next()
        .ok_or_else(|| error(sources, name, format!("undefined function '{}'", name.text)))?;
    if !context.signatures.contracts.checking() && first.concrete() && declarations.next().is_none()
    {
        // Keep the positional diagnostic for existing callers. A keyword-only
        // parameter can never be supplied by an extra positional argument.
        let order = match first.argument_order(arguments.len(), &[]) {
            Ok(order) => order,
            Err(_) if first.function.parameters.iter().any(|p| p.named) => {
                return Err(error(
                    sources,
                    name,
                    format!("no matching overload of '{}'", name.text),
                ));
            }
            Err(_) => (0..first.parameters.len()).collect(),
        };
        let signature =
            context
                .signatures
                .instantiate(first, vec![], order, name.position, sources)?;
        return bind_call(expression, &signature, lowered.collect(), locals, context);
    }
    let types =
        diagnostics::argument_type_names(argument_types.iter().map(|arg| arg.ty.clone()), sources);
    Err(no_match(format!(
        "no matching overload of '{}' for ({types})",
        name.text
    )))
}

fn length(value: Value, empty: bool) -> Value {
    let length = Value::Length(Box::new(value));
    if empty {
        Value::Compare {
            op: crate::hir::Relation::Native(ComparisonOp::Equal),
            left: Box::new(length),
            right: Box::new(Value::Int(0)),
            rest: Vec::new(),
        }
    } else {
        length
    }
}

// When a Callable result determines a builtin, construct a typed adapter
// for its operands. The ordinary resolver sees source locations and whether
// an operand is a variable, never the original expressions. Each operand is
// evaluated exactly once at the call site, including mutable receivers.
pub(in crate::hir::thir) fn adapter(
    invocation: &callable::Invocation,
    lookup: overload::Lookup,
    arguments: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<std::rc::Rc<Signature>, String> {
    use crate::hir::{Function, Statement, writes};
    let expression = ast::Call {
        name: invocation.name.clone(),
        callee: None,
        type_arguments: vec![],
        method: lookup == overload::Lookup::Method,
        keywords: invocation.keywords.clone(),
        arguments: invocation
            .sites
            .iter()
            .map(|(position, variable)| match variable {
                Some(n) => ast::Expression::Name(n.clone()),
                None => ast::Expression::Unit(*position),
            })
            .collect(),
    };
    let locals: Vec<_> = arguments.iter().map(|a| a.ty.clone()).collect();
    let parameters = (0..locals.len())
        .map(|i| Value::Local(LocalId(i), None))
        .collect();
    let element_hint = explicit
        .first()
        .and_then(GenericArgument::ty)
        .cloned()
        .or_else(|| expected.as_ref().and_then(Type::option_element));
    let selected = resolve(
        &expression,
        CallTypes {
            explicit,
            arguments,
            expected,
            element_hint,
        },
        parameters,
        &locals,
        context,
    )?;
    let (result, statements) = match selected {
        ResolvedCall::BuiltinValue(value) => {
            (Some(value.ty(&locals)), vec![Statement::ret(Some(value))])
        }
        ResolvedCall::Statement(statement) => (None, vec![*statement]),
        ResolvedCall::Function { call, result: None } => (None, vec![Statement::Call(call)]),
        ResolvedCall::Function {
            call,
            result: Some(ty),
        } => (
            Some(ty.clone()),
            vec![Statement::ret(Some(Value::Call { call, result: ty }))],
        ),
    };
    let ref_parameters = (0..locals.len())
        .map(|i| writes(&statements, LocalId(i)))
        .collect();
    Ok(context.signatures.adapter(Function {
        track_caller: context.sources.is_library(invocation.name.position.file),
        locals,
        ref_parameters,
        result,
        statements,
    }))
}
