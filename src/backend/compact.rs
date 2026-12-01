use super::cpp_tokens::{directive_name, identifier, tokens};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

pub(crate) fn render(source: String, optimize: bool, runtime: &[super::RuntimeResource]) -> String {
    let Some(original) = tokens(&source) else {
        return source;
    };
    // Macro arguments can be stringized even without token pasting.
    if (0..original.len()).any(|index| directive_name(&original[index..]) == Some("define")) {
        return source;
    }
    let rewritten = optimize
        .then(|| trim_runtime_and_releases(&source, &original, runtime))
        .flatten();
    let mut lexed = original;
    let source = if let Some(rewritten) = &rewritten {
        lexed = tokens(rewritten).expect("compact edits preserve token boundaries");
        rewritten
    } else {
        &source
    };
    let tokens = lexed;
    let names: BTreeSet<_> = tokens
        .iter()
        .map(|&(_, text)| text)
        .filter(|text| identifier(text))
        .collect();
    let shorten_internal = !(0..tokens.len()).any(|index| {
        matches!(
            directive_name(&tokens[index..]),
            Some("if" | "ifdef" | "ifndef" | "pragma")
        )
    });
    let short_names = short_names(&tokens, &names, shorten_internal);
    let mut output = String::with_capacity(source.len());
    let mut aliases = Vec::new();
    let deduplicate_includes = !tokens.windows(2).any(|pair| {
        pair[0].1 == "#"
            && matches!(
                pair[1].1,
                "if" | "ifdef" | "ifndef" | "undef" | "include_next"
            )
    });
    let mut includes = BTreeSet::new();
    for (native, alias, header) in [("int64_t", "RkI", "cstdint"), ("string", "RkS", "string")] {
        let qualified = format!("std::{native}");
        let definition = format!("#include <{header}>\nusing {alias}={qualified};\n");
        let count = tokens
            .windows(4)
            .filter(|pair| qualified_type(pair) == Some(native))
            .count();
        if !names.contains(alias) && count * (qualified.len() - alias.len()) > definition.len() {
            output += &definition;
            aliases.push((native, alias));
            includes.insert(header);
        }
    }
    const CONST_REFERENCE: &str = "constexpr const auto& cr(auto& x)noexcept{return x;}\n";
    let const_reference = !names.contains("cr")
        && tokens
            .windows(7)
            .filter(|tokens| const_argument(tokens))
            .count()
            * ("std::as_const".len() - "cr".len())
            > CONST_REFERENCE.len();
    if const_reference {
        output += CONST_REFERENCE;
    }
    let mut cursor = 0;
    let mut scopes = outer_scopes(&tokens).into_iter().peekable();
    let mut locals = BTreeMap::new();
    let mut scope_end = 0;
    for (index, &(start, text)) in tokens.iter().enumerate() {
        if index == scope_end {
            locals.clear();
        }
        if scopes.peek().is_some_and(|scope| scope.start == index) {
            let scope = scopes.next().unwrap();
            scope_end = scope.end;
            locals = local_names(&tokens[scope], &names);
        }
        if start < cursor {
            continue;
        }
        let remaining = &tokens[index..];
        if deduplicate_includes
            && let Some((header, end)) = standard_include(source, remaining)
            && !includes.insert(header)
        {
            output.push_str(&source[cursor..start]);
            cursor = end;
            continue;
        }
        if const_reference && const_argument(remaining) {
            output.push_str(&source[cursor..start]);
            output.push_str("cr");
            cursor = tokens[index + 3].0 + "as_const".len();
            continue;
        }
        if text == "INT64_C"
            && aliases.iter().any(|&(native, _)| native == "int64_t")
            && decimal_literal(&remaining[1..])
        {
            output.push_str(&source[cursor..start]);
            output.push_str("RkI");
            cursor = start + text.len();
            continue;
        }
        if matches!(remaining, [(_, "static_cast"), (_, "<"), (_, "char"), (_, ">"), rest @ ..] if decimal_literal(rest))
        {
            output.push_str(&source[cursor..start]);
            output.push_str("char");
            cursor = tokens[index + 3].0 + 1;
            continue;
        }
        if let Some(short) = locals.get(text) {
            output.push_str(&source[cursor..start]);
            output.push_str(short);
            cursor = start + text.len();
            continue;
        }
        if let Some(qualified) = qualified_type(&tokens[index..])
            && let Some(&(_, alias)) = aliases.iter().find(|&&(native, _)| native == qualified)
            // A using-declaration must still name the member of its namespace.
            && !tokens[..index]
                .iter()
                .rev()
                .find(|token| token.1 != ":")
                .is_some_and(|token| token.1 == "using")
        {
            output.push_str(&source[cursor..start]);
            output.push_str(alias);
            let (last, member) = tokens[index + 3];
            cursor = last + member.len();
            continue;
        }
        if let Some(short) = short_names.get(text) {
            output.push_str(&source[cursor..start]);
            output.push_str(short);
            cursor = start + text.len();
        }
    }
    output.push_str(&source[cursor..]);
    output
}

fn const_argument(tokens: &[(usize, &str)]) -> bool {
    matches!(tokens,
        [(_, "std"), (_, ":"), (_, ":"), (_, "as_const"), (_, "("), (_, id), (_, ")"), ..]
        if local_slot(id)
            || id.strip_prefix("rusk_p").is_some_and(decimal))
}

fn decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn decimal_literal(tokens: &[(usize, &str)]) -> bool {
    matches!(tokens, [(_, "("), (_, n), (_, ")"), ..] | [(_, "("), (_, "-"), (_, n), (_, ")"), ..] if decimal(n))
}

fn standard_include<'a>(source: &str, tokens: &[(usize, &'a str)]) -> Option<(&'a str, usize)> {
    let [
        (start, "#"),
        (_, "include"),
        (_, "<"),
        (_, header),
        (end, ">"),
        ..,
    ] = tokens
    else {
        return None;
    };
    // These standard headers can be included repeatedly with the same effect.
    // In particular, leave assert and non-standard headers alone.
    (matches!(
        *header,
        "algorithm"
            | "bit"
            | "charconv"
            | "cmath"
            | "cstdint"
            | "cstdio"
            | "cstdlib"
            | "cstring"
            | "deque"
            | "functional"
            | "iomanip"
            | "iostream"
            | "limits"
            | "memory"
            | "numeric"
            | "queue"
            | "set"
            | "sstream"
            | "streambuf"
            | "string"
            | "string_view"
            | "system_error"
            | "tuple"
            | "type_traits"
            | "unordered_map"
            | "unordered_set"
            | "utility"
            | "variant"
            | "vector"
    ) && (*start == 0 || source.as_bytes()[start - 1] == b'\n')
        && source.as_bytes().get(end + 1) == Some(&b'\n'))
    .then_some((*header, end + 2))
}

// These private inline functions can be removed independently of the rest of
// the base runtime. Count references throughout the assembled translation unit,
// including native snippets and adapters.
fn trim_runtime_and_releases(
    source: &str,
    tokens: &[(usize, &str)],
    runtime: &[super::RuntimeResource],
) -> Option<String> {
    let mut edits = super::cpp_reachability::edits(source, tokens, runtime);
    let removed: Vec<_> = edits
        .iter()
        .filter(|(_, replacement)| replacement.is_empty())
        .map(|(range, _)| range.clone())
        .collect();
    let retained = |offset: usize| {
        !removed
            .get(removed.partition_point(|range| range.end <= offset))
            .is_some_and(|range| range.contains(&offset))
    };
    if let Some((index, _)) = tokens
        .iter()
        .enumerate()
        .find(|(_, token)| token.1 == "checked_int")
        && let Some(definition) = inline_definition(source, tokens, index)
    {
        edits.extend(super::checked_arithmetic::edits(
            source,
            tokens,
            definition.end,
            retained,
        ));
    }
    for name in [
        "checked_char",
        "rusk_hash_combine",
        "rusk_read_line",
        "rusk_div_int",
        "rusk_mod_int",
        "rusk_ceil_div_int",
    ] {
        let mut references = tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| token.1 == name && retained(token.0));
        if let Some((index, _)) = references.next()
            && references.next().is_none()
            && let Some(range) = inline_definition(source, tokens, index)
        {
            edits.push((range, String::new()));
        }
    }
    const RESET: &str = "template<class... T>void rr(T&...x){(void(x.reset()),...);}\n";
    let mut releases = group_releases(source, tokens);
    releases.retain(|(range, _)| retained(range.start));
    let saving: usize = releases
        .iter()
        .map(|(range, replacement)| range.len() - replacement.len())
        .sum();
    let mut output = String::with_capacity(source.len());
    if saving > RESET.len() {
        output.push_str(RESET);
        edits.extend(releases);
    }
    if edits.is_empty() {
        return None;
    }
    // Keep insertions at the boundary of a removed declaration.
    edits.sort_unstable_by_key(|(range, _)| (range.start, range.end));
    let mut cursor = 0;
    for (range, replacement) in edits {
        if range.start >= cursor {
            output.push_str(&source[cursor..range.start]);
            output.push_str(&replacement);
            cursor = range.end;
        }
    }
    output.push_str(&source[cursor..]);
    Some(output)
}

fn inline_definition(source: &str, tokens: &[(usize, &str)], index: usize) -> Option<Range<usize>> {
    let start = source[..tokens[index].0].rfind('\n').map_or(0, |i| i + 1);
    if !source[start..].starts_with("inline ") || tokens.get(index + 1)?.1 != "(" {
        return None;
    }
    let tail = &tokens[index + 2..];
    let open = tail
        .iter()
        .position(|&(_, token)| matches!(token, "{" | ";" | "#"))?;
    if open == 0 || tail[open - 1].1 != ")" || tail[open].1 != "{" {
        return None;
    }
    let mut depth = 1;
    for &(offset, token) in &tail[open + 1..] {
        match token {
            "{" => depth += 1,
            "}" => depth -= 1,
            "#" => return None,
            _ => {}
        }
        if depth == 0 {
            let end = offset + 1;
            return source[end..].starts_with('\n').then_some(start..end + 1);
        }
    }
    None
}

fn group_releases(source: &str, tokens: &[(usize, &str)]) -> Vec<(Range<usize>, String)> {
    if tokens.iter().any(|&(_, token)| token == "rr") {
        return Vec::new();
    }
    let resets: Vec<_> = tokens
        .windows(6)
        .filter_map(|window| {
            let [
                (start, slot),
                (_, "."),
                (_, "reset"),
                (_, "("),
                (_, ")"),
                (end, ";"),
            ] = window
            else {
                return None;
            };
            (local_slot(slot)
                && (*start == 0 || source.as_bytes()[start - 1] == b'\n')
                && source.as_bytes().get(end + 1) == Some(&b'\n'))
            .then_some((*start..end + 2, *slot))
        })
        .collect();
    let mut edits = Vec::new();
    let mut start = 0;
    while start < resets.len() {
        let mut end = start + 1;
        while end < resets.len() && resets[end - 1].0.end == resets[end].0.start {
            end += 1;
        }
        // Avoid hitting C++ fold-expression nesting limits for large scopes.
        for group in resets[start..end]
            .chunks(32)
            .filter(|group| group.len() >= 2)
        {
            let range = group[0].0.start..group.last().unwrap().0.end;
            let args = group.iter().map(|(_, slot)| *slot).collect::<Vec<_>>();
            edits.push((range, format!("rr({});\n", args.join(","))));
        }
        start = end;
    }
    edits
}

fn local_slot(text: &str) -> bool {
    text.strip_prefix("rusk_v").is_some_and(decimal)
}

fn outer_scopes(tokens: &[(usize, &str)]) -> Vec<Range<usize>> {
    let mut scopes = Vec::new();
    let mut depth: usize = 0;
    let mut start = 0;
    for (index, &(_, token)) in tokens.iter().enumerate() {
        match token {
            "{" => {
                if depth == 0 {
                    start = index + 1;
                }
                depth += 1;
            }
            "}" if depth > 0 => {
                depth -= 1;
                if depth == 0 && start < index {
                    scopes.push(start..index);
                }
            }
            _ => {}
        }
    }
    scopes
}

fn local_names<'a>(
    tokens: &[(usize, &'a str)],
    occupied: &BTreeSet<&str>,
) -> BTreeMap<&'a str, String> {
    let mut counts = BTreeMap::new();
    for &(_, name) in tokens.iter().filter(|token| local_slot(token.1)) {
        *counts.entry(name).or_insert(0_usize) += 1;
    }
    let mut slots: Vec<_> = counts.into_iter().collect();
    slots.sort_unstable_by_key(|&(name, count)| (Reverse(count), name));
    let names = (0..)
        .map(|index| format!("v{}", base36(index)))
        .filter(|name| !occupied.contains(name.as_str()));
    slots.into_iter().map(|(name, _)| name).zip(names).collect()
}

fn base36(mut number: usize) -> String {
    let mut bytes = Vec::new();
    loop {
        bytes.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[number % 36]);
        number /= 36;
        if number == 0 {
            return bytes.into_iter().rev().map(char::from).collect();
        }
    }
}

fn short_names<'a>(
    tokens: &[(usize, &'a str)],
    occupied: &BTreeSet<&'a str>,
    automatic: bool,
) -> BTreeMap<&'a str, String> {
    let mut names = BTreeMap::new();
    let mut reserved = BTreeSet::new();
    let mut remaining = BTreeMap::<&str, usize>::new();
    for &(_, name) in tokens {
        if names.contains_key(name) || remaining.contains_key(name) {
            if let Some(count) = remaining.get_mut(name) {
                *count += 1;
            }
            continue;
        }
        if let Some(short) = short_name(name) {
            if !occupied.contains(short.as_str()) && reserved.insert(short.clone()) {
                names.insert(name, short);
            }
        } else if automatic
            && identifier(name)
            && (name.starts_with("rusk_")
                || name
                    .strip_prefix("Rusk")
                    .and_then(|suffix| suffix.as_bytes().first())
                    .is_some_and(u8::is_ascii_uppercase))
        {
            remaining.insert(name, 1);
        }
    }
    let mut remaining: Vec<_> = remaining.into_iter().collect();
    remaining.sort_unstable_by_key(|&(word, count)| (Reverse(count), word));
    let choices = ('A'..='Z')
        .chain('a'..='z')
        .map(|c| c.to_string())
        .chain((0..).map(|n| format!("z{}", base36(n))))
        .filter(|name| {
            name != "C" && !occupied.contains(name.as_str()) && !reserved.contains(name)
        });
    names.extend(
        remaining
            .into_iter()
            .zip(choices)
            .filter_map(|((long, _), short)| (short.len() < long.len()).then_some((long, short))),
    );
    names
}

fn short_name(text: &str) -> Option<String> {
    let name = match text {
        "Obj" => "O",
        "rusk_call_loc" => "lc",
        "rusk_return" => "ret",
        "RuskInlineScalar" => "Sc",
        "RuskTemporary" => "Tmp",
        "RuskVec" => "Vec",
        "RuskModInt" => "Mod",
        "RuskValueArray" => "VA",
        "make_obj" => "mo",
        "rusk_write" => "wr",
        "rusk_read_int" => "ri",
        "rusk_loc" => "lloc",
        "rusk_range_next" => "rn",
        "RuskI128" => "I128",
        "RuskU128" => "U128",
        "RuskIter" => "Iter",
        "RuskIntArray" => "IA",
        "RuskRange" => "Rg",
        "RuskRangeIter" => "RgI",
        "RuskBitVec" => "BV",
        _ => {
            return [
                ("rusk_v", "v"),
                ("rusk_p", "p"),
                ("rusk_generic_", "g"),
                ("rusk_value_return_", "rv"),
                ("rusk_positional_default_", "d"),
                ("rusk_owned_ref_", "o"),
                ("rusk_writes_", "w"),
                ("basic_function_", "b"),
                ("RuskRecord", "R"),
                ("RuskNativeType", "N"),
                ("RuskValue_RuskRecord", "V"),
                ("rusk_fn", "f"),
                ("rusk_source_loc_", "L"),
                ("rusk_value_ref_", "fr"),
                ("rusk_callable_", "cb"),
                ("rusk_std_int_array_", "ia"),
                ("rusk_algorithm_", "al"),
            ]
            .into_iter()
            .find_map(|(long, short)| {
                let digits = text.strip_prefix(long)?;
                (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| format!("{short}{digits}"))
            });
        }
    };
    Some(name.into())
}

fn qualified_type<'a>(tokens: &[(usize, &'a str)]) -> Option<&'a str> {
    let [(_, "std"), (_, ":"), (_, ":"), (_, member), ..] = tokens else {
        return None;
    };
    Some(member)
}

#[cfg(test)]
mod tests {
    fn render(source: String, optimize: bool) -> String {
        super::render(source, optimize, &[])
    }

    #[test]
    fn compact_names_preserve_cpp_literals_and_avoid_existing_identifiers() {
        let code = r#"rusk_v1=1'000; rusk_v2=v2; rusk_p0=rusk_v1;
auto text=R"tag(rusk_v1 " rusk_p0)tag";
auto escaped="rusk_v1 \" rusk_p0";
// rusk_v1
"#;
        let compact = render(code.to_owned(), true);
        assert!(compact.starts_with("v1=1'000; rusk_v2=v2; p0=v1;"));
        assert_eq!(
            compact.lines().skip(1).collect::<Vec<_>>(),
            code.lines().skip(1).collect::<Vec<_>>()
        );
    }

    #[test]
    fn compact_names_shorten_compiler_types_and_calls_consistently() {
        let code = "RuskTemporary<RuskRecord1> rusk_generic_2(Loc rusk_call_loc);\n\
                    auto R2=rusk_generic_2(rusk_call_loc); RuskVec<RuskRecord2> v;\n";
        assert_eq!(
            render(code.into(), true),
            "Tmp<R1> g2(Loc lc);\nauto R2=g2(lc); Vec<RuskRecord2> v;\n"
        );
    }

    #[test]
    fn compact_runtime_names_avoid_collisions_and_preserve_literal_spelling() {
        let code = "auto mo=0; auto v=make_obj<RuskI128>(mo); rusk_write(*v);\n\
                    auto f=rusk_value_ref_42; auto s=\"make_obj RuskI128\";\n";
        assert_eq!(
            render(code.into(), true),
            "auto mo=0; auto v=make_obj<I128>(mo); wr(*v);\nauto f=fr42; auto s=\"make_obj RuskI128\";\n"
        );
    }

    #[test]
    fn remaining_internal_names_are_ranked_by_frequency_and_avoid_collisions() {
        let code = "int A; using RuskEnum8=RuskEnum8Base;\n\
                    RuskEnum8 rusk_init(RuskEnum8 x);RuskEnum8 rusk_init(RuskEnum8 x);\n\
                    auto text=\"RuskEnum8 rusk_init\";\n";
        let rendered = render(code.into(), true);
        assert!(rendered.contains("using B=E;"));
        assert_eq!(rendered.matches("B D(B x);").count(), 2);
        assert!(rendered.contains("\"RuskEnum8 rusk_init\""));
    }

    #[test]
    fn each_body_gets_short_slots_without_shadowing_existing_names() {
        let code = "int v0;\nvoid a(){int rusk_v9001=v0; int rusk_v5000=rusk_v9001;}\n\
                    void b(){int rusk_v7010=v0;}\n";
        assert_eq!(
            render(code.into(), true),
            "int v0;\nvoid a(){int v1=v0; int v2=v1;}\nvoid b(){int v1=v0;}\n"
        );
    }

    #[test]
    fn compact_reuses_unconditional_standard_headers() {
        let code = "#include <string>\n#include <string>\n#include <cassert>\n#include <cassert>\n";
        assert_eq!(
            render(code.into(), true),
            "#include <string>\n#include <cassert>\n#include <cassert>\n"
        );
        let code = "#if FEATURE\n#include <string>\n#endif\n#include <string>\n";
        assert_eq!(render(code.into(), true), code);
    }

    #[test]
    fn compact_internal_reachability_keeps_address_taken_and_recursive_functions() {
        let source = concat!(
            "[[maybe_unused]] static int callback([[maybe_unused]] int n);\n",
            "[[maybe_unused]] static int dead();\n",
            "[[maybe_unused]] static int dead_helper(){return dead();}\n",
            "[[maybe_unused]] static int dead(){return dead_helper();}\n",
            "[[maybe_unused]] static int callback([[maybe_unused]] int n){",
            "return n ? callback(n-1) : 0;}\n",
            "auto entry=&callback;\n",
        );
        let compact = render(source.into(), true);
        assert!(compact.contains("static int callback(int n);"));
        assert!(compact.contains("return n ? callback(n-1) : 0;"));
        assert!(compact.contains("auto entry=&callback;"));
        assert!(!compact.contains("dead"));
    }

    #[test]
    fn compact_factors_repeated_checks_over_pre_evaluated_slots() {
        let operation = "checked_int(static_cast<__int128>(rusk_v0) + rusk_v1,rusk_call_loc);\n";
        let effectful = "checked_int(static_cast<__int128>(next()) + rusk_v1,rusk_call_loc);\n";
        let prelude = "inline int checked_int(__int128 x,Loc l){return x;}\n\
                       inline int unused(){return 0;}\n";
        let source = format!(
            "{prelude}void run(){{\n{}{effectful}}}\n",
            operation.repeat(10)
        );
        let compact = super::render(
            source,
            true,
            &[super::super::RuntimeResource {
                source: 0..prelude.len(),
                names: ["checked_int".to_owned(), "unused".to_owned()].into(),
            }],
        );
        assert!(!compact.contains("unused"));
        assert!(compact.contains("inline auto ca("));
        assert_eq!(compact.matches("ca(v1,v0,lc);").count(), 10);
        assert!(compact.contains("checked_int(static_cast<__int128>(next()) + v0,lc);"));
    }

    #[test]
    fn compact_drops_unreferenced_runtime_helpers_and_groups_releases_in_order() {
        let releases = (0..12)
            .rev()
            .map(|i| format!("rusk_v{i}.reset();\n"))
            .collect::<String>();
        let code = format!(
            "inline int checked_char(int x){{return x;}}\n\
             inline int rusk_div_int(int x){{return x;}}\n\
             void a(){{\n{releases}rusk_div_int(1);\n}}\n"
        );
        let output = render(code, true);
        assert!(!output.contains("checked_char"));
        assert!(output.contains("inline int A(int x){return x;}"));
        assert!(
            output.contains("rr(v3,v2,vb,va,v9,v8,v7,v6,v5,v4,v1,v0);"),
            "{output}"
        );
    }
}
