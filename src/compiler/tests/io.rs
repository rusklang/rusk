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
            "fn __read__(ref n:Int)->Vec<Int>{return [n];}\nin rows(2,3):Vec<Vec<Int>>;",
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
