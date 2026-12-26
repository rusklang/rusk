use super::*;

#[test]
fn result_context_cannot_override_known_type_arguments() {
    let path = Path::new("context.rusk");
    let definitions = "struct Cell<T>{v:T;} fn cell<T>(x:T)->Cell<T>{return Cell::<T>{v:x};}
            fn empty<T: Default>()->Cell<T>{return cell(T::default());} fn same<T>(x:T)->T{return x;}";
    for call in ["empty::<Int>()", "cell(1)", "same::<Cell<Int>>(cell(1))"] {
        let source = format!("{definitions} let c:Cell<Str>={call};");
        let error = transpile(&source, path).unwrap_err();
        assert!(
            error.contains("expected Cell<Str>, got Cell<Int>"),
            "{call}: {error}"
        );
    }
    let error = transpile(&format!("{definitions} empty();"), path).unwrap_err();
    assert!(error.contains("no matching overload of 'empty'"), "{error}");
}
#[test]
fn result_context_does_not_break_generic_overload_ties() {
    let path = Path::new("context.rusk");
    for definitions in [
        "fn pick<T>(x:T)->Int{return 1;}fn pick<T>(x:Vec<T>)->Str{return \"x\";}",
        "fn pick<T>(x:T)->T{return x;}fn pick<T>(x:Vec<T>)->T{return x[0];}",
        "fn pick<T>(x:Vec<T>)->T{return x[0];}fn pick<T>(x:T)->T{return x;}",
    ] {
        let source = format!("{definitions} let result:Int=pick([1]);");
        let error = transpile(&source, path).unwrap_err();
        assert!(
            error.contains("ambiguous generic call to 'pick'"),
            "{error}"
        );
    }
}
#[test]
fn checks_generic_specializations() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        ("fn f<T,T>() {}", "duplicate type parameter 'T'"),
        ("fn f<T>(a:T,a:T) {}", "duplicate variable 'a'"),
        (
            "fn f<T>(x:T,y:T) {} f(1,true);",
            "no matching overload of 'f'",
        ),
        ("fn f<T>(x:T) {} f::<Missing>(1);", "unknown type 'Missing'"),
        (
            "fn f<T>(x:T) {} f::<Int,Str>(1);",
            "no matching specialization of 'f'",
        ),
        (
            "fn f<T>(x:T) {} f::<Bool>(1);",
            "no matching specialization of 'f'",
        ),
        (
            "fn zero<T: Default>()->T {return T::default();} zero();",
            "no matching overload of 'zero'",
        ),
        (
            "fn grow<T>(x:T) {grow([x]);} grow(0);",
            "generic function specialization limit exceeded",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(
            diagnostic.starts_with("example.rusk:") && diagnostic.contains(message),
            "{diagnostic}"
        );
    }
    let declarations =
        "fn f<A,B>(x:A,y:B)->Int {return 1;} fn f<T>(x:T,y:Int)->Int {return missing;}";
    let diagnostic = transpile(declarations, path).unwrap_err();
    assert!(
        diagnostic.contains("undefined variable 'missing'"),
        "{diagnostic}"
    );
    assert_eq!(
        transpile(&format!("{declarations}\nwt f(1,2);"), path).unwrap_err(),
        diagnostic
    );

    // A Callable parameter's signature is known only after specialization.
    // The more specific overload must still report the instantiation site.
    let declarations = "fn f<A,B>(x:A,y:B)->Int {return 1;} fn f<T:Callable>(x:T,y:Int)->Int {return x(y);} fn pair(x:Int,y:Int)->Int{return x+y;}";
    transpile(declarations, path).unwrap();
    let diagnostic = transpile(&format!("{declarations}\nwt f(pair,2);"), path).unwrap_err();
    assert!(
        diagnostic.contains("no matching overload of 'pair'"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains("example.rusk:2:4: while instantiating 'f'"),
        "{diagnostic}"
    );

    let source = "fn a<T>(x:T){b(x);} fn b<T>(x:T){a(x);} a(1); a(2); a(true);";
    let compilation = load(source, path).unwrap();
    let program = compilation.checked_hir().unwrap();
    assert_eq!(program.functions.len(), 4);
}
#[test]
fn counts_distinct_specializations_and_allows_reuse_at_the_limit() {
    let path = Path::new("budget.rusk");
    let mut program = String::from("fn read_n<N: Int>() -> Int { return N; }\n");
    for n in 0..256 {
        program.push_str(&format!("wt read_n::<{n}>();\n"));
    }
    program.push_str("wt read_n::<0>();");
    transpile(&program, path).unwrap();
    program.push_str("wt read_n::<256>();");
    let message = transpile(&program, path).unwrap_err();
    assert!(
        message.contains("generic function specialization limit exceeded"),
        "{message}"
    );
}
#[test]
fn validates_integer_parameters_and_specialization_identity() {
    let path = Path::new("constants.rusk");
    for (source, message) in [
        (
            "struct X<N: Str> {}",
            "constant parameter requires Int or Bool",
        ),
        ("fn f<N: Int, N>() {}", "duplicate type parameter"),
        (
            "fn f<N: Bool>(N:Int) {}",
            "conflicts with a constant parameter",
        ),
        (
            "struct X<B: Bool> {} type Bad = X<1>;",
            "expected a boolean constant argument",
        ),
        (
            "struct X<N: Int> {} type Bad = X<true>;",
            "expected an integer constant argument",
        ),
        (
            "struct X<B: Bool> {} fn f<N:Int>(x:X<N>) {}",
            "expected a boolean constant argument",
        ),
        (
            "struct X<B:Bool>{} let x=X::<1>();",
            "argument kind mismatch",
        ),
        ("fn f<B:Bool>() {} f::<0>();", "no matching specialization"),
        (
            "fn f<B:Bool>() { B = false; } f::<true>();",
            "undefined variable",
        ),
        (
            "struct X<B:Bool>{} let x=X::<true>(); x=X::<false>();",
            "cannot assign X<false>",
        ),
        ("struct X<N: Int> { x: N; }", "expected a type"),
        (
            "struct X<N: Int> {} type Bad = X<Int>;",
            "expected an integer constant argument",
        ),
        (
            "struct X<N: Int> {} let a=X::<Int>();",
            "argument kind mismatch",
        ),
        ("let a=Some::<7>(1);", "expected a type argument"),
        (
            "fn value<N: Int>()->Int{return N;} wt value::<9223372036854775808>();",
            "out of range",
        ),
        (
            "fn value<N: Int>()->Int{return N;} wt value::<Int>();",
            "no matching specialization",
        ),
        (
            "struct X<N: Int> {} let a=X::<7>(); a=X::<11>();",
            "cannot assign X<11>",
        ),
        (
            "wt ModInt::<7>(1) + ModInt::<11>(1);",
            "trait requirement 'Add<ModInt<11>>' not satisfied for ModInt<7>",
        ),
        (
            "fn update<N: Int>() {N = 1;} update::<2>();",
            "undefined variable",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(message), "{source}: {diagnostic}");
    }
    let source = "fn literal<N: Int>()->Int{return N;} wt literal::<-9223372036854775808>();";
    transpile(source, path).unwrap();
}
#[test]
fn validates_bound_function_type_arguments() {
    let path = Path::new("bound.rusk");
    let declaration = "fn id<T>(x:T)->T {return x;}";
    for (body, expected) in [
        (
            "let f=id::<Int,Str>;",
            "no matching function specialization",
        ),
        ("let f=id::<3>;", "no matching function specialization"),
        ("let f=id::<Missing>;", "unknown type"),
        (
            "let f=id; let g=f::<Int>;",
            "no matching function specialization",
        ),
        (
            "let f=id::<Int>; wt f::<Int>(3);",
            "type arguments already supplied",
        ),
        ("let f=id::<Int>; wt f(true);", "no matching overload"),
        ("let f=id::<Int>; f=id::<Bool>;", "cannot assign"),
    ] {
        let error = transpile(&format!("{declaration} {body}"), path).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}
#[test]
fn generic_default_construction_uses_the_concrete_record() {
    let path = Path::new("default.rusk");
    let factory = "fn zero<T: Default>() -> T { return T::default(); }";
    for valid in [
        "struct Tag {} impl Default for Tag {fn default()->Self{return Tag();}} let value:Tag=zero();",
        "struct Tag<T> {} impl<T> Default for Tag<T> {fn default()->Self{return Tag::<T>();}} let value:Tag<Int>=zero();",
        "struct Box { n:Int; } impl Default for Box {fn default()->Self { return Box { n:3 }; }} let value:Box=zero();",
    ] {
        transpile(&format!("{factory} {valid}"), path).unwrap();
    }
    let error = transpile(
        &format!("{factory} struct Box {{ n:Int; }} let value:Box=zero();"),
        path,
    )
    .unwrap_err();
    assert!(error.contains("trait requirement 'Default'"), "{error}");
}
#[test]
fn validates_generic_record_fields_arguments_and_identity() {
    let path = Path::new("record.rusk");
    for (source, message) in [
        ("struct A<T,T>{}", "duplicate type parameter"),
        ("struct A<T>{x:T; x:T;}", "duplicate field"),
        ("struct A<T>{x:Missing;}", "unknown type 'Missing'"),
        ("struct A<T>{} struct A{}", "duplicate type"),
        (
            "struct A<T>{x:T;} let x = A {x:1};",
            "expects 1 type arguments",
        ),
        (
            "struct A<T>{} fn f(x:A<Int,Int>){}",
            "expects 1 type arguments",
        ),
        (
            "struct A<T>{} fn f(x:Vec<A<Missing>>){}",
            "unknown type 'Missing'",
        ),
        (
            "struct A<T>{} let a=A::<Bool>(); a=A::<Int>();",
            "cannot assign A<Int>",
        ),
        (
            "struct A<T>{} fn f(x:A<Int>){} {struct A<T>{} f(A::<Int>());}",
            "argument struct declared here",
        ),
        (
            "struct A<T>{x:T;} let a=A::<Int>{x:true};",
            "field 'x' expects Int",
        ),
        (
            "struct A<T>{a:T;b:T;} let a=A::<Int>{a:1};",
            "missing field 'b'",
        ),
        (
            "struct Grow<T>{next:Grow<Vec<T>>;}let value:Grow<Int>;",
            "struct specialization limit",
        ),
        (
            "struct Grow<T>{next:Grow<(T,T)>;}let value:Grow<Int>;",
            "struct specialization limit",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(
            diagnostic.starts_with("record.rusk:") && diagnostic.contains(message),
            "{source}: {diagnostic}"
        );
    }
}

#[test]
fn empty_literal_bounds_are_merged_before_defaulting_generic_arguments() {
    let path = Path::new("depth.rusk");
    let pair = "fn pair<T>(x:T,y:T)->T{return x;}";
    for arguments in ["[], [[]]", "[[]], []"] {
        let call = format!("pair({arguments})");
        transpile(&format!("{pair} wt {call}.len();"), path).unwrap();
        transpile(&format!("{pair} let m: Vec<Vec<Bool>> = {call};"), path).unwrap();
        let error = transpile(&format!("{pair} let m: Vec<Int> = {call};"), path).unwrap_err();
        assert!(error.contains("no matching overload of 'pair'"), "{error}");
    }
}

#[test]
fn specializations_distinguish_argument_order_but_share_default_evaluators() {
    let source = r#"
        fn first<T>(x:T, *, a:T, b:T, c:T=x)->T {return c;}
        wt first(1, a:2, b:3), first(2, b:3, a:4), first(3, a:4, b:5);
        wt first("x", a:"y", b:"z");
    "#;
    let program = load(source, Path::new("order.rusk"))
        .unwrap()
        .checked_hir()
        .unwrap();
    // Two Int call orders and one Str order, plus a default evaluator per type.
    assert_eq!(program.functions.len(), 5);
    assert_eq!(
        program
            .functions
            .iter()
            .filter(|f| f.ref_parameters == [true; 3])
            .count(),
        2
    );
}

#[test]
fn unresolved_parameters_and_concrete_arguments_are_explained_at_the_call() {
    let path = Path::new("candidate.rusk");
    let error = transpile(
        "fn empty<T: Default>() -> T {return T::default();} empty();",
        path,
    )
    .unwrap_err();
    assert_eq!(
        error,
        "candidate.rusk:1:52: no matching overload of 'empty' for ()\n\
        candidate.rusk:1:52: candidate at candidate.rusk:1:4: cannot infer generic parameter 'T'"
    );
    let source =
        "fn pick(x:Int){} fn pick(x:Str){} fn pick(x:Char){} fn pick(x:Float){}\npick(true);";
    let error = transpile(source, path).unwrap_err();
    assert_eq!(error.lines().count(), 4, "{error}");
    for (line, ty) in error.lines().skip(1).zip(["Int", "Str", "Char"]) {
        assert!(line.starts_with("candidate.rusk:2:6: candidate at candidate.rusk:1:"));
        assert!(line.ends_with(&format!("parameter 'x' expects {ty}, got Bool")));
    }
}

#[test]
fn all_bundled_generic_bodies_are_well_typed() {
    let compilation = load("wt (1, 2, 3);", Path::new("standard.rusk")).unwrap();
    if let Err(e) = hir::analyze(&compilation.0.ast, &compilation.0.sources, true) {
        panic!("{e}");
    }
}

#[test]
fn callback_empty_literals_need_a_deep_enough_vector_parameter() {
    let path = Path::new("empty_argument.rusk");
    for (literal, param, valid) in [
        ("[]", "Int", false),
        ("[]", "Vec<Bool>", true),
        ("[[]]", "Vec<Int>", false),
        ("[[]]", "Vec<Vec<Bool>>", true),
    ] {
        let src = format!("fn run<F:Callable>(f:F){{let y=f({literal});}}run((a:{param})=>1);");
        let result = transpile(&src, path);
        if valid {
            result.unwrap_or_else(|e| panic!("{src}: {e}"));
        } else {
            assert!(result.unwrap_err().contains("argument 1 of 'f' expects"));
        }
    }
}

#[test]
fn only_callback_dependent_checks_wait_for_specialization() {
    let path = Path::new("deferred.rusk");
    for (body, call, reason) in [
        (
            "let a=f(1);return a;",
            "test((n:Int)=>false);",
            "expected Int, got Bool",
        ),
        ("return f(1)[0];", "test((n:Int)=>n);", "indexing requires"),
        (
            "let (a,b)=f(1);return a;",
            "test((n:Int)=>n);",
            "incompatible type for 'pattern'",
        ),
        (
            "let xs=[1,2].map(f);return 0;",
            "fn say(x:Int){wt x;}test(say);",
            "callback must return a value",
        ),
        (
            "return f(1);",
            "test((a:Int,b:Int)=>a);",
            "lambda expects 2 arguments",
        ),
        (
            "return f(1);",
            "fn step(ref x:Int)->Int{return x;}test(step);",
            "variable for a 'ref' parameter",
        ),
        (
            "return f(1).unwrap();",
            "test((n:Int)=>n);",
            "expected Option<Int>",
        ),
        (
            "let a=f(1);a[0]=2;return 0;",
            "test((n:Int)=>n);",
            "indexed assignment requires IndexSet for Int with key Int",
        ),
    ] {
        let src = format!("fn test<F: Callable>(f:F)->Int{{\n{body}\n}}");
        transpile(&src, path).unwrap_or_else(|e| panic!("{src}: {e}"));
        let message = transpile(&format!("{src}\n{call}"), path).unwrap_err();
        assert!(
            message.starts_with("deferred.rusk:2:")
                && message.contains(reason)
                && message.contains("deferred.rusk:4:"),
            "{src}: {message}"
        );
    }
    for (body, reason) in [
        ("let y=x+f(1);", "Add"),
        ("x+=f(1);", "AddAssign"),
        ("wt f(1),x;", "Writable"),
        ("wt (f(1),x);", "Writable"),
        ("wt f(1).unknown();", "unknown"),
        ("wt f(1).len(0);", "one argument"),
        ("let (a,a)=f(1);", "duplicate variable"),
        ("match f(1){Some(y)=>{}}", "missing: None"),
    ] {
        let src = format!("fn test<F:Callable,T>(f:F,x:T){{\n{body}\n}}");
        let message = transpile(&src, path).unwrap_err();
        assert!(
            message.starts_with("deferred.rusk:2:") && message.contains(reason),
            "{src}: {message}"
        );
    }
}

#[test]
fn diagnostics_keep_user_sites_and_the_full_specialization_path() {
    let path = Path::new("日本語 directory/example.rusk");
    let source = "fn inside<F:Callable>(f:F){wt [1].any(f);}\nfn wrap<F:Callable>(f:F){inside(f);}\nwrap((n:Int)=>n);";
    let error = transpile(source, path).unwrap_err();
    let lines: Vec<_> = error.lines().collect();
    assert_eq!(lines.len(), 5, "{error}");
    assert_eq!(
        lines[0],
        "日本語 directory/example.rusk:1:35: expected Bool, got Int from 'predicate'"
    );
    assert!(
        lines[1].starts_with("<stdlib/algorithms/sequence.rusk>:")
            && lines[1].ends_with(": required here"),
        "{error}"
    );
    for (line, note) in lines[2..].iter().zip([
        "1:35: while instantiating 'any'",
        "2:26: while instantiating 'inside'",
        "3:1: while instantiating 'wrap'",
    ]) {
        assert_eq!(*line, format!("日本語 directory/example.rusk:{note}"));
    }
    for callback in ["()=>true", "(x:Str)=>true", "(n:Int)=>1"] {
        let source = format!("fn wrap<F:Callable>(f:F){{wt [1].any(f);}}\nwrap({callback});");
        let error = transpile(&source, path).unwrap_err();
        assert!(
            error.starts_with("日本語 directory/example.rusk:1:33:"),
            "{error}"
        );
        assert!(!error.contains("__Rusk"), "{error}");
    }
}

#[test]
fn output_alternatives_give_one_primary_per_item() {
    let error = transpile(
        "fn f<T>(x:T){wt x;}\nfn g<T>(x:T){wt [x];}",
        Path::new("test.rusk"),
    )
    .unwrap_err();
    let primary: Vec<_> = error
        .lines()
        .filter(|line| line.starts_with("test.rusk:"))
        .collect();
    assert_eq!(primary.len(), 2, "{error}");
    assert!(
        primary[0].contains("T: Writable'") && primary[0].contains("T: WritableMut'"),
        "{error}"
    );
    assert!(
        primary[1].contains("Vec<T>: Writable'") && !primary[1].contains("WritableMut"),
        "{error}"
    );
}
