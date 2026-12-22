import ast
import os
import re
from partitions import select
from .common import (
    CASES,
    CXX,
    command,
    execute,
)
from .fixtures import fixtures
from .generated import compare_result
from .legacy_ports import reference_compiler, compile_reference
from .legacy_examples import (
    check_assignment_effects,
    published_examples,
    regression_groups,
    check_sequence_rejections,
    check_removed_multiset_erase,
    check_old_compact,
    check_binding_contracts,
    check_captured_set_update,
    check_minmax_rejections,
    check_generic_specializations,
    check_value_signature,
    check_local_declarations,
    check_callback_errors,
    check_grammar_boundaries,
    check_type_operations,
)
from .legacy_diagnostics import compare_migrated_diagnostic


def compare_regressions(rusk, work, reference_root, groups=None, shard=None):
    old = reference_compiler(reference_root)
    examples = published_examples(reference_root)
    pinned, available = regression_groups(examples)
    selected = select(groups or available, shard)
    if "tuple_trailing_commas" in selected:
        check_grammar_boundaries(rusk, old, work)
    if "aggregate_equality_hooks" in selected:
        check_type_operations(rusk, reference_root, work)
    if "lazy_token" in selected:
        compare_migrated_diagnostic(
            rusk, reference_root, work / "unit-result.rusk",
            "let unused:=[1].map((x:Int)=>{});", "let unused=[1].map((x:Int)=>{});",
            "native nonunit reference", "no matching overload of 'map'")
    if "hash_token" in selected:
        compare_migrated_diagnostic(
            rusk, reference_root, work / "unit-key.rusk",
            "let unused:Dict<Unit,Int>;", "#[derive(Eq)] struct Key{} let unused=Dict::<Key,Int>();",
            "__hash__", "'Hash'")
    if "tuple_writers" in selected:
        source = "struct NoWriter{value:Int;}wt (1,NoWriter{value:2});"
        compare_migrated_diagnostic(rusk, reference_root, work / "tuple-write.rusk",
                                    source, source, "__write__", "no output writer for NoWriter")
    if "tuple_overloads" in selected:
        for name, hook, old_message, message in [
            ("NoOrder", "", "no matching native callable '__lt__'", "trait requirement 'PartialOrd'"),
            ("WrongOrder", "fn __lt__(a:WrongOrder,b:WrongOrder)->Int{return 1;}",
             "type mismatch", "trait requirement 'PartialOrd'"),
        ]:
            source = f"struct {name}{{value:Int;}}{hook}wt (1,{name}{{value:2}})<(1,{name}{{value:3}});"
            compare_migrated_diagnostic(rusk, reference_root, work / "tuple-order.rusk",
                                        source, source, old_message, message)
    if "hash_constructor_overloads" in selected:
        for case, message in [
            ("struct Dict{value:Int;}", "duplicate type 'Dict'"),
            ("enum Set{Empty}", "duplicate type 'Set'"),
            ('extern type<K,V> Dict{cpp_name:"std::int64_t",}', "syntax error"),
        ]:
            compare_migrated_diagnostic(rusk, reference_root, work / "duplicate-hash.rusk",
                                        case, case, "duplicate type", message)
    if "record_recursive_types" in selected:
        compare_migrated_diagnostic(
            rusk, reference_root, work / "bad-copy.rusk",
            "struct Item{value:Int;}fn __copy__(x:Item)->Int{return 1;}let b=Item{value:2};",
            "struct Item{value:Int;}impl Copy for Item {fn copy(self)->Self{return 1;}}let b=copy(Item{value:2});",
            "type mismatch", "return expects Item, got Int")
        declarations = work / "recursive.rusk"
        declarations.write_text("struct Direct{next:Direct;}enum Endless{Again(Endless)}"
                                "{struct Local{next:Local;}}struct A{next:B;}struct B{next:A;}")
        command(old, "compile", declarations, "-o", work / "old-recursive.cpp", cwd=reference_root)
        command(rusk, "transpile", declarations, "-o", work / "recursive.ll")
    if "family_lazy" in selected:
        check_callback_errors(rusk, work, reference_root)
    if "named_local_scope" in selected:
        check_local_declarations(rusk, work, reference_root, old)
    if "local_generic_forward" in selected:
        suite = (reference_root / "tests/local_generics.rs").read_text()
        body = suite.split("fn generic_capture_readiness", 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
        cases = ast.literal_eval("[" + body + "]")
        if len(cases) != 3:
            raise ValueError("unexpected local generic capture corpus")
        for case in cases:
            # The three calls specialize T to Int. Keep the captured local
            # function in place to test its declaration point in Rusk 0.2.0.
            native = case.replace(":=", "=").replace("<T>(x:T)", "(x:Int)")
            compare_migrated_diagnostic(rusk, reference_root, work / "generic-capture.rusk",
                                        case, native, "capture environment", "before initialization")
    if "generic_identity" in selected:
        check_generic_specializations(rusk, work, reference_root, old)
    if "value_signature" in selected:
        check_value_signature(rusk, work, old)
    if "collection_changes" in selected:
        check_captured_set_update(rusk, work)
    if "binding_disjoint" in selected:
        check_binding_contracts(rusk, work, reference_root, old)
    if "min_string_update" in selected:
        check_minmax_rejections(rusk, work, reference_root)
    if "packed_mapping" in selected:
        check_sequence_rejections(rusk, work, reference_root)
    if "union_container_api" in selected:
        check_removed_multiset_erase(rusk, old, work)
    if "assignment_parameter_modes" in selected:
        check_assignment_effects(rusk, work, reference_root, old)
    source_cpp = work / "io.cpp"
    programs = [work / name for name in ("io-old", "io-llvm-o0", "io-llvm-o2", "io-cpp")]
    total = 0
    if groups and (unknown := set(groups).difference(available)):
        raise ValueError(f"unknown regression groups: {', '.join(sorted(unknown))}")
    for name in selected:
        group = CASES / name
        source = group / "main.rusk"
        original = reference_root / pinned[name] if name in pinned else source.resolve()
        if (legacy_source := group / "v0.1/main.rusk").is_file():
            original = legacy_source.resolve()
        if name in examples:
            original = work / (name + ".rusk")
            original.write_text(examples[name])
        if name in ("generic_order", "permutation", "scalar_math"):
            # Rusk 0.1.1 loads these standard functions implicitly.
            original = work / (name + ".rusk")
            include, body = source.read_text().split("\n", 1)
            assert include.startswith('include "../../../lib/algorithms/')
            original.write_text("\n" + body)
        compile_reference(rusk, old, reference_root, original, source_cpp, name)
        command(CXX, "-std=c++20", "-O2", source_cpp, "-o", programs[0])
        for flag, program in zip(("-O0", "-O2"), programs[1:3]):
            command(rusk, "compile", flag, source, "-o", program)
        command(rusk, "transpile", source, "--target", "cpp", "-o", source_cpp)
        if name == "record_recursive_types":
            forwards = re.findall(r"^struct Record[0-9]+;$", source_cpp.read_text(), re.M)
            if not forwards or len(forwards) != len(set(forwards)):
                raise RuntimeError(f"missing or duplicate forward declarations: {forwards}")
        command(CXX, "-std=c++20", "-O2", source_cpp, "-o", programs[3])
        if name == "format_control":
            formatted = work / "formatted.rusk"
            formatted.write_bytes(source.read_bytes())
            command(rusk, "fmt", "--write", formatted)
            command(rusk, "fmt", "--check", formatted)
            if formatted.read_bytes() == source.read_bytes():
                raise RuntimeError("formatter did not change the compact test program")
            for flag, before in zip(("-O0", "-O2"), programs[1:3]):
                after = work / "formatted"
                command(rusk, "compile", flag, formatted, "-o", after)
                expected = execute(before, b"")
                compare_result(f"{name} after fmt ({flag})", execute(after, b""),
                               (expected.returncode, expected.stdout, expected.stderr))
        # A group can record an intentional language change with 0.1-specific expectations.
        legacy_cases = {
            case: (status, output, error.replace(b"@SOURCE@", os.fsencode(original)))
            for case, _, status, output, error in fixtures(group / "v0.1")
        }
        if name in examples or name.startswith(("opt_", "binding_", "local_generic_", "named_local_", "family_")) or name in {
            "tuple_trailing_commas", "aggregate_unit_equality", "aggregate_equality_hooks", "reference_inference",
            "expression_snapshots", "operator_binding_order", "index_hooks",
            "option_generic_read", "option_unit_absent", "option_int_absent", "lazy_user_cursor",
            "aggregate_handle", "enum_owner_release", "enum_payload_detach", "enum_payload_snapshot",
            "hash_token", "hash_vector_detach", "lazy_copy_lifetime", "lazy_copy_sharing", "lazy_token",
            "option_unit_retention", "vector_score_copy", "vector_unit_copy", "iterator_shared_owners",
            "lazy_assignment_retention",
            "tuple_output_lifetime", "tuple_comparison_lifetime", "tuple_writers", "tuple_overloads", "tuple_nested_output",
            "enum_default_constructor", "record_recursive_types", "record_copy_dispatch", "hash_unit_values",
            "hash_constructor_overloads", "hash_container_copies", "hash_default_order", "lazy_cached_state",
            "shared_copy_assignment", "iterator_state_copies", "hash_collection_operations",
        }:
            unoptimized = work / "old-no-opt"
            command(old, "compile", "--no-opt", original, "-o", source_cpp, cwd=reference_root)
            command(CXX, "-std=c++20", "-O2", source_cpp, "-o", unoptimized)
            for case, data, status, output, error in fixtures(group):
                compare_result(f"{name}/{case} (0.1 --no-opt)", execute(unoptimized, data),
                               legacy_cases.get(case, (status, output, error)))
        if name.startswith("compact_") or name in ("opt_forward_ranges", "opt_mutable", "opt_local_record"):
            check_old_compact(rusk, old, reference_root, original, group, legacy_cases, work)
        for case, data, status, output, error in fixtures(group):
            for program in programs:
                result = execute(program, data)
                expected_error = error
                if program == programs[0] and status:
                    # The old compiler receives an absolute source path; its EOF wording also differs.
                    expected_error = error.replace(str(source).encode(), str(original).encode(), 1)
                    expected_error = expected_error.replace(b": unexpected EOF\n", b": unexpected end of input\n")
                expected = (status, output, expected_error)
                if program == programs[0]:
                    expected = legacy_cases.get(case, expected)
                compare_result(f"{name}/{case} ({program.name})", result, expected)
            total += 1
    print(f"legacy input and control-flow regressions: {total} cases checked with Rusk 0.1.1, LLVM -O0/-O2 and C++20", flush=True)
