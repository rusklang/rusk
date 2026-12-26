use self::{rusk_grammar::RuskGrammar, rusk_grammar_trait::Rusk};
use parol_runtime::{ParolError, ParserError};
pub(super) use parol_runtime::{ToSpan, Token};
use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/parol_modules.rs"));

pub(crate) mod layout;
mod rusk_grammar;
pub(super) use rusk_grammar::MAX_DEPTH;

pub(crate) struct Cst<'source> {
    pub(super) root: &'source Rusk<'source>,
    source: &'source str,
}

impl<'source> Cst<'source> {
    pub(super) fn has_line_break_after(&self, node: &impl ToSpan, next_start: usize) -> bool {
        self.source[node.span().end..next_start].contains('\n')
    }

    pub(super) fn text(&self, node: &impl ToSpan) -> &'source str {
        let span = node.span();
        &self.source[span.start..span.end]
    }
}

// Depending on lookahead, Parol points at either half of a split shift.
// Check only the reported location, after parsing has failed, so spaced
// closing angles in nested type arguments remain valid.
fn split_shift(source: &str, offset: usize) -> Option<(usize, usize)> {
    let mut previous = None;
    for token in layout::Scanner::new().tokens(source) {
        let start = token.range.start;
        let raw = token.text;
        if raw.trim().is_empty() || raw.starts_with("//") {
            continue;
        }
        if let Some((first, end, angle)) = previous
            && (first == offset || start == offset)
            && end < start
            && raw.starts_with(angle)
        {
            return Some(rusk_grammar::location(source, first));
        }
        if start > offset {
            break;
        }
        previous = matches!(raw, "<" | ">").then_some((start, token.range.end, raw));
    }
    None
}

// Parol owns the complete tree until the root reduction returns. Consume
// the borrow there, but keep syntax errors ahead of any lowering errors.
pub(super) fn with_cst<T>(
    source: &str,
    path: &Path,
    mut visit: impl FnMut(&Cst<'_>) -> T,
) -> Result<T, String> {
    let mut result = None;
    let mut consume = |root: &Rusk<'_>| {
        result = Some(visit(&Cst { root, source }));
    };
    let mut grammar = RuskGrammar::default();
    grammar.visit = Some(&mut consume);
    parse(source, path, &mut grammar)?;
    Ok(result.expect("a successful parse produces a root"))
}

fn parse<'a>(source: &'a str, path: &Path, grammar: &mut RuskGrammar<'a>) -> Result<(), String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Parsing);
    rusk_grammar::delimiters(source, path)?;
    rusk_parser::parse(source, path, grammar).map_err(|error| {
        if let ParolError::UserError(detail) = &error {
            return format!("{}:{detail}", path.display());
        }
        if let ParolError::ParserError(ParserError::SyntaxErrors { entries }) = &error
            && let Some(first) = entries.first()
        {
            let location = first
                .unexpected_tokens
                .last()
                .map_or(first.error_location.as_ref(), |unexpected| {
                    &unexpected.token
                });
            let text = source.get(location.range()).unwrap_or_default();
            if matches!(text, "<" | ">" | "<=" | ">=")
                && let Some((line, column)) = split_shift(source, location.range().start)
            {
                return format!(
                    "{}:{line}:{column}: syntax error: shift operator must be written without whitespace",
                    path.display()
                );
            }
            let (line, column, detail) = if location.start_line > 0 && !text.is_empty() {
                (
                    location.start_line,
                    location.start_column,
                    format!("unexpected {text:?}"),
                )
            } else {
                let line = 1 + source.bytes().filter(|b| *b == b'\n').count() as u32;
                let tail = source.rsplit('\n').next().unwrap_or_default();
                (
                    line,
                    1 + tail.chars().count() as u32,
                    "unexpected end of input".into(),
                )
            };
            return format!("{}:{line}:{column}: syntax error: {detail}", path.display());
        }
        format!("{}: syntax error: {error}", path.display())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusk_grammar_trait::{Item, Primary, Statement, Unary};

    fn parse_cst(source: &str, path: &Path) -> Result<(), String> {
        with_cst(source, path, |_| ())
    }

    #[test]
    fn locates_the_unexpected_token_or_end_of_input() {
        for (source, expected) in [
            (
                "wt 1;\nwt 1 <=> 2 <=> 3;",
                "2:12: syntax error: unexpected \"<=>\"",
            ),
            ("wt 1 +\n", "2:1: syntax error: unexpected end of input"),
        ] {
            let diagnostic = parse_cst(source, Path::new("example.rusk")).err().unwrap();
            assert_eq!(diagnostic, format!("example.rusk:{expected}"));
        }
    }

    #[test]
    fn delimiter_limit_counts_tokens_and_reports_the_offending_bracket() {
        let source = format!(
            "wt \"{}\"; // {}\nwt {}1{};",
            "[".repeat(150),
            "{".repeat(150),
            "(".repeat(MAX_DEPTH + 1),
            ")".repeat(MAX_DEPTH + 1)
        );
        let error = parse_cst(&source, Path::new("deep.rusk")).err().unwrap();
        assert_eq!(
            error,
            "deep.rusk:2:132: delimiter nesting limit (128) exceeded"
        );
    }

    #[test]
    fn delimiter_budget_never_counts_closers_inside_literals_or_comments() {
        let path = Path::new("depth.rusk");
        for hidden in ["\")\"", "')'", "// )\n"] {
            let source = format!("({hidden}{}", "(".repeat(MAX_DEPTH));
            let message = rusk_grammar::delimiters(&source, path).unwrap_err();
            assert!(message.contains("delimiter nesting limit"), "{source}");
        }
        let at_limit = format!("{}{}", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
        rusk_grammar::delimiters(&at_limit.repeat(4), path).unwrap();
        let deep = format!("{}#[", "(".repeat(MAX_DEPTH));
        let error = rusk_grammar::delimiters(&deep, path).unwrap_err();
        assert_eq!(
            error,
            "depth.rusk:1:129: delimiter nesting limit (128) exceeded"
        );
    }

    #[test]
    fn locates_both_halves_of_split_shifts() {
        for (source, column) in [
            ("wt 1 < < 2;", 6),
            ("wt 1 > // gap\n> 2;", 6),
            ("wt \"a//b\"; wt 1 > // gap\n> 2;", 17),
            ("let n=1;n < <= 2;", 11),
            ("let n=1;n > // gap\n>= 2;", 11),
        ] {
            let diagnostic = parse_cst(source, Path::new("example.rusk")).err().unwrap();
            assert_eq!(
                diagnostic,
                format!(
                    "example.rusk:1:{column}: syntax error: shift operator must be written without whitespace"
                )
            );
        }
        parse_cst("let a: Vec<Vec<Int> > = [[1]];", Path::new("ok.rusk")).unwrap();
    }

    #[test]
    fn keywords_do_not_become_loop_labels() {
        for keyword in ["if", "return", "let", "true", "ref", "wt"] {
            let source = format!("{keyword}: loop {{ break; }}");
            assert!(
                parse_cst(&source, Path::new("bad.rusk")).is_err(),
                "{source}"
            );
        }
        parse_cst("if_ok: loop { break if_ok; }", Path::new("ok.rusk")).unwrap();
    }

    #[test]
    fn truncated_sources_keep_diagnostics_and_do_not_panic() {
        let path = Path::new("partial.rusk");
        for source in [
            "fn f<T, N:Int>(a:Vec<Vec<T>>)->T { return a[N][0]; }",
            "wt match Some(1) { Some(x) => x, None => 0, };",
            "// 日本語\r\nlet a = \"abc\\n\"; wt a[0];",
            "let f = (x:Int) => if x < 0 { -x } else { x };",
        ] {
            let mut files = crate::source::SourceFiles::default();
            let file = files.add(path.into(), Some(source.to_owned()));
            crate::syntax::parse_file(source, file, &files).unwrap();
            for (offset, _) in source.char_indices() {
                let prefix = &source[..offset];
                let parsed = crate::syntax::parse_file(prefix, file, &files);
                if let Err(diagnostic) = parsed {
                    assert!(
                        diagnostic.starts_with("partial.rusk:"),
                        "{prefix:?}: {diagnostic}"
                    );
                    assert!(!diagnostic.contains("panicked"), "{diagnostic}");
                }
            }
        }
    }

    #[test]
    fn preserves_punctuation_and_trivia_in_source_ranges() {
        let source = " \t// first\r\nlet x = (1 + // 加算\r\n 2); // end\n  ";
        with_cst(source, Path::new("example.rusk"), check_trivia).unwrap();
    }

    fn check_trivia(cst: &Cst<'_>) {
        let Item::Statement(item) = cst.root.item.as_ref() else {
            panic!("expected a statement");
        };
        let Statement::CommonStatement(common) = item.statement.as_ref() else {
            panic!("expected a common statement")
        };
        let rusk_grammar_trait::CommonStatement::Declaration(declaration) =
            common.common_statement.as_ref()
        else {
            panic!("expected a declaration");
        };
        let declaration = declaration.declaration.as_ref();
        let initializer = &declaration.declaration_opt0.as_ref().unwrap().initializer;
        let rusk_grammar_trait::Expression::LogicalExpressionExpressionOpt(expression) =
            initializer.expression.as_ref()
        else {
            panic!("expected a logical expression");
        };
        let Unary::Power(expression) = expression
            .logical_expression
            .first
            .logical_and
            .bit_or
            .bit_xor
            .bit_and
            .compared
            .three_way
            .extremum
            .shift
            .sum
            .product
            .unary
            .as_ref()
        else {
            panic!("expected a primary expression");
        };
        let Primary::Parenthesized(expression) = expression.power.postfix.primary.as_ref() else {
            panic!("expected a parenthesized expression");
        };
        let expression = expression.parenthesized.as_ref();

        assert_eq!(cst.text(declaration.let_keyword.as_ref()), "let");
        assert_eq!(cst.text(&initializer.equ), "=");
        assert_eq!(cst.text(&expression.l_paren), "(");
        assert_eq!(cst.text(&expression.r_paren), ")");
        assert_eq!(cst.text(&declaration.semicolon), ";");
        assert_eq!(cst.text(expression), "(1 + // 加算\r\n 2)");
        let span = cst.root.span();
        assert_eq!(&cst.source[..span.start], " \t// first\r\n");
        assert_eq!(&cst.source[span.end..], " // end\n  ");
    }
}

#[cfg(test)]
mod coverage;
