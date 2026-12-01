//! Retain native entry points referenced by the C++ that will actually be emitted.
use super::{Context, cpp_tokens};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn unused(context: &Context, roots: &[&str]) -> BTreeSet<usize> {
    let definitions: BTreeMap<_, _> = context
        .concrete_foreign_definitions
        .iter()
        .chain(&context.foreign_definitions)
        .map(|(id, code)| (*id, code.as_str()))
        .collect();
    if roots
        .iter()
        .copied()
        .chain(definitions.values().copied())
        .any(cpp_tokens::has_token_construction)
    {
        return BTreeSet::new();
    }
    let mut by_name = BTreeMap::<&str, Vec<usize>>::new();
    let mut candidates = BTreeSet::new();
    let mut pending: Vec<_> = context
        .native_requests
        .direct
        .iter()
        .map(|&(id, _)| id)
        .collect();
    for (&id, &code) in &definitions {
        let info = &context.functions[id];
        if info.trusted
            && info.native_entry.is_none()
            && (info.lowering.is_some() || info.range_operation.is_some())
            && cpp_tokens::identifier(&info.cpp)
            && single_function(code, &info.cpp)
        {
            candidates.insert(id);
            by_name.entry(&info.cpp).or_default().push(id);
        } else {
            pending.push(id);
        }
    }
    let references = |code: &str, pending: &mut Vec<usize>| {
        // Counting identifiers in literals and comments is conservative. It
        // can keep an extra body, and keeps these scans cheaper than tokenizing.
        for word in code.split(|c: char| !(c.is_alphanumeric() || c == '_' || !c.is_ascii())) {
            if let Some(ids) = by_name.get(word) {
                pending.extend(ids);
            }
        }
    };
    for root in roots {
        references(root, &mut pending);
    }
    let mut visited = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if visited.insert(id)
            && let Some(code) = definitions.get(&id)
        {
            candidates.remove(&id);
            references(code, &mut pending);
        }
    }
    candidates
}

/// An omitted fragment must be a function definition, with no includes or
/// global initializers of its own.
fn single_function(code: &str, name: &str) -> bool {
    let Some(tokens) = cpp_tokens::tokens(code) else {
        return false;
    };
    if tokens.iter().any(|&(_, token)| token == "#")
        || tokens
            .windows(2)
            .any(|pair| matches!((pair[0].1, pair[1].1), ("%", ":" | ">") | ("<", "%")))
    {
        return false;
    }
    let Some(open) = tokens.iter().position(|&(_, token)| token == "{") else {
        return false;
    };
    let prefix = &tokens[..open];
    let Some(declarator) = prefix
        .windows(2)
        .position(|pair| pair[0].1 == name && pair[1].1 == "(")
    else {
        return false;
    };
    if prefix
        .iter()
        .any(|&(_, token)| matches!(token, ";" | "=" | "__attribute__" | "extern"))
        || prefix[..declarator].iter().any(|&(_, token)| token == "[")
        || !prefix.last().is_some_and(|token| token.1 == ")")
    {
        return false;
    }
    let mut braces = 0;
    for (offset, &(_, token)) in tokens[open..].iter().enumerate() {
        match token {
            "{" => braces += 1,
            "}" => {
                braces -= 1;
                if braces == 0 {
                    return open + offset + 1 == tokens.len();
                }
            }
            _ => {}
        }
    }
    false
}
