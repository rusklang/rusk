"""Deterministic, independently checked performance cases for value types."""
from pathlib import Path

DIRECTORY = Path("tests/benchmarks")
LIBRARY = Path("verification/library_checker")
SOURCES = {
    "point_set_range_composite": LIBRARY / "point_set_range_composite.test.rusk",
    "shortest_path": LIBRARY / "shortest_path.test.rusk",
    **{name: DIRECTORY / f"{name}.rusk" for name in
       ("persistent_unionfind", "convolution", "record_copy", "iterator_closure")},
}


def generate(name, stdin, expected, rng):
    if name == "point_set_range_composite":
        # The reference uses a direct scan over short and long intervals.
        n, q, mod = 32768, 40000, 998244353
        values = [(rng.randrange(1, mod), rng.randrange(mod)) for _ in range(n)]
        stdin.write(f"{n} {q}\n")
        for a, b in values:
            stdin.write(f"{a} {b}\n")
        for i in range(q):
            if i % 2 == 0:
                p = rng.randrange(n)
                a, b = values[p] = (rng.randrange(1, mod), rng.randrange(mod))
                stdin.write(f"0 {p} {a} {b}\n")
            else:
                l = rng.randrange(n)
                r = rng.randrange(l, min(n, l + (n if i % 101 == 0 else 256)) + 1)
                x = rng.randrange(mod)
                stdin.write(f"1 {l} {r} {x}\n")
                for a, b in values[l:r]:
                    x = (a * x + b) % mod
                expected.write(f"{x}\n")
        return f"n={n}, q={q}"
    if name == "shortest_path":
        # The chain is the unique shortest path. Every shortcut is more costly.
        n = 32768
        stdin.write(f"{n} {3*n-4} 0 {n-1}\n")
        expected.write(f"{n-1} {n-1}\n")
        for i in range(n-1):
            stdin.write(f"{i} {i+1} 1\n{i+1} {i} 1\n")
            expected.write(f"{i} {i+1}\n")
        for i in range(2, n):
            stdin.write(f"0 {i} {2*n-i}\n")
        return f"n={n}, m={3*n-4}"
    if name == "persistent_unionfind":
        # Each branch grows the component of 0 by a fresh vertex, while the
        # parent and all siblings retain the previous partition.
        n, q = 16384, 12000
        stdin.write(f"{n} {3*q}\n")
        for i in range(1, q+1):
            parent = rng.randrange(i)
            stdin.write(f"0 {parent} 0 {i}\n1 {parent} 0 {i}\n1 {i} 0 {i}\n")
            expected.write("No\nYes\n")
        return f"n={n}, versions={q+1}"
    if name == "convolution":
        # Convolve with a geometric progression. The reference recurrence
        # runs in linear time and does not depend on a transform library.
        n, mod = 32768, 998244353
        a = [rng.randrange(mod) for _ in range(n)]
        b = [pow(7, i, mod) for i in range(n)]
        stdin.write(f"{n}\n" + " ".join(map(str, a)) + "\n" + " ".join(map(str, b)) + "\n")
        x, expired = 0, pow(7, n, mod)
        for i in range(2*n-1):
            x = (7*x + (a[i] if i < n else -a[i-n]*expired)) % mod
            expected.write(f"{x}\n")
        return f"n=m={n}"
    if name == "record_copy":
        n, rounds = 65536, 16
        stdin.write(f"{n} {rounds}\n")
        expected.write(f"{rounds*n*(n+2)} {n-1}\n")
        return f"n={n}, copies={rounds}"
    if name == "iterator_closure":
        n, offset = 1000000, 17
        stdin.write(f"{n} {offset}\n")
        expected.write(str(sum(2*i+offset for i in range(n) if (i+offset) % 3 == 0)) + "\n")
        return f"n={n}, offset={offset}"
    raise ValueError(name)
