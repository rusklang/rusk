//! Runtime declarations precede their users in the bundled header. Select
//! blocks backwards so retained definitions keep their own dependencies.
use std::collections::{HashMap, HashSet};

const RUNTIME: &str = include_str!("runtime.hpp");

fn identifiers(text: &str) -> impl Iterator<Item = &str> {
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
    let aliases = short_names(parts.clone());
    for part in parts {
        for line in part.lines().map(str::trim).filter(|s| !s.is_empty()) {
            // The emitter encodes all quotes inside literals as octal escapes.
            // Keep headers, literals and the provenance JSON outside renaming.
            let mut quoted = false;
            for chunk in line.split_inclusive('"') {
                if quoted {
                    submission.push_str(chunk);
                } else {
                    shorten(submission, chunk, &aliases);
                }
                quoted ^= chunk.ends_with('"');
            }
            submission.push('\n');
        }
    }
}

// Only rename identifiers owned by the emitter. Reserve all other names
// across the translation unit, including locals in other functions.
fn private_name(name: &str) -> bool {
    matches!(
        name,
        "record_box"
            | "immutable_record_box"
            | "inline_record"
            | "runtime_failure"
            | "rusk_detail"
            | "checked_add"
            | "checked_sub"
            | "checked_mul"
            | "from_bits"
            | "pending_byte"
            | "max_element_bytes"
            | "min_int"
            | "max_int"
            | "i64"
            | "u64"
            | "byte"
    ) || ["fn", "Record", "v"].iter().any(|prefix| {
        name.strip_prefix(prefix)
            .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn short_names<'a>(parts: impl Iterator<Item = &'a str>) -> HashMap<&'a str, String> {
    let mut counts = HashMap::new();
    for name in parts
        .flat_map(str::lines)
        .flat_map(|line| line.split('"').step_by(2))
        .flat_map(identifiers)
    {
        *counts.entry(name).or_insert(0usize) += 1;
    }
    let mut ranked: Vec<_> = counts
        .iter()
        .filter(|(name, _)| private_name(name))
        .map(|(&name, &count)| (std::cmp::Reverse(count), name))
        .collect();
    ranked.sort_unstable();
    // Single letters, then uppercase followed by decimal digits. These
    // cannot be C++ keywords or reserved underscore-prefixed identifiers.
    let mut names = (0usize..)
        .map(|i| {
            let letter = char::from(b'A' + (i % 26) as u8);
            if i < 26 {
                letter.to_string()
            } else {
                format!("{letter}{}", i / 26 - 1)
            }
        })
        .filter(|name| name != "I" && !counts.contains_key(name.as_str()))
        .peekable();
    let mut aliases = HashMap::new();
    for (_, name) in ranked {
        if names.peek().unwrap().len() < name.len() {
            aliases.insert(name, names.next().unwrap());
        }
    }
    aliases
}

fn shorten(result: &mut String, text: &str, aliases: &HashMap<&str, String>) {
    for part in text.split_inclusive(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        let name = part.trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        result.push_str(aliases.get(name).map_or(name, String::as_str));
        result.push_str(&part[name.len()..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(body: &str, compact: bool) -> String {
        let mut cpp = String::new();
        append_program(&mut cpp, body, compact);
        cpp
    }

    #[test]
    fn retains_transitive_runtime_dependencies() {
        let read = render("read_str(false);", true);
        for marker in ["bool append(", "first_byte()", "take_byte()", "bool space("] {
            assert!(read.contains(marker), "missing {marker}");
        }
        for unused in [
            "read_int()",
            "bool allocate(",
            "__SIZEOF_INT128__",
            "@runtime",
        ] {
            assert!(!read.contains(unused), "unexpected {unused}");
        }
        let all = render("", false);
        assert!(all.contains("read_int()"));
        assert!(all.contains("bool allocate("));
        assert!(!all.contains("@runtime"));
    }

    #[test]
    fn shortens_only_whole_names_outside_literals() {
        let body = r#"checked_add(a,b); own_checked_add("checked_add \042 rb", "rusk_detail");"#;
        assert!(render(body, false).ends_with(body));
        let compact = render(body, true);
        let line = compact.lines().last().unwrap();
        assert!(!line.starts_with("checked_add"));
        assert!(line.ends_with(r#"(a,b); own_checked_add("checked_add \042 rb", "rusk_detail");"#));
    }

    #[test]
    fn ranks_names_and_avoids_existing_identifiers() {
        let aliases = short_names(
            [
                r#"A B C fn0 Record2 v1 "D Record2 Record2 Record2""#,
                "fn0 v1 v1 checked_add",
            ]
            .into_iter(),
        );
        assert_eq!(aliases["v1"], "D");
        assert_eq!(aliases["fn0"], "E");
        assert_eq!(aliases["Record2"], "F");
        assert_eq!(aliases["checked_add"], "G");
        let mut output = String::new();
        shorten(
            &mut output,
            "Record2 fn0(Record2 v1) { return fn0(v1); }",
            &aliases,
        );
        assert_eq!(output, "F E(F D) { return E(D); }");
    }

    #[test]
    fn keeps_local_slots_distinct_across_functions_and_large_bodies() {
        let body = "int A; void a(){int v9001=A; int v5000=v9001;} void b(){int v7010=A;}";
        let aliases = short_names([body].into_iter());
        let mut result = String::new();
        shorten(&mut result, body, &aliases);
        assert_eq!(
            result,
            "int A; void a(){int B=A; int C=B;} void b(){int D=A;}"
        );
        let mut body = String::from("A0 Z1 I ");
        for i in 0..1000 {
            body.push_str(&format!("v{i} "));
        }
        let aliases = short_names([body.as_str()].into_iter());
        let reserved: HashSet<_> = identifiers(&body).collect();
        let mut seen = HashSet::new();
        for (original, short) in &aliases {
            assert!(short.len() < original.len());
            assert!(!reserved.contains(short.as_str()));
            assert!(seen.insert(short));
        }
        assert!(seen.len() > 900);
    }

    #[test]
    fn shares_checked_helpers_without_duplicating_effectful_operands() {
        let calls = "checked_add(v0,v1);\n".repeat(10);
        let compact = render(&format!("{calls}checked_add(next(),v1);"), true);
        let mut lines = compact.lines().rev();
        let effect = lines.next().unwrap();
        let (name, _) = effect.split_once('(').unwrap();
        let call = lines.next().unwrap();
        assert!(call.starts_with(&format!("{name}(")));
        assert_eq!(compact.lines().filter(|&line| line == call).count(), 10);
        assert_eq!(compact.matches("next()").count(), 1);
        assert_eq!(compact.matches(&format!("> {name}(")).count(), 1);
        assert!(!compact.contains("return {sub(a, b)"));
    }

    #[test]
    fn runtime_includes_each_standard_header_once_before_conditional_code() {
        let cpp = render("read_str(false); i128 x;", true);
        let headers = cpp
            .lines()
            .filter(|line| line.starts_with("#include "))
            .collect::<Vec<_>>();
        assert!(headers.contains(&"#include <string>"));
        assert_eq!(headers.len(), headers.iter().collect::<HashSet<_>>().len());
        let (_, conditional) = cpp.split_once("#ifdef __SIZEOF_INT128__").unwrap();
        assert!(!conditional.contains("#include "));
    }
}
