use super::{DefId, GenericArgument, Lowering, ReturnContext, instances::InstanceKey};
use crate::{
    hir::{Function, FunctionId, LocalId, Statement, Type},
    syntax::ast,
};
use std::collections::HashMap;

// Call arguments occupy slots in evaluation order. Bind names in declaration
// order so defaults can read earlier arguments even when keywords were reordered.
pub(super) fn bind_parameters<'ast>(
    (declaration, arguments): (DefId, &[GenericArgument]),
    function: &'ast ast::Function,
    order: &[usize],
    context: &Lowering<'_, '_>,
    bindings: &mut HashMap<&'ast str, LocalId>,
    locals: &mut Vec<Type>,
) -> Result<Vec<Statement>, String> {
    let sources = context.sources;
    let mut initializers = Vec::new();
    if function.parameters.iter().all(|p| p.default.is_none()) {
        // The signature has checked names and arity. Without defaults
        // no initializer needs a view of the earlier arguments.
        for (slot, &i) in order.iter().enumerate() {
            let param = &function.parameters[i];
            super::super::check_new_binding(&param.name, bindings, sources)?;
            bindings.insert(&param.name.text, LocalId(slot));
        }
        return Ok(initializers);
    }
    let key = InstanceKey {
        declaration,
        types: context.signatures.pool.ids(arguments),
    };
    let mut slots = vec![None; function.parameters.len()];
    for (slot, &parameter) in order.iter().enumerate() {
        slots[parameter] = Some(LocalId(slot));
    }
    let eager =
        function.origin == ast::FunctionOrigin::User || context.signatures.contracts.checking();
    for (i, param) in function.parameters.iter().enumerate() {
        super::super::check_new_binding(&param.name, bindings, sources)?;
        let mut slot = slots[i];
        if let Some(default) = &param.default
            && (slot.is_none() || eager)
        {
            let ty = super::super::generics::resolve_type(&param.ty, context.types, sources)?;
            let evaluator = evaluator(&key, i, function, default, &ty, context)?;
            if slot.is_none() {
                let destination = LocalId(locals.len());
                locals.push(ty.clone());
                let call = crate::hir::Call {
                    function: evaluator,
                    receiver: None,
                    position: default.position(),
                    arguments: slots[..i]
                        .iter()
                        .map(|id| crate::hir::Argument::Ref(id.expect("earlier parameter")))
                        .collect(),
                };
                initializers.push(Statement::Assign {
                    destination,
                    value: crate::hir::Value::Call { call, result: ty },
                });
                slot = Some(destination);
                slots[i] = slot;
            }
        }
        bindings.insert(
            param.name.text.as_str(),
            slot.expect("missing required parameter"),
        );
    }
    Ok(initializers)
}

// A return inside a default expression finishes that expression. Earlier
// parameters refer to the same slots that the rest of the function will use.
fn evaluator(
    key: &InstanceKey,
    index: usize,
    function: &ast::Function,
    default: &ast::Expression,
    ty: &Type,
    context: &Lowering<'_, '_>,
) -> Result<FunctionId, String> {
    let key = (key.clone(), index);
    if let Some(id) = context.signatures.default_id(&key) {
        return Ok(id);
    }
    let parameters = &function.parameters[..index];
    let bindings = parameters
        .iter()
        .enumerate()
        .map(|(i, param)| {
            let name = function.parameters[index]
                .default_names
                .as_ref()
                .map_or(param.name.text.as_str(), |names| names[i].as_str());
            (name, LocalId(i))
        })
        .collect::<HashMap<_, _>>();
    let mut locals = parameters
        .iter()
        .map(|p| super::super::generics::resolve_type(&p.ty, context.types, context.sources))
        .collect::<Result<Vec<_>, _>>()?;
    let context = Lowering {
        diverging_bindings: &Default::default(),
        result: ReturnContext::Function(Some(ty.clone())),
        ..context.clone()
    };
    let mut value =
        super::super::lower_expected(default, &bindings, &mut locals, &context, Some(ty.clone()))?;
    value.infer_vector_type(ty.clone());
    let value = super::super::require_type(
        value,
        ty.clone(),
        &locals,
        default.position(),
        &context,
        "invalid default argument type",
    )?;
    let body = Function {
        track_caller: context.standard_library,
        locals,
        ref_parameters: vec![true; index],
        result: Some(ty.clone()),
        statements: vec![Statement::ret(Some(value))],
    };
    Ok(context.signatures.register_default(key, body))
}
