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
    analyze(ast, sources, false)
}

pub(crate) fn analyze(
    ast: &ast::Program,
    sources: &SourceFiles,
    check_library: bool,
) -> Result<Program, String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Declarations);
    let records = records::Records::default();
    let base = TypeBindings::default();
    let library = type_declarations::scope(&base, ast.library_types.iter(), &records, sources)?;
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
        ordering: library
            .get("Ordering")
            .and_then(generics::TypeBinding::ty)
            .expect("standard Ordering type"),
        standard_library: false,
        result: ReturnContext::TopLevel,
        loop_labels: &[],
    };
    // Check every definition under its own bounds. Only a reachable
    // specialization needs to keep a typed body. Finish unused definitions
    // before reporting call-site errors, including on an early failure.
    let mut locals = Vec::new();
    let result = lower_block(&ast.statements, &mut HashMap::new(), &mut locals, &context)
        .and_then(|statements| Ok((statements, lower_functions(&context, &library)?)));
    functions::check_definitions(&context, check_library)?;
    let (statements, functions) = result?;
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
    types: &'context TypeBindings<'context>,
    ordering: &'context Type,
    standard_library: bool,
    result: ReturnContext,
    loop_labels: &'context [Option<&'context str>],
}

#[derive(Clone)]
enum ReturnContext {
    TopLevel,
    Function(Option<Type>),
    Lambda(Option<Type>),
}

impl Lowering<'_, '_> {
    /// A prior reachable return supplies literal and overload context. Final
    /// agreement is checked only after the entire lambda has been typed.
    fn return_hint<'a>(&mut self, locals: &[Type], paths: impl FnOnce() -> super::flow::Flow<'a>) {
        if matches!(self.result, ReturnContext::Lambda(None))
            && let Some((value, _)) = paths().returned.first()
        {
            self.result = ReturnContext::Lambda(Some(value.ty(locals)));
        }
    }
}

fn require_type(
    value: Value,
    expected: Type,
    locals: &[Type],
    position: crate::source::Position,
    context: &Lowering<'_, '_>,
    message: &str,
) -> Result<Value, String> {
    let actual = value.ty(locals);
    if !context.compatible(position, &expected, &actual) {
        return Err(context.mismatch(position, &expected, &actual, message));
    }
    Ok(value)
}

fn error(sources: &SourceFiles, token: &ast::Lexeme, message: impl Display) -> String {
    token.position.diagnostic(sources, message)
}
