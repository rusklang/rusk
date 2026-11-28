mod support;
use support::Case;

#[test]
fn else_if_chains_skip_later_conditions_and_preserve_block_values() {
    support::assert_output(
        r#"
fn mark(log:Vec<Int>,n:Int)->Bool {
    log.push_back(n);
    return n != 1;
}
let log:Vec<Int> := [];
if mark(log,1) { wt 10; } else if mark(log,2) { wt 20; } else if mark(log,3) { wt 30; }
wt log;
let value := if false { 1 } else if let Some(x) = Some(2) { x } else { 3 };
let tail := { if false { 1 } else if false { 2 } else { 3 } };
let discarded: Unit := { if false { 1 } else if true { 2 } };
wt value,tail;
"#,
        "",
        "20\n1 2\n2 3\n",
    );
}

#[test]
fn pattern_guards_short_circuit_and_keep_successful_bindings() {
    support::assert_output(
        r#"
fn next(calls:Int)->Option<Int> {
    calls += 1;
    if calls < 3 { return Some(copy(calls)); }
    return None;
}
let calls := 0;
let guards := 0;
if let Some(x) = None::<Int>() if (guards += 100) { wt x; } else { wt guards; }
let assigned:Int;
if let Some(x) = next(calls) if { guards += 1; assigned := 5; x := 9; true } {
    wt x,assigned,calls,guards;
}
let result := if let Some(x) = Some(7) if x < 4 { x } else if true { 8 } else { 9 };
wt result;
calls = 0;
while let Some(x) = next(calls) if { guards += 1; x < 2 } {
    wt x;
} else {
    wt calls,guards;
}
fn exits(value:Option<Int>)->Int {
    if let Some(n) = value if { return n; } { wt n; }
    return -1;
}
wt exits(Some(6)),exits(None::<Int>());
"#,
        "",
        "0\n9 5 1 1\n8\n1\n2 3\n6 -1\n",
    );
}

#[test]
fn let_else_binds_in_the_enclosing_scope_after_a_successful_match() {
    support::assert_output(
        r#"
fn get<T>(source:Option<T>, fallback:T)->T {
    let Option::<T>::Some(value): Option<T> := source else { return fallback; };
    return value;
}
wt get(Some(4),8),get(None::<Str>(),"fallback");
let item := Some([3]);
let seen := 0;
for current in [None::<Vec<Int>>(),item] {
    let Some(value) := current else { continue; };
    value[0] += 1;
    seen += 1;
}
wt item?!,seen;
loop {
    let Some(copied) = item else { break; };
    copied[0] += 1;
    wt copied,item?!;
    break;
}
let outer := 10;
loop {
    let Some(outer) := None::<Int>() else { wt outer; break; };
    wt outer;
}
fn early()->Int {
    let Some(x): Option<Int> := { return 6; } else { return 9; };
    return x;
}
wt early();
"#,
        "",
        "4 fallback\n4 1\n5 4\n10\n6\n",
    );
}

#[test]
fn let_else_rejects_fallthrough_and_keeps_bindings_out_of_the_failure_branch() {
    for (source, diagnostic) in [
        (
            "let Some(x) := Some(1) else { wt 0; };",
            "let ... else block must exit",
        ),
        (
            "fn f() { let Some(x):Option<Int> := { return; } else {}; }",
            "let ... else block must exit",
        ),
        (
            "fn f(a:Option<Int>) { let Some(x) := a else { wt x; return; }; }",
            "unknown",
        ),
        (
            "let x:=1; loop { let Some(x) := Some(2) else { break; }; let x:=3; }",
            "duplicate variable 'x'",
        ),
        (
            "fn f(a:Option<Int>) { fixed let Some(x) := a else { return; }; x := 2; }",
            "fixed",
        ),
        (
            "fn f(a:Option<Vec<Int>>) { readonly let Some(x) := a else { return; }; x[0] = 2; }",
            "readonly",
        ),
        (
            "if let Some(x) = Some(1) if false { wt x; } else { wt x; }",
            "unknown",
        ),
    ] {
        let out = Case::new(source).compile();
        assert!(!out.status.success(), "{source}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(diagnostic), "{stderr}");
        assert!(!stderr.contains("internal compiler error"), "{stderr}");
    }
}

#[test]
fn branches_and_coalescing_are_lazy_and_preserve_sharing() {
    support::assert_output(
        r#"
let count:=0;let a:=[1];let b:=[2];
let picked:=if (count+=1)==1 {a} else {b};picked[0]=7;
let none:Option<Vec<Int>>:=None;let some:=Some(a);
let fallback:=()=>[(count+=10)];
let held:=some??fallback();held[0]=8;
let absent:=none??fallback();
wt a,b,count,absent;
let chosen:=if false {fallback()} else {a};chosen[0]=9;
wt a,count;
let nested:=None::<Option<Int>>()??Some(4);wt nested?!;
let n:Option<Int>:=None;wt n??5,n.is_none(),!some;
"#,
        "",
        "8 2 11 11\n9 11\n4\n5 Yes No\n",
    );
}

#[test]
fn comparison_chains_evaluate_once_in_order_and_stop_early() {
    support::assert_output(
        r#"
let log:Vec<Int>:=[];
let mark:=(n:Int)=>log.push_back(n);
fn record(log:Vec<Int>,n:Int)->Int{log.push_back(n);return n;}
wt record(log,1)<record(log,2)<=record(log,2)!=record(log,3)==record(log,3);
wt log;log=[];
wt record(log,5)<record(log,2)<record(log,9);wt log;
let shared:=2;
fn change(x:Int)->Int{x=0;return 1;}
wt 1<shared<change(shared),shared;
"#,
        "",
        "Yes\n1 2 2 3 3\nNo\n5 2\nYes 0\n",
    );
}

#[test]
fn option_updates_keep_outer_identity_and_old_payload_alive() {
    support::assert_output(
        r#"
let row:=[1,2];let o:=Some(row);let alias:=o;let held:=o?!;
let detached=o;row[0]=7;wt detached.unwrap(),o.unwrap();
o=None;wt alias.is_none(),held;
o=Some([9]);wt alias.unwrap(),held;
let source:=Some([4]);o=source;source.unwrap()[0]=8;wt o.unwrap(),source.unwrap();
let nested:=Some(Some([3]));let copied=nested;copied.unwrap().unwrap()[0]=6;
wt nested.unwrap().unwrap(),copied.unwrap().unwrap();
"#,
        "",
        "1 2 7 2\nYes 7 2\n9 7 2\n4 8\n3 6\n",
    );
}

#[test]
fn invalid_types_and_uninitialized_paths_report_compile_errors() {
    for source in [
        "let x:=if true{1}else{false};",
        "wt 1??2;",
        "wt 1?!;",
        "wt Some(1)??false;",
        "let x:=None;",
        "let d:=Dict::<Int,Int>();d[true]:=2;",
        "let d:=Dict::<Int,Int>();d[1]:=false;",
        "in a(2):Vec<Option<Int>>;",
        "in a(2):Vec<Vec<Int>>;",
        "in a(2,3):Vec<Int>;",
        "let x:Int;let y:=if true{(x:=1)}else{2};wt x;",
        "let x:Int;wt 3<2<(x:=4);wt x;",
        "let x:=try_read::<Vec<Int>>();",
        "let x:Int;let o:=Some(1);let y:=o??(x:=2);wt x;",
        "fn Some(x:Int)->Int{return x;}fn Some(x:Int)->Int{return x;}wt Some(1);",
        "struct Item{x:Int;}fn __lt__(a:Item,b:Item)->Int{return 1;}wt Item{x:1}<Item{x:2}<Item{x:3};",
    ] {
        let out = Case::new(source).compile();
        assert!(!out.status.success(), "unexpected success: {source}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("main.rusk:"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn contextual_constructors_and_values_without_default_constructors() {
    support::assert_output(
        r#"
struct Item{x:Int;}
let d:=Dict::<Int,Item>();d.set(1,Item{x:7});wt d.get(1)?!.x,d.get(2).is_none();
let o:Option<Vec<Int>>:=Some([]);wt o?!.len();
let explicit:=Some::<Vec<Int>>([]);wt explicit?!.len();
let options:=Dict::<Str,Option<Int>>();options.set("a",None);wt options.get("a")?!.is_none();
let x:Int;let y:=if true{(x:=1)}else{(x:=2)};wt x,y;
fn unwrap_or<T>(o:Option<T>,fallback:T)->T{return o??fallback;}
wt unwrap_or(Some(3),8),unwrap_or(None::<Int>(),8);
"#,
        "",
        "7 Yes\n0\n0\nYes\n1 1\n3 8\n",
    );
    let out = Case::new("struct Item{x:Int;}let d:=Dict::<Int,Item>();wt d[1].x;").compile();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("zero-argument constructor"));
}

#[test]
fn documented_example_runs_and_unwrap_reports_operator_position() {
    support::assert_output(
        include_str!("../tests/fixtures/language/features.rusk"),
        "",
        "2 0\n1 Yes\n9 2\nYes 9 2\nYes\nsmall\n0\n",
    );
    let out = Case::new("let o:Option<Int>:=None;\nwt o?!;").run("");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("main.rusk:2:5: absent Option value"));
}
