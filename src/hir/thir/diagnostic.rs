//! Semantic errors retain source locations and types through enrichment.
//! Only the final renderer knows the CLI line format used by editors.
use super::{Lowering, SourceFiles, Type};
use crate::source::Position;
use std::rc::Rc;

/// A single, shared chain follows a specialization through the pending queue.
pub(super) struct Instantiation {
    pub(super) name: String,
    pub(super) site: Position,
    pub(super) caller: Option<Rc<Instantiation>>,
}

/// Keep semantic errors structured until their instantiation sites are known.
/// Calls into earlier stages can also return an existing CLI diagnostic.
pub(super) enum Failure {
    Semantic(Box<Diagnostic>),
    Report(String),
}

impl From<String> for Failure {
    fn from(report: String) -> Self {
        Self::Report(report)
    }
}

impl From<Diagnostic> for Failure {
    fn from(diagnostic: Diagnostic) -> Self {
        Self::Semantic(Box::new(diagnostic))
    }
}

impl Failure {
    pub(super) fn render(
        self,
        trace: Option<&Instantiation>,
        definition: Position,
        sources: &SourceFiles,
    ) -> String {
        let frames = std::iter::successors(trace, |parent| parent.caller.as_deref());
        let mut diagnostic = match self {
            Self::Semantic(d) => *d,
            Self::Report(mut report) => {
                if sources.is_library(definition.file)
                    && let Some(frame) = frames.clone().find(|f| !sources.is_library(f.site.file))
                {
                    let primary = frame.site.diagnostic(
                        sources,
                        format!("cannot instantiate '{}' with these arguments", frame.name),
                    );
                    report = format!("{primary}\n{report}");
                }
                for frame in frames {
                    trace_line(&mut report, sources, frame.site, &frame.name);
                }
                return report;
            }
        };
        for frame in frames {
            diagnostic.instantiated(frame.site, &frame.name);
        }
        diagnostic.render(sources)
    }
}

fn trace_line(report: &mut String, sources: &SourceFiles, at: Position, name: &str) {
    report.push('\n');
    report.push_str(&at.diagnostic(sources, format!("while instantiating '{name}'")));
}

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
        subject: Subject,
        expected: Type,
        actual: Type,
    },
    Requirement {
        subject: String,
        receiver: Type,
        provider: String,
        argument: Option<Type>,
        owner: String,
    },
}

enum Subject {
    Parameter(String),
    Result(Option<String>),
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
                subject: Subject::Parameter(subject.into()),
                expected: expected.clone(),
                actual: actual.clone(),
            },
        )
    }
    pub(super) fn result(
        primary: Position,
        name: Option<&str>,
        expected: Type,
        actual: Type,
    ) -> Self {
        Self::new(
            primary,
            Reason::Mismatch {
                subject: Subject::Result(name.map(str::to_owned)),
                expected,
                actual,
            },
        )
    }
    pub(super) fn missing(
        primary: Position,
        subject: String,
        receiver: Type,
        provider: String,
        argument: Option<Type>,
        owner: String,
    ) -> Self {
        Self::new(
            primary,
            Reason::Requirement {
                subject,
                receiver,
                provider,
                argument,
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
            } => match subject {
                Subject::Parameter(subject) => {
                    format!("{subject} expects {expected:?}, got {actual:?}")
                }
                Subject::Result(Some(name)) => {
                    format!("expected {expected:?}, got {actual:?} from '{name}'")
                }
                Subject::Result(None) => format!("expected {expected:?}, got {actual:?}"),
            },
            Reason::Requirement {
                subject,
                receiver,
                provider,
                argument,
                owner,
            } => {
                let arg = argument.map(|t| format!("<{t:?}>")).unwrap_or_default();
                format!(
                    "{subject} requires '{receiver:?}: {provider}{arg}' in generic function '{owner}'"
                )
            }
        };
        if let Some(help) = self.help {
            message.push_str(". ");
            message.push_str(&help);
        }
        // Point to the nearest visible call, even through several library
        // adapters. An explicit include keeps its own clickable location.
        let mut primary = self.primary;
        let mut related = self.related;
        if sources.is_library(primary.file)
            && let Some((site, _)) = self
                .trace
                .iter()
                .find(|(at, _)| !sources.is_library(at.file))
        {
            related.insert(0, (primary, "required here".into()));
            primary = *site;
        }
        let mut lines = vec![primary.diagnostic(sources, message)];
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
        lines.extend(related.into_iter().map(|(p, m)| p.diagnostic(sources, m)));
        let mut report = lines.join("\n");
        for (at, name) in self.trace {
            trace_line(&mut report, sources, at, &name);
        }
        report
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
