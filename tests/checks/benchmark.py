import hashlib
from pathlib import Path
import random
from statistics import median
import subprocess
from time import perf_counter
import benchmark_inputs
from .common import (
    CASES,
    PORTS,
    CLANG,
    CXX,
    command,
)
from .legacy_ports import reference_compiler


def benchmark_input(name, stdin, expected):
    rng = random.Random(20261205)
    if name in benchmark_inputs.SOURCES:
        return benchmark_inputs.generate(name, stdin, expected, rng)
    n = 1_000_000
    if name == "static_range_sum":
        q = 500_000
        stdin.write(f"{n} {q}\n" + (" ".join(map(str, range(1000))) + "\n") * (n // 1000))

        def prefix(index):
            cycles, remaining = divmod(index, 1000)
            return cycles * 499500 + remaining * (remaining - 1) // 2

        for _ in range(q):
            left = rng.randrange(n)
            right = rng.randrange(left + 1, n + 1)
            stdin.write(f"{left} {right}\n")
            expected.write(f"{prefix(right) - prefix(left)}\n")
        return f"n={n}, q={q}"
    if name == "binary_search":
        stdin.write(f"{n}\n" + " ".join(map(str, range(0, 2 * n, 2))) + f"\n{n}\n")
        count = 0
        for _ in range(n):
            value = rng.randrange(2 * n + 2)
            stdin.write(f"{value}\n")
            count += value < 2 * n and value % 2 == 0
        expected.write(f"{count}\n")
        return f"n={n}, q={n}"

    if name == "persistent_versions":
        # Keep all versions live. Each branch changes a previously untouched
        # index, so its range sum can be checked without copying the array.
        n, versions = 65536, 24000
        totals = [0]
        stdin.write(f"{n} {2 * versions}\n")
        for i in range(versions):
            parent = rng.randrange(len(totals))
            value = rng.randrange(-1000, 1001)
            totals.append(totals[parent] + value)
            stdin.write(f"0 {parent} {i} {value}\n1 {i+1} 0 {n}\n")
            expected.write(f"{totals[-1]}\n")
        return f"n={n}, versions={versions + 1}"

    if name == "abc177_e":
        # No pair shares a prime, so the solution must factor every element.
        limit, count = 1_000_000, 200_000
        prime = bytearray([1]) * (limit + 1)
        for divisor in range(2, 1001):
            if prime[divisor]:
                start = divisor * divisor
                prime[start::divisor] = bytes((limit - start) // divisor + 1)
        values = [x for x in range(2, limit + 1) if prime[x]]
        values.extend([1] * (count - len(values)))
        rng.shuffle(values)
        stdin.write(f"{count}\n" + " ".join(map(str, values)) + "\n")
        expected.write("pairwise coprime\n")
        return f"n={count}, max={max(values)}"

    if name == "unionfind":
        # At each level the two halves are connected internally and still disjoint.
        n = 1 << 17
        stdin.write(f"{n} {3 * (n - 1)}\n")
        half = 1
        while half < n:
            for start in range(0, n, 2 * half):
                left, right = start + half - 1, start + half
                stdin.write(f"1 {left} {right}\n0 {left} {right}\n1 {start} {right + half - 1}\n")
                expected.write("0\n1\n")
            half *= 2
        return f"n={n}, q={3 * (n - 1)}"

    stdin.write("1200 1200\n" + ("." * 1200 + "\n") * 1200)
    expected.write("2398\n")
    return "1200 x 1200, all open"


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").digest()


def benchmark(rusk, work, reference, baseline, baseline_root=Path(".")):
    command(rusk, "--version")
    if baseline:
        command(baseline, "--version")
    command(CLANG, "--version")
    old = reference_compiler(reference) if reference else None
    command(CXX, "--version")
    benchmarks = [(name, CASES / name / "main.rusk", PORTS[name])
                  for name in ("static_range_sum", "binary_search", "grid_bfs")]
    unionfind = Path("verification/library_checker/unionfind.test.rusk")
    benchmarks.append(("unionfind", unionfind, unionfind))
    coprime = Path("examples/atcoder/abc/abc177/abc177_e.rusk")
    benchmarks.append(("abc177_e", coprime, coprime))
    persistent = CASES / "persistent_versions"
    benchmarks.append(("persistent_versions", persistent / "main.rusk", (persistent / "v0.1/main.rusk").resolve()))
    benchmarks.extend((name, path, None) for name, path in benchmark_inputs.SOURCES.items())
    for name, source, original in benchmarks:
        stdin, expected, output, memory = (work / name for name in ("input", "expected", "output", "rss"))
        with stdin.open("w") as data, expected.open("w") as answers:
            dimensions = benchmark_input(name, data, answers)
        target = digest(expected)
        program = {}
        builds = {}

        def build(label, *commands):
            executable = work / label
            start = perf_counter()
            for args in commands:
                command(*args)
            builds[label] = (1000 * (perf_counter() - start), executable.stat().st_size)
            program[label] = executable

        def llvm(compiler, flag, prefix="", path=source):
            label = prefix + "LLVM " + flag
            build(label, (compiler, "compile", flag, path, "-o", work / label))

        llvm(rusk, "-O0")
        llvm(rusk, "-O2")
        cpp = work / "program.cpp"
        compilers = [("C++20 -O2", (rusk, "transpile", source, "--target", "cpp"))]
        if baseline:
            llvm(baseline, "-O2", "baseline ", baseline_root / source)
            compilers.append(("baseline C++20 -O2", (baseline, "transpile", baseline_root / source, "--target", "cpp")))
        if old and original is not None:
            compilers.append(("0.1.1 C++20", (old, "compile", reference / original)))
        for label, compiler_command in compilers:
            build(label, (*compiler_command, "-o", cpp),
                  (CXX, "-std=c++20", "-O2", cpp, "-o", work / label))
        measurements = {label: [] for label in program}
        labels = list(program)
        for repeat in range(6):
            start = repeat % len(labels)
            for label in labels[start:] + labels[:start]:
                with stdin.open("rb") as data, output.open("wb") as answers:
                    started = perf_counter()
                    subprocess.run(
                        ["/usr/bin/time", "-o", memory, "-f", "%M", program[label]],
                        stdin=data, stdout=answers, check=True,
                    )
                    elapsed = perf_counter() - started
                if digest(output) != target:
                    raise RuntimeError(f"{name} ({label}) returned incorrect output")
                if repeat:
                    measurements[label].append((elapsed * 1000, int(memory.read_text()) / 1024))
        print(f"{name} ({dimensions})", flush=True)
        for label, times in measurements.items():
            wall, rss = zip(*times)
            compile_ms, size = builds[label]
            print(f"  {label}: {median(wall):.1f} ms [{min(wall):.1f}, {max(wall):.1f}], {median(rss):.1f} MiB peak RSS, "
                  f"build {compile_ms:.1f} ms, executable {size} bytes", flush=True)
