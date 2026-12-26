//! Render call-site errors after candidate selection.
use super::*;

#[cold]
pub(super) fn argument_mismatch(
    argument: &ast::Expression,
    name: &ast::Lexeme,
    index: usize,
    expected: &Type,
    actual: &Type,
    sources: &SourceFiles,
) -> String {
    let mut diagnostic = argument.position().diagnostic(
        sources,
        format!(
            "argument {} of '{}' expects {expected:?}, got {actual:?}",
            index + 1,
            name.text
        ),
    );
    let (kind, first, second) = match (expected, actual) {
        (Type::Record { definition: a, .. }, Type::Record { definition: b, .. })
            if a.name == b.name && a.id != b.id =>
        {
            ("struct", a.position, b.position)
        }
        (Type::Enum(a), Type::Enum(b)) if a.name == b.name && a.declaration != b.declaration => {
            ("enum", a.declaration, b.declaration)
        }
        _ => return diagnostic,
    };
    for (position, role) in [(first, "expected"), (second, "argument")] {
        diagnostic.push('\n');
        diagnostic.push_str(&position.diagnostic(sources, format!("{role} {kind} declared here")));
    }
    diagnostic
}

// Distinguish identically named nominal types from separate lexical scopes.
pub(super) fn argument_type_names(
    types: impl Iterator<Item = Type>,
    sources: &SourceFiles,
) -> String {
    let mut first = HashMap::new();
    let mut ambiguous = HashSet::new();
    let arguments = types
        .map(|ty| {
            let position = match &ty {
                Type::Record { definition, .. } => Some(definition.position),
                Type::Enum(definition) => Some(definition.declaration),
                _ => None,
            };
            let name = format!("{ty:?}");
            if let Some(pos) = position
                && first
                    .insert(name.clone(), pos)
                    .is_some_and(|prev| prev != pos)
            {
                ambiguous.insert(name.clone());
            }
            (name, position)
        })
        .collect::<Vec<_>>();
    arguments
        .into_iter()
        .map(|(name, position)| {
            if let Some(pos) = position
                && ambiguous.contains(&name)
            {
                format!(
                    "{name} (declared at {}:{}:{})",
                    sources.path(pos.file).display(),
                    pos.line,
                    pos.column
                )
            } else {
                name
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn ambiguous(
    name: &ast::Lexeme,
    site: &ast::Lexeme,
    generic: bool,
    sources: &SourceFiles,
) -> String {
    let kind = if generic {
        "ambiguous generic call"
    } else {
        "ambiguous call"
    };
    error(sources, site, format!("{kind} to '{}'", name.text))
}

pub(super) enum KeywordError<'a> {
    Missing(&'a ast::Lexeme),
    Unknown(&'a ast::Lexeme),
}

impl<'a> KeywordError<'a> {
    pub(super) fn from_shape(
        shape: super::super::generics::ArgumentShapeError,
        function: &'a ast::Function,
        keywords: &'a [ast::Lexeme],
    ) -> Option<Self> {
        use super::super::generics::ArgumentShapeError::*;
        match shape {
            Missing(i) => Some(Self::Missing(&function.parameters[i].name)),
            Unknown(i) => Some(Self::Unknown(&keywords[i])),
            Arity => None,
        }
    }

    pub(super) fn diagnostic(self, site: &ast::Lexeme, sources: &SourceFiles) -> String {
        let (kind, pos, parameter) = match self {
            Self::Missing(p) => ("missing required", site.position, p),
            Self::Unknown(p) => ("unknown", p.position, p),
        };
        pos.diagnostic(
            sources,
            format!("{kind} named argument '{}'", parameter.text),
        )
    }
}

// Run only after ordinary inference, iterator inference, and builtin lookup
// failed. Never instantiate a candidate or lower an expression a second time.
#[cold]
pub(super) fn no_match(
    call: &ast::Call,
    arguments: &[ArgumentType],
    explicit: &[GenericArgument],
    expected: Option<&Type>,
    context: &Lowering<'_, '_>,
    message: String,
) -> String {
    use super::super::generics::InferenceFailure;
    let sources = context.sources;
    let mut diagnostic = super::super::diagnostic::Diagnostic::message(call.name.position, message);
    let mut notes = 0;
    for decl in context.signatures.named(&call.name, context.sources) {
        let function = decl.function;
        if function.origin != ast::FunctionOrigin::User {
            continue;
        }
        let Ok(order) = decl.argument_order(arguments.len(), &call.keywords) else {
            continue;
        };
        let Some(mut bindings) = decl.initial_types(explicit) else {
            continue;
        };
        let failure = decl.infer_into(arguments, &order, &mut bindings, expected.cloned());
        let (where_, reason) = match failure {
            Err(InferenceFailure::Argument(index)) => {
                let parameter = order[index];
                let Some(ty) = decl.parameters[parameter].0.substitute(&bindings) else {
                    continue;
                };
                let actual = &arguments[index].ty;
                if format!("{ty:?}") == format!("{actual:?}") {
                    continue;
                }
                if context.signatures.contracts.checking() {
                    let param = &function.parameters[parameter].name;
                    diagnostic.note(
                        param.position,
                        format!(
                            "parameter '{}' of '{}' declared here",
                            param.text, function.name.text
                        ),
                    );
                }
                (
                    call.arguments[index].position(),
                    format!(
                        "parameter '{}' expects {ty:?}, got {actual:?}",
                        function.parameters[parameter].name.text
                    ),
                )
            }
            Err(InferenceFailure::Result) => continue,
            Err(InferenceFailure::Unbound) | Ok(()) => {
                let Some(index) = bindings.iter().position(Option::is_none) else {
                    continue;
                };
                let parameter = &function.type_parameters[index];
                (
                    call.name.position,
                    format!("cannot infer generic parameter '{}'", parameter.name.text),
                )
            }
        };
        diagnostic.candidate(where_, function.name.position, reason);
        notes += 1;
        if notes == 3 {
            break;
        }
    }
    diagnostic.render(sources)
}
