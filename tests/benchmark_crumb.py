"""Compare the two Rusk -> LLVM paths on deterministic inputs with known answers."""

import argparse
import os
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter

import benchmark_inputs
from checks.benchmark import benchmark_input, digest
from checks.common import CLANG, PORTS, command

SOURCES = {
    "static_range_sum": Path(PORTS["static_range_sum"]),
    "binary_search": Path(PORTS["binary_search"]),
    "unionfind": Path("verification/library_checker/unionfind.test.rusk"),
    "abc177_e": Path("examples/atcoder/abc/abc177/abc177_e.rusk"),
    "point_set_range_composite": benchmark_inputs.SOURCES["point_set_range_composite"],
}


def measured_command(*args, **kwargs):
    # Waiting on a pipe avoids the polling delay of wait(timeout=...) on Linux.
    result = subprocess.run(args, stderr=subprocess.PIPE, timeout=180, **kwargs)
    if result.returncode or result.stderr:
        raise RuntimeError(f"{args}: exit {result.returncode}, {result.stderr!r}")


def compare(args, name, work):
    source = SOURCES[name]
    stdin, expected = work / "input", work / "expected"
    with stdin.open("w") as data, expected.open("w") as answers:
        size = benchmark_input(name, data, answers)
    target = digest(expected)
    print(f"{name} ({size})", flush=True)
    labels = ["llvm", "crumb"]
    builds = {label: [] for label in labels}
    runs = {label: [] for label in labels}
    rss = {label: [] for label in labels}
    for trial in range(args.repeat + 1):
        for label in labels:
            exe = work / label
            start = perf_counter()
            ir = exe.with_suffix(".ll")
            if label == "llvm":
                measured_command(args.rusk, "transpile", source, "--target", "llvm-ir", "-o", ir)
            else:
                text = exe.with_suffix(".crumb")
                measured_command(args.rusk, "transpile", source, "--target", "crumb", "-o", text)
                measured_command(args.crumb, text, "-o", ir)
            measured_command(CLANG, "-Wno-override-module", "-O2", ir, "-lm", "-o", exe)
            elapsed = perf_counter() - start
            if trial:
                builds[label].append(elapsed * 1000)
        for label in labels:
            output, peak = work / "answer", work / "rss"
            with stdin.open("rb") as data, output.open("wb") as answers:
                start = perf_counter()
                measured_command("/usr/bin/time", "-o", peak, "-f", "%M", work / label,
                                 stdin=data, stdout=answers)
                elapsed = perf_counter() - start
            if digest(output) != target:
                raise RuntimeError(f"{name}/{label}: incorrect output")
            if trial:
                runs[label].append(elapsed * 1000)
                rss[label].append(int(peak.read_text()))
        labels.reverse()
    for label in ("llvm", "crumb"):
        print(f"  {label}: build {median(builds[label]):.1f} ms, "
              f"run {median(runs[label]):.1f} ms, peak RSS {median(rss[label]):.0f} KiB",
              flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", default="target/release/rusk")
    parser.add_argument("--crumb", default=os.getenv("CRUMB") or "crumb")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("names", nargs="*", help=", ".join(SOURCES))
    args = parser.parse_args()
    if args.repeat < 1:
        parser.error("--repeat must be positive")
    if unknown := set(args.names).difference(SOURCES):
        parser.error(f"unknown benchmarks: {', '.join(sorted(unknown))}")
    command(CLANG, "--version")
    print(f"Clang -O2, median of {args.repeat} runs after one warm-up")
    with TemporaryDirectory() as folder:
        for name in args.names or SOURCES:
            compare(args, name, Path(folder))


if __name__ == "__main__":
    main()
