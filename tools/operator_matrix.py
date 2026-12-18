"""Probe Rusk's operator/type combinations with typed variables, without literal inference."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
from itertools import product
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
TYPES = ("Int", "Int128", "Float", "Bool", "Char", "Str", "Vec<Int>", "Option<Int>")
ARITHMETIC = "+ - * / % ** << >> & | ^ <? >?".split()
BINARY = [*ARITHMETIC, *"== != < <= > >= <=> && || .. [] ?? =".split(), *(op + "=" for op in ARITHMETIC)]


def probes():
    for left in TYPES:
        for op in ("+", "-", "~", "!", "?!"):
            expr = "x?!" if op == "?!" else op + "x"
            yield left, op, "", f"fn probe(x: {left}) {{ let result = {expr}; }}"
    for left, op, right in product(TYPES, BINARY, TYPES):
        expr = "x[y]" if op == "[]" else f"(x {op} y)"
        yield left, op, right, f"fn probe(x: {left}, y: {right}) {{ let result = {expr}; }}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--output", type=Path, default=ROOT / "target/operator-matrix.tsv")
    args = parser.parse_args()
    binary = args.rusk.resolve()
    output = args.output
    output.parent.mkdir(exist_ok=True)

    def check(probe):
        left, op, right, source = probe
        with TemporaryDirectory() as directory:
            path = Path(directory) / "probe.rusk"
            path.write_text(source)
            result = subprocess.run([binary, "transpile", path], stdout=subprocess.DEVNULL,
                                    stderr=subprocess.PIPE, text=True, timeout=30)
            detail = result.stderr.strip().replace(str(path) + ":", "")
            if result.returncode == 0 and not detail:
                return left, op, right, "accepted", ""
            if result.returncode != 1 or detail == result.stderr.strip() or "syntax error" in detail:
                raise RuntimeError(f"{source}: {result.stderr}")
            return left, op, right, "rejected", " | ".join(detail.splitlines())

    with ThreadPoolExecutor(args.jobs) as pool:
        rows = list(pool.map(check, probes()))
    with output.open("w", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t")
        writer.writerow(["left", "operator", "right", "status", "diagnostic"])
        writer.writerows(rows)
    print(f"{sum(row[3] == 'accepted' for row in rows)}/{len(rows)} accepted; {output}")


if __name__ == "__main__":
    main()
