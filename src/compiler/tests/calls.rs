use super::*;

#[test]
fn diagnoses_invalid_functions_and_calls() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        ("return 1;", "'return' is only allowed inside a function"),
        (
            "fn f() -> Int {}",
            "function 'f' may finish without returning a value",
        ),
        (
            "fn f(x: Bool) -> Int { if x { return 1; } }",
            "function 'f' may finish without returning a value",
        ),
        (
            "fn f() -> Int { while false { return 1; } }",
            "function 'f' may finish without returning a value",
        ),
        (
            "fn f() -> Int { return 'A'; }",
            "return expects Int, got Char",
        ),
        (
            "fn f() -> Int { loop { break; } }",
            "function 'f' may finish without returning a value",
        ),
        (
            "fn zero<T>()->T{return T();} let x=zero::<Unit>();",
            "use T::default() with T: Default",
        ),
        (
            "enum Color{Red} fn Color()->Int{return 1;}fn zero<T>()->T{return T();}let v=zero::<Color>();",
            "use T::default() with T: Default",
        ),
        ("wt missing();", "undefined function 'missing'"),
        ("fn f() -> Other { return 1; }", "unknown type 'Other'"),
        (
            "fn f(x: Int) -> Int { return x; } wt f();",
            "'f' expects 1 arguments, got 0",
        ),
        (
            "fn f(x: Int) -> Int { return x; } wt f(false);",
            "argument 1 of 'f' expects Int, got Bool",
        ),
        (
            "fn f(x: Int, x: Int) -> Int { return x; }",
            "duplicate variable 'x'",
        ),
        (
            "fn f() -> Int { return 1; } fn f() -> Int { return 2; } wt f();",
            "ambiguous call to 'f'",
        ),
        (
            "let x = 1; fn f() -> Int { return x; }",
            "undefined variable 'x'",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(
            diagnostic.starts_with("example.rusk:") && diagnostic.ends_with(message),
            "{diagnostic}"
        );
    }
}
#[test]
fn rejects_captures_of_initializers_that_never_finish() {
    let path = Path::new("capture.rusk");
    for body in [
        "fn f(){wt n;}",
        "let f=()=>n;",
        "fn f(x:Int){wt n;}f(0);",
        "fn middle(){fn f(x:Int){wt n;}f(0);}",
        "let middle=()=>{fn f(x:Int){wt n;}f(0);};",
    ] {
        let source = format!("fn outer(){{return;let n={{return;}};{body}}}outer();");
        let error = transpile(&source, path).unwrap_err();
        assert!(
            error.contains("variable used before initialization: 'n'"),
            "{error}"
        );
    }
    // A path which reaches the capture supplies a value. Unused bindings
    // and independent local identifiers in nested functions do not count.
    for source in [
        "fn outer(flag:Bool){let n=if flag {return;} else {2};fn f(){wt n;} f();} outer(false);",
        "fn outer(){let n={return;}; fn f(){let value=1;let get=()=>value;wt get();}} outer();",
    ] {
        transpile(source, path).unwrap();
    }
}
#[test]
fn checks_local_function_scope_and_capture_readiness() {
    let path = Path::new("local.rusk");
    for (source, message) in [
        (
            "fn f(x:Int){} let f=1; f(2);",
            "variable 'f' is not callable",
        ),
        ("{fn hidden(){} } hidden();", "undefined function 'hidden'"),
        (
            "fn outer(f:Int){fn f(){} }",
            "function 'f' conflicts with variable",
        ),
        ("{fn f(){} let f=1;}", "duplicate variable 'f'"),
        (
            "{fn unused(){wt missing;} }",
            "undefined variable 'missing'",
        ),
        (
            "{wt f(); let n=1; fn f()->Int{return n;}}",
            "variable used before initialization: 'f'",
        ),
        (
            "{let n=1; fn f(){n+=1;}}",
            "captured variable 'n' is read-only",
        ),
        (
            "{fn a(){b();} a(); let n=1; fn b(){wt n;}}",
            "variable used before initialization: 'a'",
        ),
        (
            "{fn f()->Int{}}",
            "function 'f' may finish without returning a value",
        ),
        (
            "{fn f()->Int{return false;}}",
            "return expects Int, got Bool",
        ),
        (
            "fn f(x:Int){} {fn f(x:Str){} f(1);}",
            "argument 1 of 'f' expects Str, got Int",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(
            diagnostic.starts_with("local.rusk:") && diagnostic.ends_with(message),
            "{diagnostic}"
        );
    }
}
#[test]
fn checks_overload_selection_at_the_call() {
    for (first, second, column) in [("Bool", "Int", 29), ("Int", "Bool", 28)] {
        let functions = format!("fn pick(x: Vec<{first}>) {{}} fn pick(x: Vec<{second}>) {{}}");
        let mismatch = format!(
            "no matching overload of 'pick' for (Bool)\n\
            example.rusk:2:6: candidate at example.rusk:1:4: parameter 'x' expects Vec<{first}>, got Bool\n\
            example.rusk:2:6: candidate at example.rusk:1:{column}: parameter 'x' expects Vec<{second}>, got Bool"
        );
        for (call, expected) in [
            ("pick([]);", "ambiguous call to 'pick'"),
            ("pick(false);", mismatch.as_str()),
            ("pick();", "no matching overload of 'pick' for ()"),
        ] {
            let error =
                transpile(&format!("{functions}\n{call}"), Path::new("example.rusk")).unwrap_err();
            assert_eq!(error, format!("example.rusk:2:1: {expected}"));
        }
        transpile(
            &format!("{functions} let flags: Vec<Bool> = []; pick(flags);"),
            Path::new("example.rusk"),
        )
        .unwrap();
    }
    for (functions, call, expected) in [
        (
            r#"fn f(x: Int) -> Int {return 1;} fn f(x: Int) -> Str {return "s";}"#,
            "let n: Int = f(1);",
            "ambiguous call to 'f'",
        ),
        (
            "fn f(x: Int) {} fn f(ref x: Int) {}",
            "let n = 1; f(n);",
            "ambiguous call to 'f'",
        ),
        (
            "fn f(ref x: Int) {} fn f(x: Bool) {}",
            "f(1);",
            "argument 1 of 'f' must be a variable for a 'ref' parameter",
        ),
    ] {
        let error =
            transpile(&format!("{functions} {call}"), Path::new("example.rusk")).unwrap_err();
        assert!(error.ends_with(expected), "{error}");
    }
}
#[test]
fn checks_lambda_parameters_and_captured_storage() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        (
            "let n=2; let f=()=>{n+=1;n};",
            "captured variable 'n' is read-only",
        ),
        (
            "let f=(n:Int)=>{if n<0{return 1;}else{};false};",
            "lambda return and tail must have the same type",
        ),
        ("let x={let a=1;a};wt a;", "undefined variable 'a'"),
        ("let x:Int={3;};", "expected Int, got Unit"),
        ("let x={1+2=3;};", "invalid assignment target"),
        ("let f=(a:Int,a:Int)=>a;", "duplicate variable 'a'"),
        (
            "let f=(x:Int)=>x; wt f();",
            "lambda expects 1 arguments, got 0",
        ),
        ("let f=(x:Int)=>x; wt f(false);", "expects Int, got Bool"),
        (
            "let f=(ref x:Int)=>x; wt f(3);",
            "must be a variable for a 'ref' parameter",
        ),
        (
            "fn inc(ref n:Int)->Int { n+=1; return n; } let n=0; let f=()=>inc(n);",
            "must be a variable for a 'ref' parameter",
        ),
        (
            "let a=[1]; let f=()=>a.pop_back();",
            "captured variable 'a' is read-only",
        ),
        (
            "let f=(x:Int)=>x; wt f::<Int>(1);",
            "lambda does not take type arguments",
        ),
        ("wt any([1],(x:Int)=>x);", "while instantiating 'any'"),
        (
            "wt fold([1],0,(a:Int,b:Int)=>true);",
            "while instantiating 'fold'",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(message), "{diagnostic}");
    }
}
#[test]
fn checks_returns_and_calls_without_values() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        ("return;", "'return' is only allowed inside a function"),
        ("fn f() -> Int { return; }", "'return' requires a value"),
        (
            "fn f() { return 1; }",
            "this function does not return a value",
        ),
        ("let x={}; wt x == 1;", "requires operands of the same type"),
        ("let x={}; wt Bool(x);", "no truth conversion for Unit"),
        ("let x={}; wt Int(x);", "cannot convert Unit to Int"),
        ("missing();", "undefined function 'missing'"),
        (
            "fn f(ref x: Int) {} f(1);",
            "argument 1 of 'f' must be a variable for a 'ref' parameter",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.ends_with(message), "{diagnostic}");
    }
}
#[test]
fn checks_named_parameter_defaults_and_refs() {
    let path = Path::new("example.rusk");
    for (source, reason) in [
        (
            "fn f(*, a:Int=b, b:Int=0) {} f(a:4);",
            "undefined variable 'b'",
        ),
        (
            "fn f(*, a:Int=\"wrong\") {}",
            "invalid default argument type",
        ),
        (
            "fn f(x:Int=1) {}",
            "only named parameters can have a default",
        ),
        (
            include_str!("../../../tests/compile_errors/positional_method_default.rusk"),
            "only named parameters can have a default",
        ),
        ("fn f(*) {}", "expected a named parameter after '*'"),
        (
            "fn f(*, a:Int, *, b:Int) {}",
            "duplicate named parameter marker",
        ),
        ("fn f(*, ref a:Int) {} f(a:1);", "must be a variable"),
        (
            "fn f(*, ref a:Int, ref b:Int) {} let x=1; f(b:x,a:x);",
            "passed by ref more than once",
        ),
        (
            "fn f<T>(x:T, *, other:T=unknown)->T{return other;} wt f(1);",
            "undefined variable 'unknown'",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(reason), "{diagnostic}");
    }
}
#[test]
fn diagnoses_invalid_reference_arguments() {
    let path = Path::new("example.rusk");
    let declaration = "fn f(ref x: Int, ref y: Int, z: Int) -> Int { return x + y + z; }";
    let invalid_place = "argument 1 of 'f' must be a variable for a 'ref' parameter";
    for (call, message) in [
        (
            "f(a, a, 0)",
            "variable 'a' is passed by ref more than once in this call",
        ),
        (
            "f(a, (a), 0)",
            "variable 'a' is passed by ref more than once in this call",
        ),
        ("f(a, c, 0)", "argument 2 of 'f' expects Int, got Bool"),
        ("f(missing, b, 0)", "undefined variable 'missing'"),
        ("f(1, b, 0)", invalid_place),
        ("f(a + 1, b, 0)", invalid_place),
        ("f(v[0], b, 0)", invalid_place),
    ] {
        let source =
            format!("{declaration} let a = 1; let b = 2; let c = true; let v = [0]; wt {call};");
        let diagnostic = transpile(&source, path).unwrap_err();
        assert!(diagnostic.ends_with(message), "{diagnostic}");
    }
    for declaration in [
        "fn g(ref x: Int) -> Int { return x; }",
        "fn g(x: Int) -> Int { return x; }",
    ] {
        let source = format!("{declaration} let a = 1; wt g(ref a);");
        let diagnostic = transpile(&source, path).unwrap_err();
        assert!(diagnostic.contains(": syntax error:"), "{diagnostic}");
    }
}
#[test]
fn rejects_ambiguous_option_overloads_at_the_call() {
    for (name, body, call) in [
        (
            "Some",
            "(x:T)->Option<T>{return Option::Some(x);}",
            "Some(1)",
        ),
        (
            "None",
            "()->Option<T>{return Option::None;}",
            "None::<Int>()",
        ),
        (
            "Option",
            "()->Option<T>{return Option::None;}",
            "Option::<Int>()",
        ),
        (
            "try_read",
            "()->Option<T>{return Option::None;}",
            "try_read::<Int>()",
        ),
    ] {
        let declaration = format!("fn {name}<T>{body}");
        let source = format!("{declaration}\n{declaration}\nlet x={call};");
        let error = transpile(&source, Path::new("option.rusk")).unwrap_err();
        assert_eq!(
            error,
            format!("option.rusk:3:7: ambiguous generic call to '{name}'")
        );
    }
}

#[test]
fn a_matching_keyword_shape_takes_priority_over_another_candidates_error() {
    let path = Path::new("keyword.rusk");
    let functions = "fn choose(x:Int, *, a:Str) {} fn choose<T>(x:T, *, y:T) {}";
    transpile(&format!("{functions}\nchoose(1, y:3);"), path).unwrap();
    for (call, expected) in [
        (
            "choose(1, y:true);",
            "1: no matching overload of 'choose' for named arguments\n\
             keyword.rusk:2:13: candidate at keyword.rusk:1:34: parameter 'y' expects Int, got Bool",
        ),
        ("choose(1, z:3);", "11: unknown named argument 'z'"),
        ("choose(1);", "1: missing required named argument 'a'"),
    ] {
        let error = transpile(&format!("{functions}\n{call}"), path).unwrap_err();
        assert_eq!(error, format!("keyword.rusk:2:{expected}"));
    }
}

#[test]
fn readers_and_qualified_calls_locate_the_invalid_keyword() {
    let path = Path::new("keyword.rusk");
    for source in [
        "in g(2, 1, weighted: true, direction: true): Graph;",
        "let g = Graph::read(2, 1, weighted: true, direction: true);",
    ] {
        let column = source.find("direction").unwrap() + 1;
        assert_eq!(
            transpile(source, path).unwrap_err(),
            format!("keyword.rusk:1:{column}: unknown named argument 'direction'")
        );
    }
}

#[test]
fn library_option_constructors_do_not_resolve_user_overloads() {
    let path = Path::new("option.rusk");
    let overload = "fn Some(x:Int)->Int{return x;}";
    transpile(
        &format!("{overload} wt Some(1), [3, 1].argmin() ?? -1;"),
        path,
    )
    .unwrap();
    let err = transpile(&format!("{overload}{overload}\nwt Some(1);"), path).unwrap_err();
    assert_eq!(err, "option.rusk:2:4: ambiguous call to 'Some'");
}

#[test]
fn library_intrinsics_do_not_override_user_declarations() {
    let path = Path::new("intrinsics.rusk");
    for (name, arguments) in [
        ("__compiler_version__", ""),
        ("__popcount__", "7"),
        ("__float_bits__", "1.0"),
        ("__float_from_integer__", "1"),
    ] {
        let source = format!("wt {name}({arguments});");
        let diagnostic = transpile(&source, path).unwrap_err();
        assert_eq!(
            diagnostic.trim_end(),
            format!("intrinsics.rusk:1:4: undefined function '{name}'")
        );
    }
    let source = r#"
        fn __popcount__(x: Int) -> Str { return "user"; }
        fn as_type<T>(n: Int) -> T where Int: Into<T> { return T(n); }
        let s: Str = __popcount__(1);
        let f: Float = as_type::<Float>(1);
        wt s, f;
    "#;
    transpile(source, path).unwrap();
    transpile("wt popcount(7);", path).unwrap();
    let collision = format!("{source} let count: Int = popcount(7); wt count;");
    transpile(&collision, path).unwrap();
}

#[test]
fn lambda_captures_only_used_bindings_in_first_read_order() {
    let source = r#"
        let unused = [10, 20];
        let first = 3;
        let last = true;
        let shadowed = "outer";
        let f = (shadowed: Int) => if last { first + shadowed } else { first };
        wt f(4);
    "#;
    let compilation = load(source, Path::new("captures.rusk")).unwrap();
    let program = compilation.checked_hir().unwrap();
    let [lambda] = program.functions.as_slice() else {
        panic!("expected one lambda");
    };
    assert_eq!(
        program.record_layout(&lambda.locals[0]),
        [hir::Type::Bool, hir::Type::Int]
    );
}

#[test]
fn checks_contextual_lambda_parameter_lists() {
    let path = Path::new("lambda.rusk");
    for (source, expected) in [
        (
            "wt [1].map((a,b)=>a).to_vec();",
            "expected 1 lambda parameter(s), got 2",
        ),
        ("wt [1].fold(0,(x,x)=>x);", "duplicate variable 'x'"),
        (
            "wt [1].map(1=>1).to_vec();",
            "expected a lambda parameter name",
        ),
        (
            "fn unknown<F>(f:F){} unknown(x=>x);",
            "cannot infer lambda parameters",
        ),
        (
            "let n=1; wt [1].map(x=>{n+=x;n}).to_vec();",
            "captured variable 'n' is read-only",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(expected), "{source}: {diagnostic}");
    }
}
