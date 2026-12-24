import json
import os
import re
import subprocess
from .common import CXX, command, execute
from .generated import compare_result
from .legacy_ports import reference_compiler, compile_reference


def compare_compile_failure(rusk, reference_root, source, diagnostic, line=None):
    old = reference_root / "target/release/rusk"
    location = f"{source}:" if line is None else f"{source}:{line}:"
    for compiler, mode, ext in [(old, "compile", ".cpp"), (rusk, "transpile", ".ll")]:
        out = subprocess.run([compiler, mode, source, "-o", source.with_suffix(ext)],
                             capture_output=True, text=True, timeout=30)
        if out.returncode == 0 or diagnostic not in out.stderr or location not in out.stderr:
            raise RuntimeError(f"{compiler}: expected {diagnostic!r} at {location}, got {out.stderr!r}")


def compare_named_call_diagnostics(rusk, work, reference_root):
    declaration = "fn f(x: Int, *, start: Int) -> Int { return x + start; }"
    source = work / "named-call.rusk"
    cases = [
        ("f(1);", "missing required named argument 'start'"),
        ("f(1, stop: 2);", "unknown named argument 'stop'"),
        ("f(1, start: 2, start: 3);", "duplicate named argument 'start'"),
        ("f(start: 2, 1);", "positional argument follows a named argument"),
        ("f(1, 2);", "no matching"),
        ("f(1, x: 2, start: 3);", "unknown named argument 'x'"),
    ]
    for call, message in cases:
        source.write_text(f"{declaration}\n{call}")
        compare_compile_failure(rusk, reference_root, source, message, line=2)
    source.write_text("fn f(x:Int, *, start:Int=0) -> Int {return x+start;}\n"
                      "fn f(x:Int, *, stop:Int=0) -> Int {return x+stop;}\nwt f(1);")
    compare_compile_failure(rusk, reference_root, source, "ambiguous", line=3)
    for program, reason in [
        ("in g(2, 1, weight: true): Graph;", "unknown named argument 'weight'"),
        ("let g = Graph(2); rd g(2, 1, weighted: true, weighted: false);", "duplicate named argument 'weighted'"),
        ("in g(2, weighted: true, 1): Graph;", "positional argument follows a named argument"),
    ]:
        source.write_text(program)
        compare_compile_failure(rusk, reference_root, source, reason, line=1)
    print("named calls: 7 function and 3 input diagnostics checked against Rusk 0.1.1", flush=True)


def compare_ambiguous_calls(rusk, work, reference_root):
    source = work / "ambiguous.rusk"
    cases = [
        ("fn f(a: Int) {} fn f(a: Int) {}", "f(1);", "ambiguous call"),
        ('fn f(a: Int) -> Int {return 1;} fn f(a: Int) -> Str {return "a";}', "let n: Int = f(1);", "ambiguous call"),
        ("fn f<T>(a:T) {} fn f<U>(b:U) {}", "f(1);", "ambiguous generic call"),
        ("fn f<T>(a:T) {} fn f<T>(b:Vec<T>) {}", "f([1]);", "ambiguous generic call"),
        ("fn f<T>(a:T,b:T) {} fn f<T,U>(a:T,b:U) {}", "f(1,2);", "ambiguous generic call"),
        ("fn f()->Int{return 1;} fn f<T>()->T{loop{}}", "let n: Int = f();", "ambiguous call"),
    ]
    for declarations, call, diagnostic in cases:
        source.write_text(f"{declarations}\n{call}\n")
        compare_compile_failure(rusk, reference_root, source, diagnostic, line=2)
    suite = (reference_root / "tests/overloads.rs").read_text()
    source.write_text(suite.split("fn chosen_body_failure_does_not_fall_back", 1)[1]
                      .split('r#"\n', 1)[1].split('"#', 1)[0])
    compare_compile_failure(rusk, reference_root, source, "has no field", line=2)
    print(f"overload diagnostics: {len(cases)} ambiguous calls and a failing selected body checked", flush=True)


def compare_invalid_programs(rusk, work, reference_root, suite_name, function, count, *, accepted=None, reason=None):
    source = work / f"invalid-{suite_name}.rusk"
    old = reference_root / "target/release/rusk"
    suite = (reference_root / f"tests/{suite_name}.rs").read_text()
    body = suite.split(f"fn {function}()", 1)[1].split("#[test]", 1)[0]
    # These pinned Rust arrays use string literals with JSON-compatible escapes.
    literals = body.split("for source in [", 1)[1].split("\n    ] {", 1)[0].strip()
    cases = json.loads("[" + literals.removesuffix(",") + "]")
    if len(cases) != count:
        raise RuntimeError(f"unexpected pinned {suite_name} diagnostic corpus")
    accepted = accepted or {}
    if not set(accepted).issubset(cases):
        raise RuntimeError(f"unexpected migration cases for {function}")
    for case in cases:
        for compiler, mode, text, suffix in [(old, "compile", case, ".cpp"),
                                            (rusk, "transpile", case.replace(":=", "="), ".ll")]:
            if mode == "transpile" and case in accepted:
                probe, expected = accepted[case]
                source.write_text(text + probe)
                binary = source.with_suffix(".bin")
                for flag in ("-O0", "-O2", "cpp"):
                    if flag == "cpp":
                        generated = source.with_suffix(".probe.cpp")
                        command(rusk, "transpile", source, "--target", "cpp", "-o", generated)
                        command(CXX, "-std=c++20", "-O2", generated, "-o", binary)
                    else:
                        command(rusk, "compile", flag, source, "-o", binary)
                    compare_result(f"{function}/{text} ({flag})", execute(binary, b""), (0, expected, b""))
                continue
            artifact = source.with_suffix(suffix)
            source.write_text(text)
            result = subprocess.run([compiler, mode, source, "-o", artifact],
                                    capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or str(source) not in result.stderr or artifact.exists()
                    or (reason and (reason not in result.stderr or f"{source}:1:" not in result.stderr))):
                raise RuntimeError(f"{compiler}: expected located compile failure for {text}: {result.stderr}")
    print(f"{suite_name}::{function}: {len(cases) - len(accepted)} located errors in both versions, "
          f"{len(accepted)} migrated cases checked", flush=True)


def compare_e2e_diagnostics(rusk, work, reference_root):
    check = (rusk, work, reference_root, "e2e")
    compare_invalid_programs(*check, "embedded_assignments_require_an_explicit_group", 9,
                             reason="put parentheses around an assignment used as a value")
    compare_invalid_programs(*check, "control_flow_checks_definite_initialization", 8, accepted={
        "let x:Int; if true { x:=1; } wt x;": ("", b"1\n"),
        "let x:Int; if true { x:=1; } else { wt x; }": (" wt x;", b"1\n"),
        "let x:Int; loop { x:=1; break; } wt x;": ("", b"1\n"),
        "let x:Int; while false {} else { x:=1; } wt x;": ("", b"1\n"),
    })
    compare_invalid_programs(*check, "invalid_copy_initializers_report_rusk_errors", 7, accepted={
        "let x = [];": (" let v: Vec<Int> = x; wt v.len();", b"0\n"),
        "let x:Int; x=1;": (" wt x;", b"1\n"),
    })
    compare_invalid_programs(*check, "prototype_mutation_and_type_errors_are_diagnosed", 4, accepted={
        """let s:="a"; s[0]:='x';""": (" wt s;", b"x\n"),
    })


def compare_e2e_runtime(rusk, work, reference_root):
    compare_runtime_failures(rusk, work, reference_root, "prototype", [
        ("wt Char(128);", "", "character out of ASCII range"),
        ("wt 'a'+100;", "", "character out of ASCII range"),
        ('wt Int("12x");', "", "invalid or out of range integer conversion"),
        ("in a(-1):Vec<Int>;", "", "negative array length"),
        ("wt [9223372036854775807,1,-1].sum();", "", "integer overflow"),
    ])
    # This observer uses the old runtime's weak_ptr ABI, which does not exist
    # in LLVM. Run the actual generated compatibility program as well.
    suite = (reference_root / "tests/e2e.rs").read_text()
    body = suite.split("fn objects_release_when_the_last_owner_leaves_scope()", 1)[1]
    source = work / "observer.rusk"
    source.write_text(body.split('r#"\n', 1)[1].split('"#', 1)[0])
    old = reference_compiler(reference_root)
    cpp = work / "observer.cpp"
    compile_reference(rusk, old, reference_root, source, cpp, "observer")
    program = work / "observer"
    command(CXX, "-std=c++20", "-O2", cpp, "-o", program)
    compare_result("legacy weak_ptr", execute(program, b""), (0, b"0\n1\n0\n1\n0\n0\n0\n0\n", b""))
    print("e2e: 5 located runtime failures and legacy weak_ptr lifetimes checked", flush=True)


def compare_invalid_arrays(rusk, work, reference_root):
    function = "invalid_arrays_are_rejected_by_rusk"
    compare_invalid_programs(rusk, work, reference_root, "e2e", function, 8, accepted={
        "let a := [];": (" let v:Vec<Int> = a; wt v.len();", b"0\n"),
        "let a := [[],[1]];": (" let v:Vec<Vec<Int>> = a; wt v[0].len(), v[1][0];", b"0 1\n"),
    })
    suite = (reference_root / "tests/e2e.rs").read_text()
    body = suite.split(f"fn {function}()", 1)[1].split("#[test]", 1)[0]
    literals = body.split("for source in [")[2].split("\n    ] {", 1)[0].strip()
    cases = json.loads("[" + literals.removesuffix(",") + "]")
    if len(cases) != 6:
        raise RuntimeError("unexpected pinned array bounds corpus")
    compare_runtime_failures(rusk, work, reference_root, function,
                             [(case, "", "array index out of range") for case in cases])
    print("arrays: 6 out-of-range reads and writes checked across all targets", flush=True)


def compare_runtime_failures(rusk, work, reference_root, function, cases):
    old = reference_compiler(reference_root)
    source = work / f"{function}.rusk"
    cpp = source.with_suffix(".cpp")
    program = source.with_suffix(".bin")
    for case, data, reason in cases:
        source.write_text(case)
        compile_reference(rusk, old, reference_root, source, cpp, function)
        for mode in ("legacy", "-O0", "-O2", "cpp"):
            if mode != "legacy":
                source.write_text(case.replace(":=", "="))
            if mode in ("legacy", "cpp"):
                if mode == "cpp":
                    command(rusk, "transpile", source, "--target", "cpp", "-o", cpp)
                command(CXX, "-std=c++20", "-O2", cpp, "-o", program)
            else:
                command(rusk, "compile", mode, source, "-o", program)
            result = execute(program, data.encode())
            if mode != "legacy" and reason == "invalid or out of range integer conversion":
                reason = "invalid integer conversion"
            if (result.returncode != 1 or result.stdout
                    or not re.fullmatch(re.escape(os.fsencode(source)) + rb":1:[0-9]+: " + re.escape(reason.encode()) + rb"\n",
                                        result.stderr)):
                raise RuntimeError(f"{mode}: expected located {reason} for {case}: {result}")


def compare_numeric_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/numeric.rs").read_text()

    def corpus(prefix, count, arity, loop=1):
        body = suite.split("fn " + prefix, 1)[1].split("#[test]", 1)[0]
        literals = body.split(" in [")[loop].split("] {", 1)[0]
        # Each of these pinned loops contains only tuples of string literals.
        values = [json.loads(token) for token in re.findall(r'"(?:[^"\\]|\\.)*"', literals)]
        if len(values) != count * arity:
            raise RuntimeError(f"unexpected pinned {prefix} corpus")
        return [values[i:i+arity] for i in range(0, len(values), arity)]

    source = work / "invalid-number.rusk"
    for case, reason in corpus("int128_invalid_literals", 5, 2):
        native = "trait requirement 'Add<Int128>' not satisfied for Int" if reason == "no matching" else reason
        compare_migrated_diagnostic(rusk, reference_root, source, case, case.replace(":=", "="), reason, native)
    for case, in corpus("invalid_shift_spelling", 4, 1):
        compare_migrated_diagnostic(rusk, reference_root, source, case, case.replace(":=", "="),
                                    "without whitespace", "without whitespace")
    print("numeric: 5 type and literal errors, 4 split shifts checked", flush=True)
    cases = corpus("int128_overflow_input", 11, 3)
    cases.extend((case, "", reason) for case, reason in corpus("invalid_shift_spelling", 5, 2, loop=2))
    compare_runtime_failures(rusk, work, reference_root, "numeric", cases)
    print("numeric: 16 runtime errors checked across all targets", flush=True)


def compare_migrated_diagnostic(rusk, reference_root, source, case, native, message, native_message):
    for compiler, mode, program, suffix, reason in [
        (reference_root / "target/release/rusk", "compile", case, ".cpp", message),
        (rusk, "transpile", native, ".ll", native_message),
    ]:
        source.write_text(program)
        artifact = source.with_suffix(suffix)
        result = subprocess.run([compiler, mode, source, "-o", artifact],
                                capture_output=True, text=True, timeout=30)
        if result.returncode != 1 or f"{source}:1:" not in result.stderr or reason not in result.stderr or artifact.exists():
            raise RuntimeError(f"{compiler}: expected located {reason!r} for {program}: {result.stderr}")


def compare_hash_key_diagnostics(rusk, work, reference_root):
    source = 'struct Key{x:Int;}fn __eq__(a:Key,b:Key)->Bool{return true;}let values:=Set::<Key>();'
    suite = (reference_root / "tests/records.rs").read_text()
    if source not in suite:
        raise RuntimeError("unexpected pinned hash key diagnostic")
    compare_migrated_diagnostic(rusk, reference_root, work / "invalid-key.rusk",
                                source, "struct Key{x:Int;}impl PartialEq for Key{fn eq(self,b:Self)->Bool{return true;}}impl Eq for Key{}let values=Set::<Key>();",
                                "__hash__", "'Hash'")
    print("structural hashing: missing custom hash rejected at container construction", flush=True)


def compare_local_function_diagnostics(rusk, work, reference_root):
    cases = [
        ("fn f(x:Int){} { fn f(x:Str){} f(1); }", "no matching function 'f'", "expects Str, got Int"),
        ("{fn hidden(){} } hidden();", "no matching function 'hidden'", "undefined function 'hidden'"),
        ("fn f(x:Int){} let f:=1; f(2);", "not callable", "not callable"),
        ("fn outer(){fn f(){} return; let f:=1;}", "conflicts with function", "duplicate variable 'f'"),
    ]
    suite = (reference_root / "tests/local_functions.rs").read_text()
    readiness = suite.split("fn capture_readiness_is_checked_through_calls_and_function_values()", 1)[1].split("#[test]", 1)[0]
    captures = re.findall(r'^        "((?:let|[{])[^"]+)",', readiness, re.MULTILINE)
    if len(captures) != 6:
        raise RuntimeError("unexpected pinned local capture corpus")
    for case in captures:
        old = "before initialization" if "let n:Int;" in case else "capture environment"
        new = "before initialization"
        cases.append((case, old, new))
    for case, old, new in cases:
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-local.rusk",
                                    case, case.replace(":=", "="), old, new)
    print(f"local functions: {len(cases)} scope and shadowing errors checked", flush=True)


def compare_postfix_diagnostics(rusk, work, reference_root):
    cases = [
        ("wt (1)(2);", "not callable", "not callable"),
        ("wt ((x:Int)=>x)(true);", "expected Int, found Bool", "expects Int, got Bool"),
        ("let a:=[(x:Int)=>x];wt a[0]();", "argument count mismatch", "expects 1 arguments"),
        ("wt ((x:Int)=>x)(1)(2);", "not callable", "not callable"),
    ]
    for case, old, new in cases:
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-postfix.rusk",
                                    case, case.replace(":=", "="), old, new)
    print(f"postfix calls: {len(cases)} invalid receivers and argument lists checked", flush=True)


def compare_enum_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/enums.rs").read_text()
    body = suite.split("fn invalid_enums_patterns_and_inference_have_source_locations()", 1)[1].split("];", 1)[0]
    cases = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', body)
    if len(cases) != 20:
        raise RuntimeError("unexpected pinned enum diagnostic corpus")
    messages = {
        "argument type mismatch": "invalid enum payload type",
        "argument count mismatch": "wrong number of enum variant arguments",
        "payload count mismatch": "wrong number of enum pattern fields",
        "expected a tuple": "tuple pattern requires a tuple",
        "type mismatch": "match arms must have the same type",
        "another enum": "pattern expects E",
        "cannot infer enum type parameter": "cannot infer enum type arguments",
        "type argument count mismatch": "wrong number of enum type arguments",
        "unknown": "undefined",
    }
    source = work / "invalid-enum.rusk"
    for case, message in cases:
        native = case.replace(":=", "=")
        compare_migrated_diagnostic(rusk, reference_root, source, case, native, message, messages.get(message, message))
    print(f"enums: {len(cases)} diagnostics checked against Rusk 0.1.1", flush=True)


def compare_loop_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/blocks_labels.rs").read_text()
    messages = {"outside a loop": "only allowed inside a loop", "unknown": "undefined variable",
                "__range__": "range end must be Int"}
    for name, count in [
        ("do_while_conditions_have_their_own_scope_and_require_initialization", 5),
        ("do_while_else_requires_a_block_and_has_no_inner_loop_label", 8),
        ("rep_obeys_loop_labels_and_keeps_its_index_local_to_the_body", 3),
        ("rrep_obeys_loop_labels_and_requires_an_index_binding", 4),
    ]:
        body = suite.split(f"fn {name}()", 1)[1].split("for (source, diagnostic) in [", 1)[1].split("] {", 1)[0]
        cases = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', body)
        if len(cases) != count:
            raise RuntimeError(f"unexpected pinned diagnostic corpus for {name}")
        for source, message in cases:
            compare_migrated_diagnostic(rusk, reference_root, work / "invalid-do-while.rusk",
                                        source, source.replace(":=", "="), message, messages.get(message, message))
    body = suite.split("fn rep_and_rrep_with_both_endpoints_follow_existing_loop_control()", 1)[1]
    forms = re.findall(r'"([^"]+)"', body.split("for source in [", 1)[1].split("] {", 1)[0])
    if len(forms) != 2:
        raise RuntimeError("unexpected number of invalid rep/rrep forms")
    for source in forms:
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-rep.rusk",
                                    source, source, "syntax", "syntax")
    print("loops: 22 diagnostics checked against Rusk 0.1.1", flush=True)


def compare_default_constructor_diagnostic(rusk, work, reference_root):
    suite = (reference_root / "tests/conditional_expressions.rs").read_text()
    body = suite.split("fn contextual_constructors_and_values_without_default_constructors()", 1)[1]
    case = re.search(r'Case::new\("([^"]+)"\)\.compile\(\)', body)[1]
    compare_migrated_diagnostic(rusk, reference_root, work / "missing-default.rusk",
                                case, case.replace(":=", "="), "zero-argument constructor",
                                "trait requirement 'Default' not satisfied for 'index' with [Int, Item]")


def compare_legacy_binding_error(rusk, reference_root, source, case, message):
    old = reference_compiler(reference_root)
    source.write_text(case)
    artifact = source.with_suffix(".cpp")
    args = ["compile", source, "-o", artifact]
    expected = subprocess.run([old, *args], capture_output=True, text=True, timeout=30)
    if (expected.returncode != 1 or artifact.exists()
            or message not in expected.stderr or f"{source}:1:" not in expected.stderr):
        raise RuntimeError(f"unexpected {message} binding diagnostic: {expected.stderr}")


def compare_read_diagnostics(rusk, work, reference_root):
    source = work / "invalid-rd.rusk"
    case = "rd missing;"
    compare_migrated_diagnostic(rusk, reference_root, source, case, case,
                                "unknown variable 'missing'", "undefined variable 'missing'")
    compare_legacy_binding_error(rusk, reference_root, source, "fixed let x: Int; rd x; rd x;",
                                 "cannot rebind fixed variable")
    print("rd: undefined target and legacy fixed target checked", flush=True)


def compare_let_else_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/conditional_expressions.rs").read_text()
    body = suite.split("fn let_else_rejects_fallthrough", 1)[1].split("] {", 1)[0]
    cases = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', body)
    if len(cases) != 7:
        raise RuntimeError("unexpected pinned let-else diagnostics")
    for i, (case, message) in enumerate(cases):
        source = work / f"invalid-let-else-{i}.rusk"
        if message not in ("readonly", "fixed"):
            reason = "undefined variable" if message == "unknown" else message
            compare_migrated_diagnostic(rusk, reference_root, source, case, case.replace(":=", "="),
                                        message, reason)
            continue
        # The old binding qualifiers only have their original meaning in 0.1.
        compare_legacy_binding_error(rusk, reference_root, source, case, message)
    print("let-else: 5 scope and control errors and 2 legacy qualifier errors checked", flush=True)


def compare_conditional_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/conditional_expressions.rs").read_text()
    body = suite.split("fn invalid_types_and_uninitialized_paths_report_compile_errors()", 1)[1].split("] {", 1)[0]
    cases = re.findall(r'^\s*"([^"]+)",', body, re.M)
    reasons = [
        ("type mismatch", "branches must have the same type"),
        ("coalesce value", "Option operand"),
        ("__unwrap__", "__unwrap__"),
        ("type mismatch", "incompatible Option fallback"),
        ("None", "cannot infer the element type"),
        ("__setitem__", "IndexSet"),
        ("__setitem__", "IndexSet"),
        ("no input reader", "no input reader"),
        ("one length per array dimension", "requires 2 lengths"),
        ("no input reader", "requires 1 length"),
        ("before initialization", None),
        ("before initialization", "before initialization"),
        ("one length per array dimension", "no input reader"),
        ("before initialization", "before initialization"),
        ("ambiguous call", "ambiguous call"),
        ("type mismatch", "expects Bool"),
    ]
    for i, (case, (old, new)) in enumerate(zip(cases, reasons, strict=True)):
        source = work / f"invalid-conditional-{i}.rusk"
        native = case.replace(":=", "=")
        if "__lt__" in case:
            # Keep testing the non-Bool comparison result after migrating the operator.
            native = native.replace("struct Item", "#[derive(PartialEq)] struct Item").replace(
                "fn __lt__(a:Item,b:Item)->Int{return 1;}",
                "impl PartialOrd for Item{fn partial_cmp(self,b:Self)->Option<Ordering>{return None;}"
                "fn lt(self,b:Self)->Int{return 1;}}",
            )
        if new is not None:
            compare_migrated_diagnostic(rusk, reference_root, source, case, native, old, new)
            continue

        # A literal true in 0.2 excludes the uninitialized else path.
        source.write_text(case)
        cpp = source.with_suffix(".cpp")
        rejected = subprocess.run([reference_root / "target/release/rusk", "compile", source, "-o", cpp],
                                  text=True, capture_output=True, timeout=30)
        if rejected.returncode != 1 or old not in rejected.stderr or f"{source}:1:" not in rejected.stderr or cpp.exists():
            raise RuntimeError(f"expected the pinned definite-initialization error: {rejected.stderr}")
        source.write_text(native)
        program = source.with_suffix(".bin")
        for flag in ("-O0", "-O2", "cpp"):
            if flag == "cpp":
                command(rusk, "transpile", source, "--target", "cpp", "-o", cpp)
                command(CXX, "-std=c++20", "-O2", cpp, "-o", program)
            else:
                command(rusk, "compile", flag, source, "-o", program)
            compare_result(f"literal conditional ({flag})", execute(program, b""), (0, b"1\n", b""))
    print(f"conditional expressions: {len(cases)} pinned cases, including the literal-condition migration", flush=True)


def compare_pattern_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/patterns.rs").read_text()
    body = suite.split("fn invalid_patterns_and_guards_report_source_errors()", 1)[1].split("\n    ] {", 1)[0]
    quoted = r'"(?:[^"\\]|\\.)*"'
    cases = re.findall(rf'\(\s*({quoted}),\s*({quoted}),?\s*\)', body)
    if len(cases) != 24:
        raise RuntimeError("unexpected pinned pattern diagnostic corpus")
    messages = {
        "unknown": "undefined variable",
        "type mismatch": "same type",
        "unknown enum variant": "expected an Option in pattern",
    }
    for program, diagnostic in cases:
        case, message = json.loads(program), json.loads(diagnostic)
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-pattern.rusk",
                                    case, case.replace(":=", "="), message, messages.get(message, message))
    # A product of alternatives exhausts the search budget. The wide record
    # reaches the depth bound without depending on generated tuple helpers.
    subject = ",".join(["true"] * 17)
    pattern = ",".join(["true | false"] * 17)
    fields = "".join(f"x{i}:Bool;" for i in range(257))
    values = ",".join(f"x{i}:true" for i in range(257))
    for program in [
        f"wt match ({subject}){{({pattern})=>1,}};",
        f"struct Row{{{fields}}}wt match Row{{{values}}}{{Row{{x256:true,..}}=>1,_=>0,}};",
    ]:
        message = "pattern analysis limit exceeded"
        compare_migrated_diagnostic(rusk, reference_root, work / "pattern-limit.rusk",
                                    program, program, message, message)
    print(f"patterns: {len(cases)} diagnostics and two analysis limits checked against Rusk 0.1.1", flush=True)


def compare_ordering_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/ordering.rs").read_text()
    body = suite.split("fn missing_invalid_and_ambiguous_ordering_is_diagnosed()", 1)[1].split("] {", 1)[0]
    cases = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', body)
    if len(cases) != 9:
        raise RuntimeError("unexpected pinned ordering diagnostic corpus")
    messages = {
        "no matching function '__cmp__'": "trait requirement 'Ord'",
        "no matching native callable '__cmp__'": "trait requirement 'Ord'",
        "tuple field 0 of type 'Float' has no total order": "trait requirement 'Ord'",
        "cannot be chained": 'syntax error: unexpected "<=>"',
        "expected Ordering": "trait requirement 'PartialOrd'",
        "expected Bool": "trait requirement 'PartialOrd'",
        "ambiguous generic call to '__lt__'": "trait requirement 'PartialOrd'",
    }
    source = work / "invalid-ordering.rusk"
    for case, message in cases:
        for compiler, mode, program, suffix, reason in [
            (reference_root / "target/release/rusk", "compile", case, ".cpp", message),
            (rusk, "transpile", case.replace(":=", "="), ".ll", messages.get(message, message)),
        ]:
            source.write_text(program)
            artifact = source.with_suffix(suffix)
            result = subprocess.run([compiler, mode, source, "-o", artifact],
                                    capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or f"{source}:1:" not in result.stderr
                    or reason not in result.stderr or artifact.exists()):
                raise RuntimeError(f"{compiler}: expected located {reason!r} for {case}: {result.stderr}")
    print(f"ordering: {len(cases)} invalid programs rejected at their source by both compilers", flush=True)


def compare_value_argument_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/value_arguments.rs").read_text()
    body = suite.split("fn invalid_value_arguments_and_writes_fail_before_cpp()", 1)[1].split("] {", 1)[0]
    cases = re.findall(r'^\s*"([^"]+)",$', body, re.M)
    if len(cases) != 9:
        raise RuntimeError("unexpected pinned value-argument diagnostic corpus")
    source = work / "value-argument.rusk"
    for program in cases:
        native = program.replace(":=", "=").replace("let x:S<9223372036854775808>;", "type Bad=S<9223372036854775808>;")
        for compiler, mode, text, extension in [
            (reference_root / "target/release/rusk", "compile", program, ".cpp"),
            (rusk, "transpile", native, ".ll"),
        ]:
            source.write_text(text)
            output = source.with_suffix(extension)
            result = subprocess.run([compiler, mode, source, "-o", output], capture_output=True, text=True, timeout=30)
            if result.returncode != 1 or f"{source}:1:" not in result.stderr or output.exists():
                raise RuntimeError(f"{compiler}: expected a located diagnostic for {text}: {result.stderr}")
    print("value arguments: 9 invalid programs rejected by both compilers", flush=True)


def compare_type_alias_errors(rusk, work, reference_root):
    source = work / "type_alias.rusk"
    cases = [
        ("type A = Vec<B>; type B = A;", "cyclic type alias"),
        ("type A = Missing;", "unknown type 'Missing'"),
        ("type A = Int; let a: A<Str> = 1;", "does not take type arguments"),
        ("type Vec = Int;", "duplicate type"),
        ("{ type A = Int; type A = Str; }", "duplicate type"),
        ("{ struct S {} type S = Int; }", "duplicate type"),
        ("{ type A = Int; } let a: A = 1;", "unknown type 'A'"),
    ]
    for program, diagnostic in cases:
        source.write_text(program)
        compare_compile_failure(rusk, reference_root, source, diagnostic)
    print(f"type aliases: {len(cases)} invalid programs checked against Rusk 0.1.1", flush=True)
