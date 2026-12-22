//! Formatting uses the same scanner and reductions as compilation.
use super::{
    RuskGrammar,
    rusk_parser::{TERMINAL_NAMES, rusk_grammar_scanner::RuskGrammarScanner},
};
use std::{collections::BTreeSet, ops::Range, path::Path};

#[derive(Default)]
pub(crate) struct LayoutHints {
    pub angles: BTreeSet<usize>,
    pub unary: BTreeSet<usize>,
    pub joint_operators: BTreeSet<usize>,
    pub blocks: BTreeSet<usize>,
    pub declaration_ends: BTreeSet<usize>,
    pub do_while_conditions: BTreeSet<usize>,
    pub indexes: BTreeSet<usize>,
    pub directives: BTreeSet<usize>,
}

pub(crate) type TokenRoles = [bool; 8];

impl LayoutHints {
    // Keep the destructuring exhaustive: a new parser hint must participate
    // in the format round-trip check or be deliberately excluded.
    pub(crate) fn roles(&self, offset: usize) -> TokenRoles {
        let Self {
            angles,
            unary,
            joint_operators,
            blocks,
            declaration_ends,
            do_while_conditions,
            indexes,
            directives,
        } = self;
        [
            angles,
            unary,
            joint_operators,
            blocks,
            declaration_ends,
            do_while_conditions,
            indexes,
            directives,
        ]
        .map(|set| set.contains(&offset))
    }
}

pub(crate) fn parse_layout(text: &str, file: &str) -> Result<LayoutHints, String> {
    let mut grammar = RuskGrammar::default();
    grammar.layout = Some(LayoutHints::default());
    super::parse(text, Path::new(file), &mut grammar)?;
    Ok(grammar.layout.unwrap())
}

pub(crate) struct Token<'a> {
    pub kind: &'static str,
    pub text: &'a str,
    pub range: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommentKind {
    File,
    Declaration,
    Ordinary,
}

impl Token<'_> {
    pub fn is_comment(&self) -> bool {
        self.kind == "LineComment"
    }

    pub fn comment_kind(&self) -> Option<CommentKind> {
        self.is_comment().then(|| {
            if self.text.starts_with("//!") {
                CommentKind::File
            } else if self.text.starts_with("///") && !self.text.starts_with("////") {
                CommentKind::Declaration
            } else {
                CommentKind::Ordinary
            }
        })
    }
}

pub(crate) fn tokenize(text: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    scan(text, |token| {
        if token.kind != "Whitespace" {
            tokens.push(token);
        }
    });
    tokens
}

// The delimiter budget and split-shift diagnostics need the original
// scanner spans, including line endings consumed by comment tokens.
pub(super) struct Scanner(RuskGrammarScanner);

impl Scanner {
    pub(super) fn new() -> Self {
        Self(RuskGrammarScanner::new())
    }

    pub(super) fn tokens<'a>(&'a self, source: &'a str) -> impl Iterator<Item = Token<'a>> {
        self.0.find_matches(source, 0).map(|found| Token {
            kind: TERMINAL_NAMES[found.token_type],
            text: &source[found.span.clone()],
            range: found.span,
        })
    }
}

// Preserve the exact byte ranges before layout and documentation skip whitespace.
fn scan<'a>(text: &'a str, mut emit: impl FnMut(Token<'a>)) {
    for Token {
        mut kind,
        range,
        text: raw,
    } in Scanner::new().tokens(text)
    {
        let mut end = range.end;
        if raw.trim().is_empty() {
            kind = "Whitespace";
        } else if kind == "LineComment" {
            end = range.start + raw.trim_end_matches(['\r', '\n']).len();
        }
        emit(Token {
            kind,
            text: &text[range.start..end],
            range: range.start..end,
        });
        if end < range.end {
            emit(Token {
                kind: "Whitespace",
                text: &text[end..range.end],
                range: end..range.end,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reconstruct(source: &str) -> Vec<CommentKind> {
        let mut result = String::new();
        let mut comments = Vec::new();
        scan(source, |token| {
            assert_eq!(result.len(), token.range.start);
            assert_eq!(token.text, &source[token.range.clone()]);
            result.push_str(token.text);
            comments.extend(token.comment_kind());
        });
        assert_eq!(result, source);
        comments
    }

    #[test]
    fn preserves_labels_literals_comments_and_line_endings() {
        let source = "//! file\r\n/// 説明\r\nfn f(){outer // label\n :loop{wt \"// \\\"\", '\\n';break outer;}}\r\n//// ordinary\n";
        use CommentKind::*;
        assert_eq!(reconstruct(source), [File, Declaration, Ordinary, Ordinary]);
    }

    #[test]
    fn retains_invalid_source_before_parsing() {
        for source in [
            "",
            "\0あ@",
            "\"unfinished",
            "//no newline",
            "\r\n\t ",
            "let \"a\nb\";",
        ] {
            reconstruct(source);
        }
    }
}
