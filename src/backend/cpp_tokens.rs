//! C++ token boundaries for compacting compiler-owned output. Native user
//! fragments bypass these transformations.

pub(super) fn identifier(text: &str) -> bool {
    text.as_bytes().first().is_some_and(|&b| name_start(b)) && text.bytes().all(name_continue)
}

fn name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || !b.is_ascii()
}

pub(super) fn name_continue(b: u8) -> bool {
    name_start(b) || b.is_ascii_digit()
}

pub(super) fn directive_name<'a>(tokens: &[(usize, &'a str)]) -> Option<&'a str> {
    match tokens {
        [(_, "#"), (_, name), ..] => Some(name),
        [(percent, "%"), (colon, ":"), (_, name), ..] if *colon == percent + 1 => Some(name),
        _ => None,
    }
}

fn quoted_end(bytes: &[u8], start: usize) -> Option<usize> {
    let quote = bytes[start];
    let mut end = start + 1;
    while let Some(&b) = bytes.get(end) {
        end += 1;
        if b == quote {
            return Some(end);
        }
        if b == b'\\' {
            end += 1;
        }
    }
    None
}

fn raw_end(text: &str, quote: usize) -> Option<usize> {
    let rest = &text[quote + 1..];
    let open = rest.find('(')?;
    let delimiter = &rest[..open];
    if delimiter.len() > 16 {
        return None;
    }
    let close = format!("){delimiter}\"");
    let tail = &rest[open + 1..];
    Some(quote + open + 2 + tail.find(&close)? + close.len())
}

fn number_end(bytes: &[u8], start: usize) -> usize {
    let mut end = start + 1;
    while let Some(&b) = bytes.get(end) {
        let continues = name_continue(b)
            || b == b'.'
            || (b == b'\'' && bytes.get(end + 1).is_some_and(|&b| name_continue(b)))
            || (matches!(b, b'+' | b'-') && matches!(bytes[end - 1], b'e' | b'E' | b'p' | b'P'));
        if !continues {
            break;
        }
        end += 1;
    }
    end
}

/// Comments and whitespace are absent. Literals occupy one token.
pub(super) fn tokens(text: &str) -> Option<Vec<(usize, &str)>> {
    // Token pasting and line splices can form identifiers absent from the source.
    if has_token_construction(text) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let rest = &text[start..];
        if bytes[start].is_ascii_whitespace() {
            start += 1;
            continue;
        }
        if rest.starts_with("//") {
            start += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if let Some(comment) = rest.strip_prefix("/*") {
            start += comment.find("*/")? + 4;
            continue;
        }
        let end = match bytes[start] {
            b'"' | b'\'' => quoted_end(bytes, start)?,
            b if b.is_ascii_digit()
                || (b == b'.' && bytes.get(start + 1).is_some_and(u8::is_ascii_digit)) =>
            {
                number_end(bytes, start)
            }
            b if name_start(b) => {
                let end = start + rest.bytes().take_while(|&b| name_continue(b)).count();
                if bytes.get(end) == Some(&b'"')
                    && matches!(&text[start..end], "R" | "u8R" | "uR" | "UR" | "LR")
                {
                    raw_end(text, end)?
                } else {
                    end
                }
            }
            _ => start + 1,
        };
        tokens.push((start, &text[start..end]));
        start = end;
    }
    Some(tokens)
}

pub(super) fn has_token_construction(text: &str) -> bool {
    text.contains("##")
        || text.contains("%:%:")
        || text.lines().any(|line| line.trim_end().ends_with('\\'))
}

pub(super) fn matching_delimiter(
    tokens: &[(usize, &str)],
    start: usize,
    open: &str,
    close: &str,
) -> Option<usize> {
    let mut depth = 1;
    for (index, &(_, token)) in tokens.iter().enumerate().skip(start + 1) {
        if token == open {
            depth += 1;
        } else if token == close {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}
