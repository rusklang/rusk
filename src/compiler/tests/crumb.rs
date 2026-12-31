use super::*;

fn emit(source: &str) -> Result<String, String> {
    load(source, Path::new("case.rusk"))?.transpile(TranspileTarget::Crumb, false)
}

#[test]
fn emits_checked_operations_without_lir_constant_folding() {
    let text = emit("let n = 20 + 22;").unwrap();
    assert!(text.contains("sadd.with.overflow i64 20, 22"));
    assert!(text.contains("\"integer overflow\", loc \"case.rusk\", 1, 12"));
    assert!(!text.contains("crumb.io"));
}

#[test]
fn validates_source_and_rejects_compact_output() {
    let error = emit("fn bad()->Int { return false; } wt 42;").unwrap_err();
    assert!(error.contains("return expects Int, got Bool"), "{error}");
    let error = load("wt 1;", Path::new("case.rusk"))
        .unwrap()
        .transpile(TranspileTarget::Crumb, true)
        .unwrap_err();
    assert!(error.contains("--compact"));
}

#[test]
fn library_errors_keep_distinct_call_sites() {
    let text = emit("in n: Int;\nwt abs(n);\nwt abs(n);").unwrap();
    for line in [2, 3] {
        assert!(
            text.contains(&format!(
                "\"integer overflow\", loc \"case.rusk\", {line}, 4"
            )),
            "{text}"
        );
    }
}

#[test]
fn sequence_parameters_distinguish_value_and_reference() {
    let text = emit(
        "fn append(ref a: Vec<Int>, b: Vec<Int>) { a.push_back(b[0]); }
         let xs = [1]; append(xs, xs); wt xs;",
    )
    .unwrap();
    assert!(text.contains("%l0: ptr, %a1: $Seq"));
    assert!(text.contains("call @copy_seq("));
    assert!(text.contains("call @drop_seq("));
}

#[test]
fn recursive_record_helpers_are_emitted_once() {
    let text=emit("struct Node { children: Vec<Node>; } let a=Node{children:[]}; let b=a; wt b.children.len();").unwrap();
    assert_eq!(text.matches(" = type { $Seq }").count(), 1);
    assert_eq!(text.matches("fn @copy0(").count(), 1);
    assert_eq!(text.matches("fn @drop0(").count(), 1);
    assert!(text.contains("call @retain(%src)"));
    assert!(text.contains("call @leave_shared(%src)"));
}

#[test]
fn guarded_match_evaluates_input_once() {
    let text = emit(
        "let x = match try_read::<Int>() {
            Some(n) if n > 0 => n,
            Some(_) => 0,
            None => -1,
        }; wt x;",
    )
    .unwrap();
    assert_eq!(text.matches("call @has_token()").count(), 1);
    assert!(!text.contains("absent Option value"));
}

#[test]
fn nested_option_boxes_even_a_null_payload() {
    let text = emit("let x = Some(None::<Int>()); wt x?!.is_none();").unwrap();
    assert!(text.contains("alloc sizeof($Box"));
    assert!(text.contains("store ptr null,"));
    assert!(text.contains("\"absent Option value\", loc \"case.rusk\""));
}

#[test]
fn floating_point_preserves_bits_and_checks_integer_bounds() {
    let text = emit("let x = -0.0; let y = Int(x); let z = Int128(x);").unwrap();
    assert!(text.contains("0x8000000000000000"));
    assert!(text.contains("fge f64"));
    assert!(text.contains("flt f64"));
    assert!(text.contains("Float cannot be converted to Int128"));
}

#[test]
fn initialization_follows_short_circuit_edges_and_loop_exits() {
    for source in [
        "in b:Bool; let x:Int; if b && (x=1)>0 { wt x; }",
        "in b:Bool; let x:Int; let y=if b && (x=1)>0 { x } else { 0 };",
        "in b:Bool; let x:Int; while b && (x=1)>0 { wt x; break; }",
        "let x:Int; loop { x=3; break; } wt x;",
        r#"let x:Str; if true { x="ok"; } wt x;"#,
    ] {
        emit(source).unwrap_or_else(|err| panic!("{source}: {err}"));
    }
}

#[test]
fn expanding_records_report_the_declaration() {
    for field in ["Grow<(T,T)>", "Vec<Grow<(T,T)>>", "Grow<Vec<T>>"] {
        let source = format!("\nstruct Grow<T>{{next:{field};}}let value:Grow<Int>;");
        assert_eq!(
            emit(&source).unwrap_err(),
            "case.rusk:2:8: struct specialization limit exceeded",
            "{field}"
        );
    }
}

#[test]
fn uninitialized_reads_are_source_errors() {
    for source in [
        "let x:Int; x=x+1;",
        "in b:Bool; let x:Int; if b || (x=1)>0 { wt x; }",
        "in b:Bool; let x:Int; while b { x=1; break; } wt x;",
        "let x:Int; wt 3<2<(x=4); wt x;",
        "let x:Vec<Int>; x.push_back(1);",
        "let x:Str; wt x.len();",
        "struct P { n:Int; } let x:P; x.n=1;",
        "fn set(ref a:Int){a=1;} let x:Int; set(x);",
        "rep i, 2 { let x:Int; if i==0 { x=9; } wt x; }",
    ] {
        let err = emit(source).unwrap_err();
        assert!(
            err.contains("before initialization: 'x'"),
            "{source}: {err}"
        );
    }
    assert_eq!(
        emit("let x:Int;\nwt x;").unwrap_err(),
        "case.rusk:2:4: variable used before initialization: 'x'"
    );
}

#[test]
fn interactive_input_does_not_wait_for_a_batch() {
    let batch = emit("in x: Int; wt x;").unwrap();
    assert!(batch.contains("call @crumb.io.read(%base, 65536)"));
    let interactive = emit("#interactive\nin x: Int; wt x;").unwrap();
    assert!(interactive.contains("call @crumb.io.read(%p, 1)"));
    assert!(!interactive.contains("global @input:"));
}

#[test]
fn allocation_failures_keep_each_input_location() {
    let text = emit("in a: Str;\nin b: Str;\nwt a, b;").unwrap();
    for line in [1, 2] {
        let message = format!(r#"on_fail "string allocation failed", loc "case.rusk", {line}, 4"#);
        assert!(
            text.lines()
                .any(|s| s.contains(" = realloc ") && s.contains(&message))
        );
        assert!(
            text.lines()
                .any(|s| s.contains(" = alloc 8,") && s.contains(&message))
        );
    }
    assert!(!text.contains(r#"loc "<input>""#));
}
