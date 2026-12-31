"""Check doc/search from an installed compiler, including all public standard declarations."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = '''//! Root file.
include "lib.rusk";
/// Does not transfer to the include.
include "./lib.rusk";
struct Native {}
fn len(x:Int)->Int{return x;}
'''

LIBRARY = '''//! Library file.
/// A generic record.
struct Box<T>{
/// A stored member.
value:T;
}
enum Choice{Empty,
/// Holds a count.
Count(Int)}
/// Distinct description.
fn len<T>(ref data:Box<T>)->Int{return 1;}
/// A box of integers.
type IntBox = Box<Int>;
'''

FORMAT = '''//! File summary.

/// A value.
struct A<T>{
/// A field.
x:T;}
/// A read.
fn get<T>(x:A<T>)->T{return x.x;}
'''

LOCALS = '''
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
    let factory=()=>{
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
'''

EXPRESSIONS = '''
fn outer(){
    if ({fn condition(){}true}) {fn yes(){}} else {fn no(){}}
    while ({fn while_condition(){}false}) {fn while_body(){}} else {fn while_else(){}}
    do {fn do_body(){}} while {fn do_condition(){}false} else {fn do_else(){}}
    for value in ({fn source(){}[1]}) {fn for_body(){}} else {fn for_else(){}}
    rep i, {fn rep_count(){}2} {fn rep_body(){}} else {fn rep_else(){}}
    rrep i, {fn rrep_start(){}1}, {fn rrep_end(){}2} {fn rrep_body(){}} else {fn rrep_else(){}}
    let result=match value {
        Some(x) if {fn guard(){}true}=>{fn selected(){}0},
        _=>{fn otherwise(){}0},
    };
    call({fn argument(){}0},()=>{fn callback(){}0});
    return {fn returned(){}0};
}
'''


DETACHED = '''// license
//! Intro

//! More
/// separated

fn a(){}
/// interrupted
// ordinary
fn b(){}
fn c(){} /// inline
fn d(){}
//! late file comment
fn e(){}
//// ignored
fn g(){}
struct A{ /// inline
field:Int;
}
'''


def check_user(run, main):
    def catalog():
        return json.loads(run("doc", "--file", main, "--json"))

    def search(query):
        return json.loads(run("search", query, "--file", main, "--json"))["entries"]

    main.write_text(ROOT)
    main.with_name("lib.rusk").write_text(LIBRARY)
    data = catalog()
    assert data["version"] == 1
    assert [f["description"] for f in data["files"]] == ["Library file.", "Root file."]
    entries = data["entries"]
    assert len(entries) == 9 and all(e["origin"] == "user" for e in entries)
    by_name = {e["name"]: e for e in entries}
    assert by_name["value"]["owner"] == "Box"
    assert by_name["value"]["description"] == "A stored member."
    assert by_name["Count"]["owner"] == "Choice"
    assert by_name["Count"]["signature"] == "Count(Int)"
    assert by_name["Count"]["description"] == "Holds a count."
    assert by_name["Native"]["description"] is None
    alias = by_name["IntBox"]
    assert alias["kind"] == "type alias" and alias["signature"] == "type IntBox = Box<Int>"
    assert alias["description"] == "A box of integers."
    first, second = sorted(search("LEN"), key=lambda e: e["file"])
    assert first["id"] != second["id"]
    assert first == next(e for e in entries if e["name"] == "len")
    assert first["description"] == "Distinct description." and first["line"] == 11
    assert first["type_parameters"] == ["T"] and first["return_type"] == "Int"
    assert first["parameters"][0]["by_ref"] and not second["parameters"][0]["by_ref"]
    assert search("distinct description") == [first]
    assert not search("no result")
    plain = run("search", "LeN", "--file", main)
    assert "Distinct description." in plain and "lib.rusk:11:" in plain
    assert first["signature"] in plain and second["signature"] in plain
    main.write_text("fn abc(){} fn abcdef(){} fn xabc(){}\n/// abc\nfn other(){}")
    assert [e["name"] for e in search("ABC")] == ["abc", "abcdef", "xabc", "other"]

    for source in [FORMAT, DETACHED, LOCALS]:
        main.write_text(source)
        before = catalog()
        if source == DETACHED:
            assert before["files"][0]["description"] == "Intro\n\nMore"
            assert all(e["description"] is None for e in before["entries"])
        run("fmt", "--write", main)
        after = catalog()
        assert before != after
        for result in [before, after]:
            for entry in result["entries"]:
                del entry["line"], entry["column"]
        assert before == after

    entries = before["entries"]
    assert len({e["id"] for e in entries}) == len(entries)
    item, other = [e for e in entries if e["name"] == "Item"]
    assert item["scope"] == ["fn outer<T>(input: T) -> Unit", "block 1"]
    assert other["scope"][1] == "block 2" and item["description"] == "The first local type."
    notes = {e["description"]: e for e in entries}
    field = notes["The stored value."]
    assert field["owner"] == "Item" and field["scope"] == item["scope"]
    assert field["qualified_name"].endswith(" / Item.value")
    assert notes["The lambda helper."]["scope"][1] == "lambda 1"
    assert notes["A local variant."]["qualified_name"].endswith("lambda 1 / Choice::Some")
    helpers = [e for e in entries if e["name"] == "helper" and e["scope"][0].startswith("fn duplicate")]
    assert len(helpers) == 2 and helpers[0]["scope"] != helpers[1]["scope"]
    assert any(e["name"] == "helper" for e in search("lambda 1"))
    markdown = run("doc", "--file", main)
    assert all("{ #" + e["id"] + " }" in markdown for e in entries)
    assert "fn outer<T>(input: T) -> Unit / block 1 / Item" in markdown

    main.write_text(EXPRESSIONS)
    entries = {e["name"]: e for e in catalog()["entries"]}
    assert set(entries) == set(re.findall(r"fn (\w+)", EXPRESSIONS))
    assert "match 1 / arm 1 / block 1 / guard" in entries["guard"]["qualified_name"]
    assert entries["guard"]["scope"] != entries["selected"]["scope"]
    main.write_text('include "missing.rusk";')
    error = run("search", "copy", "--file", main, "--json", code=1)
    assert "main.rusk:1:" in error and "missing.rusk" in error
    assert not main.with_name("a.cpp").exists()


def check_standard(run, main, crumb=False):
    main.write_text("fn len(x:Int)->Int{return x;}")
    url = "https://example.test/source"
    markdown = run("doc", "--source-url", url)
    entries = json.loads(run("doc", "--json"))["entries"]
    assert len({e["id"] for e in entries}) == len(entries) == 2324
    signatures = {e["signature"] for e in entries if e["file"].endswith(".rusk-api>")}
    assert {"type Vec<T>", "enum Option<T>", "Some(T)", "None", "fn try_read<T: Readable>() -> Option<T>",
            "fn push_back<T>(ref a: Vec<T>, value: T) -> Unit", "fn read_line() -> Str",
            "fn Bool(x: BigInt) -> Bool", "fn Int(x: Char) -> Int"} <= signatures
    examples = set()
    fence = "```"
    for e in entries:
        assert "{ #" + e["id"] + " }" in markdown
        assert e["file"].startswith("<stdlib/") and e["file"].endswith(">")
        assert f'{url}/{e["file"][8:-1]}#L{e["line"]}' in markdown
        assert e["signature"] in markdown and e["description"].strip(), e
        intro, requirements = e["description"].split("\n\n前提条件　")
        conditions, costs = requirements.split("\n\n計算量　")
        cost, sample = costs.split("\n\n" + fence + "rusk\n", 1)
        assert all(part.strip() for part in (intro, conditions, cost, sample)), e["signature"]
        for block in e["description"].split(fence + "rusk\n")[1:]:
            source, rest = block.split("\n" + fence, 1)
            data = ""
            marker = "\n\n入力\n\n" + fence + "text\n"
            if rest.startswith(marker):
                data, rest = rest[len(marker):].split("\n" + fence, 1)
                data += "\n"
            prefix = "\n\n出力\n\n" + fence + "text\n"
            assert rest.startswith(prefix), e
            expected = rest[len(prefix):].split("\n" + fence, 1)[0] + "\n"
            case = (source, data, expected)
            if case in examples:
                continue
            examples.add(case)
            example = main.with_name("example.rusk")
            example.write_text(source)
            flags = ["--backend", "crumb"] if crumb else []
            run("compile", example, *flags, "-o", "example")
            assert subprocess.check_output([main.parent / "example"], input=data.encode(), timeout=30) == expected.encode(), case
            if crumb:
                continue
            run("transpile", example, "--target", "cpp", "-o", "example.cpp")
            subprocess.run([os.environ.get("CXX") or "c++", "-std=c++20", "example.cpp", "-o", "cpp"],
                           cwd=main.parent, check=True, timeout=120)
            assert subprocess.check_output([main.parent / "cpp"], input=data.encode(), timeout=30) == expected.encode(), case
    assert len(examples) == 233

    def search(query, *args):
        return json.loads(run("search", query, *args, "--json"))["entries"]

    assert not any(e["owner"] == "PersistentFoldableArrayNode" for e in entries)
    fields = [e for e in search("PersistentFoldableArrayNode", "--all")
              if e["owner"] == "PersistentFoldableArrayNode" and e["internal"]]
    assert {e["name"] for e in fields} == {"value", "children"}
    assert search("__range__", "--all")[0]["internal"]
    assert not search("__range__")
    assert {e["origin"] for e in search("len", "--file", main, "--stdlib")} == {"stdlib", "user"}
    target = "Crumb" if crumb else "both targets"
    print(f"Checked API scopes, {len(entries)} standard declarations and {len(examples)} examples on {target}")


def check(rusk, project, crumb=False):
    env = os.environ.copy()
    if crumb and os.path.dirname(env.get("CRUMB", "")):
        env["CRUMB"] = os.path.abspath(env["CRUMB"])

    def run(*args, code=0):
        result = subprocess.run([rusk, *args], cwd=project, env=env, capture_output=True, text=True, timeout=120)
        assert result.returncode == code, (args, result.stderr)
        if code:
            assert not result.stdout
            return result.stderr
        return result.stdout

    check_user(run, project / "main.rusk")
    check_standard(run, project / "main.rusk", crumb)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rusk", type=Path)
    parser.add_argument("--backend", choices=("legacy", "crumb"), default="legacy")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        check(args.rusk.resolve(), Path(temp), args.backend == "crumb")
