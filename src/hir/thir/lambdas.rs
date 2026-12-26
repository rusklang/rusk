mod group;
use super::{Lowering, check_new_binding, generics, lower_expression, resolve_type};
use crate::{
    hir::{Function, LocalId, Statement, Type, Value, types::RecordType},
    source::Position,
    syntax::ast,
};
pub(super) use group::Group;
use std::{collections::HashMap, rc::Rc};

mod captures;
pub(super) use captures::{Captures, local};

#[derive(Clone, Copy)]
pub(super) enum Parameters<'a> {
    Typed(&'a [ast::TypedBinding]),
    Inferred(&'a [ast::Lexeme], &'a [Type]),
}

pub(super) fn lower(
    position: Position,
    parameters: Parameters<'_>,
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
    Expression(Position, Parameters<'a>, &'a ast::Expression),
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
        Body::Function(f, ..) => (f.name.position, Parameters::Typed(&f.parameters)),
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
    let parameters = match parameters {
        Parameters::Typed(params) => params
            .iter()
            .map(|p| {
                Ok((
                    &p.name,
                    resolve_type(&p.ty, context.types, context.sources)?,
                    p.by_ref,
                ))
            })
            .collect::<Result<Vec<_>, String>>()?,
        Parameters::Inferred(names, types) => {
            if names.len() != types.len() {
                return Err(position.diagnostic(
                    context.sources,
                    format!(
                        "expected {} lambda parameter(s), got {}",
                        types.len(),
                        names.len()
                    ),
                ));
            }
            names
                .iter()
                .zip(types)
                .map(|(n, t)| (n, t.clone(), false))
                .collect()
        }
    };
    for (name, ty, by_ref) in parameters {
        check_new_binding(name, &bindings, context.sources)?;
        bindings.insert(name.text.as_str(), LocalId(locals.len()));
        formals.push((ty.clone(), by_ref));
        locals.push(ty);
    }
    let group = match source {
        Body::Function(_, _, group) => Some(group),
        Body::Expression(..) => None,
    };
    let candidates =
        captures::Candidates::bind(outer, outer_locals, &mut bindings, &mut locals, group);
    let refs = std::iter::once(false)
        .chain(formals.iter().map(|(_, r)| *r))
        .collect();
    let (function_id, result, statements) = match source {
        Body::Expression(_, _, body) => {
            let mut value = lower_expression(
                body,
                &bindings,
                &mut locals,
                &Lowering {
                    captures: Some(&candidates.captures),
                    diverging_bindings: &Default::default(),
                    result: super::ReturnContext::Lambda(None),
                    loop_labels: &[],
                    ..context.clone()
                },
            )?;
            let paths = crate::hir::value_flow(&value);
            let reaches_tail = paths.next;
            let result = if let Some((first, _)) = paths.returned.first() {
                let ty = first.ty(&locals);
                for (v, site) in paths.returned.iter().skip(1) {
                    if !context.compatible(*site, &ty, &v.ty(&locals)) {
                        return Err(context.mismatch(
                            *site,
                            &ty,
                            &v.ty(&locals),
                            "lambda return values must have the same type",
                        ));
                    }
                }
                if paths.next {
                    value.infer_vector_type(ty.clone());
                    if !context.compatible(position, &ty, &value.ty(&locals)) {
                        return Err(context.mismatch(
                            position,
                            &ty,
                            &value.ty(&locals),
                            "lambda return and tail must have the same type",
                        ));
                    }
                }
                ty
            } else {
                value.ty(&locals)
            };
            let result = Some(result);
            let function_id = context
                .signatures
                .reserve_lambda(id, formals, result.clone());
            let tail = if reaches_tail {
                Statement::ret(Some(value))
            } else {
                Statement::Discard(value)
            };
            (function_id, result, vec![tail])
        }
        Body::Function(f, reserved, _) => {
            let result = f
                .result
                .as_ref()
                .map(|t| resolve_type(t, context.types, context.sources))
                .transpose()?;
            let function_id = reserved.function;
            let nested = Lowering {
                captures: Some(&candidates.captures),
                diverging_bindings: &Default::default(),
                result: super::ReturnContext::Function(result.clone()),
                loop_labels: &[],
                ..context.clone()
            };
            let mut statements = super::lower_block(&f.body, &mut bindings, &mut locals, &nested)?;
            if result.is_some() && crate::hir::flow(&statements).next {
                if result == Some(Type::Unit) {
                    statements.push(Statement::ret(Some(Value::Unit)));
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
    let captures::Environment { fields, siblings } =
        candidates.finish(id, &mut locals, &statements, position, context)?;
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
            is_closure: true,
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
