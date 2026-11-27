mod support;
use support::Case;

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
let detached=o;row[0]=7;wt detached.value(),o.value();
o=None;wt alias.is_none(),held;
o=Some([9]);wt alias.value(),held;
let source:=Some([4]);o=source;source.value()[0]=8;wt o.value(),source.value();
let nested:=Some(Some([3]));let copied=nested;copied.value().value()[0]=6;
wt nested.value().value(),copied.value().value();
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
