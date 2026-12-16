mod source_loader;
mod stdlib;

pub(crate) use source_loader::{dependencies, inspect_sources};
pub(crate) use stdlib::documented_modules;

use crate::{
    codegen::{cpp, llvm},
    hir, lir,
};
use std::path::{Path, PathBuf};

#[derive(Clone, Default, clap::ValueEnum)]
pub(crate) enum TranspileTarget {
    #[default]
    LlvmIr,
    Cpp,
}

pub(crate) struct Compilation(source_loader::Loaded);

pub(crate) fn load(source: &str, path: &Path) -> Result<Compilation, String> {
    source_loader::load(source, path).map(Compilation)
}

impl Compilation {
    pub(crate) fn dependencies(&self) -> &[PathBuf] {
        &self.0.dependencies
    }

    pub(crate) fn transpile(
        &self,
        target: TranspileTarget,
        compact: bool,
    ) -> Result<String, String> {
        let hir = hir::lower(&self.0.ast, &self.0.sources)?;
        for (index, function) in hir.functions.iter().enumerate() {
            function.validate_signature(index);
        }
        let mut lir = lir::lower(&hir, &self.0.sources)?;
        lir.validate_control_flow();
        lir.optimize();
        lir.validate_control_flow();
        Ok(match target {
            TranspileTarget::LlvmIr => llvm::generate(&lir, &self.0.sources),
            TranspileTarget::Cpp => cpp::generate(&lir, &self.0.sources, compact),
        })
    }
}

#[cfg(test)]
fn transpile(source: &str, path: &Path) -> Result<String, String> {
    load(source, path)?.transpile(TranspileTarget::LlvmIr, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax;

    #[test]
    fn lowers_enum_matching_before_target_selection() {
        let source = "enum E{A(Int),B} let e=E::A(3);wt match e{A(n)=>n,B=>0,};";
        let compilation = load(source, Path::new("enum.rusk")).unwrap();
        let hir = hir::lower(&compilation.0.ast, &compilation.0.sources).unwrap();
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

        let lir = lir::lower(&hir, &compilation.0.sources).unwrap();
        lir.validate_control_flow();
        let mut ops = lir.entry.blocks.iter().flat_map(|block| &block.operations);
        assert!(
            ops.any(|op| matches!(op, lir::Operation::Record { fields, .. } if fields.len() == 2))
        );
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
    fn optimizes_checked_constants_without_erasing_failures() {
        let optimized = |source| {
            let unit = load(source, Path::new("opt.rusk")).unwrap();
            let hir = hir::lower(&unit.0.ast, &unit.0.sources).unwrap();
            let mut program = lir::lower(&hir, &unit.0.sources).unwrap();
            program.optimize();
            program.validate_control_flow();
            program
        };
        let ok = optimized("let x = 4 + 5 * 2; wt x;");
        assert!(ok.entry.blocks.iter().flat_map(|b| &b.operations).any(|op|
            matches!(op,lir::Operation::Call {arguments,..} if matches!(arguments.as_slice(), [lir::CallArgument::Value(lir::Operand::Int(14))]))));
        assert!(
            !ok.entry
                .blocks
                .iter()
                .any(|b| matches!(b.terminator, lir::Terminator::Fail(_)))
        );
        let overflow = optimized("wt 9223372036854775807 + 1;");
        assert!(overflow.entry.blocks.iter().any(|b| matches!(
            b.terminator,lir::Terminator::Fail(lir::RuntimeError::IntegerOverflow(pos)) if pos.column==24
        )));
        let indexing = optimized("let a = [4, 9]; wt a[-1];");
        assert!(!indexing.entry.blocks.iter().any(|b| matches!(
            b.terminator,
            lir::Terminator::Fail(lir::RuntimeError::IndexOutOfRange(_))
        )));
        let resize = optimized("let a = [4, 9]; a.pop(); wt a[1];");
        assert!(resize.entry.blocks.iter().any(|b| matches!(
            b.terminator,
            lir::Terminator::Fail(lir::RuntimeError::IndexOutOfRange(_))
        )));
    }

    #[test]
    fn moves_only_after_the_last_use_on_all_paths() {
        let path = Path::new("move.rusk");
        let once = transpile("let a = [1,2]; let b = a; wt b[0];", path).unwrap();
        let reused = transpile(
            "let a = [1,2]; in n: Int; rep n { let b = a; b[0] += 1; wt b[0]; }",
            path,
        )
        .unwrap();
        // The runtime itself also defines a clone helper, so count its callers.
        let clones = |text: &str| {
            text.split("define i32 @main(")
                .nth(1)
                .unwrap()
                .split("\n}")
                .next()
                .unwrap()
                .matches("call ptr @rusk.vec.clone")
                .count()
        };
        assert_eq!(clones(&once), 0);
        assert_eq!(clones(&reused), 1);
    }

    #[test]
    fn keeps_checked_arithmetic_in_the_lir_for_constant_operands() {
        let source = "wt 1 + 2 - 3;";
        let path = Path::new("example.rusk");
        let compilation = load(source, path).unwrap();
        let ast = &compilation.0.ast;
        let hir = hir::lower(ast, &compilation.0.sources).unwrap();
        let lir = lir::lower(&hir, &compilation.0.sources).unwrap();
        let blocks = &lir.entry.blocks;
        assert!(matches!(
            blocks[0].operations.as_slice(),
            [lir::Operation::CheckedBinary {
                op: lir::CheckedOp::Add,
                left: lir::Operand::Int(1),
                right: lir::Operand::Int(2),
                ..
            }]
        ));
        assert!(matches!(
            blocks[1].terminator,
            lir::Terminator::Fail(lir::RuntimeError::IntegerOverflow(position))
                if (position.line, position.column) == (1, 6)
        ));
        assert!(matches!(
            blocks[2].operations.as_slice(),
            [lir::Operation::CheckedBinary {
                op: lir::CheckedOp::Subtract,
                left: lir::Operand::Local(_),
                right: lir::Operand::Int(3),
                ..
            }]
        ));
    }

    #[test]
    fn diagnoses_bad_arithmetic_operands_and_negative_literals() {
        let path = Path::new("example.rusk");
        for (source, expected) in [
            (
                "wt 1 + 'x';",
                "example.rusk:1:6: unsupported operand types for '+': Int and Char",
            ),
            ("wt 'x' * 1;", "example.rusk:1:8: '*' requires Int operands"),
            ("wt 1 / 'x';", "example.rusk:1:6: '/' requires Int operands"),
            ("wt 1 % 'x';", "example.rusk:1:6: '%' requires Int operands"),
            (
                "wt -'x';",
                "example.rusk:1:4: unary '-' requires an Int operand",
            ),
            (
                "wt -9223372036854775809;",
                "example.rusk:1:4: integer literal out of range for Int",
            ),
        ] {
            assert_eq!(transpile(source, path).unwrap_err(), expected);
        }
    }

    #[test]
    fn checks_integer_operator_types_and_precedence() {
        let path = Path::new("example.rusk");
        for (source, message) in [
            ("wt +false;", "unary '+' requires an Int operand"),
            ("wt ~'a';", "unary '~' requires an Int operand"),
            (
                "let a = false; a += 1;",
                "invalid operand types for compound assignment",
            ),
            (
                "let a = 1; a <?= false;",
                "invalid operand types for compound assignment",
            ),
            ("wt 1 ** false;", "'**' requires Int operands"),
            (
                "wt 1 <? false;",
                "'<?' requires ordered operands of the same type",
            ),
            (
                "let x=Some(1) >? Some(2);",
                "Option<Int> values do not support ordering",
            ),
            (
                "let x=[Some(1)] <? [Some(2)];",
                "Option<Int> values do not support ordering",
            ),
            ("wt 1 << false;", "'<<' requires Int operands"),
            ("wt 1 < 2 & 3;", "'&' requires Int operands"),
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
                "example.rusk:1:10: for requires a matching '__iter__' for Int",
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
    fn rejects_inconsistent_iterator_constraints() {
        let collect = "fn collect<S,I,T>(s:S)->Vec<T>{let c:I=__iter__(s);let t:T=__iter_next__(c);return [t];}";
        let mismatch = format!("{collect} let x:Vec<Str>=collect([1]);");
        let error = transpile(&mismatch, Path::new("protocol.rusk")).unwrap_err();
        assert!(
            error.contains("protocol.rusk:1:") && error.contains("expected Vec<Str>, got Vec<Int>"),
            "{error}"
        );
        for source in [
            format!("{collect} wt collect(1);"),
            "fn collect<S,I,T>(s:S)->Vec<T>{let c:I=__iter__(s);return [];} wt collect([1]);".into(),
            "fn collect<L,R,I,J,T>(l:L,r:R)->Vec<T>{let a:I=__iter__(l);let b:J=__iter__(r);let x:T=__iter_next__(a);let y:T=__iter_next__(b);return [x,y];} wt collect([1],[true]);".into(),
        ] {
            let error = transpile(&source, Path::new("protocol.rusk")).unwrap_err();
            assert!(error.contains("protocol.rusk:1:") && error.contains("no matching overload of 'collect'"), "{source}: {error}");
        }
    }

    #[test]
    fn reports_the_element_comparison_result_type() {
        let source = "struct Key{value:Int;} fn __eq__(a:Key,b:Key)->Int{return 1;} wt [Key{value:1}]==[Key{value:1}];";
        let error = transpile(source, Path::new("comparison.rusk")).unwrap_err();
        assert!(
            error.contains("comparison.rusk:1:")
                && error.contains("expects Bool from '__eq__', got Int"),
            "{error}"
        );
    }

    #[test]
    fn diagnoses_incomplete_iterator_protocols() {
        let path = Path::new("cursor.rusk");
        let start = "fn __iter__(x: Int) -> Int { return x; }";
        for (hooks, expected) in [
            ("fn __iter__(x: Int) {}", "'__iter__' must return a value"),
            (
                "fn __iter__(ref x: Int) -> Int { return x; }",
                "must be a variable for a 'ref' parameter",
            ),
            (start, "for requires a matching '__iter_has_next__' for Int"),
            (
                &format!("{start} fn __iter_has_next__(x: Int) -> Int {{ return x; }}"),
                "'__iter_has_next__' must return Bool",
            ),
            (
                &format!("{start} fn __iter_has_next__(x: Int) -> Bool {{ return false; }}"),
                "for requires a matching '__iter_next__' for Int",
            ),
            (
                &format!(
                    "{start} fn __iter_has_next__(x: Int) -> Bool {{ return false; }} fn __iter_next__(x: Int) {{}}"
                ),
                "'__iter_next__' must return a value",
            ),
        ] {
            let diagnostic = transpile(&format!("{hooks} for i in 3 {{}}"), path).unwrap_err();
            assert!(diagnostic.contains(expected), "{diagnostic}");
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
                "struct S{} fn __read__()->S{return S();} fn __read__()->S{return S();} in v:(S,Int);",
                "ambiguous call",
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
        let program = hir::lower(&compilation.0.ast, &compilation.0.sources).unwrap();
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
                "no matching overload",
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
            ("wt Some(1) < Some(2);", "do not support ordering"),
            ("wt Some([1])[0];", "indexing requires a vector or Str"),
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
    fn rejects_mutation_even_in_short_circuit_callbacks() {
        for call in [
            "sort_by_comp(a,(l:Int,r:Int)=>{a.push_back(1);l<r});",
            "sort_by_key(a,(x:Int)=>{a.push_back(1);x});",
            "all(a,(x:Int)=>{a.push_back(3);false});",
            "any(a,(x:Int)=>{a.push_back(3);true});",
            "fold(a,0,(s:Int,x:Int)=>{a.push_back(3);s+x});",
            "scan(a,0,(s:Int,x:Int)=>{a.push_back(3);s+x});",
        ] {
            let source = format!("let a=[2,1];{call}");
            let error = transpile(&source, Path::new("callback.rusk")).unwrap_err();
            assert!(
                error.contains("callback.rusk:1:")
                    && error.contains("captured variable 'a' is read-only"),
                "{call}: {error}"
            );
        }
    }

    #[test]
    fn reports_invalid_aggregations_and_captured_sequence_writes() {
        for (source, message) in [
            ("min([1.0,2.0]);", "no matching overload of '__cmp__'"),
            (
                "struct Entry{x:Int;} let a:Vec<Entry> = []; sum(a);",
                "no zero-argument constructor for Entry",
            ),
            (
                "let a=[1,2];min_by_comp(a,(x:Int,y:Int)=>{a.push_back(0);x<y});",
                "captured variable 'a' is read-only",
            ),
            (
                "let a=[[1]];let change=()=>{a[0].pop()};",
                "captured variable 'a' is read-only",
            ),
            (
                "let a=[1];let change=()=>{a[0]=2;};",
                "captured variable 'a' is read-only",
            ),
            (
                "fn check(){struct Item{number:Int;}let a=[Item{number:1}];fn __cmp__(x:Item,y:Item)->Ordering{a.push_back(x);return Ordering::Less;}min(a);}check();",
                "captured variable 'a' is read-only",
            ),
            (
                "fn check(){struct Item{number:Int;}let a=[Item{number:1}];fn __add__(x:Item,y:Item)->Item{a.push_back(x);return y;}sum(a,Item{number:0});}check();",
                "captured variable 'a' is read-only",
            ),
        ] {
            let error = transpile(source, Path::new("aggregate.rusk")).unwrap_err();
            assert!(
                error.contains("aggregate.rusk:1:") && error.contains(message),
                "{source}: {error}"
            );
        }
    }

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
                "undefined function 'T'\nexample.rusk:1:36: while instantiating 'zero'",
            ),
            (
                "enum Color{Red} fn Color()->Int{return 1;}fn zero<T>()->T{return T();}let v=zero::<Color>();",
                "undefined function 'T'\nexample.rusk:1:77: while instantiating 'zero'",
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
        for functions in [
            "fn pick(x: Vec<Bool>) {} fn pick(x: Vec<Int>) {}",
            "fn pick(x: Vec<Int>) {} fn pick(x: Vec<Bool>) {}",
        ] {
            for (call, expected) in [
                ("pick([]);", "ambiguous call to 'pick'"),
                ("pick(false);", "no matching overload of 'pick' for (Bool)"),
                ("pick();", "no matching overload of 'pick' for ()"),
            ] {
                let error = transpile(&format!("{functions}\n{call}"), Path::new("example.rusk"))
                    .unwrap_err();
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
    fn omits_unused_functions_and_records_after_type_checking() {
        let path = Path::new("reachability.rusk");
        let source = r#"
            struct Hidden { text: Str; }
            fn hidden(x: Int) -> Hidden { return Hidden { text: Str(x) }; }
            fn idle() -> Int { return hidden(3).text.len(); }
            fn unused_suffixes() -> Vec<Int> { return suffix_array("abc"); }
            wt 42;
        "#;
        let program = load(source, path).unwrap();
        let llvm = program.transpile(TranspileTarget::LlvmIr, false).unwrap();
        assert_eq!(llvm, transpile("wt 42;", path).unwrap());
        for compact in [false, true] {
            let cpp = program.transpile(TranspileTarget::Cpp, compact).unwrap();
            let (_, body) = cpp.split_once("// Generated C++\n").unwrap();
            assert!(!body.contains("struct Record"));
            assert!(!body.contains("fn0("));
            assert!(!body.contains("goto ") && !body.contains("bb0:"));
        }
        let invalid = load("fn idle()->Int{return \"wrong\";} wt 42;", path).unwrap();
        for target in [TranspileTarget::Cpp, TranspileTarget::LlvmIr] {
            let error = invalid.transpile(target, false).unwrap_err();
            assert!(error.contains("return expects Int, got Str"), "{error}");
        }
    }

    #[test]
    fn removes_dead_recursive_cycles_but_keeps_recursive_callbacks() {
        let path = Path::new("reachability.rusk");
        let source = r#"
            fn countdown(n: Int) -> Int {
                if n <= 0 { return 42; }
                return countdown(n - 1);
            }
            let callback = countdown;
            in n: Int;
            wt callback(n);
        "#;
        // Append dead declarations so that live diagnostic locations stay identical.
        let extended = format!(
            "{source}{}",
            r#"
            fn dead(n: Int) -> Int { return helper(n); }
            fn helper(n: Int) -> Int { return dead(n); }
        "#
        );
        let live = load(source, path).unwrap();
        let with_dead = load(&extended, path).unwrap();
        let llvm = live.transpile(TranspileTarget::LlvmIr, false).unwrap();
        assert_eq!(
            llvm,
            with_dead.transpile(TranspileTarget::LlvmIr, false).unwrap()
        );
        for compact in [false, true] {
            let cpp = live.transpile(TranspileTarget::Cpp, compact).unwrap();
            let extended_cpp = with_dead.transpile(TranspileTarget::Cpp, compact).unwrap();
            let (_, body) = cpp.split_once("// Generated C++\n").unwrap();
            assert_eq!(
                body,
                extended_cpp.split_once("// Generated C++\n").unwrap().1
            );
            assert!(body.contains("42LL"));
            if !compact {
                assert!(body.matches("fn0(").count() >= 4);
            }
        }
    }

    #[test]
    fn resolves_bundled_declarations_without_emitting_unused_functions() {
        let path = Path::new("standalone.rusk");
        let source = "fn sum_values(xs:Vec<Int>, seed:Int)->Int {return 99;} wt sum([1,2]), sum_values([],4);";
        let compilation = load(source, path).unwrap();
        assert_eq!(compilation.dependencies().len(), 1);
        let program = hir::lower(&compilation.0.ast, &compilation.0.sources).unwrap();
        assert_eq!(program.functions.len(), 3);
        assert!(
            lir::lower(&program, &compilation.0.sources)
                .unwrap()
                .records
                .is_empty()
        );

        for (source, error) in [
            (
                "fn min(x:Int,y:Int)->Int{return 0;} wt min(2,3);",
                "ambiguous call to 'min'",
            ),
            (
                "wt permutation_before([1,2],0,1);",
                "undefined function 'permutation_before'",
            ),
        ] {
            assert!(transpile(source, path).unwrap_err().contains(error));
        }
    }

    #[test]
    fn checks_truth_hooks_and_indexed_updates() {
        let path = Path::new("example.rusk");
        for (source, message) in [
            (
                "fn __bool__(n:Int)->Bool{return false;} if 1 {}",
                "ambiguous call to '__bool__'",
            ),
            (
                "fn __not__(n:Int)->Int{return 7;} wt !1;",
                "ambiguous call to '__not__'",
            ),
            (
                "wt if 0.5 { 1 } else { 2 };",
                "no truth conversion for Float",
            ),
            (
                "fn __bool__(p:(Int,Int))->Int{return 1;} if (1,2) {}",
                "must return Bool",
            ),
            (
                "struct K{x:Int;} fn __bool__(x:K)->Int{return x.x;} if K{x:1} {}",
                "'__bool__' must return Bool",
            ),
            (
                "struct K{x:Int;} fn __bool__(ref x:K)->Bool{return true;} if K{x:1} {}",
                "must be a variable for a 'ref' parameter",
            ),
            (
                "let d=Dict::<Int,Str>(); d[0]*=2;",
                "invalid operand types for compound assignment",
            ),
            (
                "struct P{x:Int;} fn __getitem__(p:P,k:Int)->Int{return p.x;} fn __setitem__(ref p:P,ref k:Int,v:Int){p.x=v;} let p=P{x:0}; p[1]+=2;",
                "argument 2 of '__setitem__' must be a variable",
            ),
        ] {
            let diagnostic = transpile(source, path).unwrap_err();
            assert!(diagnostic.contains(message), "{diagnostic}");
        }
    }

    #[test]
    fn checks_assignment_expressions_and_mutating_hooks() {
        let path = Path::new("example.rusk");
        for (source, message) in [
            ("let x=1; wt x+=2;", "put parentheses around an assignment"),
            (
                "let x=1; let v=x=3;",
                "put parentheses around an assignment",
            ),
            (
                "fn f(n:Int){} let x=1; f(x=2);",
                "put parentheses around an assignment",
            ),
            ("wt (1+2=4);", "invalid assignment target"),
            ("let a=[1]; wt (a[0]=false);", "expected Int"),
            ("fn f(ref n:Int){} let x=1; f((x=2));", "must be a variable"),
            (
                "fn __iadd__(x:Int,y:Int){} let x=1; x+=2;",
                "requires a ref receiver and must return Unit",
            ),
            (
                "fn __iadd__(ref x:Int,y:Int)->Int{return x+y;} let v=[1]; v[0]+=2;",
                "requires a ref receiver and must return Unit",
            ),
            (
                "struct A{n:Int;} fn __iadd__(a:A,n:Int){} let a=A{n:0};a+=1;",
                "requires a ref receiver and must return Unit",
            ),
            (
                "struct A{n:Int;} fn __assign__(ref a:A,b:A)->Int{return 1;} let a=A{n:0};a=a;",
                "requires a ref receiver and must return Unit",
            ),
        ] {
            let diagnostic = transpile(source, path).unwrap_err();
            assert!(diagnostic.contains(message), "{source}\n{diagnostic}");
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
    fn result_context_cannot_override_known_type_arguments() {
        let path = Path::new("context.rusk");
        let definitions = "struct Cell<T>{v:T;} fn cell<T>(x:T)->Cell<T>{return Cell::<T>{v:x};}
            fn empty<T>()->Cell<T>{return cell(T());} fn same<T>(x:T)->T{return x;}";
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
                "fn zero<T>()->T {return T();} zero();",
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
        transpile(declarations, path).unwrap();
        let diagnostic = transpile(&format!("{declarations}\nwt f(1,2);"), path).unwrap_err();
        assert!(
            diagnostic.contains("undefined variable 'missing'"),
            "{diagnostic}"
        );
        assert!(
            diagnostic.contains("example.rusk:2:4: while instantiating 'f'"),
            "{diagnostic}"
        );

        let source = "fn a<T>(x:T){b(x);} fn b<T>(x:T){a(x);} a(1); a(2); a(true);";
        let compilation = load(source, path).unwrap();
        let program = hir::lower(&compilation.0.ast, &compilation.0.sources).unwrap();
        assert_eq!(program.functions.len(), 4);
    }

    #[test]
    fn checks_float_literals_and_explicit_conversions() {
        let path = Path::new("float.rusk");
        for (source, message) in [
            ("wt 1e400;", "Float literal out of range"),
            ("wt 1e-400;", "Float literal out of range"),
            ("let x:Float = 1;", "Float"),
            ("wt 1.0 + 2;", "operand"),
            ("wt 1.0 <=> 2.0;", "__cmp__"),
        ] {
            let diagnostic = transpile(source, path).unwrap_err();
            assert!(
                diagnostic.contains("float.rusk:1:") && diagnostic.contains(message),
                "{source}: {diagnostic}"
            );
        }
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
                "unsupported operand",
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
    fn empty_hash_containers_validate_custom_key_equality() {
        let path = Path::new("key.rusk");
        let declaration = "struct Key{x:Int;} fn __eq__(a:Key,b:Key)->Bool{return true;}";
        for constructor in ["Set::<Key>()", "Dict::<Key, Int>()", "Set::<(Key, Int)>()"] {
            let source = format!("{declaration} let values={constructor};");
            let message = transpile(&source, path).unwrap_err();
            assert!(message.contains("key.rusk:1:"), "{message}");
            assert!(message.contains("requires __hash__"), "{message}");
        }
    }

    #[test]
    fn generic_default_construction_uses_the_concrete_record() {
        let path = Path::new("default.rusk");
        let factory = "fn zero<T>() -> T { return T(); }";
        for valid in [
            "struct Tag {} let value:Tag=zero();",
            "struct Tag<T> {} let value:Tag<Int>=zero();",
            "struct Box { n:Int; } fn Box()->Box { return Box { n:3 }; } let value:Box=zero();",
        ] {
            transpile(&format!("{factory} {valid}"), path).unwrap();
        }
        let error = transpile(
            &format!("{factory} struct Box {{ n:Int; }} let value:Box=zero();"),
            path,
        )
        .unwrap_err();
        assert!(
            error.contains("no zero-argument constructor for Box"),
            "{error}"
        );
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
    fn keeps_compression_keys_private_and_checks_index_signatures() {
        let path = Path::new("lookup.rusk");
        for (source, message) in [
            (
                "let c=Compress([9]); wt c.keys[0];",
                "fields of 'Compress' are private",
            ),
            (
                "let c=Compress([9]); c.keys.push(0);",
                "fields of 'Compress' are private",
            ),
            (
                "type C=Compress<Int>; let c=C {keys:[3,2]};",
                "cannot initialize opaque type",
            ),
            (
                "let c=Compress([9]); c[0]=1;",
                "indexed assignment requires",
            ),
            (
                "struct A{} fn __getitem__(a:A,i:Int){} let a=A(); wt a[1];",
                "does not return a value",
            ),
            (
                "struct A{} fn __getitem__(ref a:A,i:Int)->Bool{return true;} wt A()[1];",
                "must be a variable",
            ),
        ] {
            let error = transpile(source, path).unwrap_err();
            assert!(error.contains(message), "{error}");
        }
        transpile(
            "struct Compress<T>{keys:T;} let x=Compress::<Int>{keys:5}; wt x.keys;",
            path,
        )
        .unwrap();
    }

    #[test]
    fn borrows_read_only_value_parameters_and_snapshots_before_later_writes() {
        let source = "fn first(xs:Vec<Int>, n:Int)->Int{return xs[0];} fn bump(ref xs:Vec<Int>)->Int{xs[0]+=1;return 0;} let xs=[1]; wt first(xs,3),first(xs,bump(xs));";
        let unit = load(source, Path::new("borrow.rusk")).unwrap();
        let hir = hir::lower(&unit.0.ast, &unit.0.sources).unwrap();
        let program = lir::lower(&hir, &unit.0.sources).unwrap();
        let slots: Vec<_> = program
            .entry
            .blocks
            .iter()
            .flat_map(|b| &b.operations)
            .filter_map(|op| match op {
                lir::Operation::Call {
                    function: lir::FunctionId(0),
                    arguments,
                    ..
                } => match arguments[0] {
                    lir::CallArgument::Ref(id) => Some(id.0),
                    _ => panic!("expected a borrowed slot"),
                },
                _ => None,
            })
            .collect();
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0], 0);
        assert_ne!(slots[1], 0);
    }

    #[test]
    fn field_borrows_preserve_copy_arguments_and_require_named_user_refs() {
        let prefix = "struct Box { xs: Vec<Int>; } fn first(xs: Vec<Int>, n: Int) -> Int {return xs[0];} fn replace(ref box: Box) -> Int {box = Box {xs: [9]}; return 0;} let b = Box {xs: [1]};";
        let source = format!("{prefix} wt first(b.xs, 0), first(b.xs, replace(b));");
        let unit = load(&source, Path::new("field.rusk")).unwrap();
        let hir = hir::lower(&unit.0.ast, &unit.0.sources).unwrap();
        let program = lir::lower(&hir, &unit.0.sources).unwrap();
        let calls = program
            .entry
            .blocks
            .iter()
            .flat_map(|b| &b.operations)
            .filter_map(|op| match op {
                lir::Operation::Call {
                    function: lir::FunctionId(0),
                    arguments,
                    ..
                } => Some(arguments[0]),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(matches!(
            &calls[..],
            [
                lir::CallArgument::FieldRef { .. },
                lir::CallArgument::Ref(_)
            ]
        ));
        let source =
            format!("{prefix} fn clear_items(ref xs: Vec<Int>) {{ xs = []; }} clear_items(b.xs);");
        let unit = load(&source, Path::new("field.rusk")).unwrap();
        assert!(
            hir::lower(&unit.0.ast, &unit.0.sources)
                .err()
                .unwrap()
                .contains("must be a variable")
        );
    }

    #[test]
    fn validates_arithmetic_hooks_for_record_values() {
        let path = Path::new("operator.rusk");
        for (source, message) in [
            (
                "struct A{} fn __add__(a:A,b:A){} let x=A()+A();",
                "'__add__' does not return a value",
            ),
            (
                "struct A{} fn __sub__(ref a:A,b:Int)->Int{return b;} wt A()-1;",
                "must be a variable",
            ),
            (
                "struct A{} fn __add__(ref a:A,ref b:A)->Int{return 1;} let x=A(); wt x+x;",
                "more than once",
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
            (
                "let x={}; wt x == x;",
                "Unit values do not support equality",
            ),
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
            let source = format!(
                "{declaration} let a = 1; let b = 2; let c = true; let v = [0]; wt {call};"
            );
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
    fn checks_total_order_and_output_hooks() {
        for (source, message) in [
            ("wt (1.0,2) <=> (2.0,1);", "no matching overload"),
            (
                "let xs:Vec<Float>=[];sort(xs);",
                "order.rusk:1:22: while instantiating 'sort'",
            ),
            ("wt 1 <=> 2 <=> 3;", "syntax error"),
            ("wt Some(1) <=> Some(2);", "no matching overload"),
            (
                "enum E { A } fn __lt__(a:E,b:E)->Int {return 0;} wt E::A < E::A;",
                "expects Bool",
            ),
            (
                "enum E { A } fn __cmp__(a:E,b:E)->Bool {return true;} wt E::A >= E::A;",
                "expects Ordering",
            ),
            (
                "enum E { A } fn __lt__<T>(a:T,b:E)->Bool{return true;} fn __lt__<T>(a:E,b:T)->Bool{return false;} wt E::A < E::A;",
                "ambiguous generic call to '__lt__'",
            ),
            (
                "enum E { A } fn __lt__(ref a:E,ref b:E)->Bool{return true;} let x=E::A; wt x < x;",
                "passed by ref more than once",
            ),
            (
                "enum E { A } fn __lt__(ref a:E,b:E)->Bool{return true;} wt E::A < E::A;",
                "must be a variable",
            ),
            (
                "enum E { A } fn __cmp__(a:E,b:E)->Int {return 0;} wt E::A <=> E::A;",
                "expects Ordering",
            ),
            (
                "enum E { A } fn __write__(a:E)->Int {return 0;} wt E::A;",
                "must return Unit",
            ),
            (
                "enum E { A } fn __write__(ref a:E) {} wt E::A;",
                "requires a variable",
            ),
            (
                "{ enum Ordering { Less, Equal, Greater } wt Ordering::Less < Ordering::Greater; }",
                "do not support ordering",
            ),
        ] {
            let error = transpile(source, Path::new("order.rusk")).unwrap_err();
            assert!(error.contains(message), "{source}: {error}");
        }
    }

    #[test]
    fn validates_enum_declarations_patterns_and_operations() {
        for (source, message) in [
            ("enum E {}", "requires at least one variant"),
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
                "do not support ordering",
            ),
            ("enum E { X } if E::X {}", "no truth conversion"),
            (
                "enum E { X } fn zero<T>() -> T { return T(); } let x = zero::<E>();",
                "undefined function",
            ),
        ] {
            let diagnostic = transpile(source, Path::new("enum.rusk")).unwrap_err();
            assert!(diagnostic.contains(message), "{source}: {diagnostic}");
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
    fn checks_readonly_slice_indices() {
        for (source, message) in [
            ("let s = readonly_slice([1]); s[0] = 5;", "__setitem__"),
            (
                "let s = readonly_slice([[1]]); s[0][0] = 5;",
                "indexed assignment requires",
            ),
            (
                "let s = readonly_slice([1]); s.view.owner[0] = 5;",
                "fields of 'ReadonlySlice' are private",
            ),
            (
                "let s = slice(readonly_slice([1]), 0, 1); s[0] = 5;",
                "__setitem__",
            ),
        ] {
            let error = transpile(source, Path::new("example.rusk")).unwrap_err();
            assert!(error.contains(message), "{source}: {error}");
        }
    }

    #[test]
    fn diagnoses_invalid_array_operations() {
        let path = Path::new("example.rusk");
        for (source, diagnostic) in [
            ("in a: Vec<Int>;", "array input requires a length"),
            ("in a(1): Int;", "scalar input cannot specify a length"),
            ("in a(false): Vec<Int>;", "expected Int"),
            (
                "let a: Vec<Int> = [[]];",
                "expected Vec<Int>, got Vec<Vec<Int>>",
            ),
            ("in a(1): Vec<Vec<Int>>;", "array input requires 2 lengths"),
            (
                "in a(1,1,1): Vec<Vec<Int>>;",
                "array input requires 2 lengths",
            ),
            ("let a = [1, false];", "expected Int"),
            ("let a = [true, 0];", "expected Bool"),
            (
                "let a: Vec<Bool> = [0];",
                "expected Vec<Bool>, got Vec<Int>",
            ),
            ("let a = [false]; a[0] = 1;", "expected Bool"),
            ("wt contains(1, 2);", "'contains' expects a vector or Str"),
            ("wt [1].contains(false);", "expected Int, got Bool"),
            (
                r#"wt "abc".contains(0);"#,
                "string search expects Char or Str",
            ),
            ("wt contains([]);", "'contains' expects two arguments"),
            ("wt [true] == [1];", "requires operands of the same type"),
            (
                "let a = 1; a[0] = 2;",
                "indexed assignment requires a vector or Str",
            ),
            ("wt [1]['a'];", "expected Int"),
            (r#"let s = "x"; s[0] = 1;"#, "expected Char"),
            (
                r#"let s = "x"; s[0] -= 'x';"#,
                "invalid operand types for compound assignment",
            ),
            ("wt Char([]);", "cannot convert Vec<Int> to Char"),
        ] {
            let error = transpile(source, path).unwrap_err();
            assert!(error.ends_with(diagnostic), "{error}");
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
    fn checks_vector_push_and_pop() {
        let path = Path::new("example.rusk");
        for (source, message) in [
            ("let a = []; wt a.push(1);", "no output writer for Unit"),
            ("let a = []; a.push(false);", "expected Int"),
            ("let a = []; a.push();", "'push' expects two arguments"),
            ("let a = []; wt a.pop(1);", "'pop' expects one argument"),
            ("wt pop([1]);", "expected a vector variable"),
            (
                "struct R { v:Vec<Int>; } fn f(ref v:Vec<Int>) {} let r=R{v:[]}; f(r.v);",
                "must be a variable",
            ),
            ("let a = 1; a.push(2);", "expected a vector or Str variable"),
        ] {
            let diagnostic = transpile(source, path).unwrap_err();
            assert!(diagnostic.contains(message), "{diagnostic}");
        }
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
}
