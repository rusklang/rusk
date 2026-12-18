//! Runtime declarations precede their users in the bundled header. Select
//! blocks backwards so retained definitions keep their own dependencies.
use super::compact;
use std::collections::HashSet;

const RUNTIME: &str = include_str!("runtime.hpp");

pub(super) fn identifiers(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|token| !token.is_empty())
}

pub(super) fn append_program(submission: &mut String, body: &str, compact: bool) {
    let mut sections = RUNTIME.split("// @runtime ");
    let preamble = sections.next().unwrap();
    let mut blocks: Vec<_> = sections.map(|s| s.split_once('\n').unwrap()).collect();
    if !compact {
        submission.push_str(preamble);
        for (_, code) in blocks {
            submission.push_str(code);
        }
        submission.push_str(body);
        return;
    }

    // A token in a comment or literal can only keep an extra definition.
    let mut used: HashSet<_> = identifiers(body).collect();
    for (names, code) in blocks.iter_mut().rev() {
        if names.split_whitespace().any(|name| used.contains(name)) {
            used.extend(identifiers(code));
        } else {
            *code = "";
        }
    }
    let parts = std::iter::once(preamble)
        .chain(blocks.into_iter().map(|(_, code)| code))
        .chain([body]);
    compact::append(submission, parts);
}
