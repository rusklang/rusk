import os

from ..common import ROOT
from . import algorithms, collections, contest, io_and_control, numeric

GENERATORS = {
    "bigint_arithmetic": numeric.bigint_arithmetic,
    "bit_operations": contest.bit_operations,
    "boolean_input": io_and_control.boolean_input,
    "callback_boundaries": algorithms.callback_boundaries,
    "callback_heap": algorithms.callback_heap,
    "checked_arithmetic": numeric.checked_arithmetic,
    "compress_queries": collections.compress_queries,
    "contains": algorithms.contains,
    "deque_operations": collections.deque_operations,
    "float_decimal": numeric.float_decimal,
    "floor_sum": contest.floor_sum,
    "graph_partitions": algorithms.graph_partitions,
    "grid_bfs": algorithms.grid_bfs,
    "hash_operations": collections.hash_operations,
    "index_timing": collections.index_timing,
    "int128_checked": numeric.int128_checked,
    "integer_extrema_division": numeric.integer_extrema_division,
    "integer_overflow_modes": numeric.integer_overflow_modes,
    "io_integer_boundary": io_and_control.io_integer_boundary,
    "io_integer_edge": io_and_control.io_integer_edge,
    "io_token_boundary": io_and_control.io_token_boundary,
    "iterator_states": algorithms.iterator_states,
    "lazy_range_updates": collections.lazy_range_updates,
    "mex_updates": collections.mex_updates,
    "mixed_input": io_and_control.mixed_input,
    "modular_operations": numeric.modular_operations,
    "modular_power": numeric.modular_power,
    "multiset": collections.multiset,
    "nested_order": algorithms.nested_order,
    "ordered_operations": collections.ordered_operations,
    "ordered_set_operations": collections.ordered_set_operations,
    "permutation": algorithms.permutation,
    "permutation_rows": algorithms.permutation_rows,
    "permutation_steps": algorithms.permutation_steps,
    "persistent_versions": collections.persistent_versions,
    "pinned_sort_search": algorithms.pinned_sort_search,
    "rebind_slots": io_and_control.rebind_slots,
    "rep_bounds": io_and_control.rep_bounds,
    "scalar_math": numeric.scalar_math,
    "scalar_vectors": collections.scalar_vectors,
    "search_callbacks": algorithms.search_callbacks,
    "selection": algorithms.selection,
    "suffix_array": algorithms.suffix_array,
    "suffix_bytes": algorithms.suffix_bytes,
    "token_then_line": io_and_control.token_then_line,
    "two_sat": contest.two_sat,
}


def fixtures(group):
    for output in sorted(group.glob("*.out")):
        stdin = output.with_suffix(".in")
        stderr = output.with_suffix(".err")
        data = stdin.read_bytes() if stdin.exists() else b""
        if group.name == "early_stdin_failure":
            # Exceed pipe capacity so the process exits while its parent is still writing.
            data = b"1 " * 1_000_000
        yield (
            output.stem,
            data,
            1 if stderr.exists() else 0,
            output.read_bytes(),
            stderr.read_bytes().replace(b"@ROOT@/", os.fsencode(ROOT) + b"/") if stderr.exists() else b"",
        )

    if generate := GENERATORS.get(group.name):
        yield from generate(group)
