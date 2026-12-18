use super::*;

#[test]
fn lowers_enum_matching_before_target_selection() {
    let source = "enum E{A(Int),B} let e=E::A(3);wt match e{A(n)=>n,B=>0,};";
    let compilation = load(source, Path::new("enum.rusk")).unwrap();
    let hir = compilation.checked_hir().unwrap();
    let Some(hir::Statement::Write(values, _)) = hir.statements.last() else {
        panic!("expected a match in the output statement");
    };
    let hir::Value::Match {
        branches,
        result: hir::Type::Int,
    } = &values[0].value
    else {
        panic!("expected a typed integer match");
    };
    assert!(matches!(
        branches.arms[0].pattern,
        hir::Pattern::Variant {
            index: 0,
            element: hir::Type::Int,
            ..
        }
    ));
    assert!(matches!(
        branches.arms[1].pattern,
        hir::Pattern::Variant { index: 1, .. }
    ));

    let mut lir = lir::lower(&hir, &compilation.0.sources).unwrap();
    lir.validate_control_flow();
    let mut ops = lir.entry.blocks.iter().flat_map(|block| &block.operations);
    assert!(ops.any(|op| matches!(op, lir::Operation::Record { fields, .. } if fields.len() == 2)));
    assert!(ops.any(|op| matches!(op, lir::Operation::FieldLoad { index: 0, .. })));
    // Scalar variant payloads use a presence flag and an inline value.
    assert!(ops.any(|op| matches!(op, lir::Operation::FieldLoad { index: 0, .. })));
    assert!(ops.any(|op| matches!(op, lir::Operation::FieldLoad { index: 1, .. })));
    assert!(
        !lir.entry
            .blocks
            .iter()
            .flat_map(|b| &b.operations)
            .any(|op| matches!(op, lir::Operation::VectorAllocate { .. }))
    );
}
#[test]
fn lowers_written_integer_through_each_stage() {
    let source = "wt 42;";
    let path = Path::new("example.rusk");
    let compilation = load(source, path).unwrap();
    let ast = &compilation.0.ast;
    let [syntax::ast::Statement::Write(values, _)] = ast.statements.as_slice() else {
        panic!("expected an output statement");
    };
    let [syntax::ast::Expression::Number(token)] = values.as_slice() else {
        panic!("expected a Int literal output");
    };
    assert_eq!(token.text, "42");
    assert_eq!((token.position.line, token.position.column), (1, 4));
    let hir = hir::lower(ast, &compilation.0.sources).unwrap();
    assert!(matches!(
        hir.statements.as_slice(),
        [hir::Statement::Write(values, _)] if matches!(values.as_slice(), [hir::OutputValue { value: hir::Value::Int(42), writer: None }])
    ));
    let lir = lir::lower(&hir, &compilation.0.sources).unwrap();
    assert!(lir.entry.locals.is_empty());
    assert!(matches!(
        lir.entry.blocks[0].operations.as_slice(),
        [
            lir::Operation::Write(lir::CharOperand::Constant(b'4')),
            lir::Operation::Write(lir::CharOperand::Constant(b'2')),
            lir::Operation::Write(lir::CharOperand::Constant(b'\n')),
        ]
    ));
    let ir = transpile(source, path).unwrap();
    assert!(ir.contains(concat!(
        "  call i32 @putchar(i32 52)\n",
        "  call i32 @putchar(i32 50)\n",
        "  call i32 @putchar(i32 10)\n",
        "  ret i32 0\n",
    )));
    assert!(!ir.contains("printf"));
}
#[test]
fn lowers_written_char_through_each_stage() {
    let source = "wt 'A';";
    let path = Path::new("example.rusk");
    let compilation = load(source, path).unwrap();
    let ast = &compilation.0.ast;
    let [syntax::ast::Statement::Write(values, _)] = ast.statements.as_slice() else {
        panic!("expected an output statement");
    };
    let [syntax::ast::Expression::Char(token)] = values.as_slice() else {
        panic!("expected a Char literal output");
    };
    assert_eq!(token.text, "'A'");
    assert_eq!((token.position.line, token.position.column), (1, 4));
    let hir = hir::lower(ast, &compilation.0.sources).unwrap();
    assert!(matches!(
        hir.statements.as_slice(),
        [hir::Statement::Write(values, _)] if matches!(values.as_slice(), [hir::OutputValue { value: hir::Value::Char(b'A'), writer: None }])
    ));
    let lir = lir::lower(&hir, &compilation.0.sources).unwrap();
    assert!(lir.entry.locals.is_empty());
    assert!(matches!(
        lir.entry.blocks[0].operations.as_slice(),
        [
            lir::Operation::Write(lir::CharOperand::Constant(b'A')),
            lir::Operation::Write(lir::CharOperand::Constant(b'\n')),
        ]
    ));
    let ir = transpile(source, path).unwrap();
    assert!(ir.contains(concat!(
        "  call i32 @putchar(i32 65)\n",
        "  call i32 @putchar(i32 10)\n",
    )));
}
#[test]
fn decodes_character_escapes() {
    let path = Path::new("example.rusk");
    for (literal, value) in [
        (r"'\n'", b'\n'),
        (r"'\r'", b'\r'),
        (r"'\t'", b'\t'),
        (r"'\0'", b'\0'),
        (r"'\\'", b'\\'),
        (r"'\''", b'\''),
        (r#"'\"'"#, b'"'),
    ] {
        let source = format!("wt{literal};");
        let compilation = load(&source, path).unwrap();
        let ast = &compilation.0.ast;
        let hir = hir::lower(ast, &compilation.0.sources).unwrap();
        assert!(matches!(
            hir.statements.as_slice(),
            [hir::Statement::Write(values, _)] if matches!(values.as_slice(), [hir::OutputValue { value: hir::Value::Char(c), writer: None }] if *c == value)
        ));
    }
}
#[test]
fn lowers_integer_variable_output_to_a_runtime_call() {
    let ir = transpile("let x = 12; wt x; x = 0; wt x;", Path::new("example.rusk")).unwrap();
    assert!(ir.contains(concat!(
        "  call void @rusk.fn.0(i64 12)\n",
        "  call i32 @putchar(i32 10)\n",
        "  call void @rusk.fn.0(i64 0)\n",
    )));
    assert_eq!(ir.matches("define internal void").count(), 2);
    assert!(ir.contains("br i1 "));
    assert!(ir.contains("udiv i64 "));
    assert!(ir.contains("urem i64 "));
}
#[test]
fn allows_a_program_with_only_a_declaration() {
    let ir = transpile("let x = 1;", Path::new("example.rusk")).unwrap();
    assert!(!ir.contains("store i64 1, ptr %slot0"));
    assert!(!ir.contains("call i32 @putchar"));
}
