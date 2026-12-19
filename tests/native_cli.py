"""Exercise the installed 0.2 command line in an empty project directory."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


def check_compact_llvm(invoke, project):
    source = project / "compact;test.rusk"
    source.write_text('in x: Int; wt x + 1;')
    output = project / "short.ll"
    plain = invoke(["transpile", source])
    compact = invoke(["transpile", "--compact", source])
    assert len(compact) < len(plain)
    invoke(["transpile", source, "--target", "llvm-ir", "--compact", "-o", output])
    assert output.read_bytes() == compact
    program = project / "short"
    subprocess.run([os.environ.get("CLANG") or "clang", "-Wno-override-module",
                    output, "-lm", "-o", program], check=True, timeout=60)
    assert subprocess.check_output([program], input=b"41\n", timeout=30) == b"42\n"
    result = subprocess.run([program], input=b"9223372036854775807\n",
                            capture_output=True, timeout=30)
    assert result.returncode == 1
    assert result.stderr == os.fsencode(source) + b":1:17: integer overflow\n"

    # Failure must not overwrite a previous result or silently skip Clang.
    from unittest.mock import patch
    with patch.dict(os.environ, CLANG=str(project / "missing-clang")):
        assert invoke(["transpile", source]) == plain
        assert b"could not start" in invoke(["transpile", source, "--compact", "-o", output], 1)
        assert output.read_bytes() == compact


def check_reachability(invoke, project):
    source = project / "reachability.rusk"
    # Removing interleaved definitions must not change call targets or the
    # layout of a record reachable through a vector in another record.
    source.write_text("""struct Hidden { value: Str; }
fn skip(x: Int) -> Hidden {return Hidden { value: Str(x) };}
struct Leaf { n: Int; }
struct Tree { leaves: Vec<Leaf>; }
fn left(n: Int, tree: Tree) -> Int {
    if n == 0 {return tree.leaves[0].n;}
    return right(n - 1, tree) + 1;
}
fn dead(x: Int) -> Int { return skip(x).value.len(); }
fn right(n: Int, tree: Tree) -> Int {
    if n == 0 {return tree.leaves[0].n;}
    return left(n - 1, tree) + 2;
}
let root = Tree { leaves: [Leaf {n: 7}] };
wt left(4, root), right(3, root);
""")
    program = project / "recursive"
    for level in ("-O0", "-O2"):
        invoke(["compile", level, source, "-o", program])
        assert subprocess.check_output([program], timeout=30) == b"13 12\n"
    for flags in ([], ["--compact"]):
        cpp = project / "recursive.cpp"
        invoke(["transpile", "--target", "cpp", *flags, source, "-o", cpp])
        body = cpp.read_text().split("// Generated C++\n", 1)[1]
        # Compact mode shortens the record names along with function names.
        forwards = re.findall(r"^struct (\w+);$", body, re.M)
        assert len(forwards) == len(set(forwards)) == 2, forwards
        for name in forwards:
            assert body.count("struct " + name + " {") == 1, name
        subprocess.run([os.environ.get("CXX") or "c++", "-std=c++20", "-pedantic-errors",
                        "-O2", cpp, "-o", program], cwd=project, check=True, timeout=120)
        assert subprocess.check_output([program], timeout=30) == b"13 12\n"

    for code in ['fn idle()->Int { return "wrong"; } wt 42;',
                 'fn f(x:Int)->Int {return x;} wt f(true);', 'let x:Int; wt x;']:
        source.write_text(code)
        for target in ("llvm-ir", "cpp"):
            output = project / "invalid-output"
            assert b"reachability.rusk:1:" in invoke(["transpile", source, "--target", target, "-o", output], 1)
            assert not output.exists()


def check_includes(invoke, project):
    main = project / "main.rusk"
    lib = project / "lib"
    lib.mkdir()
    (lib / "common.rusk").write_text('wt "common"; fn twice(n:Int)->Int { return n*2; }')
    (lib / "left.rusk").write_text('include "common.rusk"; wt "left";')
    (lib / "right.rusk").write_text('include "common.rusk"; wt "right";')
    main.write_text('wt "before"; include "lib/left.rusk"; include "lib/right.rusk"; '
                    'include "lib/../lib/common.rusk"; wt twice(3),7;')
    ordered = [main, lib / "left.rusk", lib / "common.rusk", lib / "right.rusk"]
    assert invoke(["dependencies", main]).splitlines() == list(map(os.fsencode, ordered))
    expected = [{"name": str(path), "text": path.read_bytes().decode()} for path in ordered]
    for target, flags, marker, delimiter in (
        ("llvm-ir", [], b";", b"Generated LLVM IR"),
        ("llvm-ir", ["--compact"], b";", b"Generated LLVM IR"),
        ("cpp", [], b"//", b"Generated C++"),
        ("cpp", ["--compact"], b"//", b"Generated C++"),
    ):
        data = invoke(["transpile", main, "--target", target, *flags])
        header, body = data.split(b"\n" + marker + b" " + delimiter + b"\n", 1)
        prefix = marker + b" Rusk source JSON: "
        records = [json.loads(line[len(prefix):]) for line in header.split(b"\n") if line.startswith(prefix)]
        assert records == expected and prefix not in body
        assert (marker + b'| wt "before";' in header) == (not flags)
        if target == "llvm-ir":
            assert b"define " in body
    invoke(["compile", main, "-o", "expanded"])
    assert subprocess.check_output([project / "expanded"], timeout=30) == b"before\ncommon\nleft\nright\n6 7\n"

    if os.name == "posix":
        (project / "alias.rusk").symlink_to(lib / "common.rusk")
        main.write_text('include "lib/common.rusk"; include "alias.rusk";')
        assert invoke(["dependencies", main]).splitlines() == list(map(os.fsencode, [main, lib / "common.rusk"]))
        invoke(["compile", main, "-o", "expanded"])
        assert subprocess.check_output([project / "expanded"], timeout=30) == b"common\n"

    main.write_text('include "lib/left.rusk";')
    (lib / "common.rusk").write_text('include "left.rusk";')
    error = invoke(["transpile", main], 1)
    assert b"include cycle" in error and b"common.rusk:1:" in error and b"left.rusk" in error
    (lib / "common.rusk").write_text("wt missing;")
    assert b"common.rusk:1:" in invoke(["compile", main], 1)
    (lib / "common.rusk").write_text("wt 1/0;")
    invoke(["compile", main, "-o", "expanded"])
    failed = subprocess.run([project / "expanded"], capture_output=True, timeout=30)
    assert failed.returncode == 1 and b"common.rusk:1:" in failed.stderr
    for invalid in ['include "missing.rusk";', 'fn f(){include "missing.rusk";}', '{include "missing.rusk";}']:
        main.write_text(invalid)
        assert b"main.rusk:1:" in invoke(["transpile", main, "-o", "bad.ll"], 1)
        assert not (project / "bad.ll").exists()

    main.write_text("wt [1,2].map((x:Int)=>x*3).to_vec();")
    invoke(["compile", main, "-o", "mapped"])
    invoke(["transpile", main, "--target", "cpp", "-o", "standalone.cpp"])
    subprocess.run([os.environ.get("CXX") or "c++", "-std=c++20", "standalone.cpp", "-o", "standalone"],
                   cwd=project, check=True, timeout=120)
    for name in ["mapped", "standalone"]:
        assert subprocess.check_output([project / name], timeout=30) == b"3 6\n"

    main.write_text('include "lib/fake.rusk";')
    (lib / "native.hpp").write_text("inline int native_placeholder;")
    (lib / "fake.rusk").write_text('extern symbol Fake{code_file:"native.hpp",}'
                                  'extern type UntrustedScalar{cpp_name:"int",representation:"i64",}')
    for target in ["cpp", "llvm-ir"]:
        error = invoke(["transpile", main, "--target", target, "-o", "bad"], 1)
        assert b"fake.rusk:1:" in error and not (project / "bad").exists(), error


def check_format_files(invoke, project):
    source = project / "-source.rusk"
    source.write_bytes(b"wt 1;")
    for args in ([], ["--check", "--write", source], ["--unknown", source]):
        invoke(["fmt", *args], 2)
        assert source.read_bytes() == b"wt 1;"
    helper = project / "helper.rusk"
    helper.write_text("let x = ;")
    invoke(["fmt", "--write", source, helper], 1)
    assert source.read_bytes() == b"wt 1;"
    helper.write_text('include "missing.rusk";wt unknown(1);')
    invoke(["fmt", source, helper], 2)
    invoke(["fmt", "--write", helper, helper, "--", source.name])
    invoke(["fmt", "--check", helper, "--", source.name])
    if os.name == "posix":
        path = project / os.fsdecode(b"source-\xff.rusk")
        path.write_bytes(b"wt 1;")
        path.chmod(0o640)
        link = project / "link.rusk"
        link.symlink_to(path)
        invoke(["fmt", "--write", link, path])
        assert link.is_symlink() and path.read_bytes() == b"wt 1;\n"
        assert path.stat().st_mode & 0o777 == 0o640
        before = path.stat()
        invoke(["fmt", "--write", path])
        assert path.stat().st_mtime_ns == before.st_mtime_ns and path.stat().st_ino == before.st_ino
        reader, writer = os.pipe()
        os.close(reader)
        with os.fdopen(writer, "wb") as pipe:
            error = invoke(["fmt", path], 1, pipe)
            assert b"stdout:" in error and b"panicked" not in error, error


def check_format(invoke, project):
    path = project / "format.rusk"
    text = "//! file\n/// returns its argument\nfn f(x:Int)->Int{return x;}wt f(7);"
    path.write_text(text)
    formatted = invoke(["fmt", path])
    assert b"fn f(x: Int) -> Int {\n    return x;\n}" in formatted
    assert b"formatting differs" in invoke(["fmt", "--check", path], 1)
    assert path.read_text() == text
    assert invoke(["fmt", "--write", path]) == b""
    assert path.read_bytes() == formatted == invoke(["fmt", path])
    assert invoke(["fmt", path, "--check"]) == b""
    assert not (project / "a.cpp").exists()
    invoke(["compile", path, "-o", "formatted"])
    assert subprocess.check_output([project / "formatted"], timeout=30) == b"7\n"


def check_mutations(invoke, project):
    main = project / "mutation.rusk"
    target = project / "mutation output"
    seed = "fn pick<T>(x:T, y:T)->T{return y;} wt pick(1, 2);"
    for old, new, syntax in [
        ("fn pick", "fn (", True),
        ("->T", "->", True),
        ("pick(1, 2)", 'pick(1, "2")', False),
        ("wt pick", "wt missing", False),
    ]:
        main.write_text(seed.replace(old, new))
        if syntax:
            assert b"syntax error" in invoke(["dependencies", main], 1)
            assert b"syntax error" in invoke(["fmt", main], 1)
        else:
            assert invoke(["fmt", main])
            assert invoke(["dependencies", main]).splitlines() == [os.fsencode(main)]
        for flag in ["-O0", "-O2"]:
            assert b"mutation.rusk:" in invoke(["compile", main, flag, "-o", target], 1)
            assert not target.exists()

    # Returning a copy of x is legal after migrating away from noescape.
    for program, expected in [(seed, b"2\n"), (seed.replace("return y", "return x"), b"1\n")]:
        main.write_text(program)
        invoke(["compile", main, "-o", target])
        assert subprocess.check_output([target], timeout=30) == expected

    original = target.read_bytes()
    for program in ["let = ;", "wt missing;", 'let x:Int="wrong";', 'include "missing.rusk";']:
        main.write_text(program)
        for command in [["compile", "-O0"], ["compile", "-O2"],
                        ["transpile", "--target", "llvm-ir"], ["transpile", "--target", "cpp"]]:
            error = invoke([*command, main, "-o", target], 1)
            assert b"mutation.rusk:" in error and b"internal compiler error" not in error, error
            assert b"panicked" not in error and target.read_bytes() == original


def check_limits(invoke, project):
    source = project / "limits.rusk"
    target = project / "preserved"
    target.write_bytes(b"previous successful output")
    layered = "x"
    for _ in range(25):
        layered = f"({layered})" + "+x" * 300
    for program, reason in [
        ("wt " + "(" * 512 + "1" + ")" * 512 + ";", b"delimiter nesting limit"),
        ("wt " + "1+" * 512 + "1;", b"expression nesting limit"),
        ("wt " + "1**" * 512 + "1;", b"expression nesting limit"),
        ("wt " + "-" * 512 + "1;", b"expression nesting limit"),
        ("wt " + "x??" * 512 + "1;", b"expression nesting limit"),
        ("wt " + "()=>" * 512 + "1;", b"expression nesting limit"),
        ("wt (" + "x=" * 512 + "1);", b"expression nesting limit"),
        ("if true {} else " * 512 + "{}", b"expression nesting limit"),
        ("wt " + "if true {1} else " * 512 + "{2};", b"expression nesting limit"),
        ("wt (" + "1+" * 70 + "1)" + "+1" * 70 + ";", b"expression nesting limit"),
        ("fn f<T>(x:T)->T{return " + layered + ";} wt f(1);", b"expression nesting limit"),
        ("fn f(){" + "wt 1;" * 2400 + "} f();", b"block statement limit"),
        ("let x={" + "wt 1;" * 1025 + "1};", b"block statement limit"),
    ]:
        source.write_text(program)
        for command in [["dependencies"], ["compile", "-O0", "-o", target],
                        ["compile", "-O2", "-o", target], ["transpile", "--target", "cpp", "-o", target]]:
            error = invoke([*command, source], 1)
            assert b"limits.rusk:1:" in error and reason in error, (command, error)
            assert b"panicked" not in error and b"stack overflow" not in error, error
            assert source.read_text() == program
            assert target.read_bytes() == b"previous successful output"

    # Delimiters in literals and comments are tokens of their own.
    for program in [
        'wt "' + "(" * 512 + '"; // ' + "{" * 512,
        "wt " + "(" * 128 + "1" + ")" * 128 + ";",
        "wt " + "1+" * 127 + "1;",
        "fn f(){" + "wt 1;" * 1024 + "} f();",
        "let wide = [" + "1," * 1023 + "1];",
    ]:
        source.write_text(program)
        assert invoke(["dependencies", source]).splitlines() == [os.fsencode(source)]


def verify(rusk, project):
    def invoke(args, code=0, stdout=subprocess.PIPE):
        result = subprocess.run([rusk, *args], cwd=project, stdout=stdout, stderr=subprocess.PIPE,
                                timeout=60)
        if result.returncode != code or (result.stderr if code == 0 else result.stdout):
            raise RuntimeError(f"{args}: expected exit {code}, got {result!r}")
        return result.stdout if code == 0 else result.stderr

    for args, keyword in [
        (["--help"], b"transpile"), (["-h"], b"compile"),
        (["compile", "--help"], b"-O"), (["help", "compile"], b"--output"),
        (["dependencies", "--help"], b"<FILE>"), (["transpile", "-h"], b"--target"),
    ]:
        help_text = invoke(args)
        assert b"Usage:" in help_text and keyword in help_text, (args, help_text)
    assert invoke(["--version"]).strip() == b"rusk 0.2.3"

    for args in [
        [], ["unknown"], ["--compat=0.1", "--version"], ["compile"], ["transpile"], ["dependencies"],
        ["transpile", "missing", "--target", "unknown"], ["transpile", "--target"],
        ["compile", "missing", "--output"], ["compile", "missing", "--unknown"],
        ["compile", "missing", "-O1"], ["compile", "missing", "extra"],
        ["dependencies", "--no-opt"],
        ["dependencies", "missing", "extra"],
    ]:
        error = invoke(args, 2)
        assert b"Usage:" in error or b"--help" in error, (args, error)
    assert not list(project.iterdir()), "argument parsing created files"

    source = project / "-program.rusk"
    source.write_text("let value=3;let alias=value;value+=4;wt value,alias;\n")
    invoke(["compile", "--", source.name])
    executable = project / ("a.exe" if os.name == "nt" else "a.out")
    assert subprocess.check_output([executable], timeout=30) == b"7 3\n"
    for flags in [["-O0"], ["-O2"], ["-O0", "-O2"]]:
        invoke(["compile", *flags, "--output=optimized", "--", source.name])
        assert subprocess.check_output([project / "optimized"], timeout=30) == b"7 3\n"
    for target in ["llvm-ir", "cpp"]:
        expected = invoke(["transpile", "--target", target, "--", source.name])
        assert expected
        invoke(["transpile", "-o", "unused", "--output=with spaces", "--target", "cpp",
                f"--target={target}", "--", source.name])
        assert expected == (project / "with spaces").read_bytes()
        (project / "ordered.rusk").write_bytes(source.read_bytes())
        invoke(["transpile", "ordered.rusk", "--target", target, "-o", "after"])
        expected_ordered = invoke(["transpile", "--target", target, "ordered.rusk"])
        assert expected_ordered == (project / "after").read_bytes()
        assert not (project / "unused").exists()

    include = project / "extra.rusk"
    include.write_text("fn answer() -> Int { return 42; }\n")
    source.write_text('include "extra.rusk"; wt missing;\n')
    assert invoke(["dependencies", "--", source.name]).splitlines() == [
        os.fsencode(source), os.fsencode(include)]
    for mode in ["transpile", "compile"]:
        for text, reason in [("let value:Int; wt value;", b"used before initialization"),
                             ("let x=;", b"syntax error")]:
            source.write_text(text)
            error = invoke([mode, "-o", "with spaces", "--", source.name], 1)
            assert reason in error and b"Usage:" not in error, error
            assert (project / "with spaces").read_bytes() == expected
    for mode in ["compile", "dependencies"]:
        error = invoke([mode, "absent.rusk"], 1)
        assert b"absent.rusk" in error and b"Usage:" not in error, error

    source.write_text("wt 7;")
    for target in ["llvm-ir", "cpp"]:
        error = invoke(["transpile", "--target", target, "--output=no-directory/out", "--", source.name], 1)
        assert b"no-directory/out" in error, error
    if os.name == "posix":
        invalid_name = os.fsdecode(b"source-\xff.rusk")
        (project / invalid_name).write_bytes(source.read_bytes())
        assert invoke(["dependencies", invalid_name]) == os.fsencode(project / invalid_name) + b"\n"
        assert invoke(["transpile", invalid_name])
        invoke(["transpile", invalid_name, os.fsencode("--output=") + b"out-\xff.ll"])
        assert (project / os.fsdecode(b"out-\xff.ll")).stat().st_size > 0
        read_end, write_end = os.pipe()
        os.close(read_end)
        with os.fdopen(write_end, "wb") as closed_pipe:
            error = invoke(["dependencies", "--", source.name], 1, closed_pipe)
            assert b"stdout:" in error and b"panicked" not in error, error
    check_compact_llvm(invoke, project)
    check_reachability(invoke, project)
    check_includes(invoke, project)
    check_format(invoke, project)
    check_format_files(invoke, project)
    check_mutations(invoke, project)
    check_limits(invoke, project)

    # The entry file counts toward the limit.
    for i in range(127):
        (project / f"part{i}.rusk").write_text(f'include "part{i+1}.rusk";')
    (project / "part127.rusk").write_text("wt 1;")
    assert len(invoke(["dependencies", "part0.rusk"]).splitlines()) == 128
    (project / "part127.rusk").write_text('include "part128.rusk";')
    (project / "part128.rusk").write_text("wt 1;")
    for mode in ["dependencies", "transpile"]:
        error = invoke([mode, "part0.rusk"], 1)
        assert b"part127.rusk:1:" in error and b"include nesting limit (128)" in error, error

    # The pinned CLI exercises three nested blocks containing 900 statements each.
    prefix = "{" + "wt 1;" * 900
    source.write_text("fn f(){" + prefix * 3 + "}" * 3 + "} f();")
    invoke(["compile", "--output=wide", "--", source.name])
    assert subprocess.check_output([project / "wide"], timeout=30) == b"1\n" * 2700
    print("native CLI: help, arguments, exit codes, output, dependencies and paths passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rusk", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rusk-native-cli-") as directory:
        verify(args.rusk.resolve(), Path(directory).resolve())
