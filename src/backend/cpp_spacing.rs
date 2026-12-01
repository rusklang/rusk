//! Shorten spaces between C++ tokens while preserving the physical lines.
use super::cpp_tokens::{directive_name, name_continue, tokens};

pub(super) fn compact(source: String) -> String {
    let Some(tokens) = tokens(&source) else {
        return source;
    };
    let mut directives = Vec::new();
    for (index, &(start, _)) in tokens.iter().enumerate() {
        let Some(directive) = directive_name(&tokens[index..]) else {
            continue;
        };
        // A macro can observe the original spaces through stringization.
        if directive == "define" {
            return source;
        }
        let begin = source[..start].rfind(['\n', '\r']).map_or(0, |i| i + 1);
        let end = source[start..]
            .find(['\n', '\r'])
            .map_or(source.len(), |i| start + i + 1);
        directives.push(begin..end);
    }
    let mut directives = directives.into_iter().peekable();
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0;
    let mut previous = None;
    for (start, token) in tokens {
        while directives.peek().is_some_and(|line| line.end <= start) {
            directives.next();
        }
        let gap = &source[cursor..start];
        let directive = directives.peek().is_some_and(|line| line.contains(&start));
        let horizontal = |text: &str| text.bytes().all(|byte| matches!(byte, b' ' | b'\t'));
        let indentation = gap
            .rsplit_once(['\n', '\r'])
            .is_some_and(|(_, tail)| horizontal(tail))
            || (previous.is_none() && horizontal(gap));
        if directive {
            output.push_str(gap);
        } else if indentation {
            output.push_str(gap.trim_end_matches([' ', '\t']));
        } else if !horizontal(gap) {
            output.push_str(gap);
        } else if !gap.is_empty() && previous.is_some_and(|left| needs_space(left, token)) {
            output.push(' ');
        }
        output.push_str(token);
        cursor = start + token.len();
        previous = Some(token);
    }
    output.push_str(&source[cursor..]);
    output
}

fn needs_space(left: &str, right: &str) -> bool {
    let a = *left.as_bytes().last().unwrap();
    let b = right.as_bytes()[0];
    if (name_continue(a) && name_continue(b))
        || matches!(a, b'\'' | b'"' | b'\\')
        || matches!(b, b'\'' | b'"' | b'\\')
    {
        // Literal prefixes, suffixes and universal character names can span tokens.
        return true;
    }
    let number = |text: &str| {
        let bytes = text.as_bytes();
        bytes[0].is_ascii_digit()
            || (bytes[0] == b'.' && bytes.get(1).is_some_and(u8::is_ascii_digit))
    };
    if (number(left)
        && (b == b'.'
            || name_continue(b)
            || (matches!(a, b'e' | b'E' | b'p' | b'P') && matches!(b, b'+' | b'-'))))
        || (a == b'.' && number(right))
    {
        return true;
    }
    // The tokenizer exposes punctuation as single characters. Keep gaps
    // that could form a multi-character punctuator or a comment.
    matches!(
        &[a, b],
        b"++"
            | b"--"
            | b"->"
            | b"<<"
            | b">>"
            | b"<="
            | b">="
            | b"=="
            | b"!="
            | b"&&"
            | b"||"
            | b"+="
            | b"-="
            | b"*="
            | b"/="
            | b"%="
            | b"&="
            | b"|="
            | b"^="
            | b"::"
            | b".*"
            | b".."
            | b"<:"
            | b":>"
            | b"<%"
            | b"%>"
            | b"%:"
            | b"##"
            | b"//"
            | b"/*"
            | b"*/"
            | b"??"
            | b">*"
            | b"=>"
            | b":%"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_keeps_token_boundaries_comments_and_preprocessor_lines() {
        let source = concat!(
            "  #include <string>\n",
            "  auto a = p + + q; // compiled comment\n",
            "  auto b = a / * p;\n",
            "  auto c = 0x1e + 2;\n",
            "  auto d = R\"tag( preserve   this\nindent )tag\";\n",
            "  auto e = p < ::thing;\n",
            "  auto f = 1.0 . thing;\n",
            "  auto g = 1. e2;\n",
        );
        assert_eq!(
            compact(source.into()),
            concat!(
                "  #include <string>\n",
                "auto a=p+ +q; // compiled comment\n",
                "auto b=a/ *p;\n",
                "auto c=0x1e +2;\n",
                "auto d=R\"tag( preserve   this\nindent )tag\";\n",
                "auto e=p< ::thing;\n",
                "auto f=1.0 .thing;\n",
                "auto g=1. e2;\n",
            )
        );
        let macro_ = "%: define STR(x) #x\nconst char* s = STR(a   + b);\n";
        assert_eq!(compact(macro_.into()), macro_);
    }
}
