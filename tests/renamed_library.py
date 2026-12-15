"""Compile standard algorithms as user functions with unrelated names."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "tests/renamed_library"
NAMES = {
    "first_true": "boundary_search",
    "all": "every_item", "any": "some_item", "fold": "reduce_items",
    "scan": "prefixes", "to_vec": "collect_items",
    "int_merge_sort": "combine_runs", "int_bisect": "locate",
    "sort_by_comp": "order_items", "sort_by_key": "order_keys",
    "sort": "arrange", "sorted": "arranged", "bisect_left": "lower", "bisect_right": "upper",
    "contains": "has", "__eq__": "equal_items", "__ne__": "different_items",
    "__lt__": "less_items", "__le__": "at_most", "__gt__": "greater_items", "__ge__": "at_least",
    "__total_less__": "total_before",
}


def declarations():
    # All selected top-level functions close with a brace at column one.
    functions = {}
    for path in ("algorithms/search", "algorithms/int-order", "algorithms/sequence",
                 "iter/adapters", "collections/vec-comparison", "core/ordering"):
        text = (ROOT / "lib" / (path + ".rusk")).read_text()
        for match in re.finditer(r"^fn (\w+)<.*?^\}$", text, re.M | re.S):
            name = match[1]
            if name in NAMES:
                assert name not in functions, name
                functions[name] = match[0]
    assert functions.keys() == NAMES.keys(), NAMES.keys() - functions.keys()
    code = "\n".join(functions.values())
    # The location-aware assertion intrinsic is private to the bundled library.
    code = code.replace('__require__(left <= right, "invalid binary search interval");',
                        'assert(left <= right);')
    return re.sub(r"\b\w+\b", lambda m: NAMES.get(m[0], m[0]), code)


def check(rusk, work):
    source = work / "main.rusk"
    source.write_text(declarations() + "\n" + (FIXTURE / "main.rusk").read_text())
    expected = (FIXTURE / "default.out").read_bytes()
    program = work / "probe"
    for mode in ("-O0", "-O2", "cpp"):
        if mode == "cpp":
            cpp = work / "probe.cpp"
            subprocess.run([rusk, "transpile", source, "--target", "cpp", "-o", cpp],
                           timeout=120, check=True)
            subprocess.run([os.getenv("CXX", "c++"), "-std=c++20", "-O2", cpp, "-o", program],
                           timeout=180, check=True)
        else:
            subprocess.run([rusk, "compile", mode, source, "-o", program], timeout=120, check=True)
        result = subprocess.run([program], capture_output=True, timeout=30)
        assert (result.returncode, result.stdout, result.stderr) == (0, expected, b""), (mode, result)
    print(f"Verified {len(NAMES)} renamed generic declarations on LLVM -O0/-O2 and C++20")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(sys.argv[1]).resolve(), Path(tmp))
