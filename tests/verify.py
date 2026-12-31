"""Reproduce the Rusk 0.3.2 release checks on Linux."""
import argparse
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from partitions import shard_value
from checks.common import ROOT
from checks.generated import verify_compact, verify_matrix, validate_programs
from checks.legacy_ports import compare_ports
from checks.legacy_examples import regression_groups
from checks.legacy import compare_regressions
from checks.legacy_diagnostics import (
    compare_named_call_diagnostics,
    compare_ambiguous_calls,
    compare_invalid_programs,
    compare_e2e_diagnostics,
    compare_e2e_runtime,
    compare_invalid_arrays,
    compare_numeric_diagnostics,
    compare_hash_key_diagnostics,
    compare_local_function_diagnostics,
    compare_postfix_diagnostics,
    compare_enum_diagnostics,
    compare_loop_diagnostics,
    compare_default_constructor_diagnostic,
    compare_read_diagnostics,
    compare_let_else_diagnostics,
    compare_conditional_diagnostics,
    compare_pattern_diagnostics,
    compare_ordering_diagnostics,
    compare_value_argument_diagnostics,
    compare_type_alias_errors,
)
from checks.legacy_arithmetic import compare_shared_integer_sources
from checks.benchmark import benchmark


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    modes = parser.add_subparsers(dest="mode", required=True)
    sanitizers = modes.add_parser("sanitizers", help="check generated executable memory access and leaks")
    sanitizers.add_argument("--backend", choices=("llvm", "cpp", "crumb"), default="llvm")
    sanitizers.add_argument("--crumb", default=os.getenv("CRUMB") or "crumb",
                            help="Crumb executable for --backend crumb")
    sanitizers.add_argument("--jobs", "-j", type=int, default=1)
    sanitizers.add_argument("--group", action="append", help="run a single sanitizer group (repeatable)")
    compare = modes.add_parser("compare", help="compare migrated examples with Rusk 0.1.1")
    compare.add_argument("reference", type=Path, help="reference checkout with target/release/rusk built")
    compare.add_argument("--group", action="append", help="run a single regression group (repeatable)")
    compact = modes.add_parser("compact", help="verify compact LLVM IR or C++20 metadata, size and execution")
    compact.add_argument("--backend", choices=("llvm", "cpp"), default="cpp")
    compact.add_argument("--group", action="append", help="run a single program group (repeatable)")
    matrix = modes.add_parser("matrix", help="run LLVM and C++20, normal and compact, at -O0 and -O2")
    matrix.add_argument("--group", action="append", help="run a single program group (repeatable)")
    matrix.add_argument("--jobs", type=int, default=min(4, os.cpu_count() or 1))
    for mode in (compare, sanitizers, compact, matrix):
        mode.add_argument("--shard", type=shard_value, metavar="I/N",
                          help="run partition I of N (1-based, after group filtering)")
    bench = modes.add_parser("benchmark", help="measure executable time and peak RSS on large inputs")
    versions = bench.add_mutually_exclusive_group()
    versions.add_argument("--published", action="store_true", help="use the pinned 0.3.0 compiler and sources")
    versions.add_argument("--baseline", type=Path, help="also run a compatible Rusk executable at -O2 on identical sources")
    bench.add_argument("--reference", type=Path, help="also measure original 0.1.1 solutions")
    args = parser.parse_args()
    rusk = args.rusk.resolve()
    baseline = args.baseline.resolve() if getattr(args, "baseline", None) else None
    reference = args.reference.resolve() if getattr(args, "reference", None) else None
    os.chdir(ROOT)
    with TemporaryDirectory(prefix="rusk-verify-") as directory:
        work = Path(directory)
        if args.mode == "compare" and (args.group or (args.shard and args.shard[0] != 1)):
            compare_regressions(rusk, work, reference, args.group, args.shard)
        elif args.mode == "compare":
            compare_regressions(rusk, work, reference, shard=args.shard)
            # Run the ungrouped judge ports and diagnostics once, on shard 1.
            compare_ports(rusk, work, reference)
            compare_ambiguous_calls(rusk, work, reference)
            compare_named_call_diagnostics(rusk, work, reference)
            compare_value_argument_diagnostics(rusk, work, reference)
            compare_type_alias_errors(rusk, work, reference)
            compare_enum_diagnostics(rusk, work, reference)
            compare_pattern_diagnostics(rusk, work, reference)
            compare_loop_diagnostics(rusk, work, reference)
            compare_default_constructor_diagnostic(rusk, work, reference)
            compare_e2e_diagnostics(rusk, work, reference)
            compare_e2e_runtime(rusk, work, reference)
            compare_invalid_arrays(rusk, work, reference)
            compare_numeric_diagnostics(rusk, work, reference)
            compare_read_diagnostics(rusk, work, reference)
            compare_let_else_diagnostics(rusk, work, reference)
            compare_conditional_diagnostics(rusk, work, reference)
            compare_invalid_programs(rusk, work, reference, "e2e", "compile_errors_are_located_and_do_not_write_output", 9)
            compare_invalid_programs(rusk, work, reference, "e2e", "invalid_function_definitions_and_returns_are_located", 19)
            compare_invalid_programs(rusk, work, reference, "e2e", "invalid_repetition_and_method_calls_are_located", 5)
            compare_invalid_programs(rusk, work, reference, "blocks_labels",
                                     "invalid_labels_types_and_escapes_are_located", 15)
            compare_invalid_programs(rusk, work, reference, "tuples", "tuple_diagnostics_are_reported_by_rusk", 13)
            compare_invalid_programs(rusk, work, reference, "callables", "callable_errors_are_rusk_diagnostics", 12)
            compare_hash_key_diagnostics(rusk, work, reference)
            compare_local_function_diagnostics(rusk, work, reference)
            compare_postfix_diagnostics(rusk, work, reference)
            compare_ordering_diagnostics(rusk, work, reference)
            compare_shared_integer_sources(rusk, work, reference)
        elif args.mode == "matrix":
            if args.jobs < 1:
                parser.error("jobs must be positive")
            verify_matrix(rusk, work, args.group, args.shard, args.jobs)
        elif args.mode == "compact":
            verify_compact(rusk, work, args.group, args.shard, args.backend)
        elif args.mode == "sanitizers":
            if args.jobs < 1:
                parser.error("jobs must be positive")
            validate_programs(rusk, work, args.backend, args.group, args.shard, args.crumb, args.jobs)
        else:
            if args.published:
                from release_baseline import PUBLISHED, extract_source, verify_compilers
                verify_compilers(PUBLISHED, rusk)
                extract_source(work / "baseline")
                benchmark(rusk, work, reference, PUBLISHED, work / "baseline")
            else:
                benchmark(rusk, work, reference, baseline)


if __name__ == "__main__":
    main()
