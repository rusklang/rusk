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


def generated_pair(rusk, source, generated, backend):
    """Keep both outputs for the optimization matrix, with the same provenance checks."""
    llvm = backend == "llvm"
    target = "llvm-ir" if llvm else "cpp"
    prefix = b"; Rusk source JSON: " if llvm else b"// Rusk source JSON: "

    def provenance(data):
        return [line for line in data.splitlines() if line.startswith(prefix)]

    args = [rusk, "transpile", source, "--target", target]
    ordinary = command(*args, capture_output=True).stdout
    command(*args, "--compact", "-o", generated)
    compact = generated.read_bytes()
    records = provenance(ordinary)
    if not records or provenance(compact) != records:
        raise RuntimeError(f"{source}: compact {target} changed source metadata")
    if len(compact) >= len(ordinary):
        raise RuntimeError(f"{source}: compact {target} did not shrink")
    return ordinary, compact


def link_generated(generated, program, backend, optimization):
    if backend == "llvm":
        command(CLANG, "-Wno-override-module", optimization, generated, "-lm", "-o", program)
    else:
        command(CXX, "-std=c++20", "-pedantic-errors", optimization, generated, "-o", program)


def build_crumb(rusk, source, program, crumb):
    command(rusk, "compile", source, "--backend", "crumb", "-o", program,
            env={**os.environ, "CRUMB": crumb})


def build_compact(rusk, source, program, backend):
    """Check the embedded sources and byte count, then link the shortened output."""
    generated = program.with_suffix(".ll" if backend == "llvm" else ".cpp")
    ordinary, compact = generated_pair(rusk, source, generated, backend)
    link_generated(generated, program, backend, "-O2")
    return len(ordinary), len(compact)
