"""Measure Rusk compile time and peak RSS for generated large sources on Linux."""
import argparse
import hashlib
import json
import platform
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter_ns

from release_baseline import PUBLISHED, ROOT, verify_compilers


def generate(count):
    # Call each function exactly once so unreachable-function elimination cannot
    # reduce the benchmark to a constant program. Keep each block below 1024 statements.
    lines = [f"fn add{i}(n: Int) -> Int {{ return n + 1; }}" for i in range(count)]
    lines.append("in n: Int;")
    for start in range(0, count, 500):
        lines.append("{")
        lines.extend(f"n = add{i}(n);" for i in range(start, min(count, start + 500)))
        lines.append("}")
    lines.append("wt n;")
    return "\n".join(lines) + "\n"


def timed(stats, *command):
    # With a timeout and no pipes, Python can wait in 50 ms polling steps.
    # Let communicate() wake up on EOF instead. Keep the timeout for hangs.
    start = perf_counter_ns()
    subprocess.run(["/usr/bin/time", "-f", "%M", "-o", stats, *command],
                   stdout=subprocess.PIPE, check=True, timeout=300)
    return perf_counter_ns() - start, int(stats.read_text())


def measure(binary, source, executable, count):
    stats = source.with_suffix(".time")
    # Measure standalone compiler RSS separately from the Clang subprocess.
    transpile, compiler_rss = timed(stats, binary, "transpile", source, "-o", source.with_suffix(".ll"))
    elapsed, rss = timed(stats, binary, "compile", "-O2", source, "-o", executable)
    result = subprocess.check_output([executable], input=b"17\n", timeout=15)
    if result != f"{count + 17}\n".encode():
        raise ValueError(f"incorrect output from {binary}: {result!r}")
    return {"transpile_ns": transpile, "compiler_rss_kib": compiler_rss,
            "compile_ns": elapsed, "rss_kib": rss,
            "executable_bytes": executable.stat().st_size}


def startup(compilers):
    results = {}
    for name, binary in compilers.items():
        version = subprocess.check_output([binary, "--version"], timeout=15)
        results[name] = {"version": version.decode().strip(),
                         "sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                         "startup_ns": [], "programs": {}}
    for trial in range(21):
        for name in (list(compilers) if trial % 2 == 0 else reversed(compilers)):
            start = perf_counter_ns()
            version = subprocess.check_output([compilers[name], "--version"], timeout=15)
            elapsed = perf_counter_ns() - start
            if version.decode().strip() != results[name]["version"]:
                raise ValueError("compiler changed during benchmark")
            results[name]["startup_ns"].append(elapsed)
    for result in results.values():
        print(result["version"], "median startup ms", median(result["startup_ns"]) / 1e6)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, default=PUBLISHED)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--functions", type=int, nargs="+", default=[100, 1000, 3000])
    parser.add_argument("--report", type=Path, default=ROOT / "target/compiler-times.json")
    args = parser.parse_args()
    if args.repeats < 1 or min(args.functions) < 1:
        parser.error("repeats and function counts must be positive")
    compilers = {"baseline": args.baseline.resolve(), "candidate": args.rusk.resolve()}
    verify_compilers(args.baseline.resolve(), args.rusk.resolve())
    results = startup(compilers)
    with TemporaryDirectory() as tmp:
        source = Path(tmp) / "main.rusk"
        for count in args.functions:
            source.write_text(generate(count))
            print(f"{count} functions, {source.stat().st_size} bytes", flush=True)
            for trial in range(args.repeats + 1):
                for name in (list(compilers) if trial % 2 == 0 else reversed(compilers)):
                    sample = measure(compilers[name], source, Path(tmp) / "main", count)
                    if trial:
                        results[name]["programs"].setdefault(count, []).append(sample)
            for name, compiler in compilers.items():
                samples = results[name]["programs"][count]
                elapsed = [r["compile_ns"] / 1e9 for r in samples]
                peak = max(r["rss_kib"] for r in samples) / 1024
                standalone = median(r["transpile_ns"] for r in samples) / 1e6
                compiler_peak = max(r["compiler_rss_kib"] for r in samples) / 1024
                print(f"{compiler}: transpile {standalone:.2f} ms, peak {compiler_peak:.2f} MiB, "
                      f"compile {median(elapsed):.4f} s [{min(elapsed):.4f}, {max(elapsed):.4f}], "
                      f"peak {peak:.2f} MiB", flush=True)
    report = {"platform": platform.platform(), "results": results}
    args.report.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
