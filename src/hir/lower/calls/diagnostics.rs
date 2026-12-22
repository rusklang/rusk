//! Render call-site errors after candidate selection.
use super::*;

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

impl KeywordError<'_> {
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
