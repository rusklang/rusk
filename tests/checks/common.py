import os
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[2]
CASES = Path("tests/cases")
REFERENCE = "053343c923d511be2cb94cc07d18a0c5c71cb151"
PORTS = {
    "static_range_sum": "verification/library_checker/static_range_sum.test.rusk",
    "binary_search": "verification/aoj/alds1_4_b.test.rusk",
    "coin_change": "verification/aoj/dpl_1_a.test.rusk",
    "modular_power": "examples/algorithms/pow_mod.rusk",
    "longest_common_subsequence": "verification/aoj/alds1_10_c.test.rusk",
    "grid_bfs": "examples/algorithms/grid_bfs.rusk",
}
CLANG = os.getenv("CLANG") or "clang"
CC = os.getenv("CC") or "cc"
CXX = os.getenv("CXX") or "c++"


def command(*args, **kwargs):
    return subprocess.run(args, check=True, timeout=180, **kwargs)


def execute(program, data, **kwargs):
    return subprocess.run(
        [program], input=data, capture_output=True, timeout=30, **kwargs
    )
