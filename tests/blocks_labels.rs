mod support;
use support::Case;
fn output(source: &str, expected: &str) {
    let out = Case::new(source).run("");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, expected.as_bytes());
}

#[test]
fn blocks_return_shared_tail_values_and_unit_for_discarded_tails() {
    output(
        r#"
fn consume(value:Unit)->Int{return 9;}
let source:=[1];let selected:={let local:=source;local};selected[0]=7;
let detached={source};detached[0]=8;
let x:={let local:=10;local*2};
let nested:={{let local:=3;local+1}};
let u:Unit:={};let discarded:Unit:={x;};
let discarded_if:Unit:={if true{1}else{2};};
let discarded_block:Unit:={{1};};
wt source,detached,x,nested,consume(u),consume(discarded),consume(discarded_if),consume(discarded_block);
let result:={if true{let n:=4;n+1}else{0}};wt result;
{let scoped:=1;wt scoped;};
"#,
        "7 8 20 4 9 9 9 9\n5\n1\n",
    );
}

#[test]
fn labeled_break_and_continue_skip_inner_else_and_preserve_outer_else() {
    output(
        r#"
let trace:Vec<Int>:=[];
outer: for i in 0..3 {
    inner: for j in 0..3 {trace.push_back(i*10+j);if j==1{continue outer;}}
    else{trace.push_back(-1);}
}else{trace.push_back(999);}
wt trace;trace=[];
outer: for i in 0..3{for j in 0..3{trace.push_back(i*10+j);if i==1&&j==1{break outer;}}else{trace.push_back(100);}}
else{trace.push_back(-1);}
wt trace;
let outer:=7;
outer: loop {wt outer;break outer;}
outer: while true{break outer;}
"#,
        "0 1 10 11 20 21 999\n0 1 2 100 10 11\n7\n",
    );
}

#[test]
fn exits_from_expression_operands_do_not_evaluate_later_operands() {
    output(
        r#"
fn mark(log:Vec<Int>,value:Int)->Int{log.push_back(value);return value;}
fn add(a:Int,b:Int)->Int{return a+b;}
let log:Vec<Int>:=[];
outer: loop{let x:=add(mark(log,1),{break outer;});log.push_back(99);}
outer: loop{let x:=[mark(log,2),{break outer;},mark(log,99)];}
outer: loop{let x:=mark(log,3)+{break outer;};}
wt log;
fn choose(n:Int)->Int{let value:=if n<0{return 9;}else{let x:=n+1;x};return value*2;}
fn finish()->Int{let value:={return 7;};}
fn both(flag:Bool)->Int{let value:=if flag{return 3;}else{return 4;};}
wt choose(-1),choose(2),finish(),both(true),both(false);
"#,
        "1 2 3\n9 6 7 3 4\n",
    );
}

#[test]
fn short_circuiting_and_value_branches_allow_diverging_alternatives() {
    output(
        r#"
outer: loop {
    let a:=if false{break outer;}else{10};
    let b:=if true{20}else{continue outer;};
    let c:=Some(30)??{break outer;};
    let flag:=false&&{break outer;true};
    wt a,b,c,flag;
    wt 3<2<{break outer;9};
    wt 1>2<{break outer;9}<10;
    break outer;
}
let initialized:Int;
outer: loop{let x:=if true{(initialized:=5)}else{break outer;};wt initialized,x;break;}
let n:=0;
outer: while {n+=1;if n==3{break outer;}true}{wt n;}
outer: loop{let x:=None::<Int>()??{break outer;};wt 99;}
"#,
        "10 20 30 No\nNo\nNo\n5 5\n1\n2\n",
    );
}

#[test]
fn block_closures_capture_only_free_variables_and_infer_return_types() {
    output(
        r#"
let outer:=10;
let f:=(n:Int)=>{if n<0{return outer;}let local:=n+1;local*2};
wt f(-1),f(2);
let detached=f;outer=20;wt f(-1),detached(-1);
let x:=99;let local:=()=>{let x:=1;x+2};wt local(),x;
let held:={let state:=0;()=>{state+=1;state}};wt held(),held();
let nested:=()=>{let temp:=5;(x:Int)=>{let y:=temp+x;y}};wt nested()(2);
fn calculate<T>(value:T)->T{return {let held:=value;held};}
wt calculate(8);
let explicit:=(flag:Bool)=>{if flag{return 4;}else{return 5;}};wt explicit(true),explicit(false);
"#,
        "10 6\n20 10\n3 99\n1 2\n7\n8\n4 5\n",
    );
}

#[test]
fn labels_accept_comments_and_do_not_capture_record_field_prefixes() {
    output(
        r#"
struct Entry{value:Int;}
let forbidden:=7;let entry:=Entry{value:forbidden};wt entry.value;
outer // name comment
: // colon comment
for i in 0..3 {wt i;break outer;}
while true{inner: loop{break inner;}break;}
"#,
        "7\n0\n",
    );
}

#[test]
fn invalid_labels_types_and_escapes_are_located() {
    for source in [
        "let value:={let local:=1;local};wt local;",
        "let value:Int:={let local:=1;};",
        "let value:=if true{let x:=1;x}else{false};",
        "outer: loop{inner: loop{break missing;}}",
        "outer: loop{outer: loop{break;}}",
        "outer: loop{break;}break outer;",
        "outer: loop{let f:=()=>{break outer;};break;}",
        "let f:=()=>{if true{return 1;}false};",
        "fn f()->Int{let x:=1;x}",
        "outer: {break outer;}",
        "loop{break 1;}",
        "if: loop{break;}",
        "fn f()->Int{return 1;wt unknown;}",
        "let x:Int;while {x:={break;};true}{}wt x;",
        "let x:Int;let flag:=true;while {if flag{break;}x:=1;false}{}wt x;",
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
fn escaping_borrows_and_jump_cleanup_keep_their_exact_lifetimes() {
    let source = include_str!("../examples/language/blocks_and_labels.rusk");
    let case = Case::new(source);
    let out = case.run("");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"a b\nZbc!\n1 2\n");
    for stage in ["hir", "lir"] {
        let status = case.compile_with_options(&["--emit", stage]);
        assert!(status.status.success());
        let dump = std::fs::read_to_string(case.0.join("main.cpp")).unwrap();
        assert!(!dump.contains("Probe") && !dump.contains("<diverged>"));
    }
    let invalid = Case::new("let text:=\"abc\";let held:={text[0]};text.push_back('!');").run("");
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("main.rusk:"));
}

#[test]
fn condition_breaks_preserve_only_initialization_which_precedes_every_exit() {
    output("let x:Int;while {x:=7;break;true}{}wt x;", "7\n");
}

#[test]
fn rep_evaluates_the_count_once_and_exposes_a_zero_based_index() {
    output(
        r#"
let n:=3;
let calls:=0;
let indices:Vec<Int>:=[];
rep i, { calls+=1; n } {
    indices.push_back(copy(i));
    i=99;
    n=0;
} else {
    wt indices;
}
wt calls;
n=2;
rep n { wt n; n-=1; }
rep (n+1) { wt 9; }
rep 0 { wt -1; } else { wt 10; }
rep i, -2 { wt i; } else { wt 11; }
"#,
        "0 1 2\n1\n2\n1\n9\n10\n11\n",
    );
}

#[test]
fn rep_obeys_loop_labels_and_keeps_its_index_local_to_the_body() {
    output(
        r#"
outer: rep i, 4 {
    rep 2 {
        if i==0 { continue outer; }
        if i==2 { break outer; }
        wt i;
    } else { wt 8; }
} else { wt 9; }
"#,
        "1\n1\n8\n",
    );
    for (source, diagnostic) in [
        ("rep i, i {}", "unknown"),
        ("rep i, 1 {} else { wt i; }", "unknown"),
        ("rep true {}", "__range__"),
    ] {
        let out = Case::new(source).compile();
        assert!(!out.status.success(), "{source}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains(diagnostic), "{source}\n{error}");
    }
}

#[test]
fn rrep_visits_indices_in_reverse_and_keeps_the_initial_count() {
    output(
        r#"
let n:=3;
let calls:=0;
let indices:Vec<Int>:=[];
let reversed:=42;
rrep i, { calls+=1; n } {
    indices.push_back(copy(i));
    i=99;
    n=0;
} else {
    wt indices,calls;
}
wt reversed;
rrep i, 0 { wt i; } else { wt 8; }
rrep i, -9223372036854775808 { wt i; } else { wt 9; }
{
    fn reversed(source:Range)->Range {return 50..51;}
    for x in reversed(0..1) { wt x; }
    rrep i, 2 { wt i; }
}
"#,
        "2 1 0 1\n42\n8\n9\n50\n1\n0\n",
    );
}

#[test]
fn rrep_obeys_loop_labels_and_requires_an_index_binding() {
    output(
        r#"
outer: rrep i, 4 {
    rep 2 {
        if i==3 { continue outer; }
        if i==1 { break outer; }
        wt i;
    } else { wt 8; }
} else { wt 9; }
"#,
        "2\n2\n8\n",
    );
    for (source, diagnostic) in [
        ("rrep 2 {}", "syntax"),
        ("rrep i, i {}", "unknown"),
        ("rrep i, 1 {} else { wt i; }", "unknown"),
        ("rrep i, true {}", "__range__"),
    ] {
        let out = Case::new(source).compile();
        assert!(!out.status.success(), "{source}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains(diagnostic), "{source}\n{error}");
    }
}

#[test]
fn rep_and_rrep_evaluate_both_endpoints_once_in_order() {
    output(
        r#"
fn record(log:Vec<Int>, value:Int)->Int {
    log.push_back(copy(value));
    return value;
}
let log:Vec<Int>:=[];
let a:=-1;
let b:=2;
rep i, record(log,a), record(log,b) {
    wt i;
    a=9;
    b=9;
}
a=-2;
b=1;
rrep i, record(log,a), record(log,b) {
    wt i;
    a=-9;
    b=-9;
}
wt log;
rep i, 3, 3 { wt i; } else { wt 8; }
rrep i, 4, 1 { wt i; } else { wt 9; }
rep i, 9223372036854775806, 9223372036854775807 { wt i; }
rrep i, -9223372036854775808, -9223372036854775807 { wt i; }
"#,
        "-1\n0\n1\n0\n-1\n-2\n-1 2 -2 1\n8\n9\n9223372036854775806\n-9223372036854775808\n",
    );
}

#[test]
fn rep_and_rrep_with_both_endpoints_follow_existing_loop_control() {
    output(
        r#"
outer: rrep i, 2, 6 {
    rep j, 5, 7 {
        if i==5 { continue outer; }
        if i==3 { break outer; }
        wt i,j;
    } else { wt 8; }
} else { wt 9; }
"#,
        "4 5\n4 6\n8\n",
    );
    for source in ["rep 1, 2 {}", "rrep i, 0, 1, 2, 3 {}"] {
        let out = Case::new(source).compile();
        assert!(!out.status.success(), "{source}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("syntax"), "{source}\n{error}");
    }
}

#[test]
fn rep_and_rrep_use_the_same_stepped_values_in_opposite_order() {
    output(
        r#"
fn mark(log:Vec<Int>, value:Int)->Int {
    log.push_back(value);
    return value;
}
let log:Vec<Int>:=[];
let values:Vec<Int>:=[];
readonly let step:readonly Int:=3;
rep i, mark(log,2), mark(log,10), mark(log,3) { values.push_back(i); }
wt values,log;
values=[];
log=[];
rrep i, mark(log,2), mark(log,10), mark(log,3) { values.push_back(i); }
wt values,log;
rep i, 4, 4, 2 { wt i; } else { wt 0; }
rrep i, 5, 4, 2 { wt i; } else { wt 1; }
outer: rrep i, 2, 10, step {
    if i==8 { continue outer; }
    wt i;
    if i==5 { break outer; }
} else { wt 99; }
{
    fn step_by(source:Range, step:Int)->Range { return 90..91; }
    fn reversed(source:SteppedRange)->Range { return 90..91; }
    rrep i, 2, 10, 3 { wt i; break; }
}
"#,
        "2 5 8 2 10 3\n8 5 2 2 10 3\n0\n1\n5\n8\n",
    );
}

#[test]
fn do_while_runs_first_and_checks_after_continue_but_not_after_break() {
    output(
        r#"
do { wt 0; } while (0);
let i:=0;
let checks:=0;
do {
    i+=1;
    if i==1 { continue; }
    wt i;
    if i==3 { break; }
} while { checks+=1; true };
wt checks;
let text:="ab";
outer: do {
    let letter:=text[0];
    wt letter;
    while true { continue outer; } else { wt 99; }
} while { text.push_back('!'); false };
wt text;
let pass:=0;
repeat: do { pass+=1; } while {
    if pass==1 { continue repeat; }
    false
};
wt pass;
fn finished()->Int {
    do { wt 4; } while { return 5; };
}
wt finished();
"#,
        "0\n2\n3\n2\na\nab!\n2\n4\n5\n",
    );
}

#[test]
fn do_while_joins_initialization_at_the_condition_and_loop_exit() {
    output(
        r#"
fn choose<T>(value:T, flag:Bool)->T {
    let result:T;
    do {
        type Item = T;
        let held:Item := value;
        if flag { result:=held; continue; }
        result:=held;
    } while { let held:T := result; false };
    return result;
}
wt choose(1,true),choose(2,false);
let x:Int;
do { x:=3; break; } while false;
let y:Int;
do {} while { y:=4; break; };
wt x,y;
"#,
        "1 2\n3 4\n",
    );
}

#[test]
fn do_while_conditions_have_their_own_scope_and_require_initialization() {
    for (source, diagnostic) in [
        ("do { let local:=0; } while local;", "unknown"),
        ("do {} while { let local:=0; false }; wt local;", "unknown"),
        (
            "let x:Int;let flag:=true;do{if flag{continue;}x:=1;}while x;",
            "before initialization",
        ),
        (
            "let x:Int;let flag:=true;do{if flag{break;}x:=1;}while false;wt x;",
            "before initialization",
        ),
        ("do {} while false", "syntax"),
    ] {
        let out = Case::new(source).compile();
        assert!(!out.status.success(), "{source}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains(diagnostic), "{source}\n{error}");
    }
}

#[test]
fn do_while_else_runs_only_after_a_false_condition() {
    output(
        r#"
let turns:=0;
let text:="ab";
do {
    turns+=1;
    continue;
} while { let letter:=text[0]; letter=='a' && turns<2 } else {
    text.push_back('!');
    wt turns,text;
}
do { if turns==2 { break; } } while { wt 99; false } else { wt 99; }
do { break; } while false else { wt 99; }
do {} while { break; } else { wt 99; }
rows: rep i, 3 {
    once: do {} while (false) else {
        if i==0 { continue rows; }
        if i==2 { break rows; }
        wt i;
    }
    wt 8;
} else { wt 99; }
"#,
        "2 ab!\n1\n8\n",
    );
}

#[test]
fn do_while_else_joins_initialization_and_return_paths() {
    output(
        r#"
fn choose(stop:Bool)->Int {
    let result:Int;
    let ready:Int;
    do {
        if stop { result:=3; break; }
        ready:=4;
    } while false else {
        result:=ready+1;
    }
    return result;
}
fn finish<T>(value:T)->T {
    do {} while false else {
        let result:T:=value;
        return result;
    }
}
wt choose(true),choose(false),finish(9);
"#,
        "3 5 9\n",
    );
}

#[test]
fn do_while_else_requires_a_block_and_has_no_inner_loop_label() {
    for (source, diagnostic) in [
        ("do {} while false; else {}", "syntax"),
        ("do {} while false else {};", "syntax"),
        ("do {} while false else wt 1;", "syntax"),
        ("loop {} else {}", "syntax"),
        (
            "once: do {} while false else { continue once; }",
            "unknown loop label",
        ),
        ("do {} while false else { break; }", "outside a loop"),
        (
            "do { let local:=1; } while false else { wt local; }",
            "unknown",
        ),
        (
            "let x:Int; do { break; } while false else { x:=1; } wt x;",
            "before initialization",
        ),
    ] {
        let out = Case::new(source).compile();
        assert!(!out.status.success(), "{source}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains(diagnostic), "{source}\n{error}");
    }
}
