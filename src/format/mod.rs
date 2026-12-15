//! Syntax-aware formatting backed by lossless tokens from the grammar scanner.
mod files;
mod pretty;
use crate::syntax::layout::{LayoutHints, Token, parse_layout, tokenize};
pub(crate) use files::run;
use pretty::Doc;
use std::collections::{BTreeMap, BTreeSet};

const WIDTH: usize = 100;

pub(crate) fn source(text: &str, file: &str) -> Result<String, String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Formatting);
    let layout = Layout::parse(text, file)?;
    let result = layout
        .sequence(0, layout.tokens.len(), Context::Top)
        .render(WIDTH);
    // Lookahead can change the scanner's terminal for '>' when spaces
    // separate type arguments from operators. Compare grammatical roles.
    let formatted = Layout::parse(&result, file)?;
    if !layout.signature().eq(formatted.signature()) {
        return Err(format!(
            "{file}: formatting would change source tokens or comment attachment"
        ));
    }
    Ok(result)
}

fn line_breaks(text: &str) -> usize {
    text.bytes()
        .enumerate()
        .filter(|&(i, b)| b == b'\n' || (b == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n')))
        .take(2)
        .count()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Top,
    Block,
    Fields,
    List,
    Array,
}

struct Layout<'a> {
    source: &'a str,
    tokens: Vec<Token<'a>>,
    hints: LayoutHints,
    angles: BTreeSet<usize>,
    pairs: BTreeMap<usize, usize>,
}

impl<'a> Layout<'a> {
    fn signature(&self) -> impl Iterator<Item = (&'a str, [bool; 8], usize)> + '_ {
        self.tokens.iter().enumerate().map(|(i, token)| {
            let start = &token.range.start;
            let h = &self.hints;
            let roles = [
                &h.angles,
                &h.unary,
                &h.joint_operators,
                &h.blocks,
                &h.declaration_ends,
                &h.do_while_conditions,
                &h.indexes,
                &h.directives,
            ]
            .map(|set| set.contains(start));
            // Keep an inline comment inline, and a detached paragraph detached.
            let gap = if i > 0 && (token.is_comment() || self.tokens[i - 1].is_comment()) {
                line_breaks(&self.source[self.tokens[i - 1].range.end..*start])
            } else {
                0
            };
            (token.text, roles, gap)
        })
    }

    fn parse(source: &'a str, file: &str) -> Result<Self, String> {
        let tokens = tokenize(source);
        let hints = if source
            .lines()
            .all(|line| line.trim().is_empty() || line.trim_start().starts_with("//"))
        {
            LayoutHints::default()
        } else {
            parse_layout(source, file)?
        };
        let angles = tokens
            .iter()
            .enumerate()
            .filter_map(|(i, t)| hints.angles.contains(&t.range.start).then_some(i))
            .collect::<BTreeSet<_>>();
        let mut pairs = BTreeMap::new();
        let mut stack = vec![];
        for (i, token) in tokens.iter().enumerate() {
            if token.is_comment() {
                continue;
            }
            if stack.len() > 256 {
                return Err(format!("{file}: formatter nesting limit exceeded"));
            }
            match token.text {
                "(" | "[" | "{" => stack.push((i, token.text)),
                "<" if angles.contains(&i) => stack.push((i, "<")),
                ")" | "]" | "}" => {
                    let Some((open, kind)) = stack.pop() else {
                        return Err(format!("{file}: unmatched closing delimiter"));
                    };
                    if !matches!((kind, token.text), ("(", ")") | ("[", "]") | ("{", "}")) {
                        return Err(format!("{file}: mismatched delimiters"));
                    }
                    pairs.insert(open, i);
                }
                ">" if stack.last().is_some_and(|(_, kind)| *kind == "<") => {
                    let (open, _) = stack.pop().unwrap();
                    pairs.insert(open, i);
                }
                _ => {}
            }
        }
        if !stack.is_empty() {
            return Err(format!("{file}: unclosed delimiter"));
        }
        Ok(Self {
            source,
            tokens,
            hints,
            angles,
            pairs,
        })
    }

    fn sequence(&self, start: usize, end: usize, context: Context) -> Doc<'a> {
        let mut docs = vec![];
        let mut previous = None;
        let mut index = start;
        while index < end {
            if let Some(last) = previous
                && let Some(separator) = self.separator(last, index, context)
            {
                docs.push(separator);
            }
            let token = &self.tokens[index];
            if let Some(&close) = self.pairs.get(&index) {
                let inner_context = match token.text {
                    "{" if self.hints.blocks.contains(&token.range.start) => Context::Block,
                    "{" => Context::Fields,
                    "[" => Context::Array,
                    _ => Context::List,
                };
                let inner = self.sequence(index + 1, close, inner_context);
                let doc = if close == index + 1 {
                    Doc::sequence(vec![
                        Doc::Text(token.text),
                        Doc::Text(self.tokens[close].text),
                    ])
                } else if token.text == "{" {
                    let prefix = self.opening_separator(index, Doc::Line);
                    Doc::sequence(vec![
                        Doc::Text("{"),
                        Doc::sequence(vec![prefix, inner]).nest(),
                        Doc::Line,
                        Doc::Text("}"),
                    ])
                } else {
                    let prefix = self.opening_separator(index, Doc::Soft);
                    Doc::sequence(vec![
                        Doc::Text(token.text),
                        Doc::sequence(vec![prefix, inner]).nest(),
                        Doc::Soft,
                        Doc::Text(self.tokens[close].text),
                    ])
                    .group()
                };
                docs.push(doc);
                previous = Some(close);
                index = close + 1;
            } else {
                docs.push(Doc::Text(token.text));
                previous = Some(index);
                index += 1;
            }
        }
        if let Some(i) = previous
            && self.tokens[i].is_comment()
        {
            let detached = end < self.tokens.len()
                && line_breaks(
                    &self.source[self.tokens[i].range.end..self.tokens[end].range.start],
                ) > 1;
            docs.push(if detached { Doc::Blank } else { Doc::Line });
        }
        Doc::sequence(docs)
    }

    fn opening_separator(&self, open: usize, default: Doc<'a>) -> Doc<'a> {
        let next = &self.tokens[open + 1];
        if !next.is_comment() {
            return default;
        }
        match line_breaks(&self.source[self.tokens[open].range.end..next.range.start]) {
            0 => Doc::Text(" "),
            1 => Doc::Line,
            _ => Doc::Blank,
        }
    }

    fn separator(&self, previous: usize, next: usize, context: Context) -> Option<Doc<'a>> {
        let a = &self.tokens[previous];
        let b = &self.tokens[next];
        let gap = &self.source[a.range.end..b.range.start];
        let newlines = line_breaks(gap);
        if a.is_comment() {
            return Some(if newlines > 1 { Doc::Blank } else { Doc::Line });
        }
        if b.is_comment() {
            return Some(if newlines > 1 {
                Doc::Blank
            } else if newlines > 0 {
                Doc::Line
            } else {
                Doc::Text(" ")
            });
        }
        if self.hints.declaration_ends.contains(&a.range.start) && b.text != ";" {
            return Some(if newlines > 1 { Doc::Blank } else { Doc::Line });
        }
        if a.text == "#" {
            return None;
        }
        if self.hints.directives.contains(&a.range.start) {
            return Some(Doc::Line);
        }
        if a.text == ";" {
            return Some(if matches!(context, Context::Array | Context::List) {
                Doc::Text(" ")
            } else if newlines > 1 {
                Doc::Blank
            } else {
                Doc::Line
            });
        }
        if a.text == "," {
            return Some(match context {
                Context::Fields => {
                    if newlines > 1 {
                        Doc::Blank
                    } else {
                        Doc::Line
                    }
                }
                Context::List | Context::Array => Doc::Space,
                _ => Doc::Text(" "),
            });
        }
        if matches!(b.text, ";" | "," | ":" | "." | "::" | "?!")
            || self.angles.contains(&next)
            || self.hints.joint_operators.contains(&b.range.start)
        {
            return None;
        }
        if matches!(a.text, "." | "::") {
            return None;
        }
        if self.hints.unary.contains(&a.range.start) {
            return if self.hints.unary.contains(&b.range.start) {
                Some(Doc::Text(" "))
            } else {
                None
            };
        }
        if b.text == "[" && self.hints.indexes.contains(&b.range.start) {
            return None;
        }
        if b.text == "("
            && !matches!(
                a.text,
                "if" | "while"
                    | "for"
                    | "return"
                    | "wt"
                    | "wr"
                    | "wf"
                    | "in"
                    | "let"
                    | "="
                    | "=>"
                    | ":"
            )
        {
            // Operators still need a space before a parenthesized operand.
            let type_close = a.text == ">"
                && self
                    .angles
                    .iter()
                    .any(|open| self.pairs.get(open) == Some(&previous));
            if a.kind == "Identifier" || matches!(a.text, ")" | "]" | "}" | "?!") || type_close {
                return None;
            }
        }
        if a.text == "}"
            && !self.hints.do_while_conditions.contains(&b.range.start)
            && !matches!(
                b.text,
                "else"
                    | "("
                    | "["
                    | "{"
                    | "+"
                    | "-"
                    | "*"
                    | "**"
                    | "/"
                    | "%"
                    | "=="
                    | "!="
                    | "<"
                    | ">"
                    | "<="
                    | ">="
                    | "<=>"
                    | "<?"
                    | ">?"
                    | "&&"
                    | "||"
                    | "&"
                    | "|"
                    | "^"
                    | "??"
                    | ".."
                    | "="
                    | "+="
                    | "-="
                    | "*="
                    | "/="
                    | "%="
                    | "**="
                    | "&="
                    | "|="
                    | "^="
                    | "<?="
                    | ">?="
                    | "=>"
            )
        {
            return Some(if newlines > 1 { Doc::Blank } else { Doc::Line });
        }
        Some(Doc::Text(" "))
    }
}

#[cfg(test)]
mod tests;
