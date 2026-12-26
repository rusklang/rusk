//! Match call shapes and infer candidates before ranking or instantiating any of them.
use super::super::generics::Declaration;
use super::*;
use diagnostics::KeywordError;

struct Candidate<'a> {
    decl: &'a Declaration<'a>,
    types: Vec<GenericArgument>,
    order: Vec<usize>,
    indirect: bool,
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

    fn priority(&self) -> (bool, usize, bool) {
        (
            self.decl.function.origin == ast::FunctionOrigin::Derived,
            self.decl.rank,
            self.indirect,
        )
    }
}

fn select<'a>(
    mut candidates: Vec<Candidate<'a>>,
    name: &ast::Lexeme,
    site: &ast::Lexeme,
    sources: &SourceFiles,
) -> Result<Option<Candidate<'a>>, String> {
    if name.text == "map" {
        candidates.retain(|c| {
            c.decl.function.origin != ast::FunctionOrigin::Library
                || !matches!(c.types.last(), Some(GenericArgument::Type(Type::Unit)))
        });
    }
    let Some(best) = candidates.iter().map(|c| c.priority()).min() else {
        return Ok(None);
    };
    candidates.retain(|candidate| candidate.priority() == best);
    if candidates.len() > 1 {
        let generic = candidates.iter().all(|c| !c.decl.concrete());
        return Err(diagnostics::ambiguous(name, site, generic, sources));
    }
    Ok(candidates.pop())
}

pub(in crate::hir::thir) fn resolve_overload(
    name: &ast::Lexeme,
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<std::rc::Rc<Signature>>, String> {
    resolve_at(name, None, &[], values, explicit, expected, context)
}

pub(in crate::hir::thir) fn resolve_at(
    name: &ast::Lexeme,
    call_site: Option<&ast::Lexeme>,
    keywords: &[ast::Lexeme],
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Option<std::rc::Rc<Signature>>, String> {
    resolve_call(
        (name, Lookup::Free),
        call_site,
        keywords,
        values,
        explicit,
        expected,
        context,
    )
    .map(Resolution::signature)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::hir::thir) enum Lookup {
    Free,
    Method,
    Library,
}

pub(in crate::hir::thir) enum Resolution {
    Function(std::rc::Rc<Signature>, Option<iterators::CallbackInputs>),
    NativeLength,
    Fallback,
}

impl Resolution {
    pub(in crate::hir::thir) fn signature(self) -> Option<std::rc::Rc<Signature>> {
        match self {
            Self::Function(signature, _) => Some(signature),
            Self::NativeLength | Self::Fallback => None,
        }
    }
}

pub(in crate::hir::thir) fn resolve_call(
    (name, lookup): (&ast::Lexeme, Lookup),
    call_site: Option<&ast::Lexeme>,
    keywords: &[ast::Lexeme],
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> Result<Resolution, String> {
    let method = lookup == Lookup::Method;
    let site = call_site.unwrap_or(name);
    if method
        && let Some(first) = values.first()
        && let Some(sig) = context.signatures.bound_method(
            super::super::contracts::Request {
                receiver: &first.ty,
                name,
                method: true,
                target: context.dispatch.get(&name.position),
                keywords,
                values,
                explicit,
                expected: expected.as_ref(),
            },
            context.sources,
        )?
    {
        return Ok(Resolution::Function(sig, None));
    }
    let mut matches = candidates(
        (name, lookup),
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
    let Some(Candidate {
        decl, types, order, ..
    }) = select(matches, name, site, context.sources)?
    else {
        return Ok(Resolution::Fallback);
    };
    if decl.function.origin == ast::FunctionOrigin::Intrinsic {
        return Ok(Resolution::Fallback);
    }
    // Preserve native length access only after dispatch has selected the
    // library method. A user trait with the same name still participates.
    if method
        && name.text == "len"
        && decl.function.origin == ast::FunctionOrigin::Library
        && context.signatures.method_trait(decl.index).is_some()
        && matches!(values, [v] if v.ty.sequence_element().is_some())
    {
        return Ok(Resolution::NativeLength);
    }
    let adapter = if decl.function.origin == ast::FunctionOrigin::Library {
        iterators::shape(&decl.function.name.text, values.len())
    } else {
        None
    };
    context
        .signatures
        .instantiate(decl, types, order, site.position, context.sources)
        .map(|sig| Resolution::Function(sig, adapter))
}

/// A delayed value cannot hide a missing name, an impossible call shape
/// or a mismatch in the other arguments. Check those before postponing lookup.
pub(super) fn depends_on_result(
    (name, lookup): (&ast::Lexeme, Lookup),
    keywords: &[ast::Lexeme],
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    context: &Lowering<'_, '_>,
) -> bool {
    if keywords.is_empty()
        && explicit.is_empty()
        && matches!(
            (name.text.as_str(), values.len()),
            ("push" | "push_back" | "contains", 2)
                | (
                    "pop"
                        | "pop_back"
                        | "assert"
                        | "Int"
                        | "Int128"
                        | "Char"
                        | "Float"
                        | "Str"
                        | "Bool",
                    1
                )
        )
    {
        return true;
    }
    if values.len() == 1
        && keywords.is_empty()
        && explicit.len() <= 1
        && explicit.first().is_none_or(|t| t.ty().is_some())
        && (OptionOperation::named(&name.text).is_some()
            || matches!(name.text.as_str(), "len" | "is_empty"))
    {
        return true;
    }
    let methods = (lookup == Lookup::Method)
        .then(|| context.signatures.methods(name))
        .into_iter()
        .flatten();
    methods
        .chain(context.signatures.named(name, context.sources))
        .any(|decl| {
            let Ok(order) = decl.argument_order(values.len(), keywords) else {
                return false;
            };
            let Some(mut bindings) = decl.initial_types(explicit) else {
                return false;
            };
            values.iter().zip(order).all(|(arg, i)| {
                arg.ty.delayed()
                    || arg.inferable_depth.is_some()
                    || decl.parameters[i].0.infer(arg.ty.clone(), &mut bindings)
            })
        })
}

fn candidates<'a>(
    (name, lookup): (&ast::Lexeme, Lookup),
    site: &ast::Lexeme,
    keywords: &[ast::Lexeme],
    values: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<&Type>,
    context: &'a Lowering<'_, '_>,
) -> Result<Vec<Candidate<'a>>, String> {
    let method = lookup == Lookup::Method;
    let mut matches = Vec::new();
    let mut constraint_error = None;
    let mut shape_error = None;
    let mut fallback = Vec::new();
    let methods = method
        .then(|| context.signatures.methods(name))
        .into_iter()
        .flatten();
    for decl in methods.chain(context.signatures.named(name, context.sources)) {
        if lookup == Lookup::Library && decl.function.origin != ast::FunctionOrigin::Library {
            continue;
        }
        if method
            && !context
                .signatures
                .accepts(context.dispatch, name, decl.index)
        {
            continue;
        }
        match decl.argument_order(values.len(), keywords) {
            Ok(order) => {
                let Some(mut initial) = decl.initial_types(explicit) else {
                    continue;
                };
                context.signatures.contracts.infer_literal_arguments(
                    decl,
                    values,
                    &order,
                    &mut initial,
                    context.sources,
                );
                let inferred = decl.infer_into(values, &order, &mut initial, expected.cloned());
                // Preserve ties between equally direct generic overloads. A
                // source adapter may additionally need the cursor and item
                // inferred through associated equalities.
                let indirect = initial.iter().any(Option::is_none);
                if inferred.is_ok()
                    && let Some(types) = context.signatures.contracts.complete_arguments(
                        decl,
                        initial,
                        context.sources,
                    )
                {
                    matches.push(Candidate {
                        decl,
                        types,
                        order,
                        indirect,
                    });
                } else {
                    fallback.push((decl, order));
                }
            }
            Err(shape) => {
                shape_error = shape_error
                    .or_else(|| KeywordError::from_shape(shape, decl.function, keywords));
            }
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
    // Only infer the callback result when ordinary inference failed
    // for every declaration and the caller supplied no explicit arguments.
    if explicit.is_empty() {
        for (decl, order) in fallback {
            if let Some(types) =
                iterators::infer(decl, values, &order, expected.cloned(), site, context)?
            {
                matches.push(Candidate {
                    decl,
                    types,
                    order,
                    indirect: true,
                });
            }
        }
    }
    matches.retain(viable);
    // String search is a native overload alongside the generic Sequence
    // algorithm. A failed Sequence bound must not hide the native overload.
    if matches.is_empty()
        && builtins::string_search(&name.text, values.first().map(|v| &v.ty))
        && explicit.is_empty()
        && keywords.is_empty()
    {
        return Ok(matches);
    }
    if matches.is_empty()
        && let Some(e) = constraint_error
    {
        return Err(e);
    }
    Ok(matches)
}
