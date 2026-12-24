use super::*;

#[test]
fn checks_tuple_types_indices_bindings_and_product_coverage() {
    for (source, message) in [
        ("let x=(1,2); wt x[2];", "tuple index out of range"),
        (
            "let x=(1,2); let i=1; x[i]=3;",
            "nonnegative integer literal",
        ),
        ("let x=(1,2); wt x[-1];", "nonnegative integer literal"),
        ("let (x,x)=(1,1);", "duplicate variable"),
        ("let (x,y,z)=(1,2);", "wrong number"),
        ("let (x,y)=1;", "requires a tuple"),
        ("let (x,0)=(1,2);", "requires else"),
        ("let x:(Int,Str)=(1,2);", "expected (Int, Str)"),
        ("type A=(Int,B); type B=Vec<A>;", "cyclic type alias"),
        ("type A=Tuple<Int>;", "at least two"),
        (
            "struct Handle{} in v:(Handle,Int);",
            "no input reader for Handle",
        ),
        (
            "struct S{} impl Readable for S{fn read()->Self{return S();}} impl Readable for S{fn read()->Self{return S();}} in v:(S,Int);",
            "overlapping implementations of trait 'Readable'",
        ),
        ("type A=Vec<Int,Bool>;", "one type argument"),
        (
            "match (true,true) { (true,_) => {} (_,false) => {} }",
            "non-exhaustive",
        ),
        (
            "match (true,true) { (true,_) => {} (false,_) => {} (_,true) => {} }",
            "unreachable match arm",
        ),
    ] {
        let error = transpile(source, Path::new("tuple.rusk")).unwrap_err();
        assert!(error.contains(message), "{source}: {error}");
    }
}
#[test]
fn checks_match_coverage_scope_and_result_types() {
    for (source, message) in [
        ("wt match true { true => 1, };", "missing: false"),
        (
            "match Some(Some(1)) { Some(Some(_)) => {} None => {} }",
            "missing: Some(None)",
        ),
        ("wt match 1 { _ if true => 1, };", "non-exhaustive match"),
        (
            "wt match 1 { 0 => 1, -0 => 2, _ => 0, };",
            "unreachable match arm",
        ),
        (
            r#"wt match "a" { "a" => 1, "\u0061" => 2, _ => 0, };"#,
            "unreachable match arm",
        ),
        (
            "match true { true => {} false => {} _ => {} }",
            "unreachable match arm",
        ),
        (
            "wt match Some(1) { Some(n) => n, None => n, };",
            "undefined variable",
        ),
        ("wt match 1 { true => 2, _ => 3, };", "pattern expects Int"),
        (
            "wt match true { true => 1, false => false, };",
            "match arms must have the same type",
        ),
        ("match 1 {}", "non-exhaustive match"),
        (
            "wt match 1 { 0 | -0 if true => 1, _ => 0, };",
            "unreachable or-pattern alternative",
        ),
        (
            "if let Some(false | true | _) = Some(true) {}",
            "unreachable or-pattern alternative",
        ),
        ("if let Some(x) | None = Some(1) {}", "same names"),
        ("if let Some(x) | x = Some(1) {}", "same types"),
        ("if let Some(x) | y = Some(1) {}", "same names"),
        (
            "wt match Some(1) { Some(0 | 1) => 1, Some(1) => 2, _ => 0, };",
            "unreachable match arm",
        ),
        (
            "wt match Some(true) { Some(false | true) => 1, };",
            "missing: None",
        ),
    ] {
        let error = transpile(source, Path::new("example.rusk")).unwrap_err();
        assert!(error.contains(message), "{source}: {error}");
    }
}
#[test]
fn diagnoses_invalid_record_fields() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        ("struct R { x:Missing; }", "unknown type"),
        ("fn f(){struct R { x:Missing; }}", "unknown type"),
        ("struct R { x:Int; } struct R { y:Int; }", "duplicate type"),
        (
            "{struct R { x:Int; } struct R { y:Int; }}",
            "duplicate type",
        ),
        ("{struct R { x:Int; }} let x:R;", "unknown type"),
        (
            "struct R { x:Int; } let r=R { x:1 }; r.x=true;",
            "expected Int",
        ),
        (
            "struct R { x:Int; } let r=R();",
            "no zero-argument constructor",
        ),
        (
            "struct R { x:Int; } let a=[R { x:1 }]; a.sort();",
            "trait requirement 'Ord'",
        ),
        ("struct R { x:Int; x:Char; }", "duplicate field"),
        ("struct R { x:Int; } let r=R { y:1 };", "unknown field"),
        (
            "struct R { x:Int; y:Bool; } let r=R { x:1 };",
            "missing field",
        ),
        (
            "struct R { x:Int; } let r=R { x:1, x:2 };",
            "duplicate initializer",
        ),
        ("struct R { x:Int; } let r=R { x:true };", "expects Int"),
        (
            "struct R { x:Int; } let r=R { x:1 }; wt r.y;",
            "unknown field",
        ),
        ("let n=1; wt n.x;", "has no field"),
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(
            error.contains("example.rusk:1:") && error.contains(message),
            "{source}: {error}"
        );
    }
}
#[test]
fn rejects_invalid_option_operations() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        ("wt Some(1);", "no output writer"),
        ("in x(2): Vec<Option<Int>>;", "no input reader"),
        (
            "struct A {} wt Some(A()) < Some(A());",
            "trait requirement 'PartialOrd'",
        ),
        (
            "wt Some([1])[0];",
            "indexing requires Index or IndexMut for Option<Vec<Int>> with key Int",
        ),
        ("wt Bool(Some(1));", "cannot convert Option<Int> to Bool"),
        ("let x: Vec<Int> = Some(1);", "expected Vec<Int>"),
        ("let x: Option<Int> = [1];", "expected Option<Int>"),
        ("wt Int(Some(3));", "cannot convert"),
        ("let x = None;", "cannot infer"),
        (
            "let Some(x) = Some(1) else { wt 0; };",
            "let ... else block must exit",
        ),
        (
            "fn f(o: Option<Int>) { let Some(x) = o else { wt x; return; }; }",
            "undefined variable 'x'",
        ),
        (
            "loop { let Some(x) = Some(1) else { break; }; let x = 2; }",
            "duplicate variable 'x'",
        ),
        ("let Some(x) = Some(1);", "requires else"),
        (
            "loop { let Some(x): Option<Bool> = Some(1) else { break; }; }",
            "expected Bool",
        ),
        ("if let Some(Some(n)) = Some(1) {}", "expected an Option"),
        ("if let Some(2) = Some(true) {}", "pattern expects Bool"),
        (
            "if let None(x) = Some(1) {}",
            "invalid Option pattern payload",
        ),
        ("if let Foo(n) = Some(1) {}", "invalid pattern payload"),
        ("for let Some(x) in [1] {}", "expected an Option in pattern"),
        (
            "for let Some(x) in [Some(1)] {} else { wt x; }",
            "undefined variable 'x'",
        ),
        (
            "wt if let Some(x) = Some(1) { x } else { x };",
            "undefined variable 'x'",
        ),
        (
            "wt if let Some(x) = Some(1) { x } else { false };",
            "if branches must have the same type",
        ),
        (
            "if let None = None::<Int>() if missing {}",
            "undefined variable 'missing'",
        ),
        (
            "fn __coalesce_test__(x:Int)->Int{return x;} fn __coalesce_value__(x:Int)->Int{return x;} wt 1 ?? 2;",
            "must return Bool",
        ),
        (
            "fn __coalesce_test__(x:Int)->Bool{return false;} wt 1 ?? 2;",
            "__coalesce_value__",
        ),
        (
            "fn __coalesce_test__(ref x:Int)->Bool{return true;} fn __coalesce_value__(x:Int)->Int{return x;} wt (1 + 2) ?? 4;",
            "must be a variable",
        ),
        (
            "fn __unwrap__(ref x:Int)->Int{return x;} wt (1 + 2)?!;",
            "must be a variable",
        ),
        ("wt Some(1) ?? missing;", "undefined variable 'missing'"),
        (
            "fn __unwrap__(x: Int) {} wt 4?!;",
            "no output writer for Unit",
        ),
        (
            "fn __unwrap__<T>(x:T)->Int{return 9;} wt Some(1)?!;",
            "ambiguous generic call",
        ),
        (
            "fn __coalesce_value__<T>(x:Option<T>)->T{return x.unwrap();} wt Some(1) ?? 2;",
            "ambiguous generic call",
        ),
        (
            "fn __coalesce_test__(ref x:Option<Int>)->Bool{return true;} let y:Int=None??0;",
            "must be a variable",
        ),
        ("let x = 1 ?? 2;", "expected an Option"),
        ("wt Some(1) ?? true;", "incompatible Option fallback"),
        (
            "if let Some(x) = Some(1) {} else { wt x; }",
            "undefined variable 'x'",
        ),
        (
            "while let Some(x) = None::<Int>() {} wt x;",
            "undefined variable 'x'",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(message), "{source}: {diagnostic}");
    }
}
#[test]
fn validates_enum_declarations_patterns_and_operations() {
    for (source, message) in [
        (
            include_str!("../../../tests/compile_errors/empty_enum.rusk"),
            "requires at least one variant",
        ),
        ("enum E { X, X }", "duplicate enum variant"),
        ("enum E { X } type E = Int;", "duplicate type"),
        ("enum E { X } wt E::Y;", "unknown enum variant"),
        (
            "enum E { X, Y } wt match E::X { X => 1, };",
            "missing: E::Y",
        ),
        (
            "enum E { X } wt match E::X { X => 0, E::X => 1, };",
            "unreachable",
        ),
        (
            "enum E { X } let x = E::X; { enum E { X } wt x == E::X; }",
            "same type",
        ),
        ("enum E { X } wt E::X;", "no output writer"),
        ("enum E { X } in x: E;", "no input reader"),
        ("enum E { X } let x = try_read::<E>();", "no input reader"),
        (
            "enum E { X } wt [E::X] < [E::X];",
            "trait requirement 'PartialOrd'",
        ),
        ("enum E { X } if E::X {}", "no truth conversion"),
        (
            "enum E { X } fn zero<T: Default>() -> T { return T::default(); } let x = zero::<E>();",
            "trait requirement 'Default'",
        ),
    ] {
        let diagnostic = transpile(source, Path::new("enum.rusk")).unwrap_err();
        assert!(diagnostic.contains(message), "{source}: {diagnostic}");
    }
}
