use std::fmt::Write;

// The fields of a tuple can have unrelated types. Generate ordinary generic
// Rusk declarations for the arities in the program and use normal overload
// resolution for each field, including nested tuples and user-defined hooks.
pub(super) fn declarations(arity: usize) -> String {
    let params = (0..arity)
        .map(|i| format!("T{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let pair = format!("a: ({params}), b: ({params})");
    let mut code = String::new();
    let bounded = |contract: &str| {
        (0..arity)
            .map(|i| format!("T{i}: {contract}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    writeln!(code, "impl<{}> Eq for ({params}) {{}}", bounded("Eq")).unwrap();
    writeln!(
        code,
        "impl<{}> PartialEq for ({params}) {{ fn eq(self,other:Self) -> Bool {{",
        bounded("PartialEq")
    )
    .unwrap();
    for i in 0..arity {
        writeln!(code, "if !(self[{i}] == other[{i}]) {{ return false; }}").unwrap();
    }
    code.push_str("return true; } }\n");
    for (provider, method, result, equal) in [
        (
            "PartialOrd",
            "partial_cmp",
            "Option<Ordering>",
            "Some(Ordering::Equal)",
        ),
        ("Ord", "cmp", "Ordering", "Ordering::Equal"),
    ] {
        writeln!(
            code,
            "impl<{}> {provider} for ({params}) {{ fn {method}(self, other:Self) -> {result} {{",
            bounded(provider)
        )
        .unwrap();
        for i in 0..arity {
            writeln!(code, "let x{i}: T{i} = self[{i}]; let order{i} = x{i}.{method}(other[{i}]); if order{i} != {equal} {{return order{i};}}").unwrap();
        }
        writeln!(code, "return {equal}; }} }}").unwrap();
    }
    writeln!(code, "fn __lt__<{params}>({pair}) -> Bool {{").unwrap();
    for i in 0..arity {
        writeln!(code, "let x{i} = a[{i}]; let y{i} = b[{i}];").unwrap();
        writeln!(
            code,
            "if x{i} < y{i} {{ return true; }} if y{i} < x{i} {{ return false; }}"
        )
        .unwrap();
    }
    code.push_str("return false; }\n");
    for (name, body) in [
        ("__le__", "!(b < a)"),
        ("__gt__", "b < a"),
        ("__ge__", "!(a < b)"),
    ] {
        writeln!(
            code,
            "fn {name}<{params}>({pair}) -> Bool {{ return {body}; }}"
        )
        .unwrap();
    }
    writeln!(code, "fn __cmp__<{params}>({pair}) -> Ordering {{").unwrap();
    for i in 0..arity {
        writeln!(code, "let x{i} = a[{i}]; let y{i} = b[{i}];").unwrap();
        writeln!(
            code,
            "let order{i} = x{i} <=> y{i}; if !is_equal(order{i}) {{ return order{i}; }}"
        )
        .unwrap();
    }
    code.push_str("return Ordering::Equal; }\n");
    writeln!(
        code,
        "impl<{}> Hash for ({params}) {{ fn hash(self) -> Int {{",
        bounded("Hash")
    )
    .unwrap();
    // Include the field order and hash each value through its Hash implementation.
    code.push_str("let state = 0;\n");
    for i in 0..arity {
        writeln!(code, "let x{i}: T{i} = self[{i}];").unwrap();
        writeln!(
            code,
            "state = ((state << 9) | ((state >> 55) & 511)) ^ x{i}.hash();"
        )
        .unwrap();
    }
    code.push_str("return state; } }\n");
    let fields = (0..arity)
        .map(|i| format!("a[{i}]"))
        .collect::<Vec<_>>()
        .join(",");
    writeln!(
        code,
        "fn __write__<{params}>(a: ({params})) {{ wr {fields}; }}"
    )
    .unwrap();
    code
}
