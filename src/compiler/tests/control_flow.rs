use super::*;

#[test]
fn checks_while_condition_and_scope() {
    let path = Path::new("example.rusk");
    for (source, expected) in [
        (
            "break;",
            "example.rusk:1:1: 'break' is only allowed inside a loop",
        ),
        (
            "continue;",
            "example.rusk:1:1: 'continue' is only allowed inside a loop",
        ),
        (
            "for i in 'a'..3 {}",
            "example.rusk:1:10: range start must be Int",
        ),
        (
            "for i in 5 {}",
            "example.rusk:1:10: for requires IntoIterator or IntoIteratorMut for Int",
        ),
        (
            "for c in \"a\" {} else { wt c; }",
            "example.rusk:1:27: undefined variable 'c'",
        ),
        (
            "for i in 0..1 {}\nwt i;",
            "example.rusk:2:4: undefined variable 'i'",
        ),
        (
            "while false { let x = 1; }\nwt x;",
            "example.rusk:2:4: undefined variable 'x'",
        ),
        (
            "let x = 1;\nwhile false { let x = 2; }",
            "example.rusk:2:19: duplicate variable 'x'",
        ),
    ] {
        assert_eq!(transpile(source, path).unwrap_err(), expected);
    }
}
#[test]
fn checks_loop_label_scope_and_reachability() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        (
            "a: loop { a: rep 0 {} }",
            "example.rusk:1:11: duplicate active loop label",
        ),
        (
            "a: loop { break b; }",
            "example.rusk:1:17: unknown loop label 'b'",
        ),
        (
            "a: do {} while false else { continue a; }",
            "unknown loop label 'a'",
        ),
        (
            "a: for let Some(x) in { break a; } {}",
            "unknown loop label 'a'",
        ),
        (
            "a: for let Some(x) in [Some(1)] {} else { break a; }",
            "unknown loop label 'a'",
        ),
        ("a: loop { break; } break a;", "unknown loop label 'a'"),
        (
            "fn f() { break a; } a: loop { f(); break; }",
            "unknown loop label 'a'",
        ),
        (
            "fn f() -> Int { a: loop { loop { break a; } } }",
            "may finish without returning a value",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(message), "{source}: {diagnostic}");
    }
    transpile(
        "fn f() -> Int { a: loop { do { continue a; } while false; } }",
        path,
    )
    .unwrap();
}
#[test]
fn checks_repetition_bounds_and_index_scope() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        ("rep i, i {}", "undefined variable 'i'"),
        ("rep i, 1 {} else { wt i; }", "undefined variable 'i'"),
        ("rep true {}", "range end must be Int"),
        ("rrep i, false, 1 {}", "range start must be Int"),
        ("rep i, 0, 2, false {}", "range step must be Int"),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.ends_with(message), "{source}: {diagnostic}");
    }
}
#[test]
fn checks_do_while_scope_and_return_paths() {
    let path = Path::new("example.rusk");
    for source in [
        "fn f()->Int { do {return 7;} while false; } wt f();",
        "fn f()->Int { do {continue;} while true; }",
        "fn f()->Int { do {} while false else {return 0;} }",
    ] {
        transpile(source, path).unwrap();
    }
    for (source, message) in [
        (
            "do {let inner = 1;} while inner;",
            "undefined variable 'inner'",
        ),
        (
            "fn f()->Int { do {continue;} while false; }",
            "may finish without returning a value",
        ),
        (
            "fn f()->Int { do {break;} while true else {return 0;} }",
            "may finish without returning a value",
        ),
    ] {
        assert!(transpile(source, path).unwrap_err().contains(message));
    }
    assert!(transpile("do {} while false", path).is_err());
}
#[test]
fn guarded_writes_only_initialize_the_paths_that_execute_them() {
    let path = Path::new("guard.rusk");
    for source in [
        "in b:Bool; let x:Int; if b && (x=1)>0 { wt x; }",
        "in b:Bool; let x:Int; if b || (x=1)>0 {} else { wt x; }",
        "in b:Bool; let x:Int; let y=if b && (x=1)>0 { x } else { 0 };",
        "a: for let Some(x) in [Some(1)] if { break a; } {}",
        "let x:Int; for let Some(n) in [Some(1)] if (x=n)>0 { wt x; }",
        "in b:Bool; let x:Int; while b && (x=1)>0 { wt x; break; }",
    ] {
        transpile(source, path).unwrap_or_else(|e| panic!("{source}: {e}"));
    }
    for source in [
        "in b:Bool; let x:Int; if b || (x=1)>0 { wt x; }",
        "in b:Bool; let x:Int; if b && (x=1)>0 {} else { wt x; }",
        "let x:Int; if let Some(n)=None::<Int>() if (x=n)>0 {} wt x;",
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(
            error.contains("before initialization: 'x'"),
            "{source}: {error}"
        );
    }
}
#[test]
fn delayed_bindings_require_a_value_on_each_reaching_path() {
    let path = Path::new("example.rusk");
    for source in [
        "let x: Int; x = x + 1;",
        "in n:Int; let x:Int; if n>0 { x=1; } wt x;",
        "in n:Int; let x:Int; while n>0 { x=1; break; } wt x;",
        "in n:Int; let x:Int; wt n>0 && (x=1)>0; wt x;",
        "let x:Int; let o=Some(1); wt o??(x=2); wt x;",
        "let x:Int; wt 3<2<(x=4); wt x;",
        "let x:Int; x+=1;",
        "let x:Vec<Int>; x.push_back(1);",
        "struct Point { n:Int; } let x:Point; x.n=2;",
        "fn change(ref n:Int) { n=1; } let x:Int; change(x);",
        "let x:Int; let f=(n:Int)=>x+n;",
        "rep i, 2 { let x:Int; if i==0 { x=9; } wt x; }",
        "fn use(a:Int,b:Int) {} let x:Int; use(x,(x=2));",
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(
            diagnostic.contains("variable used before initialization: 'x'"),
            "{source}: {diagnostic}"
        );
    }
    assert_eq!(
        transpile("let x:Int;\nwt x;", path).unwrap_err(),
        "example.rusk:2:4: variable used before initialization: 'x'"
    );
    assert_eq!(
        transpile("struct Point { n:Int; } let x:Point;\nx.n=4;", path).unwrap_err(),
        "example.rusk:2:1: variable used before initialization: 'x'"
    );
    for (source, reason) in [
        ("let x;", "requires a type annotation"),
        ("let (a,b):(Int,Int);", "requires a variable name"),
    ] {
        assert!(transpile(source, path).unwrap_err().contains(reason));
    }
}

#[test]
fn lambda_result_uses_only_reachable_exits_after_checking_every_expression() {
    let path = Path::new("lambda_flow.rusk");
    for body in [
        "if false {return true;} else {}; x",
        "while false {return true;} x",
        "match true {false=>{return true;},_=>{return x;}}",
        "match flag {y if false=>{return true;},_=>{return x;}}",
        "match flag {y if true=>{return x;},_=>{return true;}}",
        "match flag {y if {return x;true}=>{return true;},_=>{return true;}}",
        "match Some(x){Some(y)=>{return y;},None=>{return true;}}",
        "match (true,x){(false,_)=>{return true;},(_,z)=>{return z;}}",
        "return x; return true;",
        "if true {return x;} else {return true;}; false",
        "outer: loop {loop {break outer;} return true;} x",
        "do {return x;} while false else {return true;}",
        "while true {return x;} else {return true;}",
        "let inner=()=>{return true;}; x",
        "let a={return x;return true;};return true;",
        "if flag {return x;} else {return x;}; false",
    ] {
        for (params, ty) in [("", "Int"), ("<T>", "T")] {
            let src = format!(
                "fn f{params}(x:{ty},flag:Bool)->{ty}{{let g=()=>{{{body}}};return g();}}wt f(3,true);"
            );
            transpile(&src, path).unwrap_or_else(|e| panic!("{src}: {e}"));
        }
    }
    for (body, reason) in [
        ("if false {wt x;}", "Writable"),
        ("match true {false=>{wt x;},_=>{}}", "Writable"),
        (
            "match flag {_ if false=>{wt missing;},_=>{}}",
            "undefined variable",
        ),
        (
            "let f=()=>{match flag {true=>{return x;},_=>{return true;}}};",
            "expects T, got Bool",
        ),
        ("return; let y:Bool=x;", "expects Bool"),
        ("loop {break; wt missing;}", "undefined variable"),
        ("while false {let y=x+x;}", "Add"),
        ("let f=()=>{if false {return x+x;} else {}; x};", "Add"),
        (
            "let g=()=>{return x; return missing;};",
            "undefined variable",
        ),
        (
            "let g=()=>{if flag {return x;} else {}; true};",
            "expects T, got Bool",
        ),
        ("if false {break label;}", "unknown loop label"),
    ] {
        for call in ["", "check(3,true);"] {
            let src = format!("fn check<T>(x:T,flag:Bool){{{body}}}{call}");
            let message = transpile(&src, path).unwrap_err();
            assert!(
                message.contains("lambda_flow.rusk:1:") && message.contains(reason),
                "{src}: {message}"
            );
        }
    }
}

#[test]
fn reachable_returns_still_hint_later_literal_types() {
    let path = Path::new("literal_returns.rusk");
    for body in [
        "if b{return [true];}else{return [];}",
        "if b{return Some(1);}else{return None;}",
        "if b{return 1i128;}else{return 2;}",
        "if b{return Some(1);}else {};return None;",
        "if false{return 1;}else {};if b{return Some(1);}else {};return None;",
        "match b{true=>{return Some(1);},false=>{return None;}}",
        "match true{false=>{return 1;},true=>{if b{return Some(1);}else{return None;}}}",
        "while false{return 1;}if b{return [true];}else {};return [];",
    ] {
        let src = format!("let f=(b:Bool)=>{{{body}}};let y=f(true);");
        transpile(&src, path).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
}
