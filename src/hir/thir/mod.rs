//! Shared semantic analysis. Check a body with either concrete or rigid
//! parameters. The latter produces a template for later HIR specialization.
mod arrays;
mod assignment;
mod calls;
mod coalescing;
mod comparison;
mod conditions;
mod contracts;
mod diagnostic;
mod interner;
pub(in crate::hir) use contracts::Symbol;
mod enums;
mod expressions;
mod functions;
mod generics;
mod indexed_update;
mod iteration;
mod lambdas;
mod matches;
mod patterns;
mod readers;
mod records;
mod scope;
mod statements;
mod type_declarations;

use calls::{ResolvedCall, lower_call};
use conditions::{lower_condition, truth};
use expressions::{lower_expected, lower_expression, lower_int, lower_integer_op, tuple_index};
use patterns::{lower_pattern, lower_test};
pub(super) use records::RecordFields;
use scope::{check_new_binding, declare, resolve};
use statements::{lower_block, lower_block_items};

use self::functions::{Signatures, collect_signatures, lower_functions};
use self::generics::{TypeBindings, resolve_type};
use super::{ComparisonOp, IntegerOp, LocalId, Program, Statement, Type, Value};
use crate::{
    source::SourceFiles,
    syntax::{
        ast,
        literal::{decode_char, decode_str},
    },
};
use std::{collections::HashMap, fmt::Display};

pub(crate) fn lower(ast: &ast::Program, sources: &SourceFiles) -> Result<Program, String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Declarations);
    let records = records::Records::default();
    let library =
        type_declarations::scope(&HashMap::new(), ast.library_types.iter(), &records, sources)?;
    // Dict and Set moved into the library, but remain reserved global type names.
    for declaration in &ast.type_declarations {
        let name = declaration.name.text.as_str();
        if matches!(name, "Dict" | "Set") && library.contains_key(name) {
            return Err(error(
                sources,
                &declaration.name,
                format!("duplicate type '{name}'"),
            ));
        }
    }
    let types =
        type_declarations::scope(&library, ast.type_declarations.iter(), &records, sources)?;
    let contracts = contracts::Contracts::collect(ast, &types, &library, sources)?;
    let methods = contracts::methods(ast, &contracts, sources)?;
    let signatures = collect_signatures(
        contracts,
        &methods,
        &ast.functions,
        &records.borrow(),
        &types,
        &library,
        sources,
    )?;
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Hir);
    let context = Lowering {
        dispatch: &Default::default(),
        default_impl: None,
        captures: None,
        diverging_bindings: &Default::default(),
        sources,
        records: &records,
        signatures: &signatures,
        types: &types,
        ordering: library["Ordering"].ty().expect("standard Ordering type"),
        standard_library: false,
        result: ReturnContext::TopLevel,
        loop_labels: &[],
    };
    functions::check_definitions(&context)?;
    let mut locals = Vec::new();
    let statements = lower_block(&ast.statements, &mut HashMap::new(), &mut locals, &context)?;
    let functions = lower_functions(&context, &library)?;
    Ok(Program {
        records: records.into_inner(),
        interactive: ast.interactive,
        locals,
        statements,
        functions,
    })
}

#[derive(Clone)]
struct Lowering<'context, 'ast> {
    dispatch: &'context contracts::Dispatch,
    default_impl: Option<&'context contracts::Target>,
    captures: Option<&'context lambdas::Captures>,
    // LIR has no reads for unreachable closures. Keep track of initializers
    // that can never produce a value while collecting their captures in HIR.
    diverging_bindings: &'context std::cell::RefCell<Vec<LocalId>>,
    records: &'context records::Records,
    sources: &'context SourceFiles,
    signatures: &'context Signatures<'ast>,
    types: &'context TypeBindings<'ast>,
    ordering: &'context Type,
    standard_library: bool,
    result: ReturnContext,
    loop_labels: &'context [Option<&'context str>],
}

#[derive(Clone)]
enum ReturnContext {
    TopLevel,
    Function(Option<Type>),
    Lambda,
}

fn require_type(
    value: Value,
    expected: Type,
    locals: &[Type],
    position: crate::source::Position,
    sources: &SourceFiles,
    message: &str,
) -> Result<Value, String> {
    if value.ty(locals) != expected {
        let actual = value.ty(locals);
        if matches!(actual, Type::Rigid(_)) || matches!(expected, Type::Rigid(_)) {
            let detail = if message.ends_with(&format!("expects {expected:?}")) {
                format!("{message}, got {actual:?}")
            } else {
                format!("{message}; operand expects {expected:?}, got {actual:?}")
            };
            return Err(position.diagnostic(sources, detail));
        }
        return Err(position.diagnostic(sources, message));
    }
    Ok(value)
}

fn error(sources: &SourceFiles, token: &ast::Lexeme, message: impl Display) -> String {
    token.position.diagnostic(sources, message)
}
