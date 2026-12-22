use super::*;

#[test]
fn trait_index_checks_forward_references_diamonds_and_defaults() {
    let source = "
        trait Top: Left + Right {}
        trait Left: Base {}
        trait Right: Base {}
        trait Base {
            type Item;
            const N: Int = 2;
            fn get(self) -> Self::Item;
            fn width(self) -> Int { return 1; }
        }
        impl Base for Int {
            type Item = Int;
            fn get(self) -> Int { return self; }
        }
        impl Left for Int {}
        impl Right for Int {}
        impl Top for Int {}
        wt 42;
    ";
    transpile(source, Path::new("traits.rusk")).unwrap();
}

#[test]
fn invalid_contract_declarations_are_rejected_without_calls() {
    for (source, reason) in [
        ("trait A {} trait A {}", "duplicate trait 'A'"),
        ("trait A: B {} trait B: A {}", "A -> B -> A"),
        ("trait A: A {}", "A -> A"),
        ("trait A: Missing {}", "unknown trait 'Missing'"),
        ("trait A<T> {} trait B: A {}", "expects 1 arguments"),
        (
            "trait A { type X; const X: Int; }",
            "duplicate associated item",
        ),
        (
            "trait A { type X; } impl A for Int {}",
            "missing required item 'X'",
        ),
        (
            "trait A {} impl A for Int { type X = Int; }",
            "not a member",
        ),
        (
            "trait A { fn f(ref self); } impl A for Int { fn f(self) {} }",
            "incompatible declaration",
        ),
        ("impl Int { fn f(self); }", "requires a definition"),
        ("fn f<T: Missing>() {}", "unknown trait 'Missing'"),
        ("fn f<T>() where T: Missing {}", "unknown trait 'Missing'"),
        (
            "trait A { type X; } fn f<T:A<X=Int,X=Bool>>() {}",
            "duplicate associated binding",
        ),
    ] {
        let message = transpile(source, Path::new("traits.rusk")).unwrap_err();
        assert!(
            message.starts_with("traits.rusk:") && message.contains(reason),
            "{source}: {message}"
        );
    }
}
