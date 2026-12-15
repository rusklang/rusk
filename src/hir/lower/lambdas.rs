mod group;
use super::{Lowering, check_new_binding, generics, lower_expression, resolve_type};
use crate::{
    hir::{Function, LocalId, Statement, Type, Value, types::RecordType},
    source::Position,
    syntax::ast,
};
pub(super) use group::Group;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(super) struct Captures {
    first: usize,
    types: Vec<Type>,
    fields: RefCell<HashMap<LocalId, usize>>,
    siblings: HashMap<LocalId, LocalId>,
    used_siblings: RefCell<HashMap<LocalId, LocalId>>,
}

pub(super) fn local(id: LocalId, position: Position, context: &Lowering<'_, '_>) -> Value {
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

pub(super) fn lower(
    position: Position,
    parameters: &[ast::TypedBinding],
    body: &ast::Expression,
    outer: &HashMap<&str, LocalId>,
    outer_locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Value, String> {
    let lowered = lower_callable(
        Body::Expression(position, parameters, body),
        outer,
        outer_locals,
        context,
    )?;
    context
        .signatures
        .finish_lambda(lowered.function_id, lowered.body);
    Ok(Value::Record {
        ty: lowered.ty,
        fields: lowered.fields,
    })
}

struct Lowered {
    ty: Type,
    fields: Vec<(usize, Value)>,
    function_id: crate::hir::FunctionId,
    body: Function,
    siblings: Vec<(LocalId, LocalId)>,
}

struct Reserved {
    pub(super) ty: Type,
    id: usize,
    function: crate::hir::FunctionId,
}

fn reserve(function: &ast::Function, context: &Lowering<'_, '_>) -> Result<Reserved, String> {
    super::functions::check_local_names(function, context.sources)?;
    if !function.type_parameters.is_empty() {
        return Err(function.name.position.diagnostic(
            context.sources,
            "generic local functions are not supported yet",
        ));
    }
    if let Some(p) = function.parameters.iter().find(|p| p.named) {
        return Err(p.name.position.diagnostic(
            context.sources,
            "named parameters on local functions are not supported yet",
        ));
    }
    let parameters = function
        .parameters
        .iter()
        .map(|p| {
            Ok((
                resolve_type(&p.ty, context.types, context.sources)?,
                p.by_ref,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let result = function
        .result
        .as_ref()
        .map(|t| resolve_type(t, context.types, context.sources))
        .transpose()?;
    let (id, ty) = environment(function.name.position, context);
    let function = context.signatures.reserve_lambda(id, parameters, result);
    Ok(Reserved { ty, id, function })
}

enum Body<'a> {
    Expression(Position, &'a [ast::TypedBinding], &'a ast::Expression),
    Function(
        &'a ast::Function,
        &'a Reserved,
        &'a HashMap<LocalId, Reserved>,
    ),
}

fn lower_callable(
    source: Body<'_>,
    outer: &HashMap<&str, LocalId>,
    outer_locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Lowered, String> {
    let (position, parameters) = match source {
        Body::Expression(position, parameters, _) => (position, parameters),
        Body::Function(f, ..) => (f.name.position, f.parameters.as_slice()),
    };
    let (id, ty) = match source {
        Body::Expression(..) => environment(position, context),
        Body::Function(_, reserved, _) => (reserved.id, reserved.ty.clone()),
    };
    let mut locals = vec![ty.clone()];
    let mut bindings = HashMap::new();
    if let Body::Function(f, ..) = source {
        bindings.insert(f.name.text.as_str(), LocalId(0));
    }
    let mut formals = Vec::new();
    for binding in parameters {
        check_new_binding(&binding.name, &bindings, context.sources)?;
        let ty = resolve_type(&binding.ty, context.types, context.sources)?;
        bindings.insert(binding.name.text.as_str(), LocalId(locals.len()));
        formals.push((ty.clone(), binding.by_ref));
        locals.push(ty);
    }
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
    if let Body::Function(_, _, group) = source {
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
    let refs = std::iter::once(false)
        .chain(formals.iter().map(|(_, r)| *r))
        .collect();
    let (function_id, result, statements) = match source {
        Body::Expression(_, _, body) => {
            let returns = Rc::new(RefCell::new(None));
            let mut value = lower_expression(
                body,
                &bindings,
                &mut locals,
                &Lowering {
                    captures: Some(&captures),
                    diverging_bindings: &Default::default(),
                    result: super::ReturnContext::Lambda(returns.clone()),
                    loop_labels: &[],
                    ..context.clone()
                },
            )?;
            let result = match returns.take() {
                Some(ty) => {
                    value.infer_vector_type(ty.clone());
                    if crate::hir::value_flow(&value).next && ty != value.ty(&locals) {
                        return Err(position.diagnostic(
                            context.sources,
                            "lambda return and tail must have the same type",
                        ));
                    }
                    ty
                }
                None => value.ty(&locals),
            };
            let result = Some(result);
            let function_id = context
                .signatures
                .reserve_lambda(id, formals, result.clone());
            (function_id, result, vec![Statement::Return(Some(value))])
        }
        Body::Function(f, reserved, _) => {
            let result = f
                .result
                .as_ref()
                .map(|t| resolve_type(t, context.types, context.sources))
                .transpose()?;
            let function_id = reserved.function;
            let nested = Lowering {
                captures: Some(&captures),
                diverging_bindings: &Default::default(),
                result: super::ReturnContext::Function(result.clone()),
                loop_labels: &[],
                ..context.clone()
            };
            let mut statements = super::lower_block(&f.body, &mut bindings, &mut locals, &nested)?;
            if result.is_some() && crate::hir::flow(&statements).next {
                if result == Some(Type::Unit) {
                    statements.push(Statement::Return(Some(Value::Unit)));
                } else {
                    return Err(position.diagnostic(
                        context.sources,
                        format!(
                            "function '{}' may finish without returning a value",
                            f.name.text
                        ),
                    ));
                }
            }
            (function_id, result, statements)
        }
    };
    for (offset, (name, _)) in candidates.iter().enumerate() {
        if crate::hir::borrowing::writes(&statements, LocalId(first + offset)) {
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
    for &(inner, outer_id) in &siblings {
        locals[inner.0] = outer_locals[outer_id.0].clone();
    }
    Ok(Lowered {
        ty,
        fields,
        function_id,
        siblings,
        body: Function {
            track_caller: context.sources.is_library(position.file),
            locals,
            ref_parameters: refs,
            result,
            statements,
        },
    })
}

fn environment(position: Position, context: &Lowering<'_, '_>) -> (usize, Type) {
    // Reserve the environment before the body so self calls can use slot zero.
    let id = context.records.borrow().len();
    context.records.borrow_mut().push(Vec::new());
    let ty = Type::Record {
        definition: Rc::new(RecordType {
            id,
            name: format!("lambda@{}:{}", position.line, position.column),
            position,
            parameter_kinds: Vec::new(),
            variants: Vec::new(),
            access: crate::types::RecordAccess::Private,
        }),
        arguments: Rc::new([]),
    };
    (id, ty)
}
