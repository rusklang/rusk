use std::fmt::Write;

// The fields of a tuple can have unrelated types. Generate ordinary generic
// Rusk declarations for the arities in the program and use normal overload
// resolution for each field, including nested tuples and user-defined writers.
pub(super) fn declarations(arity: usize) -> String {
    let params = (0..arity)
        .map(|i| format!("T{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let mut code = String::new();
    let bounded = |contract: &str| {
        (0..arity)
            .map(|i| format!("T{i}: {contract}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    writeln!(code, "impl<{params}> Copy for ({params}) {{}}").unwrap();
    let defaults = (0..arity)
        .map(|i| format!("T{i}::default()"))
        .collect::<Vec<_>>()
        .join(",");
    writeln!(
        code,
        "impl<{}> Default for ({params}) {{ fn default() -> Self {{ return ({defaults},); }} }}",
        bounded("Default")
    )
    .unwrap();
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
    writeln!(
        code,
        "impl<{}> Readable for ({params}) {{ fn read() -> Self {{",
        bounded("Readable")
    )
    .unwrap();
    for i in 0..arity {
        writeln!(code, "in x{i}: T{i};").unwrap();
    }
    let items = (0..arity)
        .map(|i| format!("x{i}"))
        .collect::<Vec<_>>()
        .join(",");
    writeln!(code, "return ({items},); }} }}").unwrap();
    let fields = (0..arity)
        .map(|i| format!("self[{i}]"))
        .collect::<Vec<_>>()
        .join(",");
    writeln!(
        code,
        "impl<{}> Writable for ({params}) {{ fn write(self) {{ wr {fields}; }} }}",
        bounded("Writable")
    )
    .unwrap();
    code
}
