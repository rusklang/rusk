//! Match call shapes and infer candidates before ranking or instantiating any of them.
use super::super::generics::{ArgumentShapeError, Declaration};
use super::*;
use crate::hooks;
use diagnostics::KeywordError;

struct Candidate<'a> {
    decl: &'a Declaration<'a>,
    types: Vec<GenericArgument>,
    order: Vec<usize>,
}

impl Candidate<'_> {
    fn result_matches(&self, expected: &Type) -> bool {
        let bindings: Vec<_> = self.types.iter().cloned().map(Some).collect();
        self.decl
            .result
            .as_ref()
            .and_then(|result| result.substitute(&bindings))
            .as_ref()
            == Some(expected)
    }

    fn eligible(&self, name: &str, expected: Option<&Type>) -> bool {
        match (name, expected) {
            ("map", _) if self.decl.function.origin == ast::FunctionOrigin::Library => {
                !matches!(self.types.last(), Some(GenericArgument::Type(Type::Unit)))
            }
            (hooks::READ, Some(ty)) => self.result_matches(ty),
            _ => true,
        }
    }

    // Compare in priority order. Only a result-directed reader prefers a
    // concrete declaration before considering derived and user functions.
    fn priority(&self, reader: bool) -> (bool, bool, usize) {
        (
            reader && !self.decl.concrete(),
            self.decl.function.origin == ast::FunctionOrigin::Derived,
            self.decl.rank,
        )
    }
}

fn select<'a>(
    mut candidates: Vec<Candidate<'a>>,
    name: &ast::Lexeme,
    site: &ast::Lexeme,
    expected: Option<&Type>,
    sources: &SourceFiles,
) -> Result<Option<Candidate<'a>>, String> {
    candidates.retain(|candidate| candidate.eligible(&name.text, expected));
    let reader = name.text == hooks::READ && expected.is_some();
    let Some(best) = candidates.iter().map(|c| c.priority(reader)).min() else {
        return Ok(None);
    };
    candidates.retain(|candidate| candidate.priority(reader) == best);
    if candidates.len() > 1 {
        let generic = candidates.iter().all(|c| !c.decl.concrete());
        return Err(diagnostics::ambiguous(name, site, generic, sources));
    }
    Ok(candidates.pop())
}

pub(in crate::hir::lower) fn resolve_overload(
    name: &ast::Lexeme,
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<std::rc::Rc<Signature>>, String> {
    resolve_at(name, None, &[], values, explicit, expected, context)
}

pub(in crate::hir::lower) fn resolve_at(
    name: &ast::Lexeme,
    call_site: Option<&ast::Lexeme>,
    keywords: &[ast::Lexeme],
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<std::rc::Rc<Signature>>, String> {
    resolve_call(
        (name, false),
        call_site,
        keywords,
        values,
        explicit,
        expected,
        context,
    )
}

pub(in crate::hir::lower) fn resolve_call(
    (name, method): (&ast::Lexeme, bool),
    call_site: Option<&ast::Lexeme>,
    keywords: &[ast::Lexeme],
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<std::rc::Rc<Signature>>, String> {
    let site = call_site.unwrap_or(name);
    let mut matches = candidates(
        (name, method),
        site,
        keywords,
        values,
        explicit,
        expected.as_ref(),
        context,
    )?;
    if method
        && let Some(priority) = matches
            .iter()
            .map(|c| context.signatures.method_priority(c.decl.index))
            .min()
    {
        matches.retain(|c| context.signatures.method_priority(c.decl.index) == priority);
    }
    // The result can determine a trait argument shared by no input (e.g.
    // Into<T>). It must never choose between different traits or free functions.
    if method
        && matches.len() > 1
        && let Some(ty) = expected.as_ref()
        && let Some(id) = context.signatures.method_trait(matches[0].decl.index)
        && matches
            .iter()
            .all(|c| context.signatures.method_trait(c.decl.index) == Some(id))
        && matches.iter().any(|c| c.result_matches(ty))
    {
        matches.retain(|c| c.result_matches(ty));
    }
    let Some(Candidate { decl, types, order }) =
        select(matches, name, site, expected.as_ref(), context.sources)?
    else {
        return Ok(None);
    };
    if decl.function.origin == ast::FunctionOrigin::Intrinsic {
        return Ok(None);
    }
    context
        .signatures
        .instantiate(decl, types, order, site.position, context.sources)
        .map(Some)
}

fn candidates<'a>(
    (name, method): (&ast::Lexeme, bool),
    site: &ast::Lexeme,
    keywords: &[ast::Lexeme],
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<&Type>,
    context: &'a Lowering<'_, '_>,
) -> Result<Vec<Candidate<'a>>, String> {
    let mut matches = Vec::new();
    let mut constraint_error = None;
    let mut shape_error = None;
    let mut fallback = Vec::new();
    let methods = method
        .then(|| context.signatures.methods(name))
        .into_iter()
        .flatten();
    for decl in methods.chain(context.signatures.named(name)) {
        if method
            && !context
                .signatures
                .accepts(context.dispatch, name, decl.index)
        {
            continue;
        }
        match decl.argument_order(values.len(), keywords) {
            Ok(order) => {
                let Some(mut initial) =
                    decl.call_bindings(explicit, context.dispatch.get(&name.position))
                else {
                    continue;
                };
                if decl
                    .infer_into(values, &order, &mut initial, expected.cloned())
                    .is_ok()
                    && let Some(types) = context.signatures.contracts.complete_arguments(
                        decl,
                        initial,
                        context.sources,
                    )
                {
                    matches.push(Candidate { decl, types, order });
                } else {
                    fallback.push((decl, order));
                }
            }
            Err(ArgumentShapeError::Missing(i)) => {
                shape_error.get_or_insert(KeywordError::Missing(&decl.function.parameters[i].name));
            }
            Err(ArgumentShapeError::Unknown(i)) => {
                shape_error.get_or_insert(KeywordError::Unknown(&keywords[i]));
            }
            Err(ArgumentShapeError::Arity) => {}
        }
    }
    let mut viable = |c: &Candidate<'_>| match context.signatures.contracts.check_call(
        c.decl,
        &c.types,
        site.position,
        context.sources,
    ) {
        Ok(()) => true,
        Err(e) => {
            constraint_error.get_or_insert(e);
            false
        }
    };
    matches.retain(&mut viable);
    if !matches.is_empty() {
        return Ok(matches);
    }
    if fallback.is_empty()
        && let Some(reason) = shape_error
    {
        return Err(reason.diagnostic(site, context.sources));
    }
    // Only try implicit iterator constraints when ordinary inference failed
    // for every declaration and the caller supplied no explicit arguments.
    if explicit.is_empty() {
        for (decl, order) in fallback {
            if let Some(types) =
                iterators::infer(decl, values, &order, expected.cloned(), site, context)?
            {
                matches.push(Candidate { decl, types, order });
            }
        }
    }
    matches.retain(viable);
    if matches.is_empty()
        && let Some(e) = constraint_error
    {
        return Err(e);
    }
    Ok(matches)
}
