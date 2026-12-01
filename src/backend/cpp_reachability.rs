//! Reachability within the finalized, compiler-owned C++ translation unit.
use super::cpp_tokens::{directive_name, identifier, matching_delimiter};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

pub(crate) struct RuntimeResource {
    pub source: Range<usize>,
    pub names: BTreeSet<String>,
}

struct Declaration<'a> {
    name: &'a str,
    tokens: Range<usize>,
    source: Range<usize>,
    forward: bool,
    trim_attributes: bool,
}

pub(super) fn edits(
    source: &str,
    tokens: &[(usize, &str)],
    runtime: &[RuntimeResource],
) -> Vec<(Range<usize>, String)> {
    if (0..tokens.len()).any(|index| {
        matches!(
            directive_name(&tokens[index..]),
            Some("if" | "ifdef" | "ifndef" | "pragma")
        )
    }) {
        return Vec::new();
    }
    let mut declarations = Vec::new();
    for resource in runtime {
        if let Some(items) = runtime_declarations(source, tokens, resource) {
            declarations.extend(items);
        }
    }
    let mut depth = 0_usize;
    let mut index = runtime.last().map_or(0, |resource| {
        tokens.partition_point(|&(offset, _)| offset < resource.source.end)
    });
    while index < tokens.len() {
        if depth == 0
            && let Some(function) = function(source, tokens, index)
        {
            index = function.tokens.end;
            declarations.push(function);
        } else {
            match tokens[index].1 {
                "{" => depth += 1,
                "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
            index += 1;
        }
    }
    let candidates: BTreeSet<_> = declarations
        .iter()
        .filter(|function| !function.forward)
        .map(|function| function.name)
        .collect();
    declarations.retain(|function| candidates.contains(function.name));

    let references = |tokens: &[(usize, &'_ str)], names: &mut BTreeSet<_>| {
        names.extend(
            tokens
                .iter()
                .map(|token| token.1)
                .filter_map(|name| candidates.get(name).copied()),
        );
    };
    let mut roots = BTreeSet::new();
    let mut dependencies = BTreeMap::<_, BTreeSet<_>>::new();
    let mut cursor = 0;
    for function in &declarations {
        references(&tokens[cursor..function.tokens.start], &mut roots);
        references(
            &tokens[function.tokens.clone()],
            dependencies.entry(function.name).or_default(),
        );
        cursor = function.tokens.end;
    }
    references(&tokens[cursor..], &mut roots);

    let mut pending: Vec<_> = roots.into_iter().collect();
    let mut live = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if live.insert(name) {
            pending.extend(dependencies[&name].iter().copied());
        }
    }

    let mut edits = Vec::new();
    for function in declarations {
        if !live.contains(function.name) {
            edits.push((function.source, String::new()));
        } else if function.trim_attributes {
            let text = &source[function.source.clone()];
            edits.push((function.source, text.replace("[[maybe_unused]] ", "")));
        }
    }
    edits
}

fn function<'a>(
    source: &str,
    tokens: &[(usize, &'a str)],
    start: usize,
) -> Option<Declaration<'a>> {
    let [
        (offset, "["),
        (_, "["),
        (_, "maybe_unused"),
        (_, "]"),
        (_, "]"),
        (_, "static"),
        ..,
    ] = &tokens[start..]
    else {
        return None;
    };
    if *offset > 0 && source.as_bytes()[offset - 1] != b'\n' {
        return None;
    }
    let head = &tokens[start + 6..];
    let open = head
        .iter()
        .position(|&(_, token)| matches!(token, "(" | "{" | ";" | "#"))?;
    if open < 2 || head[open].1 != "(" || !identifier(head[open - 1].1) {
        return None;
    }
    let name = head[open - 1].1;
    let close = matching_delimiter(tokens, start + 6 + open, "(", ")")? + 1;
    let forward = tokens.get(close)?.1 == ";";
    let end = match tokens.get(close)?.1 {
        ";" => close,
        "{" => matching_delimiter(tokens, close, "{", "}")?,
        _ => return None,
    };
    let stop = tokens[end].0 + 1;
    if !source[stop..].starts_with('\n') {
        return None;
    }
    let begin = if !forward && *offset > 0 {
        let before = source[..offset - 1].rfind('\n').map_or(0, |i| i + 1);
        if source[before..*offset].starts_with("// Rusk function ") {
            before
        } else {
            *offset
        }
    } else {
        *offset
    };
    Some(Declaration {
        name,
        tokens: start..end + 1,
        source: begin..stop + 1,
        forward,
        trim_attributes: forward,
    })
}

fn runtime_declarations<'a>(
    source: &str,
    tokens: &[(usize, &'a str)],
    resource: &RuntimeResource,
) -> Option<Vec<Declaration<'a>>> {
    let mut start = tokens.partition_point(|&(offset, _)| offset < resource.source.start);
    let limit = tokens.partition_point(|&(offset, _)| offset < resource.source.end);
    let tokens = &tokens[..limit];
    let mut declarations = Vec::new();
    while start < limit {
        let (begin, first) = tokens[start];
        if directive_name(&tokens[start..]).is_some() {
            let line_end = source[begin..]
                .find('\n')
                .map_or(source.len(), |n| begin + n);
            start = tokens.partition_point(|&(offset, _)| offset < line_end);
            continue;
        }
        let declaration = if first == "template" && tokens.get(start + 1)?.1 == "<" {
            matching_delimiter(tokens, start + 1, "<", ">")? + 1
        } else {
            start
        };
        let (end, parameters, body) = runtime_end(tokens, declaration)?;
        let name = match &tokens[declaration..end] {
            [(_, "struct" | "class"), (_, name), ..] => Some((*name, !body)),
            [(_, "using"), (_, name), (_, "="), ..] => Some((*name, false)),
            head => parameters.and_then(|parameters| {
                // An initializer can contain a call, but the variable remains a root.
                let prefix = &head[..parameters - declaration];
                prefix.last().and_then(|&(_, name)| {
                    (identifier(name) && !prefix.iter().any(|&(_, token)| token == "="))
                        .then_some((name, !body))
                })
            }),
        };
        if let Some((name, forward)) = name
            && resource.names.contains(name)
        {
            let (last, token) = tokens[end - 1];
            let end_byte = last + token.len();
            let end_byte = end_byte + usize::from(source.as_bytes().get(end_byte) == Some(&b'\n'));
            declarations.push(Declaration {
                name,
                tokens: start..end,
                source: begin..end_byte,
                forward,
                trim_attributes: false,
            });
        }
        start = end;
    }
    Some(declarations)
}

// Return the end of a whole declaration, including a possible template
// prefix's definition and any braces in its default arguments.
fn runtime_end(tokens: &[(usize, &str)], mut index: usize) -> Option<(usize, Option<usize>, bool)> {
    let mut parameters = None;
    loop {
        match tokens.get(index)?.1 {
            "(" => {
                parameters.get_or_insert(index);
                index = matching_delimiter(tokens, index, "(", ")")? + 1;
            }
            "[" => index = matching_delimiter(tokens, index, "[", "]")? + 1,
            "{" => {
                let end = matching_delimiter(tokens, index, "{", "}")? + 1;
                let end = end + usize::from(tokens.get(end).is_some_and(|token| token.1 == ";"));
                return Some((end, parameters, true));
            }
            ";" => return Some((index + 1, parameters, false)),
            "#" => return None,
            _ => index += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::cpp_tokens::tokens;

    #[test]
    fn runtime_templates_are_removed_with_their_headers_and_dependencies() {
        let prelude = concat!(
            "template<class T> struct Dead;\n",
            "template<class T>\nstruct Dead { T x; };\n",
            "template<class T>\ninline Dead<T> unused(T x) { return {x}; }\n",
            "inline int support(int x) { return x; }\n",
            "template<class T> T live(T x) { return support(x); }\n",
            "int keep = live(2);\n",
        );
        let output = format!(
            "{prelude}[[maybe_unused]] static int removed() {{ return unused(1).x; }}\n\
             int main() {{return keep;}}\n"
        );
        let resources = [RuntimeResource {
            source: 0..prelude.len(),
            names: ["Dead", "unused", "support", "live"]
                .map(str::to_owned)
                .into(),
        }];
        let tokens = tokens(&output).unwrap();
        let mut changes = edits(&output, &tokens, &resources);
        changes.sort_unstable_by_key(|(range, _)| range.start);
        let actual = changes
            .into_iter()
            .rev()
            .fold(output, |mut text, (range, replacement)| {
                text.replace_range(range, &replacement);
                text
            });
        assert!(actual.starts_with("inline int support(int x)"));
        assert!(actual.contains("template<class T> T live(T x)"));
        assert!(actual.contains("int keep = live(2);"));
        assert!(!actual.contains("Dead"));
        assert!(!actual.contains("unused"));
        assert!(!actual.contains("removed"));
    }
}
