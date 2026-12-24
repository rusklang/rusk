use super::*;

#[test]
fn reports_invalid_bindings_at_the_variable_name() {
    let path = Path::new("example.rusk");
    for (source, expected) in [
        ("wt x;", "example.rusk:1:4: undefined variable 'x'"),
        ("x = 1;", "example.rusk:1:1: undefined variable 'x'"),
        ("let x = x;", "example.rusk:1:9: undefined variable 'x'"),
        (
            "let x = 1;\nlet x = 2;",
            "example.rusk:2:5: duplicate variable 'x'",
        ),
        (
            "let x = 1;\nx = 'A';",
            "example.rusk:2:1: cannot assign Char to 'x' of type Int",
        ),
    ] {
        assert_eq!(transpile(source, path).unwrap_err(), expected);
    }
}
#[test]
fn distinguishes_same_named_argument_types_by_declaration() {
    for declaration in ["struct Item {value:Int;}", "enum Item { Tag }"] {
        let value = if declaration.starts_with("struct") {
            "Item {value:1}"
        } else {
            "Item::Tag"
        };
        let program = format!(
            "fn same<T>(a:T,b:T){{}}\nlet a = {{ {declaration} {value} }};\nlet b = {{ {declaration} {value} }};\nsame(a,b);"
        );
        let diagnostic = transpile(&program, Path::new("lookup.rusk")).unwrap_err();
        for line in [2, 3] {
            assert!(
                diagnostic.contains(&format!("Item (declared at lookup.rusk:{line}:")),
                "{diagnostic}"
            );
        }
        assert!(!diagnostic.contains("__RuskLocalType"));
    }
}
#[test]
fn branch_bindings_and_overloads_stay_in_their_lexical_scope() {
    let path = Path::new("scope.rusk");
    let source = "if true {let a=1;wt a;} else {let a=2;wt a;}";
    let compilation = load(source, path).unwrap();
    let program = compilation.checked_hir().unwrap();
    let [
        hir::Statement::If {
            then_block,
            else_block,
            ..
        },
    ] = program.statements.as_slice()
    else {
        panic!("expected one branch");
    };
    let binding = |block: &[hir::Statement]| {
        let hir::Statement::Assign { destination, .. } = &block[0] else {
            panic!("expected an initialized local");
        };
        destination.0
    };
    assert_ne!(binding(then_block), binding(else_block));
    for (source, reason) in [
        ("if true {let x=1;} wt x;", "undefined variable 'x'"),
        (
            "fn choose(x:Int){} {fn choose(x:Str){} choose(1);}",
            "argument 1 of 'choose' expects Str, got Int",
        ),
        (
            "{fn sibling(x:Int){}} {sibling(1);}",
            "undefined function 'sibling'",
        ),
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    transpile(
        "fn choose(x:Int){} {fn choose(x:Str){} {choose(\"a\");}} choose(1);",
        path,
    )
    .unwrap();
}
#[test]
fn local_operations_do_not_leak_into_generic_definition_scopes() {
    for (program, message) in [
            ("fn extract<T>(x:T)->Int{return adjusted(x);}
              let item = {let offset=10;struct Item{value:Int;}fn adjusted(x:Item)->Int{return x.value+offset;}Item{value:2}};
              wt extract(item);", "undefined function 'adjusted'"),
            ("fn extract<T>(x:T)->Int{return element_only(x);}
              let values={struct Item{value:Int;}fn element_only(x:Vec<Item>)->Int{return 7;}[Item{value:1}]};
              wt extract(values);", "undefined function 'element_only'"),
            ("struct A{} struct B{}
              fn combine<T>(a:A,b:T)->Int{return 1;}
              fn combine<T>(a:T,b:B)->Int{return 2;}
              wt combine(A(),B());", "ambiguous generic call"),
        ] {
            let diagnostic = transpile(program, Path::new("lookup.rusk")).unwrap_err();
            assert!(diagnostic.contains(message), "{program}: {diagnostic}");
        }
}
#[test]
fn protects_reserved_type_names_in_all_scopes() {
    for (name, message) in [
        ("Tuple", "reserved tuple type constructor"),
        ("__RuskLocalType0", "reserved internal type name"),
    ] {
        for declaration in [
            format!("struct {name} {{}}"),
            format!("struct {name}<T> {{ value:T; }}"),
            format!("enum {name} {{ Empty }}"),
            format!("enum {name}<T> {{ Full(T) }}"),
            format!("type {name} = Int;"),
        ] {
            for source in [format!("{{ {declaration} }}"), declaration] {
                let diagnostic = transpile(&source, Path::new("namespace.rusk")).unwrap_err();
                assert!(
                    diagnostic.contains("namespace.rusk:1:") && diagnostic.contains(message),
                    "{source}: {diagnostic}"
                );
            }
        }
    }
    for source in [
        "fn f<__RuskConcreteType_Int>() {}",
        "struct S<__RuskConcreteType_T> {}",
    ] {
        let diagnostic = transpile(source, Path::new("namespace.rusk")).unwrap_err();
        assert!(
            diagnostic.contains("reserved internal type parameter name"),
            "{diagnostic}"
        );
    }
}
#[test]
fn generic_blocks_reserve_aliases_before_checking_bodies() {
    let path = Path::new("forward_alias.rusk");
    for body in [
        "type A=B; type B=Int; let n:A=1; wt n;",
        "struct S { y:A; } type A=Int; let a=S{y:1}; wt a.y;",
        "let n:A=1; type A=Int; wt n;",
        "fn id(a:A)->A{return a;} type A=Int; wt id(1);",
        "let a:Item=x; type Item=T; wt a;",
    ] {
        let decl = format!("fn f<T:Writable>(x:T){{{body}}}");
        for call in ["", "f(1);"] {
            transpile(&format!("{decl}{call}"), path).unwrap_or_else(|e| panic!("{body}: {e}"));
        }
    }
    for body in [
        "type A=B; type B=Missing;",
        "{type Missing=Int;} let n:Missing=1;",
        "fn id(a:Missing)->Missing{return a;}",
    ] {
        let err = transpile(&format!("fn f<T>(x:T){{{body}}}"), path).unwrap_err();
        assert!(err.contains("unknown type 'Missing'"), "{body}: {err}");
    }
}

#[test]
fn validates_unused_aliases_and_lexical_scope() {
    for (program, message) in [
        ("type A = Vec<B>; type B = A;", "cyclic type alias"),
        ("type A = A;", "cyclic type alias"),
        ("type A = Missing;", "unknown type 'Missing'"),
        (
            "type A = Int; let a: A<Str> = 0;",
            "does not take type arguments",
        ),
        ("type Vec = Int;", "duplicate type"),
        ("type Count = Int; wt Count(1);", "undefined function"),
        (
            "fn f<T>() { type T = Int; wt T(); } f::<Str>();",
            "undefined function",
        ),
        ("{ type A = Int; type A = Str; }", "duplicate type"),
        ("{ struct S {} type S = Int; }", "duplicate type"),
        ("{ type A = Int; } let a: A = 1;", "unknown type 'A'"),
    ] {
        let diagnostic = transpile(program, Path::new("alias.rusk")).unwrap_err();
        assert!(diagnostic.contains(message), "{program}: {diagnostic}");
    }
}

#[test]
fn alias_dependencies_resolve_before_fields_and_respect_shadowing() {
    let path = Path::new("alias.rusk");
    let source = "
        type Pair = (A, B);
        struct Boxed { v: Next; }
        type Next = Pair;
        type A = Leaf;
        type B = Leaf;
        type Leaf = Int;
        let b = Boxed {v: (1, 2)};
        wt b.v;
    ";
    transpile(source, path).unwrap();
    for (source, expected) in [
        (
            "type A = Bool; {type A = Vec<B>; type B = A;}",
            "22: cyclic type alias",
        ),
        ("struct S<T,T>{}", "12: duplicate type parameter 'T'"),
        ("enum E<T,T>{A(T)}", "10: duplicate type parameter 'T'"),
        ("fn f<T,T>(){}", "8: duplicate type parameter 'T'"),
    ] {
        assert_eq!(
            transpile(source, path).unwrap_err(),
            format!("alias.rusk:1:{expected}")
        );
    }
}

#[test]
fn same_named_enum_argument_reports_both_declarations() {
    let source = "enum Item { A }\nfn take(x: Item) {}\n{ enum Item { A } take(Item::A); }";
    let message = transpile(source, Path::new("enum.rusk")).unwrap_err();
    assert_eq!(
        message,
        "enum.rusk:3:24: argument 1 of 'take' expects Item, got Item\n\
         enum.rusk:1:6: expected enum declared here\n\
         enum.rusk:3:8: argument enum declared here"
    );
}
