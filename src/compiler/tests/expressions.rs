use super::*;

#[test]
fn diagnoses_out_of_range_integer_literals() {
    let path = Path::new("example.rusk");
    for source in ["wt -9223372036854775809;", "wt 9223372036854775808;"] {
        assert_eq!(
            transpile(source, path).unwrap_err(),
            "example.rusk:1:4: integer literal out of range for Int"
        );
    }
}
#[test]
fn checks_integer_operator_types_and_precedence() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        (
            "wt 1 + 'x';",
            "example.rusk:1:6: trait requirement 'Add<Char>' not satisfied for Int at '+'",
        ),
        (
            "wt 'x' * 1;",
            "example.rusk:1:8: trait requirement 'Mul<Int>' not satisfied for Char at '*'",
        ),
        (
            "wt 1 / 'x';",
            "example.rusk:1:6: trait requirement 'Div<Char>' not satisfied for Int at '/'",
        ),
        (
            "wt -'x';",
            "example.rusk:1:4: trait requirement 'Neg' not satisfied for Char at '-'",
        ),
        (
            "wt +false;",
            "example.rusk:1:4: trait requirement 'Pos' not satisfied for Bool at '+'",
        ),
        (
            "wt ~'a';",
            "example.rusk:1:4: trait requirement 'BitNot' not satisfied for Char at '~'",
        ),
        (
            "fn unused<T>(x:T)->T{return -x;}",
            "operator '-' requires 'T: Neg' in generic function 'unused'",
        ),
        (
            "fn unused<T>(x:T)->T{return +x;}",
            "operator '+' requires 'T: Pos' in generic function 'unused'",
        ),
        (
            "fn unused<T>(x:T)->T{return ~x;}",
            "operator '~' requires 'T: BitNot' in generic function 'unused'",
        ),
        (
            "let a = false; a += 1;",
            "trait requirement 'AddAssign<Int>' not satisfied for Bool at '+='",
        ),
        (
            "let a = 1; a <?= false;",
            "trait requirement 'MinAssign<Bool>' not satisfied for Int at '<?='",
        ),
        (
            "wt 1 % 'x';",
            "example.rusk:1:6: trait requirement 'Rem<Char>' not satisfied for Int at '%'",
        ),
        (
            "wt 1 ** false;",
            "example.rusk:1:6: trait requirement 'Pow<Bool>' not satisfied for Int at '**'",
        ),
        (
            "wt 1 <? false;",
            "trait requirement 'Min<Bool>' not satisfied for Int at '<?'",
        ),
        (
            "struct A {} let x=Some(A()) >? Some(A());",
            "trait requirement 'PartialOrd'",
        ),
        (
            "struct A {} let x=[Some(A())] <? [Some(A())];",
            "trait requirement 'PartialOrd'",
        ),
        (
            "wt 1 << false;",
            "trait requirement 'Shl<Bool>' not satisfied for Int at '<<'",
        ),
        (
            "wt 1 < 2 & 3;",
            "trait requirement 'BitAnd<Int>' not satisfied for Bool at '&'",
        ),
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}
#[test]
fn checks_comparison_types_and_branch_scopes() {
    let path = Path::new("example.rusk");
    for (source, expected) in [
        (
            "if 1 < 'A' {}",
            "example.rusk:1:6: '<' requires operands of the same type",
        ),
        (
            "let x = true;\nx = 'A';",
            "example.rusk:2:1: cannot assign Char to 'x' of type Bool",
        ),
        (
            "let x = 1;\nif true { let x = 2; }",
            "example.rusk:2:15: duplicate variable 'x'",
        ),
        (
            "{ let x = 1; }\nwt x;",
            "example.rusk:2:4: undefined variable 'x'",
        ),
        (
            "if true { let x = 1; }\nwt x;",
            "example.rusk:2:4: undefined variable 'x'",
        ),
        (
            "if true { let x = 1; }\nelse { wt x; }",
            "example.rusk:2:11: undefined variable 'x'",
        ),
    ] {
        assert_eq!(transpile(source, path).unwrap_err(), expected);
    }
    assert_eq!(
        transpile("if 3 < 2 < 'A' {}", path).unwrap_err(),
        "example.rusk:1:10: '<' requires operands of the same type"
    );
}
#[test]
fn expands_conjunction_in_the_ast_before_type_checking() {
    use syntax::ast::{Expression, IfOrigin, Statement};
    let path = Path::new("example.rusk");
    let compilation = load("wt false && true;", path).unwrap();
    let ast = &compilation.0.ast;
    let [Statement::Write(values, _)] = ast.statements.as_slice() else {
        panic!("expected an output statement");
    };
    assert!(matches!(
        values.as_slice(),
        [Expression::If {
            origin: IfOrigin::Logical(position),
            condition,
            then_value,
            else_value,
        }] if (position.line, position.column) == (1, 10)
            && matches!(condition.as_ref(), syntax::ast::Condition::Expression(Expression::Bool { value: false, .. }))
            && matches!(then_value.as_ref(), Expression::Bool { value: true, .. })
            && matches!(else_value.as_ref(), Expression::Bool { value: false, .. })
    ));
    let hir = hir::lower(ast, &compilation.0.sources).unwrap();
    let [hir::Statement::Write(values, _)] = hir.statements.as_slice() else {
        panic!("expected a lowered output statement");
    };
    assert!(matches!(
        values.as_slice(),
        [hir::OutputValue {value: hir::Value::If {
            condition,
            then_value,
            else_value,
            result: hir::Type::Bool,
        },writer:None}] if matches!(condition.as_ref(), hir::Value::Bool(false))
            && matches!(then_value.as_ref(), hir::Value::Bool(true))
            && matches!(else_value.as_ref(), hir::Value::Bool(false))
    ));
}
#[test]
fn checks_if_expression_and_conjunction_types() {
    let path = Path::new("example.rusk");
    let diagnostic = transpile("wt if true { 1 } else { 'A' };", path).unwrap_err();
    assert!(
        diagnostic.ends_with("if branches must have the same type, got Int and Char"),
        "{diagnostic}"
    );
    assert!(
        transpile("wt if true { 1 };", path)
            .unwrap_err()
            .contains(": syntax error:")
    );
}
#[test]
fn checks_float_literals_and_explicit_conversions() {
    let path = Path::new("float.rusk");
    for (source, message) in [
        ("wt 1e400;", "Float literal out of range"),
        ("wt 1e-400;", "Float literal out of range"),
        ("let x:Float = 1;", "Float"),
        (
            "wt 1.0 + 2;",
            "trait requirement 'Add<Int>' not satisfied for Float",
        ),
        ("wt 1.0 <=> 2.0;", "trait requirement 'Ord'"),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(
            diagnostic.contains("float.rusk:1:") && diagnostic.contains(message),
            "{source}: {diagnostic}"
        );
    }
}
#[test]
fn checks_string_literals_and_types() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        (r#"wt "あ";"#, "Str requires ASCII characters"),
        (r#"wt "\q";"#, "unsupported string escape"),
        (
            r#"wt "\u004";"#,
            r"expected four hexadecimal digits after \u",
        ),
        (
            r#"wt "\u00xz";"#,
            r"expected four hexadecimal digits after \u",
        ),
        (r#"wt "\u0080";"#, "Str requires ASCII characters"),
        (r#"wt "\uD800\uDC00";"#, "Str requires ASCII characters"),
        (r#"wt "abc"[true];"#, "expected Int"),
        (
            r#"wt "abc"[0] == 1;"#,
            "'==' requires operands of the same type",
        ),
        ("in text(3): Str;", "scalar input cannot specify a length"),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.ends_with(message), "{diagnostic}");
    }
}
#[test]
fn checks_assert_signature() {
    for (source, message) in [
        ("assert(1);", "'assert' expects Bool"),
        ("assert();", "'assert' expects one argument"),
        ("wt assert(true);", "no output writer for Unit"),
    ] {
        let diagnostic = transpile(source, Path::new("example.rusk")).unwrap_err();
        assert!(diagnostic.ends_with(message), "{diagnostic}");
    }
}
#[test]
fn rejects_invalid_character_literals() {
    let path = Path::new("example.rusk");
    for source in ["wt '';", "wt 'ab';", "wt '\n';", "wt 'a;"] {
        let error = transpile(source, path).unwrap_err();
        assert!(error.contains(": syntax error:"), "{error}");
    }
    assert_eq!(
        transpile("\nwt 'あ';", path).unwrap_err(),
        "example.rusk:2:4: Char requires one ASCII character"
    );
    assert_eq!(
        transpile(r"wt '\q';", path).unwrap_err(),
        "example.rusk:1:4: unsupported character escape"
    );
}
#[test]
fn rejects_invalid_syntax_and_out_of_range_integers() {
    let path = Path::new("example.rusk");
    for source in [
        "",
        "wt42;",
        "let x=[1,2,];",
        "let x=(1,);",
        "let x=if true {1};",
        "wt match [1]{[n]=>n,_=>0,};",
        "wt match 1{1..3=>1,_=>0,};",
        "wt match 1{n @ 1=>n,_=>0,};",
        "if let Some(x)=Some(1) && let Some(y)=Some(2){wt x,y;}",
        "wt 42",
        "wt 4 +;",
        "rrep 2 {}",
        "rep 1, 2 {}",
        "rrep i, 0, 1, 2, 3 {}",
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(error.contains(": syntax error:"), "{error}");
    }
    let error = transpile("\nwt 9223372036854775808;", path).unwrap_err();
    assert_eq!(
        error,
        "example.rusk:2:4: integer literal out of range for Int"
    );
}
