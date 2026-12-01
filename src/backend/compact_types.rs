//! Reuse the common const reference to an object handle in compact C++.
use super::cpp_tokens::{directive_name, matching_delimiter, tokens};
use std::ops::Range;

pub(super) fn alias_const_objects(source: String) -> String {
    let Some(tokens) = tokens(&source) else {
        return source;
    };
    if tokens.iter().any(|token| token.1 == "C")
        || (0..tokens.len()).any(|index| {
            matches!(
                directive_name(&tokens[index..]),
                Some("define" | "if" | "ifdef" | "ifndef" | "pragma")
            )
        })
    {
        return source;
    }
    let Some((object, insertion)) = object_definition(&source, &tokens) else {
        return source;
    };
    let declaration = format!("template<class T>using C=const {object}<T>&;\n");
    let mut edits = Vec::new();
    for (index, &(start, _)) in tokens.iter().enumerate() {
        if start >= insertion
            && let Some((prefix, suffix)) = const_reference(&source, &tokens, index, object)
        {
            edits.extend([(prefix, "C<"), (suffix, "")]);
        }
    }
    // Compare the surviving spelling after the final whitespace pass.
    if edits.len() / 2 * ("const ".len() + object.len()) <= declaration.len() {
        return source;
    }
    edits.push((insertion..insertion, &declaration));
    edits.sort_unstable_by_key(|(range, _)| (range.start, range.end));
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0;
    for (range, text) in edits {
        output.push_str(&source[cursor..range.start]);
        output.push_str(text);
        cursor = range.end;
    }
    output.push_str(&source[cursor..]);
    output
}

fn object_definition<'a>(source: &str, tokens: &[(usize, &'a str)]) -> Option<(&'a str, usize)> {
    tokens.windows(16).find_map(|window| {
        let [
            (_, "template"),
            (_, "<"),
            (_, "class"),
            (_, param),
            (_, ">"),
            (_, "using"),
            (_, object @ ("O" | "Obj")),
            (_, "="),
            (_, "std"),
            (_, ":"),
            (_, ":"),
            (_, "shared_ptr"),
            (_, "<"),
            (_, argument),
            (_, ">"),
            (semicolon, ";"),
        ] = window
        else {
            return None;
        };
        (*param == *argument && source.as_bytes().get(semicolon + 1) == Some(&b'\n'))
            .then_some((*object, semicolon + 2))
    })
}

fn const_reference(
    source: &str,
    tokens: &[(usize, &str)],
    start: usize,
    object: &str,
) -> Option<(Range<usize>, Range<usize>)> {
    let [(begin, "const"), (name, found), (open, "<"), ..] = &tokens[start..] else {
        return None;
    };
    if *found != object
        || start
            .checked_sub(1)
            .is_some_and(|previous| tokens[previous].1 == "volatile")
        || !source[begin + "const".len()..*name].bytes().all(horizontal)
        || !source[name + object.len()..*open].bytes().all(horizontal)
    {
        return None;
    }
    let close = matching_delimiter(tokens, start + 2, "<", ">")?;
    let (reference, "&") = *tokens.get(close + 1)? else {
        return None;
    };
    if tokens.get(close + 2).is_some_and(|token| token.1 == "&")
        || tokens[start + 3..close].iter().any(|&(_, token)| {
            matches!(
                token,
                "(" | ")" | "[" | "]" | "{" | "}" | "?" | ";" | "#" | "="
            )
        })
    {
        return None;
    }
    Some((*begin..open + 1, reference..reference + 1))
}

fn horizontal(b: u8) -> bool {
    matches!(b, b' ' | b'\t')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_const_reference_aliases_keep_other_reference_types() {
        let prefix = "template<class T>using O=std::shared_ptr<T>;\n";
        let repeated = "void f(const O<O<int>>&v);\n".repeat(8);
        let other = "void g(volatile const O<int>&v,const O<int>&&r,const /*hint*/ O<int>&s);\n";
        let actual = alias_const_objects(format!("{prefix}{repeated}{other}"));
        assert!(actual.contains("template<class T>using C=const O<T>&;\n"));
        assert_eq!(actual.matches("void f(C<O<int>>v);").count(), 8);
        assert!(actual.ends_with(other));
        let collision = format!("{prefix}int C;\n{repeated}");
        assert_eq!(alias_const_objects(collision.clone()), collision);
    }
}
