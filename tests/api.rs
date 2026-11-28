mod support;

use serde_json::Value;
use std::{fs, process::Command};
use support::Case;

fn rusk(case: &Case, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_rusk"))
        .current_dir(&case.0)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn json(case: &Case, args: &[&str]) -> Value {
    serde_json::from_str(&rusk(case, args)).unwrap()
}

#[test]
fn catalog_keeps_overloads_members_comments_and_include_identity() {
    let case = Case::new(
        r#"//! Root file.
include "lib.rusk";
/// Does not transfer to the include.
include "./lib.rusk";
extern symbol Native {code_file:"unavailable.hpp",}
fn len(x:Int)->Int{return x;}
"#,
    );
    fs::write(
        case.0.join("lib.rusk"),
        r#"//! Library file.
/// A generic record.
struct Box<T>{
/// A stored member.
value:T;
}
enum Choice{Empty,
/// Holds a count.
Count(Int)}
/// Distinct description.
extern fn len<T>(readonly noescape data:Box<T>)->Int{code:"not compiled",}
/// A box of integers.
type IntBox = Box<Int>;
"#,
    )
    .unwrap();
    let data = json(&case, &["doc", "--file", "main.rusk", "--json"]);
    assert_eq!(data["version"], 1);
    let files = data["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["description"], "Library file.");
    assert_eq!(files[1]["description"], "Root file.");
    let entries = data["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 9);
    assert!(entries.iter().all(|entry| entry["origin"] == "user"));
    let lookup = |name: &str| entries.iter().find(|entry| entry["name"] == name).unwrap();
    assert_eq!(lookup("value")["owner"], "Box");
    assert_eq!(lookup("value")["description"], "A stored member.");
    assert_eq!(lookup("Count")["owner"], "Choice");
    assert_eq!(lookup("Count")["signature"], "Count(Int)");
    assert_eq!(lookup("Count")["description"], "Holds a count.");
    assert_eq!(lookup("Native")["kind"], "extern symbol");
    assert!(lookup("Native")["description"].is_null());
    assert_eq!(lookup("IntBox")["kind"], "type alias");
    assert_eq!(lookup("IntBox")["signature"], "type IntBox = Box<Int>");
    assert_eq!(lookup("IntBox")["description"], "A box of integers.");
    let native_len = lookup("len");
    assert_eq!(native_len["kind"], "extern function");
    assert_eq!(native_len["description"], "Distinct description.");
    assert_eq!(native_len["type_parameters"][0], "T");
    assert_eq!(native_len["parameters"][0]["access"], "readonly");
    assert_eq!(native_len["parameters"][0]["escape"], "noescape");
    assert_eq!(native_len["return_type"], "Int");
    assert_eq!(native_len["line"], 11);

    let overloads = json(&case, &["search", "LEN", "--file", "main.rusk", "--json"]);
    assert_eq!(overloads["entries"].as_array().unwrap().len(), 2);
    assert_eq!(overloads["entries"][0], *native_len);
    assert_ne!(overloads["entries"][0]["id"], overloads["entries"][1]["id"]);
    let description = json(
        &case,
        &[
            "search",
            "distinct description",
            "--file",
            "main.rusk",
            "--json",
        ],
    );
    assert_eq!(description["entries"][0], *native_len);
    assert!(!case.0.join("a.cpp").exists());
}

#[test]
fn formatting_keeps_catalog_identity_and_attachments() {
    let case = Case::new(
        r#"//! File summary.

/// A value.
struct A<T>{
/// A field.
x:T;}
/// A read.
fn get<T>(readonly x:A<T>)->T{return x.x;}
"#,
    );
    let args = ["doc", "--file", "main.rusk", "--json"];
    let mut before = json(&case, &args);
    rusk(&case, &["fmt", "--write", "main.rusk"]);
    let mut after = json(&case, &args);
    assert_ne!(before, after, "source positions must reflect formatting");
    for catalog in [&mut before, &mut after] {
        for entry in catalog["entries"].as_array_mut().unwrap() {
            let fields = entry.as_object_mut().unwrap();
            fields.remove("line");
            fields.remove("column");
        }
    }
    assert_eq!(before, after);
}

#[test]
fn tuple_externs_and_include_errors_are_handled_from_source() {
    let case =
        Case::new("/// A tuple representation.\nextern type (Int, Str) {cpp_name:\"Unused\",}");
    let catalog = json(&case, &["doc", "--file", "main.rusk", "--json"]);
    assert_eq!(catalog["entries"][0]["name"], "Tuple");
    assert_eq!(
        catalog["entries"][0]["description"],
        "A tuple representation."
    );

    let broken = Case::new("include \"missing.rusk\";");
    let output = Command::new(env!("CARGO_BIN_EXE_rusk"))
        .current_dir(&broken.0)
        .args(["search", "copy", "--file", "main.rusk", "--json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("main.rusk:1:") && error.contains("missing.rusk"),
        "{error}"
    );
}

#[test]
fn library_reference_has_unique_stable_anchors_and_located_signatures() {
    let case = Case::new("fn len(x:Int)->Int{return x;}");
    let source_url = "https://example.test/source";
    let markdown = rusk(&case, &["doc", "--source-url", source_url]);
    let catalog = json(&case, &["doc", "--json"]);
    let mut ids = std::collections::BTreeSet::new();
    for entry in catalog["entries"].as_array().unwrap() {
        let id = entry["id"].as_str().unwrap();
        let file = entry["file"].as_str().unwrap();
        let file = file
            .strip_prefix("<stdlib/")
            .unwrap()
            .strip_suffix('>')
            .unwrap();
        assert!(ids.insert(id));
        assert!(markdown.contains(&format!("{{ #{id} }}")));
        assert!(markdown.contains(&format!("{source_url}/{file}#L{}", entry["line"])));
        assert!(markdown.contains(entry["signature"].as_str().unwrap()));
        assert!(
            entry["description"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty()),
            "{} has no API description",
            entry["signature"]
        );
    }
    assert!(ids.len() > 100);

    let query = json(&case, &["search", "__range__", "--all", "--json"]);
    assert_eq!(query["entries"][0]["internal"], true);
    let query = json(&case, &["search", "__range__", "--json"]);
    assert!(query["entries"].as_array().unwrap().is_empty());
    let query = json(
        &case,
        &["search", "len", "--file", "main.rusk", "--stdlib", "--json"],
    );
    let origins = query["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["origin"].as_str().unwrap());
    assert_eq!(
        origins.collect::<std::collections::BTreeSet<_>>(),
        ["stdlib", "user"].into()
    );
}

#[test]
fn documented_standard_api_examples_run() {
    let root = Case::new("");
    let catalog = json(&root, &["doc", "--json"]);
    let mut tested = 0;
    for entry in catalog["entries"].as_array().unwrap() {
        let Some(description) = entry["description"].as_str() else {
            continue;
        };
        for block in description.split("```rusk\n").skip(1) {
            let (source, rest) = block.split_once("\n```").unwrap();
            let expected = rest
                .strip_prefix("\n\n出力\n\n```text\n")
                .and_then(|text| text.split_once("\n```"))
                .map(|(text, _)| format!("{text}\n"))
                .unwrap_or_else(|| panic!("missing output block in {}", entry["signature"]));
            let output = Case::new(source).run("");
            assert!(
                output.status.success(),
                "{}: {}",
                entry["signature"],
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(output.stdout, expected.as_bytes(), "{}", entry["signature"]);
            tested += 1;
        }
    }
    assert!(tested >= 2);
}

#[test]
fn local_declarations_keep_distinct_scopes_comments_and_stable_formatted_anchors() {
    let case = Case::new(
        r#"
/// A root overload.
fn outer<T>(input:T) {
    /// A local helper.
    fn helper(value:T)->T{return value;}
    {
        /// The first local type.
        struct Item{
            /// The stored value.
            value:Missing;
        }
    }
    {struct Item{value:Int;}}
    let factory:=()=>{
        /// The lambda helper.
        fn helper(value:Int)->Int{return value;}
        enum Choice{
            /// A local variant.
            Some(Int),None
        }
        0
    };
}
fn outer(input:Int){fn helper(value:Int)->Int{return value;}}
fn duplicate(){fn helper(){}}
fn duplicate(){fn helper(){}}
"#,
    );
    let args = ["doc", "--file", "main.rusk", "--json"];
    let mut before = json(&case, &args);
    let entries = before["entries"].as_array().unwrap();
    let ids = entries
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids.len(), entries.len());
    let item = entries
        .iter()
        .filter(|entry| entry["name"] == "Item")
        .collect::<Vec<_>>();
    assert_eq!(item.len(), 2);
    assert_eq!(
        item[0]["scope"],
        serde_json::json!(["fn outer<T>(input: T) -> Unit", "block 1"])
    );
    assert_eq!(item[1]["scope"][1], "block 2");
    assert_eq!(item[0]["description"], "The first local type.");
    let field = entries
        .iter()
        .find(|entry| entry["description"] == "The stored value.")
        .unwrap();
    assert_eq!(field["owner"], "Item");
    assert_eq!(field["scope"], item[0]["scope"]);
    assert!(
        field["qualified_name"]
            .as_str()
            .unwrap()
            .ends_with(" / Item.value")
    );
    let lambda = entries
        .iter()
        .find(|entry| entry["description"] == "The lambda helper.")
        .unwrap();
    assert_eq!(lambda["scope"][1], "lambda 1");
    let variant = entries
        .iter()
        .find(|entry| entry["name"] == "Some")
        .unwrap();
    assert!(
        variant["qualified_name"]
            .as_str()
            .unwrap()
            .ends_with("lambda 1 / Choice::Some")
    );
    assert_eq!(variant["description"], "A local variant.");
    let duplicates = entries
        .iter()
        .filter(|entry| {
            entry["name"] == "helper"
                && entry["scope"][0]
                    .as_str()
                    .is_some_and(|name| name.starts_with("fn duplicate"))
        })
        .collect::<Vec<_>>();
    assert_eq!(duplicates.len(), 2);
    assert_ne!(duplicates[0]["scope"], duplicates[1]["scope"]);
    let matches = json(
        &case,
        &["search", "lambda 1", "--file", "main.rusk", "--json"],
    );
    assert!(
        matches["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["name"] == "helper")
    );
    let markdown = rusk(&case, &["doc", "--file", "main.rusk"]);
    for entry in entries {
        assert!(markdown.contains(&format!("{{ #{} }}", entry["id"].as_str().unwrap())));
    }
    assert!(markdown.contains("fn outer<T>(input: T) -> Unit / block 1 / Item"));
    rusk(&case, &["fmt", "--write", "main.rusk"]);
    let mut after = json(&case, &args);
    for catalog in [&mut before, &mut after] {
        for entry in catalog["entries"].as_array_mut().unwrap() {
            let fields = entry.as_object_mut().unwrap();
            fields.remove("line");
            fields.remove("column");
        }
    }
    assert_eq!(before, after);
}

#[test]
fn declaration_search_reaches_conditions_loops_match_guards_and_expression_arguments() {
    let case = Case::new(
        r#"
fn outer(){
    if ({fn condition(){}true}) {fn yes(){}} else {fn no(){}}
    while ({fn while_condition(){}false}) {fn while_body(){}} else {fn while_else(){}}
    do {fn do_body(){}} while {fn do_condition(){}false} else {fn do_else(){}}
    for value in ({fn source(){}[1]}) {fn for_body(){}} else {fn for_else(){}}
    rep i, {fn rep_count(){}2} {fn rep_body(){}} else {fn rep_else(){}}
    rrep i, {fn rrep_start(){}1}, {fn rrep_end(){}2} {fn rrep_body(){}} else {fn rrep_else(){}}
    let result:=match value {
        Some(x) if {fn guard(){}true}=>{fn selected(){}0},
        _=>{fn otherwise(){}0},
    };
    call({fn argument(){}0},()=>{fn callback(){}0});
    return {fn returned(){}0};
}
"#,
    );
    let catalog = json(&case, &["doc", "--file", "main.rusk", "--json"]);
    let entries = catalog["entries"].as_array().unwrap();
    let expected = [
        "outer",
        "condition",
        "yes",
        "no",
        "while_condition",
        "while_body",
        "while_else",
        "do_body",
        "do_condition",
        "do_else",
        "source",
        "for_body",
        "for_else",
        "rep_count",
        "rep_body",
        "rep_else",
        "rrep_start",
        "rrep_end",
        "rrep_body",
        "rrep_else",
        "guard",
        "selected",
        "otherwise",
        "argument",
        "callback",
        "returned",
    ];
    let names = entries
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(names, expected.into_iter().collect());
    let guard = entries
        .iter()
        .find(|entry| entry["name"] == "guard")
        .unwrap();
    assert!(
        guard["qualified_name"]
            .as_str()
            .unwrap()
            .contains("match 1 / arm 1 / block 1 / guard")
    );
    let selected = entries
        .iter()
        .find(|entry| entry["name"] == "selected")
        .unwrap();
    assert_ne!(guard["scope"], selected["scope"]);
    assert!(!case.0.join("a.cpp").exists());
}
