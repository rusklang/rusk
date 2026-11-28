mod support;
use support::Case;

#[test]
fn dictionary_values_share_rebind_and_survive_deletion() {
    support::assert_output(
        r#"
let d:=Dict::<Str,Vec<Int>>();let row:=[1];d.set("a",row);
let held:=d.get("a")?!;row[0]=2;wt held;
d["a"]:=[3];wt held,d["a"];
let current:=d["a"];d["a"]=[4];wt current;
let detached=d;d.erase("a");current[0]=5;
wt held,current,detached["a"],d.len(),d.get("a").is_none();
d["new"].push_back(7);wt d["new"],d.len();
let options:=Dict::<Str,Option<Int>>();options["a"]:=None;wt options.get("a")?!.is_none();
"#,
        "",
        "2\n2 3\n4\n2 5 4 0 Yes\n7 1\nYes\n",
    );
}

#[test]
fn keys_are_protected_on_insertion_export_and_iteration() {
    support::assert_output(
        r#"
let key:=(1,("a",true));let d:=Dict::<(Int,(Str,Bool)),Int>();d.set(key,2);
key[1][0]="changed";wt d.contains((1,("a",true))),d.contains(key);
let keys:=d.keys();keys[0][0]=9;
for (k,v) in d {k[1][0]="other";v=7;d.set((1,("a",true)),v);}
wt d.get((1,("a",true)))??0;
let s:=Set::<(Int,(Str,Bool))>();let k:=(2,("b",false));s.insert(k);k[0]=8;
let exported:=s.get((2,("b",false)))?!;exported[0]=9;
for v in s {v[0]=10;s.insert((2,("b",false)));}
wt s.contains((2,("b",false))),s.len();
let chars:=Set::<Char>();chars.insert('a');wt chars.contains('a');
"#,
        "",
        "Yes No\n7\nYes 1\nYes\n",
    );
}

#[test]
fn dictionary_and_set_match_reference_after_many_operations() {
    let source = r#"let d:=Dict::<Int,Int>();let s:=Set::<Int>();
in n:Int;for i in 0..n{in op,key,value:Int;
if op==0{d.set(key,value);s.insert(key);}
else{if op==1{d.erase(key);s.erase(key);}else{wt d.get(key)??(-1),s.contains(key),d.len(),s.len();}}
}
let total:=0;for (k,v) in d{total+=k+v;}wt total;
let sum:=0;for k in s{sum+=k;}wt sum;"#;
    let mut input = String::from("240\n");
    let mut map = std::collections::BTreeMap::new();
    let mut set = std::collections::BTreeSet::new();
    let mut seed = 314159u64;
    let mut expected = String::new();
    for _ in 0..240 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let key = ((seed >> 32) % 31) as i64;
        let value = (seed % 100) as i64;
        input += &format!("{} {key} {value}\n", seed % 4);
        match seed % 4 {
            0 => {
                map.insert(key, value);
                set.insert(key);
            }
            1 => {
                map.remove(&key);
                set.remove(&key);
            }
            _ => {
                expected += &format!(
                    "{} {} {} {}\n",
                    map.get(&key).unwrap_or(&-1),
                    if set.contains(&key) { "Yes" } else { "No" },
                    map.len(),
                    set.len()
                );
            }
        }
    }
    expected += &format!(
        "{}\n{}\n",
        map.iter().map(|(k, v)| k + v).sum::<i64>(),
        set.iter().sum::<i64>()
    );
    support::assert_output(source, &input, &expected);
}

#[test]
fn collection_iterators_compose_with_lazy_operations_and_copy() {
    support::assert_output(
        r#"
let d:=Dict::<Int,Int>();for i in 0..5 {d.set(i,i*10);}
let it:=d.map((p:(Int,Int))=>p[0]+p[1]);let snapshot=it;
wt it.fold(0,(a:Int,b:Int)=>a+b),snapshot.fold(0,(a:Int,b:Int)=>a+b);
let s:=Set::<Int>();for i in 0..5{s.insert(i);}
wt s.filter((x:Int)=>x%2==0).fold(0,(a:Int,b:Int)=>a+b);
let detached=d;d.clear();wt detached.len(),d.len();
"#,
        "",
        "110 110\n6\n5 0\n",
    );
}

#[test]
fn find_reports_first_index_or_absence() {
    support::assert_output(
        "let a:=[3,1,3];wt a.find(3)??(-1),a.find(9)??(-1);let empty:Vec<Int>:=[];wt empty.find(1).is_none();",
        "",
        "0 -1\nYes\n",
    );
}

#[test]
fn absent_values_and_structural_changes_fail_at_source_location() {
    for (source, message) in [
        ("let x:Option<Int>:=None;wt x?!;", "absent Option value"),
        (
            "let d:=Dict::<Int,Int>();d.set(1,2);for p in d{d.set(2,3);}",
            "container changed during iteration",
        ),
        (
            "let s:=Set::<Int>();s.insert(1);for x in s{s.erase(x);}",
            "container changed during iteration",
        ),
        (
            "let s:=Set::<Int>();s.insert(1);for x in s{s=Set::<Int>();}",
            "container changed during iteration",
        ),
        (
            "let d:=Dict::<Int,Int>();d.set(1,2);let it:=d.map((p:(Int,Int))=>p[1]);d.clear();wt it.to_vec();",
            "container changed during iteration",
        ),
        ("wt try_read::<Int>()??0;", "invalid"),
        ("in a(-1,2):Vec<Vec<Int>>;", "negative array length"),
        ("in a(0,-1):Vec<Vec<Int>>;", "negative array length"),
        (
            "let s:=Set::<Int>();s.insert(1);wt s.map((x:Int)=>s.insert(2)).to_vec();",
            "container changed during iteration",
        ),
    ] {
        let out = Case::new(source).run("bad");
        assert!(!out.status.success(), "unexpected success: {source}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.contains(message) && error.contains("main.rusk:"),
            "{source}\n{error}"
        );
    }
}

#[test]
fn nested_containers_and_option_callbacks_copy_recursively() {
    support::assert_output(
        r#"
struct Box<T>{value:T;}
let d:=Dict::<Str,Option<Vec<Int>>>();d.set("a",Some([1]));
let all:=[Box::<Dict<Str,Option<Vec<Int>>>>{value:d}];let detached=all;
all[0].value.get("a")?!.unwrap()[0]=5;
wt all[0].value.get("a")?!.unwrap(),detached[0].value.get("a")?!.unwrap();
let state:=0;let callback:=()=>(state+=1);let o:=Some(callback);let copied=o;
wt o?!(),copied?!(),state;
"#,
        "",
        "5 1\n1 1 1\n",
    );
}

#[test]
fn rusk_library_find_supports_nested_values_and_custom_equality() {
    support::assert_output(
        r#"
struct Item { key: Int; calls: Int; }
fn __eq__(a: Item, b: Item) -> Bool { a.calls += 1; return a.key == b.key; }
let calls := 0;
let a := [Item { key: 3, calls: calls }, Item { key: 7, calls: calls }, Item { key: 7, calls: calls }];
wt find(a, Item { key: 7, calls: 0 }) ?? -1, calls;
wt find::<Int>([4, 5], 5) ?? -1;
let nested: Vec<Vec<Int>> := [[], [1]];
wt nested.find([]) ?? -1;
wt ["a", "b"].find("b") ?? -1, ['a', 'b'].find('x').is_none();
"#,
        "",
        "1 2\n1\n0\n1 Yes\n",
    );
}

#[test]
fn rusk_library_algorithms_return_independent_values() {
    support::assert_output(
        r#"
let a := 3; let b := 7;
let low := min(a, b); let high := max(a, b); let positive := abs(a);
low = 100; high = 200; positive = 300;
let initial := 10; let total := [a, b].sum(initial); total = 0;
wt a, b, initial, total;
wt sum([]), sum([], 9), min(a, a), max(b, b), abs(-4), abs(0);
"#,
        "",
        "3 7 10 0\n0 9 3 7 4 0\n",
    );
}

#[test]
fn rusk_library_failures_keep_the_user_call_location() {
    for source in [
        "wt 0;\nwt sum([9223372036854775807,1]);",
        "wt 0;\nwt abs(-9223372036854775808);",
    ] {
        let out = Case::new(source).run("");
        assert!(!out.status.success());
        let message = String::from_utf8_lossy(&out.stderr);
        assert!(message.contains("main.rusk:2:4:"), "{message}");
        assert!(message.contains("integer overflow"), "{message}");
    }
}

#[test]
fn find_checks_structural_changes_even_when_comparison_matches() {
    for matches in ["true", "false"] {
        let source = format!(
            r##"
extern symbol mutation {{ code: "#include <functional>\nstd::function<void()> rusk_test_mutate;", }}
struct Item {{ key: Int; }}
extern fn install(a: Vec<Item>) {{
    cpp_name: "rusk_test_install",
    code: "void rusk_test_install(auto a, Loc) {{ rusk_test_mutate = [a] {{ a->clear(); ++a->version; }}; }}",
}}
extern fn mutate() {{
    cpp_name: "rusk_test_do_mutate",
    code: "void rusk_test_do_mutate(Loc) {{ auto f = std::move(rusk_test_mutate); f(); }}",
}}
fn __eq__(a: Item, b: Item) -> Bool {{ mutate(); return {matches}; }}
let a := [Item {{ key: 1 }}]; install(a);
wt a.find(Item {{ key: 1 }}) ?? -1;
"##
        );
        let out = Case::new(&source).run("");
        assert!(!out.status.success());
        let message = String::from_utf8_lossy(&out.stderr);
        assert!(message.contains("container changed"), "{message}");
        assert!(!message.contains("<stdlib/"), "{message}");
    }
}
