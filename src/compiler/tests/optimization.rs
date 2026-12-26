use super::*;

#[test]
fn indexed_store_reuses_length_only_while_the_receiver_is_stable() {
    let lengths = |rhs: &str| {
        let source = format!(
            "fn replace(ref a: Vec<Int>) -> Int {{ a = [7, 8, 9]; return 5; }}
             in i: Int;
             let a = [1, 2];
             let b = [3, 4];
             a[i] = {rhs};"
        );
        let unit = load(&source, Path::new("length.rusk")).unwrap();
        let hir = hir::lower(&unit.0.ast, &unit.0.sources).unwrap();
        let lir = lir::lower(&hir, &unit.0.sources).unwrap();
        lir.entry
            .blocks
            .iter()
            .flat_map(|block| &block.operations)
            .filter(|op| matches!(op, lir::Operation::VectorLength { .. }))
            .count()
    };
    assert_eq!(lengths("5"), 1);
    assert_eq!(lengths("replace(b)"), 1);
    assert_eq!(lengths("replace(a)"), 2);
}

#[test]
fn optimizes_checked_constants_without_erasing_failures() {
    let optimized = |source| {
        let unit = load(source, Path::new("opt.rusk")).unwrap();
        unit.lower().unwrap().lir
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
fn llvm_body(ir: &str) -> &str {
    ir.split_once("\n; Generated LLVM IR\n").unwrap().1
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
    let program = load(source, path).unwrap().lower().unwrap();
    let llvm = program.transpile(TranspileTarget::LlvmIr, false).unwrap();
    assert_eq!(
        llvm_body(&llvm),
        llvm_body(&transpile("wt 42;", path).unwrap())
    );
    for compact in [false, true] {
        let cpp = program.transpile(TranspileTarget::Cpp, compact).unwrap();
        let (_, body) = cpp.split_once("// Generated C++\n").unwrap();
        assert!(!body.contains("struct Record"));
        assert!(!body.contains("fn0("));
        assert!(!body.contains("goto ") && !body.contains("bb0:"));
    }
    for target in [TranspileTarget::Cpp, TranspileTarget::LlvmIr] {
        let invalid = load("fn idle()->Int{return \"wrong\";} wt 42;", path).unwrap();
        let error = invalid.transpile(target, false).unwrap_err();
        assert!(error.contains("return expects Int, got Str"), "{error}");
    }
}
#[test]
fn generic_sequence_loops_do_not_retain_a_cursor_record() {
    let path = Path::new("iteration.rusk");
    let source = r#"
        fn count_elements<S: IntoIterator>(s: S) -> Int {
            let n = 0;
            for _ in s { n += 1; }
            return n;
        }
        wt count_elements([1, 2]), count_elements("abc");
    "#;
    let program = load(source, path).unwrap().lower().unwrap();
    assert!(program.lir.records.is_empty());
    let explicit = source.replace(
        "count_elements([1, 2])",
        "count_elements([1, 2].into_iter())",
    );
    let program = load(&explicit, path).unwrap().lower().unwrap();
    assert!(!program.lir.records.is_empty());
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
    let live = load(source, path).unwrap().lower().unwrap();
    let with_dead = load(&extended, path).unwrap().lower().unwrap();
    let llvm = live.transpile(TranspileTarget::LlvmIr, false).unwrap();
    assert_eq!(
        llvm_body(&llvm),
        llvm_body(&with_dead.transpile(TranspileTarget::LlvmIr, false).unwrap())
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
    let source =
        "fn sum_values(xs:Vec<Int>, seed:Int)->Int {return 99;} wt sum([1,2]), sum_values([],4);";
    let compilation = load(source, path).unwrap();
    assert_eq!(compilation.dependencies().len(), 1);
    let program = compilation.checked_hir().unwrap();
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
fn cpp_distinguishes_borrowed_values_and_mutable_references() {
    let source = "fn size(s: Str) -> Int { return s.len(); } fn replace(ref s: Str) { s = \"x\"; } let s = \"abc\"; wt size(s); replace(s); wt s;";
    let unit = load(source, Path::new("borrow.rusk")).unwrap();
    let cpp = unit.transpile(TranspileTarget::Cpp, false).unwrap();
    assert!(cpp.contains("(str const& v0"));
    assert!(cpp.contains("(str& v0"));
}
