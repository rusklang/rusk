"""Generate deterministic Rusk programs and compare LLVM and C++ with Python."""
import argparse
from bisect import bisect_left, bisect_right
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import random
import tempfile

from checks.common import ROOT, CLANG, CXX, command, execute

HEADER = """fn change<T, F: Callable>(ref live: Vec<T>, copy: Vec<T>, i: Int, f: F) -> Vec<T> {
    live[i] = f(copy[i]);
    return copy;
}
fn grow(ref rows: Vec<Vec<Int>>, row: Int, value: Int) -> Int {
    rows[row].push(value);
    return value;
}
in x, y, z: Int;
let a = [x, y, z];
"""


def sequence_operations(seed, lines, output):
    # Exercise distinct storage and access costs with duplicates and empty inputs.
    rng = random.Random(seed + 1024)
    kind = ("Array", "DynamicSequence", "Deque", "FoldableArray")[seed % 4]
    values = [rng.randrange(-5, 6) for _ in range(seed % 16)]
    middle = rng.randrange(len(values) + 1)
    target = rng.randrange(-5, 6)
    extra = ", SumMonoid(0)" if kind == "FoldableArray" else ""
    lines.extend([
        f"let input: Vec<Int> = {values};",
        f"let seq = {kind}(input{extra});",
        f"seq.rotate({middle});",
        "wt seq.to_vec();",
        "seq.sort_by_key(v => v % 3);",
        "wt seq.to_vec();",
        "wt seq.inversion_number();",
        "seq.sort();",
        "wt seq.to_vec();",
        f"wt seq.bisect_left({target}), seq.bisect_right({target});",
    ])
    rotated = values[middle:] + values[:middle]
    ordered = sorted(values)
    keyed = sorted(rotated, key=lambda x: x % 3)
    for row in (rotated, keyed):
        output.append(" ".join(map(str, row)))
    output.append(str(sum(x > y for i, x in enumerate(keyed) for y in keyed[i+1:])))
    output.append(" ".join(map(str, ordered)))
    output.append(f"{bisect_left(ordered, target)} {bisect_right(ordered, target)}")


def generate(seed):
    rng = random.Random(seed)
    lines = HEADER.splitlines()
    state = [rng.randint(-100, 100) for _ in range(3)]
    data = " ".join(map(str, state)) + "\n"
    output = []
    order = ["+", "-", "*", "/", "%", "^", "wrapping_add", "checked_div"]
    rng.shuffle(order)
    for n, op in enumerate(order):
        i, j = rng.sample(range(3), 2)
        b = rng.choice([-5, -2, -1, 1, 2, 3, 4])
        # Capture a vector before mutating it, then pass the same vector by ref and by value.
        value = f"(v + a[{j}])"
        lhs = state[i] + state[j]
        if op == "checked_div":
            b = rng.choice([0, b])
            expr = f"{value}.checked_div({b}) ?? 17"
            result = lhs // b if b else 17
        elif op == "wrapping_add":
            expr = f"{value}.wrapping_add(9223372036854775807) % 97"
            result = ((lhs + 2**64 - 1) % 2**64 - 2**63) % 97
        else:
            expr = f"{value} {op} ({b})"
            result = {"+": lhs+b, "-": lhs-b, "*": lhs*b, "/": lhs//b,
                      "%": lhs%b, "^": lhs^b}[op]
        delta = rng.randint(1, 10)
        lines.extend([f"let f{n} = (v: Int) => {expr};", f"a[{j}] += {delta};",
                      f"let old{n} = change(a, a, {i}, f{n});"])
        state[j] += delta
        old = state.copy()
        state[i] = result
        if rng.randrange(2):
            lines.append(f"old{n}[{j}] = {n};")
            old[j] = n
        lines.append(f"wt a, old{n};")
        output.append(" ".join(map(str, state + old)))
        if rng.randrange(2):
            lines.append(f"a = old{n};")
            state = old
    # Resolve a negative index before the RHS grows the same row. A fresh
    # normalization would overwrite the appended value instead of the old slot.
    lines.append("let rows = [a, a];")
    rows = [state.copy(), state.copy()]
    for _ in range(4):
        row = rng.randrange(2)
        index = -rng.randint(1, len(rows[row]))
        delta = rng.randint(1, 10)
        lines.append(f"rows[{row}][{index}] += grow(rows, {row}, {delta});")
        rows[row][index] += delta
        rows[row].append(delta)
    lines.append("wt rows[0], rows[1], a;")
    output.append(" ".join(map(str, rows[0] + rows[1] + state)))
    sequence_operations(seed, lines, output)
    error = ""
    if seed % 4 == 0:
        lines.append("wt a[3];")
        error = f"main.rusk:{len(lines)}:5: array index out of range\n"
    return "\n".join(lines) + "\n", data.encode(), (int(bool(error)), ("\n".join(output)+"\n").encode(), error.encode())


def check(seed, rusk):
    source, data, expected = generate(seed)
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        (work / "main.rusk").write_text(source)

        def build(*args):
            command(*args, cwd=work)

        for backend, name, compiler in [
            ("llvm-ir", "main.ll", [CLANG, "-Wno-override-module"]),
            ("cpp", "main.cpp", [CXX, "-std=c++20", "-pedantic-errors"]),
        ]:
            build(rusk, "transpile", "main.rusk", "--target", backend, "-o", name)
            for opt in ("-O0", "-O2"):
                build(*compiler, opt, name, "-lm", "-o", "program")
                result = execute(work / "program", data)
                actual = result.returncode, result.stdout, result.stderr
                if actual != expected:
                    raise RuntimeError(f"seed {seed} {backend} {opt}: {actual!r}, expected {expected!r}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--count", type=int, default=16)
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    if args.count < 1 or args.jobs < 1:
        parser.error("count and jobs must be positive")
    seeds = range(args.seed, args.seed + args.count)
    with ThreadPoolExecutor(args.jobs) as pool:
        for seed, future in zip(seeds, [pool.submit(check, n, args.rusk.resolve()) for n in seeds]):
            try:
                future.result()
            except Exception:
                source, data, _ = generate(seed)
                out = ROOT / "target/differential" / str(seed)
                out.mkdir(parents=True, exist_ok=True)
                (out / "main.rusk").write_text(source)
                (out / "input.txt").write_bytes(data)
                print(f"Reproducer: {out}")
                raise
    print(f"Passed {args.count} programs x 2 backends x 2 optimization levels")
