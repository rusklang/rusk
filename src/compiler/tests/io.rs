use super::*;

#[test]
fn checks_input_types_and_redeclarations() {
    let path = Path::new("example.rusk");
    for (source, expected) in [
        (
            "in rows(2,3,4,5):Vec<Vec<Vec<Int>>>;",
            "example.rusk:1:4: array input requires 3 lengths",
        ),
        (
            "in rows(2,3):Vec<Vec<Vec<Int>>>;",
            "example.rusk:1:4: array input requires 3 lengths",
        ),
        (
            "impl Vec<Int>{fn read(ref n:Int)->Self{return [n];}}\nin rows(2,3):Vec<Vec<Int>>;",
            "example.rusk:2:4: nested input lengths must be passed by value",
        ),
        (
            "in x(1): Bool;",
            "example.rusk:1:6: scalar input cannot specify a length",
        ),
        (
            "rd missing;",
            "example.rusk:1:4: undefined variable 'missing'",
        ),
        ("in x, x: Int;", "example.rusk:1:7: duplicate variable 'x'"),
        (
            "in x(y), y(1): Vec<Int>;",
            "example.rusk:1:6: undefined variable 'y'",
        ),
        (
            "in x: Int, x: Int;",
            "example.rusk:1:12: duplicate variable 'x'",
        ),
        (
            "let x = 1;\nin x: Int;",
            "example.rusk:2:4: duplicate variable 'x'",
        ),
        (
            "if true { in x: Int; }\nwt x;",
            "example.rusk:2:4: undefined variable 'x'",
        ),
    ] {
        assert_eq!(transpile(source, path).unwrap_err(), expected);
    }
}
#[test]
fn validates_interactive_directive() {
    let path = Path::new("example.rusk");
    for (source, expected) in [
        (
            "#unknown\nwt 1;",
            "example.rusk:1:1: unknown directive '#unknown'",
        ),
        (
            "#interactive\n#interactive\nwt 1;",
            "example.rusk:2:1: duplicate '#interactive' directive",
        ),
        (
            "# interactive\nwt 1;",
            "example.rusk:1:1: write '#interactive' without spaces",
        ),
        (
            "#interactive wt 1;",
            "example.rusk:1:1: put '#interactive' on its own line",
        ),
    ] {
        assert_eq!(transpile(source, path).unwrap_err(), expected);
    }
    assert!(transpile("wt 1;\n#interactive\nwt 2;", path).is_err());
}
#[test]
fn only_interactive_code_flushes_before_reading() {
    let path = Path::new("example.rusk");
    let source = r##"fn read() { in word: Str; } in n: Int; read(); wt "#";"##;
    let batch = transpile(source, path).unwrap();
    let interactive = transpile(
        &format!("// mode\r\n\r\n#interactive // prompt\r\n{source}"),
        path,
    )
    .unwrap();

    // Both modes flush output when reporting a runtime error.
    let flush = "call i32 @fflush(ptr null)";
    assert_eq!(batch.matches(flush).count(), 1);
    assert_eq!(interactive.matches(flush).count(), 3);
}

#[test]
fn input_requires_a_declared_reader_before_specialization() {
    let path = Path::new("generic.rusk");
    for body in [
        "in x: T;",
        "rd value;",
        "in xs(2,3): Vec<Vec<T>>;",
        "let x = try_read::<T>();",
        "let x: Option<T> = try_read();",
    ] {
        let source = format!("fn unused<T>(value:T) {{ {body} }}");
        let error = transpile(&source, path).unwrap_err();
        assert!(error.contains("T: Readable"), "{body}: {error}");
        transpile(&source.replacen("<T>(", "<T: Readable>(", 1), path).unwrap();
    }
    for source in [
        "struct S{} fn __read__()->S{return S();} in x:S;",
        "struct S{} impl S{fn read()->Self{return S();}} in x:S;",
    ] {
        assert!(
            transpile(source, path)
                .unwrap_err()
                .contains("no input reader for S")
        );
    }
}

#[test]
fn configured_readers_check_owner_arguments_and_duplicates() {
    for (source, expected) in [
        (
            "struct S{} impl S {fn read(k:Int)->Int{return k;}} in x(1):S;",
            "input reader for S must return S",
        ),
        (
            "struct S{} impl S {fn read(k:Int)->Self{return S();}} in x(true):S;",
            "no matching associated function 'S::read'",
        ),
        (
            "struct S{} impl S {fn read(k:Int)->Self{return S();} fn read(l:Int)->Self{return S();}}",
            "duplicate associated item 'read'",
        ),
    ] {
        let error = transpile(source, Path::new("configured.rusk")).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}
