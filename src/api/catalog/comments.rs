//! Attach comments to the following declaration by the position of its name.
use crate::syntax::layout::{CommentKind, Token, tokenize};
use std::collections::BTreeMap;

type Notes = BTreeMap<(u32, u32), String>;

fn body(text: &str) -> &str {
    text[3..].strip_prefix(' ').unwrap_or(&text[3..])
}

fn own_line(text: &str, token: &Token<'_>) -> bool {
    text[..token.range.start]
        .rsplit(['\r', '\n'])
        .next()
        .unwrap()
        .trim()
        .is_empty()
}

pub(super) fn collect(text: &str) -> (String, Notes) {
    let mut file = Vec::new();
    let mut notes = Notes::new();
    let mut pending = Vec::new();
    let mut first = true;
    let mut in_attribute = false;
    let mut name_note = None;
    let mut line = 1u32;
    let mut start = 0;
    let mut last = 0;
    let mut last_file = None;
    for token in tokenize(text) {
        let offset = token.range.start;
        let previous = line;
        for (i, c) in text[last..offset].match_indices('\n') {
            start = last + i + c.len();
            line += 1;
        }
        last = offset;
        if line > previous + 1 {
            pending.clear();
        }
        if token.text == "#[" {
            in_attribute = true;
            continue;
        }
        if in_attribute {
            in_attribute = token.text != "]";
            continue;
        }
        if let Some(kind) = token.comment_kind() {
            let separate = own_line(text, &token);
            if separate && kind == CommentKind::Declaration {
                pending.push(body(token.text));
            } else {
                pending.clear();
            }
            if first && separate && kind == CommentKind::File {
                if last_file.is_some_and(|prev| line > prev + 1) {
                    file.push("");
                }
                file.push(body(token.text));
                last_file = Some(line);
            }
            continue;
        }
        first = false;
        let leading = (!pending.is_empty()).then(|| pending.join("\n"));
        pending.clear();
        if matches!(
            token.text,
            "fn" | "type" | "struct" | "enum" | "trait" | "const"
        ) {
            name_note = leading;
        } else if let Some(description) = name_note.take().or(leading) {
            let column = text[start..offset].chars().count() as u32 + 1;
            notes.insert((line, column), description);
        }
    }
    (file.join("\n"), notes)
}
