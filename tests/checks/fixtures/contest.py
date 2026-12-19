"""Independent oracles for integer helpers and Boolean satisfiability."""
from itertools import product
import random


def batch(name, rows, expected):
    data = "\n".join([str(len(rows)), *rows]) + "\n"
    return name, data.encode(), 0, ("\n".join(expected) + "\n").encode(), b""


def floor_sum(group):
    rng = random.Random(152)
    rows, expected = [], []
    limit = 1 << 63
    for _ in range(600):
        n = rng.randrange(100)
        m = rng.choice([1, 2, 3, rng.randrange(1, limit)])
        a, b = (rng.randrange(-limit, limit) for _ in range(2))
        rows.append(f"{n} {m} {a} {b}")
        expected.append(str(sum((a*i + b) // m for i in range(n))))
    yield batch("direct", rows, expected)
    n = limit - 1
    rows, expected = [], []
    for a, b in [(5, -limit), (-5, n), (-4, 0), (0, -limit)]:
        rows.append(f"{n} 1 {a} {b}")
        expected.append(str(a*n*(n-1)//2 + n*b))
    # A coprime slope permutes residues modulo n over a complete period.
    for a in [-limit, 2, n-1]:
        rows.append(f"{n} {n} {a} {n-1}")
        expected.append(str((a-1)*(n-1)//2 + n-1))
    yield batch("wide", rows, expected)


def bit_operations(group):
    rng = random.Random(128)
    for width in (64, 128):
        rows, expected = [], []
        limit = 1 << (width-1)
        values = [0, -1, -limit, limit-1, *[1 << k for k in range(width-1)]]
        values.extend(rng.randrange(-limit, limit) for _ in range(100))
        for x, k in product(values, (-(1 << 63), -1, 0, 1, 63, 64, width-1, width, (1 << 63)-1)):
            rows.append(f"{width} {k} {x}")
            bits = x % (2*limit)
            size = bits.bit_length()
            low = (bits & -bits).bit_length()-1 if bits else width
            expected.append(f"{bits.bit_count()} {width-size} {low} {size}")
            if 0 <= k < width:
                left = ((x << k) + limit) % (2*limit) - limit
                expected.append(f"Yes {left} Yes {x >> k}")
            else:
                expected.append("No 0 No 0")
        yield batch(f"bits-{width}", rows, expected)


def two_sat(group):
    rng = random.Random(2026)
    rows, expected = [], []
    for n in range(1, 9):
        for _ in range(60):
            clauses = [(rng.randrange(n), rng.randrange(2), rng.randrange(n), rng.randrange(2))
                       for _ in range(rng.randrange(3*n+1))]
            possible = any(all(x[i] == f or x[j] == g for i, f, j, g in clauses)
                           for x in product(range(2), repeat=n))
            rows.append("\n".join([f"{n} {len(clauses)}",
                                   *(f"{i} {f} {j} {g}" for i, f, j, g in clauses)]))
            expected.append("Yes" if possible else "No")
    yield batch("exhaustive", rows, expected)
    n = 5000
    chain = ["0 1 0 1", *(f"{i} 0 {i+1} 1" for i in range(n-1))]
    rows = ["\n".join([f"{n} {n}", *chain]),
            "\n".join([f"{n} {n+1}", *chain, f"{n-1} 0 {n-1} 0"])]
    yield batch("chain", rows, ["Yes", "No"])
