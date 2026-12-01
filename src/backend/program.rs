//! Assemble the C++ target from LIR and its separate native runtime bindings.
use super::{FunctionInfo, cpp, value_returns};
use crate::ir::lir::{Program, ProgramFunction};
use std::collections::BTreeMap;
pub(crate) struct Context {
    pub types: BTreeMap<String, String>,
    pub functions: Vec<FunctionInfo>,
    pub reachable: Vec<bool>,
    pub prelude: String,
    pub runtime_resources: Vec<super::RuntimeResource>,
    pub concrete_foreign_definitions: Vec<(usize, String)>,
    pub foreign_definitions: Vec<(usize, String)>,
    pub native_requests: crate::native::NativeRequests,
    pub epilogue: String,
    pub observable_ownership: bool,
    pub packed_arrays: BTreeMap<String, String>,
    pub compact: bool,
    pub locations: super::Locations,
}
pub(super) fn signature(function: &ProgramFunction, context: &Context, optimize: bool) -> String {
    let result = if function.result == "Unit" && !context.functions[function.id].unit_object {
        "void".into()
    } else {
        format!("Obj<{}>", context.types[&function.result])
    };
    signature_with_result(
        function,
        context,
        optimize,
        &result,
        &context.functions[function.id].cpp,
    )
}
fn value_signature(function: &ProgramFunction, context: &Context, optimize: bool) -> String {
    signature_with_result(
        function,
        context,
        optimize,
        &context.types[&function.result],
        &value_returns::name(function.id),
    )
}
fn signature_with_result(
    function: &ProgramFunction,
    context: &Context,
    optimize: bool,
    result: &str,
    name: &str,
) -> String {
    let mut params = function
        .params
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let borrowed = optimize && super::borrows_parameter(function, i);
            if borrowed {
                format!("const Obj<{}>& rusk_p{i}", context.types[t])
            } else {
                format!("Obj<{}> rusk_p{i}", context.types[t])
            }
        })
        .collect::<Vec<_>>();
    params.push("[[maybe_unused]] Loc rusk_call_loc".into());
    // Rusk bodies have internal linkage within the generated translation unit.
    let linkage = if function.body.is_some() {
        "[[maybe_unused]] static "
    } else {
        ""
    };
    format!("{linkage}{result} {name}({})", params.join(","))
}
pub(crate) fn emit(program: &Program, context: &Context, optimize: bool) -> String {
    let values = if optimize && !context.observable_ownership {
        value_returns::Plan::new(program, context)
    } else {
        value_returns::Plan::default()
    };
    let records = if optimize && !context.observable_ownership {
        super::inline_records::Plan::new(program, context)
    } else {
        super::inline_records::Plan::default()
    };
    let native_targets: std::collections::BTreeSet<_> = context.native_requests.targets().collect();
    let needs_boxed_entry = |id| !values.returns_value(id) || native_targets.contains(&id);
    let mut prelude = context.prelude.clone();
    prelude += &context.locations.declarations();
    prelude += &records.declarations(program, context);
    prelude += &super::native_environments::prelude(context);
    let environment_declarations = super::native_environments::declarations(program, context);
    let environment_definitions =
        super::native_environments::definitions(program, context, optimize);
    let mut out = String::new();
    for (id, query) in &context.native_requests.effects {
        out += &format!(
            "constexpr bool rusk_{}_{id} = {};\n",
            query.name(),
            query.evaluate(&program.functions[*id].effects)
        );
    }
    for (id, bridge) in &context.native_requests.unit_bridges {
        let f = &program.functions[*id];
        let args = (0..super::native_environments::parameters(f, context).len())
            .map(|i| format!("rusk_a{i}"))
            .collect::<Vec<_>>();
        let mut params = super::native_environments::parameters(f, context)
            .iter()
            .zip(&args)
            .map(|(ty, arg)| format!("const Obj<{}>& {arg}", context.types[ty]))
            .collect::<Vec<_>>();
        params.push("[[maybe_unused]] Loc rusk_loc".into());
        let mut actual = super::native_environments::arguments(f, context, args);
        actual.push("rusk_loc".into());
        let result = match bridge {
            crate::native::abi::UnitBridge::Discard => "void".into(),
            crate::native::abi::UnitBridge::Box => format!("Obj<{}>", context.types["Unit"]),
        };
        let finish = match bridge {
            crate::native::abi::UnitBridge::Discard => String::new(),
            crate::native::abi::UnitBridge::Box => format!(
                "return make_obj<{}>({}{{}});",
                context.types["Unit"], context.types["Unit"]
            ),
        };
        let keep_result = match bridge {
            crate::native::abi::UnitBridge::Discard => format!(
                "[[maybe_unused]] Obj<{}> rusk_result=",
                context.types["Unit"]
            ),
            crate::native::abi::UnitBridge::Box => String::new(),
        };
        out += &format!(
            "{result} {}({}){{{keep_result}{}({});{finish}}}\n",
            bridge.name(*id),
            params.join(","),
            context.functions[*id].cpp,
            actual.join(",")
        );
    }
    for id in &context.native_requests.values {
        let f = &program.functions[*id];
        let result = if f.result == "Unit" {
            "void"
        } else {
            &context.types[&f.result]
        };
        let mut params = super::native_environments::parameters(f, context)
            .iter()
            .map(|ty| format!("const Obj<{}>&", context.types[ty]))
            .collect::<Vec<_>>();
        params.push("Loc".into());
        out += &format!("{} rusk_value_ref_{id}({});\n", result, params.join(","));
    }
    for (id, kind) in context
        .native_requests
        .owned
        .iter()
        .map(|id| (id, "owned"))
        .chain(
            context
                .native_requests
                .rooted
                .iter()
                .map(|id| (id, "rooted")),
        )
    {
        let f = &program.functions[*id];
        let mut params = super::native_environments::parameters(f, context)
            .iter()
            .map(|ty| format!("const Obj<{}>&", context.types[ty]))
            .collect::<Vec<_>>();
        params.push("Loc".into());
        out += &format!(
            "Obj<{}> rusk_{kind}_ref_{id}({});\n",
            context.types[&f.result],
            params.join(",")
        );
    }
    for id in &context.native_requests.values {
        let f = &program.functions[*id];
        let info = &context.functions[*id];
        let args = (0..super::native_environments::parameters(f, context).len())
            .map(|i| format!("rusk_a{i}"))
            .collect::<Vec<_>>();
        let mut params = super::native_environments::parameters(f, context)
            .iter()
            .zip(&args)
            .map(|(ty, arg)| format!("const Obj<{}>& {arg}", context.types[ty]))
            .collect::<Vec<_>>();
        params.push("[[maybe_unused]] Loc rusk_loc".into());
        let expression = info
            .lowering
            .as_ref()
            .filter(|_| info.trusted)
            .and_then(|l| l.scalar.as_ref())
            .map(|t| t.render(&args, "rusk_loc"))
            .or_else(|| {
                info.captures.is_empty().then_some(())?;
                values.forwarded.get(id).map(|wrapper| {
                    wrapper.render_with_args(&args, &[], "rusk_loc", &context.locations)
                })
            })
            .or_else(|| {
                values.returns_value(*id).then(|| {
                    let mut actual =
                        super::native_environments::arguments(f, context, args.clone());
                    actual.push("rusk_loc".into());
                    format!("{}({})", value_returns::name(*id), actual.join(","))
                })
            })
            .unwrap_or_else(|| {
                let mut call_args = super::native_environments::arguments(f, context, args.clone());
                call_args.push("rusk_loc".into());
                let call = format!("{}({})", info.cpp, call_args.join(","));
                if f.result == "Unit" && info.unit_object {
                    format!(
                        "([&](){{[[maybe_unused]] Obj<{}> rusk_result={call};}}())",
                        context.types[&f.result]
                    )
                } else if f.result == "Unit" {
                    call
                } else {
                    // Complete the call's full-expression, including argument
                    // destruction, before observing its shared result.
                    format!(
                        "([&](){{Obj<{}> rusk_result={call};return *rusk_result;}}())",
                        context.types[&f.result]
                    )
                }
            });
        let (result, expression) = if f.result == "Unit" {
            ("void", format!("static_cast<void>({expression})"))
        } else {
            (context.types[&f.result].as_str(), expression)
        };
        out += &format!(
            "{} rusk_value_ref_{id}({}){{return {expression};}}\n",
            result,
            params.join(",")
        );
    }
    for (id, kind) in context
        .native_requests
        .owned
        .iter()
        .map(|id| (id, "owned"))
        .chain(
            context
                .native_requests
                .rooted
                .iter()
                .map(|id| (id, "rooted")),
        )
    {
        let f = &program.functions[*id];
        let info = &context.functions[*id];
        let args = (0..super::native_environments::parameters(f, context).len())
            .map(|i| format!("rusk_a{i}"))
            .collect::<Vec<_>>();
        let mut params = super::native_environments::parameters(f, context)
            .iter()
            .zip(&args)
            .map(|(ty, arg)| format!("const Obj<{}>& {arg}", context.types[ty]))
            .collect::<Vec<_>>();
        params.push("[[maybe_unused]] Loc rusk_loc".into());
        let lowering = info.lowering.as_ref().filter(|_| info.trusted);
        let expression = lowering
            .and_then(|l| {
                if kind == "rooted" {
                    l.rooted.as_ref().or(l.owned.as_ref())
                } else {
                    l.owned.as_ref()
                }
            })
            .map(|t| t.render(&args, "rusk_loc"))
            .or_else(|| {
                let returned = &f.effects.returned;
                (f.result != "Unit"
                    && returned.fresh
                    && !returned.unknown
                    && returned.aliases.is_empty())
                .then(|| {
                    lowering.and_then(|l| l.scalar.as_ref()).map(|t| {
                        format!(
                            "make_obj<{}>({})",
                            context.types[&f.result],
                            t.render(&args, "rusk_loc")
                        )
                    })
                })
                .flatten()
            })
            .unwrap_or_else(|| {
                let name = if f.result == "Unit" && !info.unit_object {
                    crate::native::abi::UnitBridge::Box.name(*id)
                } else {
                    info.cpp.clone()
                };
                let mut actual = if f.result == "Unit" && !info.unit_object {
                    args.clone()
                } else {
                    super::native_environments::arguments(f, context, args.clone())
                };
                actual.push("rusk_loc".into());
                format!("{name}({})", actual.join(","))
            });
        out += &format!(
            "Obj<{}> rusk_{kind}_ref_{id}({}){{return {expression};}}\n",
            context.types[&f.result],
            params.join(",")
        );
    }
    let adapters = std::mem::take(&mut out);
    out += &records.definitions(program, context);
    for f in &program.functions {
        if context.reachable[f.id]
            && let Some(body) = &f.body
        {
            let body_signature = if values.returns_value(f.id) {
                if needs_boxed_entry(f.id) {
                    let mut args: Vec<_> = (0..f.params.len())
                        .map(|index| {
                            if super::borrows_parameter(f, index) {
                                format!("rusk_p{index}")
                            } else {
                                format!("std::move(rusk_p{index})")
                            }
                        })
                        .collect();
                    args.push("rusk_call_loc".into());
                    out += &format!(
                        "{} {{return make_obj<{}>({}({}));}}\n",
                        signature(f, context, optimize),
                        context.types[&f.result],
                        value_returns::name(f.id),
                        args.join(",")
                    );
                }
                value_signature(f, context, optimize)
            } else {
                signature(f, context, optimize)
            };
            out += &format!(
                "// Rusk function {}: {}\n{} {{\n{}\n}}\n",
                f.id,
                f.name,
                body_signature,
                cpp(body, program, context, optimize, Some(f), &values, &records)
            );
        }
    }
    out += &context.epilogue;
    out += "int main() {\n";
    out += &cpp(
        &program.main,
        program,
        context,
        optimize,
        None,
        &values,
        &records,
    );
    out += "}\n";
    let bodies = out;
    let mut out = prelude;
    let unused = if context.compact && optimize {
        super::native_reachability::unused(
            context,
            &[
                &out,
                &environment_declarations,
                &environment_definitions,
                &adapters,
                &bodies,
            ],
        )
    } else {
        std::collections::BTreeSet::new()
    };
    for f in &program.functions {
        if unused.contains(&f.id) {
            continue;
        }
        if (context.reachable[f.id] && f.body.is_some())
            || context.native_requests.declarations.contains(&f.id)
            || context.functions[f.id].native_entry.is_some()
        {
            if needs_boxed_entry(f.id) {
                out += &signature(f, context, optimize);
                out += ";\n";
            }
            if values.returns_value(f.id) {
                out += &value_signature(f, context, optimize);
                out += ";\n";
            }
        }
    }
    out += &environment_declarations;
    // Concrete externs may declare qualified names and precede their adapters.
    for (id, native) in &context.concrete_foreign_definitions {
        if !unused.contains(id) {
            out += native;
            out += "\n";
        }
    }
    out += &environment_definitions;
    out += &adapters;
    for (id, native) in &context.foreign_definitions {
        if !unused.contains(id) {
            out += native;
            out += "\n";
        }
    }
    out += &bodies;
    out
}
