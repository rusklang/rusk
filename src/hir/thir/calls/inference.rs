use super::*;

// Use types already apparent at the call site to contextualize nested generic
// calls without lowering arguments twice or changing their evaluation order.
pub(in crate::hir::thir) fn known_argument_type(
    argument: &ast::Expression,
    bindings: &HashMap<&str, LocalId>,
    locals: &[Type],
) -> Option<Type> {
    use ast::Expression::*;
    match argument {
        Unit(_) => Some(Type::Unit),
        Number(token) => Some(if token.text.contains(['.', 'e', 'E']) {
            Type::Float
        } else if token.text.ends_with("i128") {
            Type::Int128
        } else {
            Type::Int
        }),
        Bool { .. } | Compare { .. } => Some(Type::Bool),
        Str(_) => Some(Type::Str),
        Char(_) => Some(Type::Char),
        Name(name) => bindings
            .get(name.text.as_str())
            .map(|id| locals[id.0].clone()),
        Vector { elements, .. } => elements
            .iter()
            .find_map(|e| known_argument_type(e, bindings, locals))
            .map(Type::vector_of),
        RepeatVector { value, .. } => {
            known_argument_type(value, bindings, locals).map(Type::vector_of)
        }
        _ => None,
    }
}

pub(in crate::hir::thir) fn argument_hints(
    (name, keywords): (&ast::Lexeme, &[ast::Lexeme]),
    arguments: &[ast::Expression],
    bindings: &HashMap<&str, LocalId>,
    locals: &[Type],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
) -> (Vec<Option<Type>>, Vec<Option<Type>>) {
    let known: Vec<_> = arguments
        .iter()
        .map(|arg| known_argument_type(arg, bindings, locals))
        .collect();
    let infer = |known: &[Option<Type>]| {
        parameter_hints(
            (name, keywords),
            known,
            explicit,
            expected.clone(),
            context,
            |i, hint| accepts_hint(&arguments[i], hint, bindings),
        )
    };
    let mut hints = contextual_hints(arguments.iter(), &known, infer);
    // Native fallbacks have additional inputs outside the overload set.
    // Do not force an unknown callback result to be BigInt for Int(f())
    // or Deque<T> for a[i].push_back(x).
    if matches!(known.first(), Some(None))
        && keywords.is_empty()
        && context.signatures.contracts.checking()
        && (builtins::is_sequence_builtin(&name.text)
            || matches!(
                name.text.as_str(),
                "Int" | "Int128" | "Char" | "Float" | "Str" | "Bool"
            ))
    {
        hints[0] = None;
    }
    (known, hints)
}

pub(super) fn contextual_hints<'a>(
    arguments: impl Iterator<Item = &'a ast::Expression> + Clone,
    known: &[Option<Type>],
    infer: impl Fn(&[Option<Type>]) -> Vec<Option<Type>>,
) -> Vec<Option<Type>> {
    let mut hints = infer(known);
    // An unsuffixed literal defaults to Int, but a unique Int128 parameter
    // provides a context before parsing even a literal outside the Int range.
    // Vector literals likewise default to Vec until a parameter supplies
    // an array type. Prefer an already matching overload in either case.
    let contextual = |arg: &ast::Expression| match arg {
        ast::Expression::Number(token) => token.text.bytes().all(|b| b.is_ascii_digit()),
        ast::Expression::Vector { .. } | ast::Expression::RepeatVector { .. } => true,
        _ => false,
    };
    if arguments
        .clone()
        .zip(&hints)
        .any(|(arg, hint)| hint.is_none() && contextual(arg))
    {
        let relaxed: Vec<_> = arguments
            .zip(known)
            .map(|(arg, ty)| if contextual(arg) { None } else { ty.clone() })
            .collect();
        for (hint, contextual) in hints.iter_mut().zip(infer(&relaxed)) {
            if hint.is_none() {
                *hint = contextual;
            }
        }
    }
    hints
}

pub(super) fn accepts_hint(
    expr: &ast::Expression,
    hint: &Option<Type>,
    bindings: &HashMap<&str, LocalId>,
) -> bool {
    // An unbound None is an Option constructor even before its element type is known.
    !matches!(expr, ast::Expression::Name(n) if n.text == "None" && !bindings.contains_key("None"))
        || matches!(hint, None | Some(Type::Option(_)))
}

pub(super) fn parameter_hints(
    (name, keywords): (&ast::Lexeme, &[ast::Lexeme]),
    known: &[Option<Type>],
    explicit: &[GenericArgument],
    expected: Option<Type>,
    context: &Lowering<'_, '_>,
    accepts: impl Fn(usize, &Option<Type>) -> bool,
) -> Vec<Option<Type>> {
    if context.dispatch.contains_key(&name.position)
        && explicit.is_empty()
        && let Some(hints) = context.signatures.bound_hints(
            name,
            known,
            keywords,
            context.dispatch.get(&name.position),
            expected.clone(),
        )
        && hints.iter().enumerate().all(|(i, h)| accepts(i, h))
    {
        return hints;
    }
    let mut candidates = context
        .signatures
        .named(name, context.sources)
        .chain(
            context
                .dispatch
                .contains_key(&name.position)
                .then(|| context.signatures.methods(name))
                .into_iter()
                .flatten(),
        )
        .filter(|d| context.signatures.accepts(context.dispatch, name, d.index))
        // Option supplies its own contextual payload hint after user candidates.
        .filter(|d| d.function.origin != ast::FunctionOrigin::Intrinsic)
        .filter_map(|d| {
            d.argument_hints(
                known,
                keywords,
                d.initial_types(explicit)?,
                expected.clone(),
            )
        })
        .filter(|hints| hints.iter().enumerate().all(|(i, h)| accepts(i, h)));
    let mut hints = candidates.next().unwrap_or_else(|| vec![None; known.len()]);
    for other in candidates {
        for (hint, ty) in hints.iter_mut().zip(other) {
            if *hint != ty {
                *hint = None;
            }
        }
    }
    hints
}

// A callback can determine an operand, but it cannot add methods to a
// type parameter. Retain only choices available under the declared bounds.
pub(super) enum Lookup {
    Ready,
    Selected(std::rc::Rc<Signature>),
    Choices(Vec<(super::super::contracts::BoundCall, Signature)>),
    Open,
}

pub(super) fn lookup(
    name: &ast::Lexeme,
    method: bool,
    keywords: &[ast::Lexeme],
    types: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<&Type>,
    context: &Lowering<'_, '_>,
) -> Result<Lookup, String> {
    if let Some(receiver) = types.first()
        && matches!(receiver.ty, Type::Rigid(_))
        && !receiver.ty.delayed()
        && (method || builtins::is_sequence_builtin(&name.text))
    {
        if !method || !types.iter().skip(1).any(|arg| arg.ty.contains_result()) {
            return Ok(Lookup::Ready);
        }
        let request = super::super::contracts::Request {
            receiver: &receiver.ty,
            name,
            method,
            target: context.dispatch.get(&name.position),
            keywords,
            values: types,
            explicit,
            expected,
        };
        let mut choices = Vec::new();
        let Some((call, sig)) =
            context
                .signatures
                .bound_candidates(request, context.sources, Some(&mut choices))?
        else {
            return Ok(Lookup::Ready);
        };
        if choices.is_empty() {
            return Ok(Lookup::Selected(
                context.signatures.reserve_bound(call, sig),
            ));
        }
        choices.push((call, sig));
        return Ok(Lookup::Choices(choices));
    }
    Ok(if types.iter().any(|arg| arg.ty.delayed()) {
        Lookup::Open
    } else {
        Lookup::Ready
    })
}
