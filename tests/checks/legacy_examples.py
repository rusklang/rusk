import ast
import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
from .common import (
    CASES,
    PORTS,
    CXX,
    command,
    execute,
)
from .fixtures import fixtures
from .generated import compare_result
from .legacy_ports import compile_reference
from .legacy_diagnostics import compare_invalid_programs, compare_migrated_diagnostic


def check_assignment_effects(rusk, work, reference_root, old):
    # The first assertion in this pinned test fails on 0.1.1. Exercise each
    # case independently so that it cannot mask regressions in later cases.
    suite = (reference_root / "tests/library_migration.rs").read_text()
    body = suite.split("fn derived_assignment_keeps_unknown_effects_and_propagates_copy_failures()", 1)[1]
    sources = re.findall(r'^\s*"([^"]+)",$', body.split("] {", 1)[0], re.M)
    diagnostics = [None, "cannot prove noescape for parameter 'x'", "cannot modify readonly access"]
    for index, (code, diagnostic) in enumerate(zip(sources, diagnostics, strict=True)):
        source = work / f"assignment-{index}.rusk"
        source.write_text(code)
        for flags in ([], ["--no-opt"]):
            cpp = source.with_suffix(".cpp")
            cpp.unlink(missing_ok=True)
            result = subprocess.run([old, "compile", *flags, source, "-o", cpp],
                                    cwd=reference_root, capture_output=True, text=True, timeout=30)
            if diagnostic is None:
                if result.returncode or not cpp.is_file():
                    raise RuntimeError(f"{old}: expected accepted Row assignment: {result.stderr}")
            elif (not result.returncode or cpp.exists() or diagnostic not in result.stderr
                  or f"{source}:1:" not in result.stderr):
                raise RuntimeError(f"{old}: expected {diagnostic!r}: {result.stderr}")


def access_examples(reference_root, harness):
    """Reproduce the additional code appended by the pinned documentation tests."""
    for page, constant, count, indices in [
        ("bindings", "BINDINGS", 4, range(4)),
        ("access", "ACCESS", 9, (0, 1, 2, 3, 4, 5, 8)),
        ("escape", "ESCAPE", 10, range(10)),
    ]:
        text = (reference_root / f"docs/reference/{page}.md").read_text()
        blocks = re.findall(r"^```(?:rusk|text)\n(.*?)^```$", text, re.M | re.S)
        pattern = (rf"let blocks = examples\({constant}, {count}\);\s+"
                   r"for \(index, suffix, expected\) in (\[.*?\]) \{")
        match = re.search(pattern, harness, re.S)
        if not match:
            raise ValueError(f"missing reference cases for {page}")
        cases = ast.literal_eval(match[1])
        if len(blocks) != count or [i for i, _, _ in cases] != list(indices):
            raise ValueError(f"incorrect reference coverage for {page}")
        for i, suffix, expected in cases:
            yield f"example_{page}_{i + 1:02d}", blocks[i] + "\n" + suffix, expected


def published_examples(reference_root):
    """Match each pinned runnable_examples call to a migrated program and its I/O."""
    harness = (reference_root / "tests/documentation.rs").read_text()
    calls = re.findall(
        r'runnable_examples\(\s*include_str!\("\.\./([^"]+)"\),\s*&(\[.*?\])\s*,?\s*\);',
        harness, re.S,
    )
    examples = {}
    for path, literals in calls:
        document = (reference_root / path).read_text()
        blocks = [part.split("```", 1)[0] for part in document.split("```rusk\n")[1:]]
        # The pinned Rust harness uses plain string pairs with escapes common
        # to Rust and Python. Never evaluate source code from the reference.
        cases = ast.literal_eval(literals)
        if path == "docs/library/extended.md":
            # 053343c added a third block without adding its expected output.
            names = ("example_permutations", "example_value_array", "example_multiset")
            cases.insert(1, ("", "red green\n"))
        else:
            label = Path(path).stem.lower().replace("-", "_")
            if path == "docs/getting-started/index.md":
                label = "getting_started"
            names = [f"example_{label}_{i:02d}" for i in range(1, len(blocks) + 1)]
        for name, block, (data, output) in zip(names, blocks, cases, strict=True):
            if name in examples:
                raise ValueError(f"duplicate example {name} in {path}")
            expected = [(data.encode(), 0, output.encode(), b"")]
            if [case[1:] for case in fixtures(CASES / name)] != expected:
                raise ValueError(f"{name}: fixture differs from {path} in 0.1.1")
            examples[name] = block.replace('include "examples/', f'include "{reference_root}/examples/')
    if len(calls) != 15 or len(examples) != 88:
        raise ValueError(f"incomplete 0.1.1 example coverage: {len(calls)} pages, {len(examples)} examples")
    for name, source, expected in access_examples(reference_root, harness):
        if [case[1:] for case in fixtures(CASES / name)] != [(b"", 0, expected.encode(), b"")]:
            raise ValueError(f"{name}: fixture differs from 0.1.1 documentation test")
        examples[name] = source
    return examples


def regression_groups(examples):
    pinned = {
        "lazy_copy_lifetime": "tests/fixtures/runtime/lazy_copy_lifetime.rusk",
        "lazy_copy_sharing": "tests/fixtures/runtime/lazy_copy_sharing.rusk",
        "tuple_output_lifetime": "tests/fixtures/runtime/tuple_output_lifetime.rusk",
        "tuple_comparison_lifetime": "tests/fixtures/runtime/tuple_comparison_lifetime.rusk",
        "hash_container_copies": "tests/fixtures/runtime/hash_collection_copies.rusk",
        "hash_unit_values": "tests/fixtures/runtime/dictionary_unit_values.rusk",
        "lazy_cached_state": "tests/fixtures/runtime/lazy_iterators.rusk",
        "judge_grl_1_a": "verification/aoj/grl_1_a.test.rusk",
        "judge_dsl_3_a": "verification/aoj/dsl_3_a.test.rusk",
        "judge_dsl_3_a_min_left": "verification/aoj/dsl_3_a_min_left.test.rusk",
        "judge_alds1_4_d": "verification/aoj/alds1_4_d.test.rusk",
        "judge_itp1_4_d_fold": "verification/aoj/itp1_4_d_fold.test.rusk",
        "judge_alds1_2_c": "verification/aoj/alds1_2_c.test.rusk",
        "judge_point_set_range_composite": "verification/library_checker/point_set_range_composite.test.rusk",
        "pattern_pairs": "verification/aoj/itp1_3_c_patterns.test.rusk",
        "pattern_digits": "verification/aoj/itp1_8_b.test.rusk",
        "migrate_copied_recursion": "tests/fixtures/functions/copied_recursion.rusk",
        "migrate_function_families": "tests/fixtures/functions/function_families.rusk",
        "migrate_local_generics": "tests/fixtures/functions/local_generics.rusk",
        "migrate_local_types": "tests/fixtures/functions/local_types.rusk",
        "migrate_native_captures": "tests/fixtures/functions/native_captures.rusk",
        "grid_bfs": PORTS["grid_bfs"],
        "block_chars": "examples/language/blocks_and_labels.rusk",
        "pinned_sort_search": "examples/algorithms/sort_search.rusk",
        "legacy_hash_policies": "tests/fixtures/runtime/hash_key_policies.rusk",
        "cyclic_graph_copy": "tests/fixtures/library/graph_copy.rusk",
        "legacy_numeric_operators": "tests/fixtures/library/numeric_operators.rusk",
        "language_features": "tests/fixtures/language/features.rusk",
        "shared_copy_assignment": "tests/fixtures/library/shared_copy_assignment.rusk",
        "vector_output_lifetime": "tests/fixtures/runtime/vector_output_lifetime.rusk",
        "iterator_state_copies": "tests/fixtures/runtime/iterator_state_copies.rusk",
        "iterator_shared_owners": "tests/fixtures/runtime/iterator_shared_owners.rusk",
        "lazy_assignment_retention": "tests/fixtures/runtime/lazy_assignment_retention.rusk",
        "vector_ordering_lifetime": "tests/fixtures/runtime/vector_ordering_lifetime.rusk",
        "vector_comparison_lifetime": "tests/fixtures/runtime/vector_comparison_lifetime.rusk",
        "hash_collection_operations": "tests/fixtures/runtime/hash_collection_operations.rusk",
        "hash_collection_iterators": "tests/fixtures/runtime/hash_collection_iterators.rusk",
        "boolean_generic_tags": "examples/language/value_arguments.rusk",
        "block_control": "tests/fixtures/language/control_flow.rusk",
        "coalesce_payloads": "tests/fixtures/runtime/coalesce_protocols.rusk",
    }
    shared_cases = ("aggregate_unit_equality", "aggregate_equality_hooks", "output_endings", "overload_duplicates", "overload_rank", "overload_rank_reverse", "overload_repeated", "overload_zero",
                    "contest_helper_errors", "pinned_sum_overflow", "pinned_abs_overflow",
                    "language_features", "hash_collection_iterators", "hash_collection_operations", "shared_copy_assignment", "vector_output_lifetime", "iterator_state_copies", "iterator_shared_owners", "lazy_assignment_retention", "vector_ordering_lifetime", "vector_comparison_lifetime",
                 "function_families", "callback_result", "specialized_functions", "callback_structures", "callback_boundaries",
                 "callback_heap", "assignment_values", "update_hooks", "typed_updates", "minmax_precedence", "minmax_updates", "minmax_payloads", "minmax_evaluation", "block_values", "block_exits", "block_value_control", "unit_values", "iterator_adapters", "iterator_callbacks", "iterator_collections", "iterator_errors", "iterator_states", "stepped_adapters", "callback_order", "key_sort_lifetime", "selection_numeric", "range_values", "range_errors", "hash_protocol", "callback_scan", "callback_errors", "rerooting_states", "record_operators", "counter_mex", "mex_updates", "ordered_set", "multiset", "slices", "slice_errors", "container_sequences", "modint", "group_potentials", "integer_parameters", "modular_operations", "modular_errors", "int128", "int128_checked", "shortest_paths", "tree_queries", "congruences", "spanning_forest", "lazy_segment_tree", "persistent_segment_tree", "algorithms_and_structures", "persistent_versions", "persistent_errors", "packed_segment_tree", "lazy_range_updates", "segment_tree_errors", "fixed_array", "packed_bits", "sequence_errors", "bigint_arithmetic", "bigint_values", "bigint_io", "scalar_conversions", "bigint_errors", "float_values", "float_powers", "numeric_operator_types", "concat_copy", "caller_locations", "compiler_metadata", "float_tokens", "float_decimal", "float_errors", "wide_values",
                 "ordered_dictionary", "ordered_operations", "hash_operations", "hash_collisions", "hash_updates",
                 "mixed_input", "token_then_line", "io_token_boundary", "io_integer_boundary", "io_integer_edge", "read_existing", "block_control",
                 "sequence_iteration", "sequence_iteration_mutation", "boolean_input", "boolean_type_arguments", "boolean_generic_defaults", "boolean_generic_tags", "scalar_vectors", "scalar_constructors", "nested_vectors", "nested_order", "grouped_input", "contains", "do_while", "suffix_array", "lcp_errors", "lcp_int_errors", "rep_control", "option_aggregate", "option_find", "match", "or_patterns", "ordering", "truth_operators", "truth_input", "operator_examples", "tuple_total_order", "tuple_field_order", "order_hook_counts", "enum_tags", "union_find", "rollback_union_find", "rollback_history_copy", "prime_sieve_api", "graph_api", "graph_input", "graph_input_errors", "graph_partitions", "tree_api", "tree_errors", "tree_input", "tuple_iteration_copy", "tuple_binding_copy", "tuple_assignments", "custom_tuple_readers", "tuple_input_errors", "potential_union_find", "value_arrays", "type_aliases", "ref_migration", "rebind_slots", "ordered_extrema", "integer_extrema_division", "let_else", "pattern_scope_migration", "explicit_copy", "string_literal_bytes", "option_guards", "option_patterns", "option_values", "coalesce_protocols", "coalesce_payloads", "generic_records", "generic_record_tags", "generic_record_layouts", "range_sum_trees", "range_sum_queries", "range_sum_tree_errors", "rectangle_snapshots", "rectangle_updates", "rectangle_errors", "rectangle_fields", "compress_api", "compress_order", "compress_errors", "compress_queries", "deque_api", "deque_operations", "deque_errors", "deque_versions", "contest_tables", "coalesce_hook_error", "option_input", "option_unwrap_error", "labeled_loops", "rep_bounds", "rep_step_error", "standard_functions", "standard_algorithms", "algorithm_preconditions", "standard_sum", "selection", "selection_errors", "numeric_sequences", "overloads", "named_arguments", "named_overloads", "named_standard_arguments", "named_input", "graph_input_rebinding", "named_enumerate", "generic_functions", "generic_order", "permutation", "permutation_cursor", "permutation_cursor_state", "permutation_cursor_errors", "permutation_rows", "iterator_protocol", "scalar_math")
    source_pairs = sorted(path.parent.parent.name for path in CASES.glob("*/v0.1/main.rusk"))
    return pinned, list(dict.fromkeys((*shared_cases, *pinned, *source_pairs, *examples)))


def check_sequence_rejections(rusk, work, reference_root):
    """Distinguish old alias violations from read-only operations in Rusk 0.2.0."""
    suite = (reference_root / "tests/standard_expansion.rs").read_text()

    def rows(test):
        body = suite.split(f"fn {test}()", 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
        return ast.literal_eval("[" + body + "]")

    reads = rows("readonly_and_value_reads_cannot_silently_mutate_copies")
    mutations = rows("mutation_during_lazy_iteration_and_callbacks_is_detected")
    if (len(reads), len(mutations)) != (8, 5):
        raise ValueError("expected eight access and five mutation cases")
    errors = [
        (reads[0], "undefined function 'IntArray'"),
        (reads[5], "ReadonlySlice"),
        (reads[6], "ReadonlySlice"),
        (reads[7].replace("Array", "StaticArray"), "expected StaticArray<Int, 3>, got StaticArray<Int, 2>"),
        *((mutations[i][0].replace("IntArray([1,2])", "[1,2]"), "captured variable 'a' is read-only") for i in (0, 3, 4)),
    ]
    source, output = work / "sequence.rusk", work / "sequence.out"
    for code, message in errors:
        source.write_text(code.replace(":=", "="))
        for backend in ("llvm-ir", "cpp"):
            result = subprocess.run([rusk, "transpile", source, "--target", backend, "-o", output],
                                    capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or message not in result.stderr or output.exists()
                    or f"{source}:1:" not in result.stderr):
                raise RuntimeError(f"{backend}: expected {message!r} for {code}: {result}")


def check_removed_multiset_erase(rusk, old, work):
    # MultiSet exposes erase_one and erase_all. Only OrderedSet has erase.
    source = work / "removed.rusk"
    for driver, binding, diagnostic in [
        ([old, "compile"], ":=", "no matching function 'erase'"),
        ([old, "compile", "--no-opt"], ":=", "no matching function 'erase'"),
        ([rusk, "transpile"], "=", "no matching overload of 'erase'"),
        ([rusk, "transpile", "--target", "cpp"], "=", "no matching overload of 'erase'"),
    ]:
        source.write_text(f"let m {binding} MultiSet::<Int>();m.erase(1);")
        target = work / "removed.out"
        result = subprocess.run([*driver, source, "-o", target], capture_output=True, text=True, timeout=30)
        if result.returncode != 1 or diagnostic not in result.stderr or target.exists():
            raise RuntimeError(f"{driver}: expected MultiSet.erase rejection, got {result}")


def check_old_compact(rusk, old, root, original, group, legacy_cases, work):
    # Two pinned tests check optimized C++ spelling even with --no-opt.
    # Exercise all their programs in both modes independently of those checks.
    cpp = work / "old-compact.cpp"
    binary = work / "old-compact"
    for extra in ([], ["--no-opt"]):
        args = ["compile", original, "--compact", *extra, "-o"]
        command(old, *args, cpp, cwd=root)
        command(CXX, "-std=c++20", "-O2", cpp, "-o", binary)
        for name, data, status, output, error in fixtures(group):
            expected = legacy_cases.get(name, (status, output, error))
            compare_result(f"{group}/{name} (0.1 compact {extra})", execute(binary, data), expected)


def check_binding_contracts(rusk, work, reference_root, old):
    """0.1 distinguishes rebinding from updating an object, including in IR dumps."""
    source = work / "binding.rusk"

    def compare(text, stage, errors=()):
        source.write_text(text)
        with TemporaryDirectory(dir=work) as tmp:
            output = Path(tmp) / "binding.out"
            result = subprocess.run([old, "compile", "--emit", stage, source, "-o", output],
                                    cwd=reference_root, capture_output=True, timeout=30)
            if (result.returncode != int(bool(errors)) or output.exists() == bool(errors)
                    or any(msg.encode() not in result.stderr for msg in errors)):
                raise RuntimeError(f"{stage}: {text}: {result}")
            return None if errors else output.read_bytes()

    for stage in ("ast", "hir", "lir"):
        dump = compare("fixed let x:=1;rebindable let y:=x;y:=2;wt x,y;", stage)
        if (b"Fixed" not in dump or b"Rebindable" not in dump
                or (stage != "ast" and b"AnnotateBinding" not in dump)):
            raise RuntimeError(f"{stage}: missing binding annotations")
    for stage in ("hir", "lir", "cpp"):
        compare("fixed let x: Int;\nif true {x := 1;}\nx := 2;\n", stage,
                (f"{source}:3:", f"{source}:1:", "binding declared here", "fixed modifier is here"))

    suite = (reference_root / "tests/bindings.rs").read_text()
    for prefix, count in (("initialized_fixed_bindings", 9), ("conditional_initialization", 8)):
        body = suite.split("fn " + prefix, 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
        cases = ast.literal_eval("[" + body + "]")
        if len(cases) != count:
            raise ValueError(f"unexpected pinned {prefix} case count")
        for case in cases:
            compare(case, "cpp", (f"{source}:1:", "cannot rebind fixed variable"))
    for modifiers, reason in (("fixed fixed", "duplicate"), ("rebindable rebindable", "duplicate"),
                              ("fixed rebindable", "conflicting"), ("rebindable fixed", "conflicting")):
        compare(f"{modifiers} let x:=1;", "cpp", (f"{source}:1:", reason + " binding modifier"))
    compare("fn f(fixed x:Int){}fn f(rebindable x:Int){}f(1);", "cpp", ("ambiguous call",))


def check_captured_set_update(rusk, work):
    # In 0.1 the callback mutates the iterated set and invalidates its cursor.
    # A 0.2 capture cannot be passed as a mutable ref. Use an explicit loop.
    source = work / "captured-set.rusk"
    source.write_text("let s=Set::<Int>();s.insert(1);wt s.map((x:Int)=>s.insert(2)).to_vec();")
    for backend in ("llvm-ir", "cpp"):
        output = work / "captured-set.out"
        result = subprocess.run([rusk, "transpile", source, "--target", backend, "-o", output],
                                capture_output=True, text=True, timeout=30)
        if (result.returncode != 1 or output.exists() or f"{source}:1:" not in result.stderr
                or "argument 1 of 'insert' must be a variable for a 'ref' parameter" not in result.stderr):
            raise RuntimeError(f"{backend}: expected captured set mutation rejection: {result}")


def check_minmax_rejections(rusk, work, reference_root):
    suite = (reference_root / "tests/minmax.rs").read_text()
    body = suite.split("fn invalid_operands_targets", 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
    cases = ast.literal_eval("[" + body + "]")
    messages = ["trait requirement 'Min<Str>' not satisfied for Int", "before initialization", 'unexpected "<?="',
                "trait requirement 'PartialOrd'", "trait requirement 'PartialOrd'"]
    for (case, message), native in zip(cases, messages, strict=True):
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-minmax.rusk",
                                    case, case.replace(":=", "="), message, native)


def check_generic_specializations(rusk, work, reference_root, old):
    compare_invalid_programs(rusk, work, reference_root, "generics",
                             "generic_specialization_failures_have_source_context", 12)
    source = work / "bad-specialization.rusk"
    missing = "fn bad<T>(value:T)->Int { return value.missing; }"
    output = work / "bad-specialization.out"
    # Unknown fields are now rejected even when no specialization exists.
    # Keep a separate late failure to exercise both locations on each backend.
    for driver in ([old, "compile"], [rusk, "transpile"], [rusk, "transpile", "--target", "cpp"]):
        if driver[0] == old:
            source.write_text(missing + "\nwt bad(1);")
        else:
            source.write_text(missing)
            early = subprocess.run([*driver, source, "-o", output], capture_output=True, text=True, timeout=30)
            if (early.returncode != 1 or output.exists()
                    or f"{source}:1:40: T has no field 'missing'" not in early.stderr):
                raise RuntimeError(f"{driver}: missing definition context: {early}")
            source.write_text("fn bad<F:Callable>(f:F)->Int { return f(1); }\n"
                              "fn takes_str(x:Str)->Int{return 1;} wt bad(takes_str);")
        result = subprocess.run([*driver, source, "-o", output], capture_output=True, text=True, timeout=30)
        if (result.returncode != 1 or output.exists() or "while instantiating" not in result.stderr
                or not all(f"{source}:{line}:" in result.stderr for line in (1, 2))):
            raise RuntimeError(f"{driver}: missing specialization context: {result}")


def check_value_signature(rusk, work, old):
    source = work / "value-signature.rusk"
    original = (CASES / "value_signature/v0.1/main.rusk").read_bytes()
    for compiler in (old, rusk):
        source.write_bytes(original)
        formatted = command(compiler, "fmt", source, capture_output=True).stdout
        if b"Slots<T, N: Int, B: Bool>" not in formatted or b"offset::<-7>" not in formatted:
            raise RuntimeError(f"{compiler}: incorrect value arguments in {formatted!r}")
        source.write_bytes(formatted)
        info = json.loads(command(compiler, "doc", "--file", source, "--json", capture_output=True).stdout)
        slots = [entry for entry in info["entries"] if entry["name"] == "Slots"]
        if len(slots) != 1 or slots[0]["type_parameters"] != ["T", "N: Int", "B: Bool"]:
            raise RuntimeError(f"{compiler}: incorrect value parameter metadata: {slots}")


def check_local_declarations(rusk, work, reference_root, old):
    source = work / "local-declarations.rusk"
    suite = (reference_root / "tests/local_functions.rs").read_text()
    body = suite.split("fn unreachable_capture_initializers", 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
    cases = ast.literal_eval("[" + body + "]")
    if len(cases) != 5:
        raise ValueError("unexpected unreachable capture corpus")
    for case in cases:
        native = case.replace(":=", "=").replace("<T>(x:T)", "(x:Int)")
        compare_migrated_diagnostic(rusk, reference_root, source, case, native,
                                    "used before initialization", "used before initialization: 'n'")
    for case, before, after in [
        ("{fn f(x:Int){} fn f(x:Int){} f(1);}", "ambiguous call", "duplicate local function 'f'"),
        ("{fn f(){} let f:=1;}", "conflicts with function", "duplicate variable 'f'"),
        ("fn outer(f:Int){fn f(){} }", "conflicts with variable", "conflicts with variable"),
        ("{fn unused(){wt missing;} }", "unknown variable", "undefined variable 'missing'"),
    ]:
        compare_migrated_diagnostic(rusk, reference_root, source, case, case.replace(":=", "="), before, after)

    # The old overload set was legal until called. Rusk 0.2.0 diagnoses it at declaration.
    source.write_text("{fn f(x:Int){} fn f(x:Int){} } wt 1;")
    cpp = work / "unused-overload.cpp"
    compile_reference(rusk, old, reference_root, source, cpp, "unused local overload")
    program = work / "unused-overload"
    command(CXX, "-std=c++20", cpp, "-o", program)
    compare_result("unused local overload", execute(program, b""), (0, b"1\n", b""))
    result = subprocess.run([rusk, "transpile", source, "-o", program.with_suffix(".ll")],
                            capture_output=True, text=True, timeout=30)
    if result.returncode != 1 or "duplicate local function 'f'" not in result.stderr:
        raise RuntimeError(f"expected duplicate local function: {result}")


def check_callback_errors(rusk, work, reference_root):
    suite = (reference_root / "tests/higher_order.rs").read_text()
    body = suite.split("fn mutation_and_invalid_callback_signatures_fail_safely()", 1)[1].split("#[test]", 1)[0]
    mutations, signatures = [
        ast.literal_eval("[" + rows + "]")
        for rows in re.findall(r"for source in \[(.*?)\] \{", body, re.S)
    ]
    if len(mutations) != 3 or len(signatures) != 4:
        raise ValueError("unexpected pinned callback corpus")
    # Mutating a captured input used to fail when the iterator noticed a
    # structural change. The new compiler rejects the write during lowering.
    cases = [(code, [(column, "captured variable 'a' is read-only")])
             for code, column in zip(mutations, [26, 27, 28], strict=True)]
    # Report a signature mismatch on the lambda in the user's source, with
    # the call as context, even when the callback is invoked by the library.
    callbacks = [
        ("map", 12, "Int", "Str"),
        ("any", 12, "Bool", "Int"),
        ("first_true", 19, "Bool", "Int"),
        ("fold", 15, "Int", "Bool"),
    ]
    for code, (name, column, expected, actual) in zip(signatures, callbacks, strict=True):
        cases.append((code, [
            (column, f"callback for '{name}' expects {expected}, got {actual}"),
            (4, f"while instantiating '{name}'"),
        ]))
    cases.extend([
        ("fn choose(x:Int){}fn choose(x:Int){}let operation:=choose;operation(0);",
         [(58, "ambiguous call to 'choose'")]),
        ("{let n:=0;let operation:=next;fn next(value:Int)->Int{return n;}operation(0);}",
         [(24, "variable used before initialization: 'next'")]),
        ("fn apply<F:Callable,R>(f:F,x:Int)->R{return f(x);}fn select<T>(x:T)->Int{return 1;}"
         'fn select<T>(x:T)->Str{return "a";}let result:Int=apply(select,0);',
         [(45, "ambiguous generic call to 'select'"), (134, "while instantiating 'apply'")]),
    ])
    source, output = work / "callback.rusk", work / "callback.out"
    for code, diagnostics in cases:
        source.write_text(code.replace(":=", "="))
        stderr = "".join(f"{source}:1:{column}: {message}\n" for column, message in diagnostics)
        for backend in ("llvm-ir", "cpp"):
            result = subprocess.run([rusk, "transpile", source, "--target", backend, "-o", output],
                                    capture_output=True, text=True, timeout=30)
            if result.returncode != 1 or result.stdout or output.exists() or result.stderr != stderr:
                raise RuntimeError(f"{backend}: expected {stderr!r} for {code}: {result}")


def check_grammar_boundaries(rusk, old, work):
    source = work / "invalid-grammar.rusk"
    for code in [
        "wt [1,2,];", "fn f(x:Int){}f(1,);", "fn f(x:Int,){}", "fn f<T,>(){}",
        "fn f<T>(){}f::<Int,>();", "let x:(Int,Int,):=(1,2);", "wt (1,);", "wt ();",
        "for (a,b,) in [(1,2)] {wt a,b;}", "wt (1,2),;", "wt 0xFF;", "wt 1_000;",
        "let 名前:=1;", "/* block */ wt 1;", "let x:=1;x++;", "let x:=1;x--;",
        "loop{break 42;}", "outer:{break outer;}",
    ]:
        for compiler, mode, program in [(old, "compile", code), (rusk, "transpile", code.replace(":=", "="))]:
            source.write_text(program)
            output = work / "unexpected-output"
            result = subprocess.run([compiler, mode, source, "-o", output], capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or output.exists() or str(source) not in result.stderr
                    or "syntax error" not in result.stderr):
                raise RuntimeError(f"{compiler}: expected syntax error for {program}: {result.stderr}")


def check_type_operations(rusk, reference_root, work):
    # Keep the pinned rejections and execute the newly valid programs.
    old = reference_root / "target/release/rusk"
    for name, code, reason, expected in [
        ("unit-equality", "wt {}=={};", "__eq__", b"Yes\n"),
        ("option-unit-equality", "wt Some({})==Some({});", "__eq__", b"Yes\n"),
        ("vec-slice", "let x:=[1];wt x[0..1];", "__getitem__", b"1\n"),
    ]:
        source = work / f"{name}.rusk"
        source.write_text(code)
        artifact = source.with_suffix(".cpp")
        result = subprocess.run([old, "compile", source, "-o", artifact],
                                text=True, capture_output=True, timeout=30)
        if (result.returncode != 1 or f"{source}:1:" not in result.stderr
                or reason not in result.stderr or artifact.exists()):
            raise RuntimeError(f"expected old {reason} diagnostic for {code}: {result.stderr}")
        source.write_text(code.replace(":=", "="))
        program = work / name
        command(rusk, "compile", source, "-o", program)
        compare_result(str(source), execute(program, b""), (0, expected, b""))
    for code, old_message, message in [
        ('wt "あ";', "ASCII", "ASCII"),
        ("wt 1+2.0;", "__add__", "trait requirement 'Add<Float>' not satisfied for Int"),
        ("let x:=None;", "None", "cannot infer"),
        ("wt 1<=>2<=>3;", "cannot be chained", "syntax error"),
        ("wt 1..2..3;", "cannot be chained", "syntax error"),
        ("in x:Vec<Int>;", "array input requires", "array input requires"),
        *((f"in x:{t};", "no input reader", "no input reader") for t in ("Unit", "Option<Int>")),
        *((f"if {x} {{}}", "__bool__", "no truth conversion") for x in ("1.0", "(1,2)", "{}")),
        *((f"wt {x};", "__write__", "no output writer")
          for x in ("Some(1)", "Dict::<Int,Int>()", "Set::<Int>()", "{}")),
        *((f"wt {x}=={x};", "__eq__", "trait requirement 'PartialEq' not satisfied")
          for x in ("Dict::<Int,Int>()", "Set::<Int>()", "Some(Set::<Int>())")),
        ("struct R{d:Dict<Int,Int>;}let v:=R{d:Dict::<Int,Int>()};wt v==v;", "__eq__", "trait requirement 'PartialEq' not satisfied"),
        ("let s:=Set::<Int>();wt s!=s;", "__ne__", "trait requirement 'PartialEq' not satisfied"),
    ]:
        compare_migrated_diagnostic(rusk, reference_root, work / "type-operation.rusk",
                                    code, code.replace(":=", "="), old_message, message)
