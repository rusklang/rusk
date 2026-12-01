//! Factor checked arithmetic over evaluated slots. Other expressions keep
//! their original C++ evaluation and overload resolution.
use std::ops::Range;

pub(super) fn edits(
    source: &str,
    tokens: &[(usize, &str)],
    after_checked_int: usize,
    retained: impl Fn(usize) -> bool,
) -> Vec<(Range<usize>, String)> {
    let mut edits = Vec::new();
    let mut helpers = String::new();
    let calls: Vec<_> = tokens
        .iter()
        .enumerate()
        .filter(|&(_, &(offset, token))| {
            offset >= after_checked_int && token == "checked_int" && retained(offset)
        })
        .filter_map(|(index, _)| call(source, &tokens[index..]))
        .collect();
    for (operator, name) in [("+", "ca"), ("-", "cs"), ("*", "cm")] {
        if tokens.iter().any(|&(_, token)| token == name) {
            continue;
        }
        let replacements: Vec<_> = calls
            .iter()
            .filter(|call| call.operator == operator)
            .map(|call| {
                (
                    call.range.clone(),
                    format!("{name}({},{},{})", call.left, call.right, call.location),
                )
            })
            .collect();
        let helper = format!(
            "inline auto {name}(auto& a,auto& b,Loc l){{return checked_int(static_cast<__int128>(a){operator}b,l);}}\n"
        );
        let saved: usize = replacements
            .iter()
            .map(|(range, replacement)| range.len().saturating_sub(replacement.len()))
            .sum();
        if saved > helper.len() {
            edits.extend(replacements);
            helpers += &helper;
        }
    }
    if !helpers.is_empty() {
        edits.push((after_checked_int..after_checked_int, helpers));
    }
    edits
}

struct Call<'a> {
    operator: &'a str,
    range: Range<usize>,
    left: &'a str,
    right: &'a str,
    location: &'a str,
}

fn call<'a>(source: &'a str, tokens: &[(usize, &'a str)]) -> Option<Call<'a>> {
    let [
        (start, "checked_int"),
        (_, "("),
        (_, "static_cast"),
        (_, "<"),
        (_, "__int128"),
        (_, ">"),
        (_, "("),
        tail @ ..,
    ] = tokens
    else {
        return None;
    };
    let (left, tail) = split(source, tail, operand_len(tail)?);
    let [(_, ")"), (_, operator @ ("+" | "-" | "*")), tail @ ..] = tail else {
        return None;
    };
    let (right, tail) = split(source, tail, operand_len(tail)?);
    let [(_, ","), tail @ ..] = tail else {
        return None;
    };
    let location_len = match tail {
        [(_, "rusk_call_loc" | "loc"), ..] => 1,
        [(_, name), (_, "("), (_, a), (_, ","), (_, b), (_, ")"), ..]
            if name.strip_prefix("rusk_source_loc_").is_some_and(decimal)
                && decimal(a)
                && decimal(b) =>
        {
            6
        }
        _ => return None,
    };
    let (location, tail) = split(source, tail, location_len);
    let [(stop, ")"), ..] = tail else { return None };
    Some(Call {
        operator,
        range: *start..stop + 1,
        left,
        right,
        location,
    })
}

fn operand_len(tokens: &[(usize, &str)]) -> Option<usize> {
    let len = match tokens {
        [(_, "*"), (_, name), ..] if slot(name) => 2,
        [(_, "("), (_, name), (_, ")"), ..] if slot(name) => 3,
        [(_, name), ..] if slot(name) => 1,
        [
            (_, "*"),
            (_, "RuskInlineScalar"),
            (_, "<"),
            (_, "std"),
            (_, ":"),
            (_, ":"),
            (_, "int64_t"),
            (_, ">"),
            (_, "("),
            (_, "INT64_C"),
            (_, "("),
            tail @ ..,
        ] => match tail {
            [(_, digits), (_, ")"), (_, ")"), ..] if decimal(digits) => 14,
            [(_, "-"), (_, digits), (_, ")"), (_, ")"), ..] if decimal(digits) => 15,
            _ => return None,
        },
        _ => return None,
    };
    Some(len)
}

fn split<'a, 't>(
    source: &'a str,
    tokens: &'t [(usize, &'a str)],
    count: usize,
) -> (&'a str, &'t [(usize, &'a str)]) {
    let (last, token) = tokens[count - 1];
    (&source[tokens[0].0..last + token.len()], &tokens[count..])
}

fn slot(text: &str) -> bool {
    text.strip_prefix("rusk_v")
        .or_else(|| text.strip_prefix("rusk_p"))
        .is_some_and(decimal)
}

fn decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}
