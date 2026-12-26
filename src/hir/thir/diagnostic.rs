//! Semantic errors retain source locations and types through enrichment.
//! Only the final renderer knows the CLI line format used by editors.
use super::{Lowering, SourceFiles, Type};
use crate::source::Position;

pub(super) struct Diagnostic {
    primary: Position,
    reason: Reason,
    related: Vec<(Position, String)>,
    candidates: Vec<Candidate>,
    trace: Vec<(Position, String)>,
    help: Option<String>,
}

enum Reason {
    Message(String),
    Mismatch {
        subject: String,
        expected: Type,
        actual: Type,
    },
    Requirement {
        subject: String,
        missing: String,
        owner: String,
    },
}

struct Candidate {
    declaration: Position,
    argument: Position,
    reason: String,
}

impl Diagnostic {
    fn new(primary: Position, reason: Reason) -> Self {
        Self {
            primary,
            reason,
            related: vec![],
            candidates: vec![],
            trace: vec![],
            help: None,
        }
    }

    pub(super) fn message(primary: Position, message: impl Into<String>) -> Self {
        Self::new(primary, Reason::Message(message.into()))
    }
    pub(super) fn mismatch(
        primary: Position,
        subject: impl Into<String>,
        expected: &Type,
        actual: &Type,
    ) -> Self {
        Self::new(
            primary,
            Reason::Mismatch {
                subject: subject.into(),
                expected: expected.clone(),
                actual: actual.clone(),
            },
        )
    }
    pub(super) fn missing(
        primary: Position,
        subject: String,
        missing: String,
        owner: String,
    ) -> Self {
        Self::new(
            primary,
            Reason::Requirement {
                subject,
                missing,
                owner,
            },
        )
    }
    pub(super) fn note(&mut self, at: Position, note: impl Into<String>) {
        self.related.push((at, note.into()));
    }
    pub(super) fn candidate(&mut self, argument: Position, declaration: Position, reason: String) {
        self.candidates.push(Candidate {
            argument,
            declaration,
            reason,
        });
    }
    pub(super) fn instantiated(&mut self, at: Position, name: &str) {
        self.trace.push((at, name.into()));
    }
    pub(super) fn suggest(&mut self, help: String) {
        self.help = Some(help);
    }
    #[cold]
    pub(super) fn render(self, sources: &SourceFiles) -> String {
        let mut message = match self.reason {
            Reason::Message(text) => text,
            Reason::Mismatch {
                subject,
                expected,
                actual,
            } => format!("{subject} expects {expected:?}, got {actual:?}"),
            Reason::Requirement {
                subject,
                missing,
                owner,
            } => format!("{subject} requires '{missing}' in generic function '{owner}'"),
        };
        if let Some(help) = self.help {
            message.push_str(". ");
            message.push_str(&help);
        }
        let mut lines = vec![self.primary.diagnostic(sources, message)];
        for Candidate {
            argument,
            declaration,
            reason,
        } in self.candidates
        {
            let location = format!(
                "{}:{}:{}",
                sources.path(declaration.file).display(),
                declaration.line,
                declaration.column
            );
            lines.push(argument.diagnostic(sources, format!("candidate at {location}: {reason}")));
        }
        lines.extend(
            self.related
                .into_iter()
                .map(|(p, m)| p.diagnostic(sources, m)),
        );
        lines.extend(
            self.trace
                .into_iter()
                .map(|(at, name)| at.diagnostic(sources, format!("while instantiating '{name}'"))),
        );
        lines.join("\n")
    }
}

impl Lowering<'_, '_> {
    #[cold]
    pub(super) fn mismatch(
        &self,
        at: Position,
        expected: &Type,
        actual: &Type,
        ordinary: impl Into<String>,
    ) -> String {
        self.signatures
            .contracts
            .mismatch(at, expected, actual)
            .unwrap_or_else(|| Diagnostic::message(at, ordinary))
            .render(self.sources)
    }
}
