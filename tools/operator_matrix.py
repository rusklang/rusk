"""Probe Rusk's operator/type combinations with typed variables, without literal inference."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
from itertools import product
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
COMMON_TYPES = ("Int", "Int128", "Float", "Bool", "Char", "Str", "Vec<Int>", "Option<Int>")
TYPES = (*COMMON_TYPES, "Unit", "(Int, Bool)", "Ordering", "ModInt998244353",
         "StaticArray<Int, 2>", "Array<Int>", "PersistentArray<Int>", "SparseArray<Int>",
         "DynamicSequence<Int>", "Range", "RangeFrom", "RangeInclusive")
ARITHMETIC = "+ - * / % ** << >> & | ^ <? >?".split()
BINARY = [*ARITHMETIC, *"== != < <= > >= <=> && || .. [] ?? =".split(), *(op + "=" for op in ARITHMETIC)]


def probes(common=False):
    types = COMMON_TYPES if common else TYPES
    binary = BINARY if common else [*BINARY, "..="]
    for left in types:
        for op in ("+", "-", "~", "!", "?!"):
            expr = "x?!" if op == "?!" else op + "x"
            yield left, op, "", f"fn probe(x: {left}) {{ let result = {expr}; }}"
    for left, op, right in product(types, binary, types):
        expr = "x[y]" if op == "[]" else f"(x {op} y)"
        yield left, op, right, f"fn probe(x: {left}, y: {right}) {{ let result = {expr}; }}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    parser.add_argument("--common", action="store_true", help="restrict to the 0.2.4 matrix")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--output", type=Path, default=ROOT / "target/operator-matrix.tsv")
    args = parser.parse_args()
    binary = args.rusk.resolve()
    output = args.output
    output.parent.mkdir(exist_ok=True)

    # Check every declaration independently. Unknown type names would otherwise
    # look like unsupported combinations for an entire row and column.
    with TemporaryDirectory() as directory:
        path = Path(directory) / "types.rusk"
        path.write_text("\n".join(
            f"fn check{i}(x: {ty}) {{}}" for i, ty in enumerate(COMMON_TYPES if args.common else TYPES)))
        subprocess.run([binary, "transpile", path], stdout=subprocess.DEVNULL, check=True, timeout=30)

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
        rows = list(pool.map(check, probes(args.common)))
    with output.open("w", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t")
        writer.writerow(["left", "operator", "right", "status", "diagnostic"])
        writer.writerows(rows)
    print(f"{sum(row[3] == 'accepted' for row in rows)}/{len(rows)} accepted; {output}")


if __name__ == "__main__":
    main()
