"""Measure Rusk compile time and peak RSS for generated large sources on Linux."""
import argparse
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]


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


def measure(binary, source, executable, count):
    stats = source.with_suffix(".time")
    subprocess.run(["/usr/bin/time", "-f", "%e %M", "-o", stats, binary, "compile",
                    "-O2", source, "-o", executable], check=True, timeout=300)
    result = subprocess.check_output([executable], input=b"17\n", timeout=15)
    if result != f"{count + 17}\n".encode():
        raise ValueError(f"incorrect output from {binary}: {result!r}")
    seconds, kib = stats.read_text().split()
    return float(seconds), int(kib) / 1024


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, default=ROOT / "target/published-0.2.3/rusk")
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--functions", type=int, nargs="+", default=[100, 1000, 3000])
    args = parser.parse_args()
    if args.repeats < 1 or min(args.functions) < 1:
        parser.error("repeats and function counts must be positive")
    with TemporaryDirectory() as tmp:
        source = Path(tmp) / "main.rusk"
        for count in args.functions:
            source.write_text(generate(count))
            print(f"{count} functions, {source.stat().st_size} bytes", flush=True)
            compilers = [args.baseline.resolve(), args.rusk.resolve()]
            results = [[], []]
            for trial in range(args.repeats):
                for index in ((0, 1) if trial % 2 == 0 else (1, 0)):
                    results[index].append(measure(compilers[index], source, Path(tmp) / "main", count))
            for compiler, samples in zip(compilers, results):
                elapsed, rss = zip(*samples)
                print(f"{compiler}: {median(elapsed):.2f} s [{min(elapsed):.2f}, {max(elapsed):.2f}], "
                      f"peak {max(rss):.2f} MiB", flush=True)


if __name__ == "__main__":
    main()
