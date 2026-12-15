"""Reproduce the Rusk 0.2.0 release checks on Linux."""
import argparse
import ast
from bisect import bisect_left, bisect_right
from collections import Counter, deque
from decimal import Decimal
import hashlib
import json
from itertools import permutations, product
from math import gcd, isqrt, lcm
import os
from pathlib import Path
import random
import re
from statistics import median
import struct
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter

from partitions import select, shard_value

ROOT = Path(__file__).resolve().parent.parent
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


def fixtures(group):
    for output in sorted(group.glob("*.out")):
        stdin = output.with_suffix(".in")
        stderr = output.with_suffix(".err")
        data = stdin.read_bytes() if stdin.exists() else b""
        if group.name == "early_stdin_failure":
            # Exceed pipe capacity so the process exits while its parent is still writing.
            data = b"1 " * 1_000_000
        yield (
            output.stem,
            data,
            1 if stderr.exists() else 0,
            output.read_bytes(),
            stderr.read_bytes().replace(b"@ROOT@/", os.fsencode(ROOT) + b"/") if stderr.exists() else b"",
        )

    if group.name == "float_decimal":
        rng = random.Random(754)
        patterns = [1, (1 << 52) - 1, 1 << 52, 0x7fefffffffffffff, 1 << 63]
        patterns.extend(rng.getrandbits(64) for _ in range(160))
        rows, expected = [], []
        for bits in patterns:
            if (bits >> 52) & 2047 == 2047:
                continue
            x = struct.unpack(">d", bits.to_bytes(8, "big"))[0]
            digits = rng.choice((0, 1, 2, 6, 17, 50))
            decimal = Decimal(repr(abs(x))).normalize()
            mantissa, exponent = format(decimal, "e").split("e")
            scientific = f"{mantissa}e{int(exponent):+03d}"
            fixed = format(abs(x), ".0f") if x.is_integer() else format(decimal, "f")
            shortest = min((fixed, scientific), key=len)
            sign = "-" if bits >> 63 else ""
            rows.append(f"{x!r} {digits}")
            expected.append(f"{sign}{shortest} {x:.{digits}f} Yes")
        yield "binary64", ("\n".join([str(len(rows)), *rows]) + "\n").encode(), 0, ("\n".join(expected) + "\n").encode(), b""
    elif group.name == "persistent_versions":
        rng = random.Random(691)
        versions = [[0] * 53]
        ops, output = [], []
        for _ in range(3500):
            op = rng.choice([0, 0, 1, 2])
            version = rng.randrange(len(versions))
            i = rng.randrange(53)
            if op == 0:
                v = rng.randint(-1000, 1000)
                next_version = versions[version].copy()
                next_version[i] = v
                versions.append(next_version)
            elif op == 1:
                i = rng.randrange(54)
                v = rng.randrange(i, 54)
                output.append(str(sum(versions[version][i:v])))
            else:
                v = 0
                output.append(str(versions[version][i]))
            ops.append(f"{op} {version} {i} {v}")
        data = f"53 {len(ops)}\n" + "\n".join(ops) + "\n"
        yield "branching-versions", data.encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "iterator_states":
        rng = random.Random(149)
        for case in range(16):
            lo = rng.randint(-30, 0)
            hi = rng.randint(lo - 2, 70)
            step = rng.randint(1, 9)
            start = rng.randint(-50, 50)
            values = list(enumerate((x * x for x in range(lo, hi, step) if x % 3), start))
            pos = saved = 0
            ops = [rng.randrange(5) for _ in range(160)]
            outputs = []
            for op in ops:
                if op == 0:
                    outputs.append("Yes" if pos < len(values) else "No")
                elif op == 1:
                    if pos == len(values):
                        outputs.append("empty")
                    else:
                        outputs.append(" ".join(map(str, values[pos])))
                        pos += 1
                elif op == 2:
                    saved = pos
                elif op == 3:
                    pos = saved
                else:
                    outputs.append(" ".join(str(x) for pair in values[pos:] for x in pair))
            data = f"{lo} {hi} {step} {start} {len(ops)}\n" + " ".join(map(str, ops)) + "\n"
            yield f"cursor-{case}", data.encode(), 0, ("\n".join(outputs) + "\n").encode(), b""
    elif group.name == "ordered_set_operations":
        rng = random.Random(713)
        values = set()
        ops = [(0, k) for k in range(-64, 65)]
        ops.extend((1, k) for k in range(0, 65, 2))
        ops.extend((rng.choice((0, 0, 0, 1, 1, 2, 3, 4)), rng.randrange(-80, 81)) for _ in range(1600))
        ops.extend([(5, 0), (5, 0), (3, 0), (1, 0), (0, -1), (4, 0)])
        expected = []
        for op, key in ops:
            if op == 0:
                expected.append("No" if key in values else "Yes")
                values.add(key)
            elif op == 1:
                expected.append("Yes" if key in values else "No")
                values.discard(key)
            elif op == 2:
                expected.append("Yes 1" if key in values else "No 0")
            elif op == 3:
                lower = min((v for v in values if v >= key), default=999)
                upper = min((v for v in values if v > key), default=999)
                expected.append(f"{lower} {upper}")
            elif op == 4:
                expected.append(" ".join(map(str, sorted(values))))
            else:
                values.clear()
            expected.append(f"{min(values)} {max(values)} {len(values)} No" if values else "999 999 0 Yes")
        data = [str(len(ops)), *(f"{op} {key}" for op, key in ops)]
        yield "ordered-set", ("\n".join(data) + "\n").encode(), 0, ("\n".join(expected) + "\n").encode(), b""
    elif group.name == "multiset":
        rng = random.Random(717)
        values, operations = [], []
        expected = ["2 a y", "Yes b x", "bxy", "2 0 1", "bz", "abxy", "Yes Yes Yes"]
        for _ in range(1600):
            op = rng.choice((0, 0, 0, 1, 2, 3, 4, 5, 6))
            key = rng.randrange(-8, 9)
            operations.append(f"{op} {key}")
            left, right = bisect_left(values, key), bisect_right(values, key)
            if op == 0:
                values.insert(right, key)
            elif op == 1:
                expected.append("Yes" if right > left else "No")
                if right > left:
                    values.pop(left)
            elif op == 2:
                expected.append(str(right - left))
                del values[left:right]
            elif op == 3:
                expected.append(f"{right - left} {'Yes' if right > left else 'No'}")
            elif op == 4:
                expected.append(f"{values[left] if left < len(values) else 999} {values[right] if right < len(values) else 999}")
            elif op == 5:
                expected.append(f"{values[0] if values else 999} {values[-1] if values else 999} {len(values)}")
            else:
                expected.append(" ".join(map(str, values)))
        rows = [str(len(operations)), *operations]
        yield "duplicate-keys", ("\n".join(rows) + "\n").encode(), 0, ("\n".join(expected) + "\n").encode(), b""
    elif group.name == "lazy_range_updates":
        rng = random.Random(286)
        n, q = 83, 2000
        values = [0] * n
        rows, expected = [f"{n} {q}"], []
        for _ in range(q):
            kind = rng.randrange(4)
            left = rng.randrange(n if kind in (1, 3) else n + 1)
            right = rng.randrange(left, n + 1)
            value = rng.randint(-999, 999)
            rows.append(f"{kind} {left} {right} {value}")
            if kind == 0:
                for i in range(left, right):
                    values[i] += value
            elif kind == 1:
                values[left] = value
            else:
                expected.append(str(sum(values[left:right]) if kind == 2 else values[left]))
        yield "overlapping-updates", ("\n".join(rows) + "\n").encode(), 0, ("\n".join(expected) + "\n").encode(), b""
    elif group.name == "bigint_arithmetic":
        rng = random.Random(314159)
        rows, expected = [], []
        for i in range(180):
            width = rng.choice((1, 30, 31, 60, 64, 128, 255, 512, 1024))
            a = rng.getrandbits(width) * rng.choice((-1, 1))
            b = (rng.getrandbits(width) or 1) * rng.choice((-1, 1))
            shift = rng.choice((-129, -65, -30, -1, 0, 1, 30, 65, 129))
            left = a >> -shift if shift < 0 else a << shift
            right = a << -shift if shift < 0 else a >> shift
            rows.append(f"{a} {b} {shift}")
            values = (a+b, a-b, a*b, a//b, a%b, a&b, a|b, a^b, ~a, left, right, a)
            expected.append(" ".join(map(str, values)) + (" Yes" if a == b else " No")
                            + (" Yes" if a < b else " No"))
        yield "python", ("\n".join([str(len(rows)), *rows]) + "\n").encode(), 0, ("\n".join(expected) + "\n").encode(), b""
    elif group.name == "int128_checked":
        rng = random.Random(128)
        bound = 2**127
        rows, output = [], []
        def shift(a, n):
            if n < 0:
                return a >> min(-n, 128)
            return 0 if n >= 128 else ((a << n) + bound) % (2*bound) - bound
        for _ in range(450):
            op = rng.randrange(7)
            a, b = (rng.randrange(-bound, bound) for _ in range(2))
            if op < 2:
                a, b = a//2, b//2
                result = a+b if op == 0 else a-b
            elif op == 2:
                a, b = a >> 65, b >> 62
                result = a*b
            elif op in (3, 4):
                b = b or 1
                result = a//b if op == 3 else a%b
            elif op == 5:
                b = rng.choice([-2**63, -129, -128, -127, -1, 0, 1, 127, 128, 129, 2**63-1])
                result = f"{shift(a,b)} {shift(a,-b)}"
            else:
                result = f"{a&b} {a|b} {a^b}"
            rows.append(f"{op} {a} {b}")
            output.append(str(result))
        data = "\n".join([str(len(rows)), *rows]) + "\n"
        yield "full-width", data.encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "modular_operations":
        rng = random.Random(998244353)
        limit = 2**63
        rows, output = ["400"], []
        for i in range(400):
            m = 12 if i % 2 == 0 else limit - 1
            a, b = (rng.randrange(-limit, limit) for _ in range(2))
            e = rng.randrange(0, 200)
            rows.append(f"{i % 2} {a} {b} {e}")
            eq, ne = ("Yes", "No") if (a-b) % m == 0 else ("No", "Yes")
            output.append(f"{(a+b)%m} {(a-b)%m} {(a*b)%m} {pow(a,e,m)} {eq} {ne}")
            if gcd(b, m) == 1:
                output.append(str(a * pow(b, -1, m) % m))
        yield "modular-ring", ("\n".join(rows) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "mex_updates":
        rng = random.Random(330)
        n, q = 31, 2000
        values = list(range(n))
        rows = [f"{n} {q}", " ".join(map(str, values))]
        output = []
        for _ in range(q):
            pos, value = rng.randrange(n), rng.randrange(-3, n + 4)
            rows.append(f"{pos} {value}")
            values[pos] = value
            present = set(values)
            output.append(str(next(i for i in range(n + 1) if i not in present)))
        output.append(" ".join(map(str, [n, *values])))
        yield "point-updates", ("\n".join(rows) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "deque_operations":
        rng = random.Random(247)
        queue, operations, output = deque(), [], []
        for _ in range(4000):
            op = rng.choice([0, 1, 8] if not queue else [0, 0, 1, 1, 2, 3, 4, 5, 6, 7, 8])
            x, y = rng.randrange(-1000, 1001), rng.randrange(-1000, 1001)
            if op in (4, 5):
                x = rng.randrange(-len(queue), len(queue))
            operations.append(f"{op} {x} {y}")
            if op == 0:
                queue.appendleft(x)
            elif op == 1:
                queue.append(x)
            elif op == 2:
                output.append(str(queue.popleft()))
            elif op == 3:
                output.append(str(queue.pop()))
            elif op == 4:
                output.append(str(queue[x]))
            elif op == 5:
                queue[x] = y
            elif op == 6:
                output.append(f"{queue[0]} {queue[-1]}")
            elif op == 7:
                queue.clear()
            else:
                output.append(" ".join(map(str, queue)))
            output.append(f"{len(queue)} {'No' if queue else 'Yes'}")
        data = "\n".join([str(len(operations)), *operations]) + "\n"
        yield "ring-operations", data.encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "hash_operations":
        seed, table, output, rows = 314159, {}, [], ["240"]
        for _ in range(240):
            seed = (seed * 6364136223846793005 + 1) % (1 << 64)
            op, key, value = seed % 4, (seed >> 32) % 31, seed % 100
            rows.append(f"{op} {key} {value}")
            if op == 0:
                table[key] = value
            elif op == 1:
                table.pop(key, None)
            else:
                output.append(f"{table.get(key, -1)} {'Yes' if key in table else 'No'} {len(table)} {len(table)}")
        output.extend((str(sum(table) + sum(table.values())), str(sum(table))))
        yield "pinned-operations", ("\n".join(rows) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "ordered_operations":
        rng = random.Random(217)
        table, rows, output = {}, [], []
        for _ in range(4000):
            op = rng.choices(range(7), weights=[40, 28, 12, 12, 4, 3, 1])[0]
            key, value = rng.randrange(-64, 65), rng.randrange(1000)
            rows.append(f"{op} {key} {value}")
            keys = sorted(table)
            if op == 0:
                table[key] = value
            elif op == 1:
                output.append("Yes" if table.pop(key, None) is not None else "No")
            elif op == 2:
                output.append(f"{table.get(key, -1)} {'Yes 1' if key in table else 'No 0'}")
            elif op == 3:
                lo, hi = bisect_left(keys, key), bisect_right(keys, key)
                output.append(f"{keys[lo] if lo < len(keys) else -999} {keys[hi] if hi < len(keys) else -999}")
            elif op == 4:
                output.append(f"{keys[0] if keys else -999} {keys[-1] if keys else -999} {len(keys)}")
            elif op == 5:
                output.extend((" ".join(map(str, keys)), " ".join(str(table[k]) for k in keys)))
            else:
                table.clear()
        data = "\n".join([str(len(rows)), *rows]) + "\n"
        yield "mixed-operations", data.encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "callback_heap":
        data, output, values, seed = ["250"], [], [], 7
        for _ in range(250):
            seed = (seed * 6364136223846793005 + 1) % (1 << 64)
            if not values or seed % 3:
                value = (seed >> 32) % 1000
                values.append(value)
                data.append(f"0 {value}")
            else:
                value = min(values)
                values.remove(value)
                data.append("1 0")
                output.append(f"{value} {value}")
        output.extend(map(str, sorted(values)))
        yield "sorted-multiset", ("\n".join(data) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "callback_boundaries":
        values = [0] * 23
        data, output, seed = ["180"], [], 314159265
        for step in range(180):
            seed = (seed * 6364136223846793005 + 1) % (1 << 64)
            position, value = seed % 23, (seed >> 16) % 11
            bound, limit = (seed >> 32) % 24, (seed >> 40) % 70
            values[position] = value
            left = right = bound
            total = 0
            while right < len(values) and total + values[right] <= limit:
                total += values[right]
                right += 1
            total = 0
            while left and total + values[left - 1] <= limit:
                left -= 1
                total += values[left]
            data.append(f"{position} {value} {bound} {limit}")
            output.append(f"{right} {left}")
            if step % 15 == 0:
                output.append(str(sum(values)))
        yield "random-updates", ("\n".join(data) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "permutation_rows":
        arrays = [xs for n in range(5) for xs in product((-1, 0, 1), repeat=n)]
        data, output = [str(len(arrays))], []
        for values in arrays:
            data.append(" ".join(map(str, (len(values), *values))))
            rows = sorted(set(permutations(values)))
            output.extend(" ".join(map(str, row)) for row in rows)
            output.append(str(len(rows)))
        yield "all-small-arrays", ("\n".join(data) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "compress_queries":
        arrays = [xs for n in range(5) for xs in product((-2, 0, 2), repeat=n)]
        queries = tuple(range(-3, 4))
        data, output = [str(len(arrays))], []
        for values in arrays:
            keys = sorted(set(values))
            data.append(" ".join(map(str, (len(values), *values, len(queries), *queries))))
            output.append(f"{len(keys)} {'No' if keys else 'Yes'}")
            output.append(" ".join(str(keys.index(v)) for v in values))
            output.extend(f"{i} {key}" for i, key in enumerate(keys))
            output.extend(f"{bisect_left(keys, q)} {bisect_right(keys, q)}" for q in queries)
        yield "all-small-arrays", ("\n".join(data) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "graph_partitions":
        # Compute an independent oracle using transitive closure on all directed
        # graphs of up to three vertices, including every choice of self-loops.
        cases, answers = [], []
        for n in range(4):
            for mask in range(1 << (n * n)):
                edges = [(i, j) for i in range(n) for j in range(n) if mask >> (i * n + j) & 1]
                reachable = [[(i, j) in edges for j in range(n)] for i in range(n)]
                for k in range(n):
                    for i in range(n):
                        for j in range(n):
                            reachable[i][j] |= reachable[i][k] and reachable[k][j]
                cyclic = any(reachable[i][i] for i in range(n))
                parts = [tuple(j for j in range(n) if i == j or reachable[i][j] and reachable[j][i])
                         for i in range(n)]
                same = sum(1 << (i * n + j) for i, part in enumerate(parts) for j in part)
                cases.append(" ".join(map(str, [n, len(edges), *(v for edge in edges for v in edge)])))
                answers.append(f"{'No' if cyclic else 'Yes'} {len(set(parts))} {same}")
        yield "all-directed-graphs", ("\n".join([str(len(cases)), *cases]) + "\n").encode(), 0, ("\n".join(answers) + "\n").encode(), b""
    # Generated cases reproduce the byte counts from Rusk 0.1.1 tests/buffered_io.rs.
    if group.name == "io_token_boundary":
        token = b"x" * 131100
        ends = b"9223372036854775807 " + token + b" -9223372036854775808"
        yield "cross-buffer", b" " * 65530 + b"+" + ends, 0, ends + b"\n", b""
    elif group.name == "io_integer_boundary":
        zeros = b"0" * 40
        yield "long-integers", b" " * 65529 + b"+" + zeros + b"42 -" + zeros + b"7", 0, b"42 -7\n", b""
        error = f"{group}/main.rusk:1:4: invalid integer input\n".encode()
        yield "long-invalid", zeros + b"x", 1, b"", error
    elif group.name == "io_integer_edge":
        for index, (token, message) in enumerate([
            (b"9223372036854775808", "integer input out of range"),
            (b"-9223372036854775809", "integer input out of range"),
            (b"+", "invalid integer input"), (b"--1", "invalid integer input"),
            (b"12x", "invalid integer input"),
            (b"", "unexpected EOF"),
        ]):
            error = f"{group}/main.rusk:1:4: {message}\n".encode()
            yield f"invalid-at-edge-{index}", b" " * 65530 + token, 1, b"", error
    elif group.name == "rebind_slots":
        # Rusk 0.1.1 tests/e2e.rs uses these exact 300 operations and prints after every one.
        seed = 314
        def next_word():
            nonlocal seed
            seed = (seed * 6364136223846793005 + 1) % (1 << 64)
            return seed >> 32

        cells = [[0] for _ in range(8)]
        data = ["300"]
        output = []
        for _ in range(300):
            op, a, b, value = next_word() % 5, next_word() % 8, next_word() % 8, next_word() % 21 - 10
            data.append(f"{op} {a} {b} {value}")
            if op == 0:
                cells[a] = [value]
            elif op == 1:
                cells[a][0] = value
            elif op == 2:
                cells[a] = cells[b]
            elif op == 3:
                cells[a][0] += value
            else:
                cells[a] = cells[b].copy()
            output.append(" ".join(str(cell[0]) for cell in cells))
        yield "object-model", ("\n".join(data) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "integer_extrema_division":
        pairs = [(a, b) for a in range(-12, 13) for b in range(-12, 13)]
        data = [str(len(pairs))]
        output = []
        for a, b in pairs:
            data.append(f"{a} {b}")
            lo, hi = sorted((a, b))
            output.append(f"{lo} {hi} {lo} {hi}")
            if b:
                q, r = divmod(a, b)
                output.append(f"{q} {r}")
        yield "signed-pairs", "\n".join(data).encode(), 0, ("\n".join(output) + "\n").encode(), b""
    elif group.name == "contains":
        rng = random.Random(211)
        for i in range(32):
            text = bytes(rng.choices(b"abcx\0", k=rng.randrange(64)))
            if i % 2 and text:
                start = rng.randrange(len(text))
                needle = text[start:rng.randrange(start, len(text) + 1)]
            else:
                needle = bytes(rng.choices(b"abcx\0", k=rng.randrange(12)))
            expected = b" ".join(b"Yes" if flag else b"No" for flag in (needle in text, b"x" in text))
            yield f"search-{i}", text + b"\n" + needle + b"\n", 0, expected + b" Yes No\nYes Yes No\nNo Yes\nYes No\n", b""
    elif group.name == "suffix_bytes":
        rng = random.Random(144)
        alphabet = bytes(b for b in range(128) if b not in (10, 13))
        texts = [b"", b"x", b"\0", b"\x7f\0\r\x7f", alphabet, b"ab" * 128, b"x" * 257]
        texts.extend(bytes(rng.choices(chars, k=n)) for chars in (alphabet, b"ab\0\x7f")
                     for n in (2, 3, 5, 16, 31, 64, 127, 256))
        for index, text in enumerate(texts):
            def common(i, j):
                return next((k for k, (a, b) in enumerate(zip(text[i:], text[j:])) if a != b),
                            len(text) - max(i, j))
            order = sorted(range(len(text)), key=lambda i: text[i:])
            lcp = [common(i, j) for i, j in zip(order, order[1:])]
            z = [common(0, i) for i in range(len(text))]
            output = "".join(" ".join(map(str, seq)) + "\n" for seq in (order, lcp, z))
            yield f"bytes-{index}", text + b"\n", 0, output.encode(), b""
    elif group.name == "suffix_array":
        rng = random.Random(141)
        for n in [0, 1, 2, 7, 31, 64, 127, 256]:
            for label, values in [("equal", [7] * n), ("mixed", rng.choices(range(-5, 5), k=n))]:
                order = sorted(range(n), key=lambda i: values[i:])
                common = [next((k for k, (a, b) in enumerate(zip(values[i:], values[j:])) if a != b),
                               n - max(i, j)) for i, j in zip(order, order[1:])]
                output = "".join(" ".join(map(str, seq)) + "\n" for seq in (order, common))
                yield (f"{label}-{n}", " ".join(map(str, [n, *values])).encode(), 0,
                       output.encode() + b"5 3 1 0 4 2\n1 3 0 0 2\n0 0 0\n", b"")
    elif group.name == "rep_bounds":
        low, high = -2**63, 2**63 - 1
        bounds = [(a, b, step) for a, b in [(low, low + 7), (high - 7, high), (-8, 11),
                                               (high, low), (7, 7)]
                  for step in (1, 2, 3, 6, high)]
        bounds += [(low, high, high - k) for k in range(4)]
        for a, b, step in bounds:
            values = range(a, b, step)
            output = "".join(" ".join(map(str, seq)) + "\n" for seq in (values, reversed(values)))
            yield f"bounds-{a}-{b}-{step}", f"{a} {b} {step}".encode(), 0, output.encode(), b""
    elif group.name == "modular_power":
        limit = 2**63 - 1
        for base in (-2**63, -2, 0, 3037000500, limit - 1, limit):
            for exponent in (0, 1, 2, limit):
                for modulus in (1, 17, 3037000501, limit):
                    data = f"{base} {exponent} {modulus}\n".encode()
                    expected = f"{pow(base, exponent, modulus)}\n".encode()
                    yield f"pow-{base}-{exponent}-{modulus}", data, 0, expected, b""
    elif group.name == "search_callbacks":
        endpoints = (-2**63, -2**63 + 1, -1, 0, 1, 2**63 - 2, 2**63 - 1)
        cases = [(lo, hi, target) for lo, hi, target in product(endpoints, repeat=3) if lo <= hi]
        rng = random.Random(819)
        for _ in range(256):
            lo, hi = sorted(rng.randrange(-2**63, 2**63) for _ in range(2))
            cases.append((lo, hi, rng.randrange(-2**63, 2**63)))
        data = f"{len(cases)}\n" + "".join(f"{lo} {hi} {t}\n" for lo, hi, t in cases)
        output = "".join(f"{max(lo, min(t, hi))}\n" for lo, hi, t in cases)
        output += "123No\n123Yes\nYes No\n15 5 6 8 11 15\n5 5\n"
        yield "signed-boundaries", data.encode(), 0, output.encode(), b""
    elif group.name == "scalar_math":
        extremes = (-2**63, -2**63 + 1, -1, 0, 1, 2**63 - 1)
        for a, b in product(extremes, extremes[1:]):
            low, high = min(a, b), max(a, b)
            output = f"{low} {high} {low} {high}\n{abs(b)}\n"
            yield f"extremes-{a}-{b}", f"{a} {b}\n".encode(), 0, output.encode(), b""
    elif group.name == "grid_bfs":
        # Same boards as the pinned e2e test. Compute distances independently.
        seed = 7
        h, w = 6, 7
        for case in range(30):
            rows = []
            for _ in range(h):
                row = ""
                for _ in range(w):
                    seed = (seed * 6364136223846793005 + 1) % (1 << 64)
                    row += "#" if seed >> 61 == 0 else "."
                rows.append(row)
            distance = {(0, 0): 0} if rows[0][0] == "." else {}
            queue = deque(distance)
            while queue:
                r, c = queue.popleft()
                for i, j in ((r + 1, c), (r - 1, c), (r, c + 1), (r, c - 1)):
                    if 0 <= i < h and 0 <= j < w and rows[i][j] == "." and (i, j) not in distance:
                        distance[i, j] = distance[r, c] + 1
                        queue.append((i, j))
            data = f"{h} {w}\n" + "\n".join(rows) + "\n"
            expected = f"{distance.get((h - 1, w - 1), -1)}\n"
            yield f"oracle-{case}", data.encode(), 0, expected.encode(), b""
    elif group.name == "pinned_sort_search":
        # Reproduce tests/e2e.rs::prototype_sort_search_matches_linear_counting.
        seed = 19
        queries = list(range(-20, 21))
        for size in (0, 1, 2, 15, 80):
            values = []
            for _ in range(size):
                seed = (seed * 6364136223846793005 + 1) % (1 << 64)
                values.append((seed >> 32) % 31 - 15)
            tokens = [size, len(queries), *values, *queries]
            output = "".join(f"{sum(v <= q for v in values)}\n" for q in queries)
            yield f"linear-{size}", " ".join(map(str, tokens)).encode(), 0, output.encode(), b""
    elif group.name == "selection":
        rng = random.Random(1019)
        for length in [0, 1, 2, 3, 7, 8, 15, 16, 31, 127, 512]:
            values = [rng.randrange(-5, 6) for _ in range(length)]
            others = [rng.randrange(-7, 8) for _ in range((length + 3) // 2)]
            for label, a in [("mixed", values), ("descending", sorted(values, reverse=True))]:
                ordered = sorted(a)
                left, right = Counter(a), Counter(others)
                for k in sorted({0, length // 2, max(0, length - 1), length}):
                    rows = [[ordered[k]]] if k < length else []
                    rows.extend([ordered[:k], a[k:] + a[:k], sorted(a + others)])
                    for counts in (left | right, left & right, left - right,
                                   (left - right) + (right - left)):
                        rows.append(sorted(counts.elements()))
                    rows.append([len(rows[-1])])
                    stdin = " ".join(map(str, [length, len(others), k, *a, *others])).encode()
                    output = "".join(" ".join(map(str, row)) + "\n" for row in rows).encode()
                    yield f"{label}-{length}-{k}", stdin, 0, output, b""
    elif group.name == "permutation_steps":
        def line(row):
            return " ".join(map(str, row))

        cases, answers = [], []
        for n in range(6):
            for values in product((-1, 0, 1), repeat=n):
                rows = sorted(set(permutations(values)))
                i = rows.index(values)
                order = sorted(range(n), key=values.__getitem__)
                inverse = [order.index(j) for j in range(n)]
                start = i % (n + 1)
                end = start + (len(rows) - i) % (n - start + 1)
                cases.append([n, start, end, *values])
                # wt inserts a separator even when the trailing vector is empty.
                answers.extend([line(order), line(inverse),
                                ("Yes " if i + 1 < len(rows) else "No ") + line(rows[(i + 1) % len(rows)]),
                                ("Yes " if i else "No ") + line(rows[i - 1]),
                                line(values[:start] + values[start:end][::-1] + values[end:])])
        data = str(len(cases)) + "\n" + "".join(line(row) + "\n" for row in cases)
        output = "\n".join(answers) + "\n"
        yield "exhaustive-ternary", data.encode(), 0, output.encode(), b""
    elif group.name == "permutation":
        rng = random.Random(213)
        fixed_lines = (group / "mixed.out").read_bytes().splitlines(keepends=True)[2:]
        for length in [0, 1, 2, 3, 7, 8, 15, 16, 31, 32, 127, 128]:
            keys = rng.choices(["z", "a", "aaa", "b"], k=length)
            order = sorted(range(length), key=keys.__getitem__)
            inverse = sorted(range(length), key=order.__getitem__)
            lines = [" ".join(map(str, row)).encode() + b"\n" for row in (order, inverse)]
            stdin = " ".join([str(length), *keys]).encode()
            yield f"stable-{length}", stdin, 0, b"".join(lines + fixed_lines), b""
    elif group.name == "nested_order":
        # Use Python's lexicographic ordering as an independent oracle.
        pairs = [
            ([[1, 2], [3, 4]], [[1, 2], [3, 4]]),
            ([[0, 8], [1, 2]], [[0, 8], [1, 1]]),
            ([[-2**63]], [[2**63 - 1]]),
            ([[1, 0]], [[1], [2]]),
            ([list(range(1024))], [list(range(1023)) + [-1]]),
            ([[], []], []),
        ]
        for index, (a, b) in enumerate(pairs):
            tokens = []
            for rows in (a, b):
                tokens.extend((len(rows), len(rows[0]) if rows else 0))
                tokens.extend(x for row in rows for x in row)
            data = " ".join(map(str, tokens)).encode()
            answers = (a == b, a != b, a < b, a <= b, a > b, a >= b)
            yield f"order-{index}", data, 0, b" ".join(b"Yes" if x else b"No" for x in answers) + b"\n", b""
    elif group.name == "scalar_vectors":
        for name, data, detail in [("char-eof", b"2 A", "unexpected EOF"),
                                   ("char-non-ascii", b"2 A\xff", "non-ASCII input")]:
            error = f"{group}/main.rusk:1:12: {detail}\n".encode()
            yield name, data, 1, b"", error
    elif group.name == "boolean_input":
        flags = [b"Yes", b"No", b"true", b"false", b"1", b"0"]
        n = 2048
        tokens = [flags[i % len(flags)] for i in range(n)]
        data = f"{n} ".encode() + b"1 " + b" ".join(tokens) + b" No\n"
        output = f"Yes {n}\n".encode() + b" ".join([b"Yes", b"No"] * (n // 2)) + b"\nNo\n\n"
        yield "many-tokens", data, 0, output, b""
        for name, token in [("non-ascii", b"\xff"), ("suffix-nul", b"No\x00"), ("padding", b"00001")]:
            error = f"{group}/main.rusk:1:12: invalid boolean input\n".encode()
            yield name, b"0 " + token, 1, b"", error
    elif group.name == "mixed_input":
        yield "empty-lines", b"0\r\nA\r\n\r\n", 0, b"0  A  \n", b""
    elif group.name == "token_then_line":
        yield "embedded-nul", b"abc\t\x00x\r\nend\r", 0, b"abc 3 3\n\t\x00x end", b""
        yield "internal-cr", b"a\nq\rr\n", 0, b"a 0 3\n q\rr", b""


def compare_result(label, result, expected):
    actual = (result.returncode, result.stdout, result.stderr)
    if actual != expected:
        raise RuntimeError(f"{label}\nexpected {expected!r}\nreceived {actual!r}")


def verify_compact(rusk, work, groups, shard):
    sources = {p.parent.name: p for p in sorted(CASES.glob("*/main.rusk"))}
    if groups and (unknown := set(groups).difference(sources)):
        raise ValueError(f"unknown compact groups: {', '.join(sorted(unknown))}")
    cpp, program = work / "compact.cpp", work / "compact"
    checked = 0
    for group in select(groups or sources, shard):
        source = sources[group]
        args = [rusk, "transpile", source, "--target", "cpp"]
        ordinary = command(*args, capture_output=True).stdout
        command(*args, "--compact", "-o", cpp)
        compact = cpp.read_bytes()
        def provenance(data):
            return [line for line in data.splitlines() if line.startswith(b"// Rusk source JSON: ")]
        if not provenance(ordinary) or provenance(compact) != provenance(ordinary):
            raise RuntimeError(f"{group}: compact output changed source metadata")
        if len(compact) >= len(ordinary):
            raise RuntimeError(f"{group}: compact output did not shrink")
        command(CXX, "-std=c++20", "-pedantic-errors", "-O2", cpp, "-o", program)
        for name, stdin, status, stdout, stderr in fixtures(source.parent):
            compare_result(f"{group}/{name} (compact)", execute(program, stdin), (status, stdout, stderr))
            checked += 1
        print(f"compact: {group} ({len(ordinary)} -> {len(compact)} bytes)", flush=True)
    print(f"compact C++20: {checked} cases", flush=True)


def build_sanitized(rusk, source, program, backend):
    if backend == "cpp":
        cpp = program.with_suffix(".cpp")
        command(rusk, "transpile", source, "--target", "cpp", "-o", cpp)
        command(
            CXX, "-std=c++20", "-O1", "-no-pie", "-fsanitize=address,undefined",
            "-fno-sanitize-recover=undefined", cpp, "-o", program,
        )
        return

    ir = program.with_suffix(".ll")
    obj = program.with_suffix(".o")
    command(rusk, "transpile", source, "-o", ir)
    # Mark definitions for the ASan pass when Clang starts from LLVM IR.
    instrumented = re.sub(
        r"^(define [^\n]+) \{$", r"\1 sanitize_address {", ir.read_text(), flags=re.M
    )
    ir.write_text(instrumented)
    command(CLANG, "-Wno-override-module", "-O1", "-fsanitize=address", "-c", ir, "-o", obj)
    command(CC, "-no-pie", "-fsanitize=address", obj, "-lm", "-o", program)


def validate_programs(rusk, work, backend, groups=None, shard=None):
    program = work / "sanitized"
    env = dict(os.environ, ASAN_OPTIONS="halt_on_error=1:detect_leaks=1")
    checked = 0
    sources = {path.parent.name: path for path in sorted(CASES.glob("*/main.rusk"))}
    if groups and (unknown := set(groups).difference(sources)):
        raise ValueError(f"unknown sanitizer groups: {', '.join(sorted(unknown))}")
    for group in select(groups or sources, shard):
        source = sources[group]
        build_sanitized(rusk, source, program, backend)
        for name, stdin, status, stdout, stderr in fixtures(source.parent):
            compare_result(
                f"{source.parent.name}/{name}", execute(program, stdin, env=env),
                (status, stdout, stderr),
            )
            checked += 1
        if source.parent.name == "string_input_errors":
            token = b"0x" * 32768
            compare_result("64 KiB string", execute(program, token, env=env), (0, b"7\n" + token + b"\n", b""))
            checked += 1
    sanitizers = "ASan/LSan/UBSan" if backend == "cpp" else "ASan/LSan"
    print(f"{sanitizers} ({backend}): {checked} cases", flush=True)


def generated_input(name, rng):
    n = rng.randint(1, 40)
    q = rng.randint(1, 40)
    if name == "static_range_sum":
        values = " ".join(str(rng.randint(0, 10**9)) for _ in range(n))
        lefts = [rng.randrange(n) for _ in range(q)]
        ranges = "".join(f"{left} {rng.randint(left + 1, n)}\n" for left in lefts)
        return f"{n} {q}\n{values}\n{ranges}"
    if name == "binary_search":
        values = sorted(rng.sample(range(100), n))
        queries = rng.sample(range(110), q)
        return f"{n}\n{' '.join(map(str, values))}\n{q}\n{' '.join(map(str, queries))}\n"
    if name == "coin_change":
        target = rng.randint(1, 150)
        coins = [1] + sorted(rng.sample(range(2, target + 1), min(n - 1, target - 1)))
        return f"{target} {len(coins)}\n{' '.join(map(str, coins))}\n"
    if name == "modular_power":
        return f"{rng.randrange(-2**63, 2**63)} {rng.randrange(2**63)} {rng.randint(1, 2**63 - 1)}\n"
    if name == "longest_common_subsequence":
        words = ["".join(rng.choices("ABCabc012#", k=rng.randint(1, 90))) for _ in range(2)]
        return f"1\n{' '.join(words)}\n"
    height, width = n, q
    probability = rng.uniform(0, 0.55)
    rows = [["#" if rng.random() < probability else "." for _ in range(width)]
            for _ in range(height)]
    if rng.random() < 0.75:
        rows[0][0] = rows[-1][-1] = "."
    return f"{height} {width}\n" + "".join("".join(row) + "\n" for row in rows)


def reference_compiler(reference_root):
    revision = command(
        "git", "-C", reference_root, "rev-parse", "HEAD", capture_output=True, text=True
    ).stdout.strip()
    if revision != REFERENCE:
        raise RuntimeError(f"Expected Rusk 0.1.1 revision {REFERENCE}, found {revision}")
    return reference_root / "target/release/rusk"


def compile_reference(rusk, compiler, reference_root, source, cpp, name):
    """Check the unmodified 0.1 program through both CLI entry points."""
    compat = cpp.with_name("compat.cpp")
    compat.unlink(missing_ok=True)
    command(compiler, "compile", source, "-o", cpp, cwd=reference_root)
    command(
        rusk, "--compat=0.1", "compile", source, "-o", compat,
        cwd=reference_root, env=dict(os.environ, RUSK_LEGACY=str(compiler)),
    )
    if compat.read_bytes() != cpp.read_bytes():
        raise RuntimeError(f"{name}: compatibility CLI changed the original C++ output")
    if name == "resource_dependencies":
        generated = compat.read_bytes()
        for marker in (b"inline int zeta()", b"inline int alpha()"):
            if generated.count(marker) != 1:
                raise RuntimeError(f"{name}: expected one definition of {marker!r}")
        if generated.index(b"inline int zeta()") > generated.index(b"inline int alpha()"):
            raise RuntimeError(f"{name}: generated C++ uses alpha before its dependency")
        migrated = (CASES / name / "main.rusk").resolve()
        for entry, args, suffix in [(source, ["--compat=0.1"], ".hpp"), (migrated, [], ".rusk")]:
            paths = command(rusk, *args, "dependencies", entry, capture_output=True,
                            env=dict(os.environ, RUSK_LEGACY=str(compiler))).stdout.splitlines()
            expected = [entry, *(entry.parent / "lib" / file for file in
                                ["defs.rusk", "alpha" + suffix, "zeta" + suffix])]
            if sorted(paths) != sorted(map(os.fsencode, expected)):
                raise RuntimeError(f"{name}: missing or repeated dependency: {paths!r}")
    if name == "block_chars":
        for stage in ("hir", "lir"):
            direct, routed = cpp.with_suffix("." + stage), compat.with_suffix("." + stage)
            args = ["compile", source, "--emit", stage, "-o"]
            command(compiler, *args, direct, cwd=reference_root)
            command(rusk, "--compat=0.1", *args, routed, cwd=reference_root,
                    env=dict(os.environ, RUSK_LEGACY=str(compiler)))
            dump = routed.read_bytes()
            if not dump or dump != direct.read_bytes() or b"Probe" in dump or b"<diverged>" in dump:
                raise RuntimeError(f"{name}: invalid compatibility {stage} dump")
    if name == "packed_tree_actions":
        # The 0.1 regression also checks the storage ABI of the generated C++.
        # Only the compatibility target retains the original runtime classes.
        generated = compat.read_text()
        for marker in ("=RuskPackedValueArray<RuskRecord", "=RuskPackedValueArray<RuskModInt<998244353>",
                       "=RuskPackedValueArray<bool,", "->set_value(checked_index(",
                       "->at(checked_index(", "::Borrowed{"):
            if marker not in generated:
                raise RuntimeError(f"{name}: legacy storage marker missing: {marker}")


def compare_ports(rusk, work, reference_root):
    original_compiler = reference_compiler(reference_root)
    cpp = work / "reference.cpp"
    old, new, unoptimized = (work / name for name in ("reference", "native", "native-o0"))
    for name, original_source in PORTS.items():
        group = CASES / name
        source = reference_root / original_source
        compile_reference(rusk, original_compiler, reference_root, source, cpp, name)
        command(CXX, "-std=c++20", "-O2", cpp, "-o", old)
        command(rusk, "compile", group / "main.rusk", "-o", new)
        command(rusk, "compile", "-O0", group / "main.rusk", "-o", unoptimized)
        fixed = 0
        for case, stdin, status, stdout, stderr in fixtures(group):
            for program in (old, new, unoptimized):
                compare_result(f"{name}/{case} ({program.name})", execute(program, stdin), (status, stdout, stderr))
            fixed += 1
        rng = random.Random(20261205)
        for index in range(40):
            stdin = generated_input(name, rng).encode("ascii")
            original = execute(old, stdin)
            original.check_returncode()
            if original.stderr:
                raise RuntimeError(f"{name}/{index}: reference stderr {original.stderr!r}")
            for program in (new, unoptimized):
                compare_result(f"{name}/{index} ({program.name}) input {stdin!r}", execute(program, stdin), (0, original.stdout, b""))
        print(f"{name}: {fixed} fixed + 40 randomized inputs matched Rusk 0.1.1", flush=True)


def check_assignment_effects(rusk, work, reference_root, old):
    # The first assertion in this pinned test fails on 0.1.1. Exercise each
    # case independently so that it cannot mask regressions in later cases.
    suite = (reference_root / "tests/library_migration.rs").read_text()
    body = suite.split("fn derived_assignment_keeps_unknown_effects_and_propagates_copy_failures()", 1)[1]
    sources = re.findall(r'^\s*"([^"]+)",$', body.split("] {", 1)[0], re.M)
    diagnostics = [None, "cannot prove noescape for parameter 'x'", "cannot modify readonly access"]
    for index, (code, diagnostic) in enumerate(zip(sources, diagnostics, strict=True)):
        source = work / f"assignment-{index}.rusk"
        source.write_text(code)
        for flags in ([], ["--no-opt"]):
            outputs = []
            for driver in ([old], [rusk, "--compat=0.1"]):
                cpp = source.with_suffix(".cpp")
                cpp.unlink(missing_ok=True)
                result = subprocess.run([*driver, "compile", *flags, source, "-o", cpp],
                                        env=dict(os.environ, RUSK_LEGACY=str(old)),
                                        cwd=reference_root, capture_output=True, text=True, timeout=30)
                if diagnostic is None:
                    if result.returncode or not cpp.is_file():
                        raise RuntimeError(f"{driver}: expected accepted Row assignment: {result.stderr}")
                elif (not result.returncode or cpp.exists() or diagnostic not in result.stderr
                      or f"{source}:1:" not in result.stderr):
                    raise RuntimeError(f"{driver}: expected {diagnostic!r}: {result.stderr}")
                outputs.append((result.returncode, result.stdout, result.stderr,
                                cpp.read_bytes() if cpp.is_file() else None))
            if outputs[0] != outputs[1]:
                raise RuntimeError(f"{source}: compatibility CLI changed assignment behavior")


def access_examples(reference_root, harness):
    """Reproduce the additional code appended by the pinned documentation tests."""
    for page, constant, count, indices in [
        ("bindings", "BINDINGS", 4, range(4)),
        ("access", "ACCESS", 9, (0, 1, 2, 3, 4, 5, 8)),
        ("escape", "ESCAPE", 10, range(10)),
    ]:
        text = (reference_root / f"docs/reference/{page}.md").read_text()
        blocks = re.findall(r"^```(?:rusk|text)\n(.*?)^```$", text, re.M | re.S)
        pattern = (rf"let blocks = examples\({constant}, {count}\);\s+"
                   r"for \(index, suffix, expected\) in (\[.*?\]) \{")
        match = re.search(pattern, harness, re.S)
        if not match:
            raise ValueError(f"missing reference cases for {page}")
        cases = ast.literal_eval(match[1])
        if len(blocks) != count or [i for i, _, _ in cases] != list(indices):
            raise ValueError(f"incorrect reference coverage for {page}")
        for i, suffix, expected in cases:
            yield f"example_{page}_{i + 1:02d}", blocks[i] + "\n" + suffix, expected


def published_examples(reference_root):
    """Match each pinned runnable_examples call to a migrated program and its I/O."""
    harness = (reference_root / "tests/documentation.rs").read_text()
    calls = re.findall(
        r'runnable_examples\(\s*include_str!\("\.\./([^"]+)"\),\s*&(\[.*?\])\s*,?\s*\);',
        harness, re.S,
    )
    examples = {}
    for path, literals in calls:
        document = (reference_root / path).read_text()
        blocks = [part.split("```", 1)[0] for part in document.split("```rusk\n")[1:]]
        # The pinned Rust harness uses plain string pairs with escapes common
        # to Rust and Python. Never evaluate source code from the reference.
        cases = ast.literal_eval(literals)
        if path == "docs/library/extended.md":
            # 053343c added a third block without adding its expected output.
            names = ("example_permutations", "example_value_array", "example_multiset")
            cases.insert(1, ("", "red green\n"))
        else:
            label = Path(path).stem.lower().replace("-", "_")
            if path == "docs/getting-started/index.md":
                label = "getting_started"
            names = [f"example_{label}_{i:02d}" for i in range(1, len(blocks) + 1)]
        for name, block, (data, output) in zip(names, blocks, cases, strict=True):
            if name in examples:
                raise ValueError(f"duplicate example {name} in {path}")
            expected = [(data.encode(), 0, output.encode(), b"")]
            if [case[1:] for case in fixtures(CASES / name)] != expected:
                raise ValueError(f"{name}: fixture differs from {path} in 0.1.1")
            examples[name] = block.replace('include "examples/', f'include "{reference_root}/examples/')
    if len(calls) != 15 or len(examples) != 88:
        raise ValueError(f"incomplete 0.1.1 example coverage: {len(calls)} pages, {len(examples)} examples")
    for name, source, expected in access_examples(reference_root, harness):
        if [case[1:] for case in fixtures(CASES / name)] != [(b"", 0, expected.encode(), b"")]:
            raise ValueError(f"{name}: fixture differs from 0.1.1 documentation test")
        examples[name] = source
    return examples


def regression_groups(examples):
    pinned = {
        "lazy_copy_lifetime": "tests/fixtures/runtime/lazy_copy_lifetime.rusk",
        "lazy_copy_sharing": "tests/fixtures/runtime/lazy_copy_sharing.rusk",
        "tuple_output_lifetime": "tests/fixtures/runtime/tuple_output_lifetime.rusk",
        "tuple_comparison_lifetime": "tests/fixtures/runtime/tuple_comparison_lifetime.rusk",
        "hash_container_copies": "tests/fixtures/runtime/hash_collection_copies.rusk",
        "hash_unit_values": "tests/fixtures/runtime/dictionary_unit_values.rusk",
        "lazy_cached_state": "tests/fixtures/runtime/lazy_iterators.rusk",
        "judge_grl_1_a": "verification/aoj/grl_1_a.test.rusk",
        "judge_dsl_3_a": "verification/aoj/dsl_3_a.test.rusk",
        "judge_dsl_3_a_min_left": "verification/aoj/dsl_3_a_min_left.test.rusk",
        "judge_alds1_4_d": "verification/aoj/alds1_4_d.test.rusk",
        "judge_itp1_4_d_fold": "verification/aoj/itp1_4_d_fold.test.rusk",
        "judge_alds1_2_c": "verification/aoj/alds1_2_c.test.rusk",
        "judge_point_set_range_composite": "verification/library_checker/point_set_range_composite.test.rusk",
        "pattern_pairs": "verification/aoj/itp1_3_c_patterns.test.rusk",
        "pattern_digits": "verification/aoj/itp1_8_b.test.rusk",
        "migrate_copied_recursion": "tests/fixtures/functions/copied_recursion.rusk",
        "migrate_function_families": "tests/fixtures/functions/function_families.rusk",
        "migrate_local_generics": "tests/fixtures/functions/local_generics.rusk",
        "migrate_local_types": "tests/fixtures/functions/local_types.rusk",
        "migrate_native_captures": "tests/fixtures/functions/native_captures.rusk",
        "grid_bfs": PORTS["grid_bfs"],
        "block_chars": "examples/language/blocks_and_labels.rusk",
        "pinned_sort_search": "examples/algorithms/sort_search.rusk",
        "legacy_hash_policies": "tests/fixtures/runtime/hash_key_policies.rusk",
        "cyclic_graph_copy": "tests/fixtures/library/graph_copy.rusk",
        "legacy_numeric_operators": "tests/fixtures/library/numeric_operators.rusk",
        "language_features": "tests/fixtures/language/features.rusk",
        "shared_copy_assignment": "tests/fixtures/library/shared_copy_assignment.rusk",
        "vector_output_lifetime": "tests/fixtures/runtime/vector_output_lifetime.rusk",
        "iterator_state_copies": "tests/fixtures/runtime/iterator_state_copies.rusk",
        "iterator_shared_owners": "tests/fixtures/runtime/iterator_shared_owners.rusk",
        "lazy_assignment_retention": "tests/fixtures/runtime/lazy_assignment_retention.rusk",
        "vector_ordering_lifetime": "tests/fixtures/runtime/vector_ordering_lifetime.rusk",
        "vector_comparison_lifetime": "tests/fixtures/runtime/vector_comparison_lifetime.rusk",
        "hash_collection_operations": "tests/fixtures/runtime/hash_collection_operations.rusk",
        "hash_collection_iterators": "tests/fixtures/runtime/hash_collection_iterators.rusk",
        "boolean_generic_tags": "examples/language/value_arguments.rusk",
        "block_control": "tests/fixtures/language/control_flow.rusk",
        "coalesce_payloads": "tests/fixtures/runtime/coalesce_protocols.rusk",
    }
    shared_cases = ("aggregate_unit_equality", "aggregate_equality_hooks", "output_endings", "overload_duplicates", "overload_rank", "overload_rank_reverse", "overload_repeated", "overload_zero",
                    "contest_helper_errors", "pinned_sum_overflow", "pinned_abs_overflow",
                    "language_features", "hash_collection_iterators", "hash_collection_operations", "shared_copy_assignment", "vector_output_lifetime", "iterator_state_copies", "iterator_shared_owners", "lazy_assignment_retention", "vector_ordering_lifetime", "vector_comparison_lifetime",
                 "function_families", "callback_result", "specialized_functions", "callback_structures", "callback_boundaries",
                 "callback_heap", "assignment_values", "update_hooks", "typed_updates", "minmax_precedence", "minmax_updates", "minmax_payloads", "minmax_evaluation", "block_values", "block_exits", "block_value_control", "unit_values", "iterator_adapters", "iterator_callbacks", "iterator_collections", "iterator_errors", "iterator_states", "stepped_adapters", "callback_order", "key_sort_lifetime", "selection_numeric", "range_values", "range_errors", "hash_protocol", "callback_scan", "callback_errors", "rerooting_states", "record_operators", "counter_mex", "mex_updates", "ordered_set", "multiset", "slices", "slice_errors", "container_sequences", "modint", "group_potentials", "integer_parameters", "modular_operations", "modular_errors", "int128", "int128_checked", "shortest_paths", "tree_queries", "congruences", "spanning_forest", "lazy_segment_tree", "persistent_segment_tree", "algorithms_and_structures", "persistent_versions", "persistent_errors", "packed_segment_tree", "lazy_range_updates", "segment_tree_errors", "fixed_array", "packed_bits", "sequence_errors", "bigint_arithmetic", "bigint_values", "bigint_io", "scalar_conversions", "bigint_errors", "float_values", "float_powers", "numeric_operator_types", "concat_copy", "caller_locations", "compiler_metadata", "float_tokens", "float_decimal", "float_errors", "wide_values",
                 "ordered_dictionary", "ordered_operations", "hash_operations", "hash_collisions", "hash_updates",
                 "mixed_input", "token_then_line", "io_token_boundary", "io_integer_boundary", "io_integer_edge", "read_existing", "block_control",
                 "sequence_iteration", "sequence_iteration_mutation", "boolean_input", "boolean_type_arguments", "boolean_generic_defaults", "boolean_generic_tags", "scalar_vectors", "scalar_constructors", "nested_vectors", "nested_order", "grouped_input", "contains", "do_while", "suffix_array", "lcp_errors", "lcp_int_errors", "rep_control", "option_aggregate", "option_find", "match", "or_patterns", "ordering", "truth_operators", "truth_input", "operator_examples", "tuple_total_order", "tuple_field_order", "order_hook_counts", "enum_tags", "union_find", "rollback_union_find", "rollback_history_copy", "prime_sieve_api", "graph_api", "graph_input", "graph_input_errors", "graph_partitions", "tree_api", "tree_errors", "tree_input", "tuple_iteration_copy", "tuple_binding_copy", "tuple_assignments", "custom_tuple_readers", "tuple_input_errors", "potential_union_find", "value_arrays", "type_aliases", "ref_migration", "rebind_slots", "ordered_extrema", "integer_extrema_division", "let_else", "pattern_scope_migration", "explicit_copy", "string_literal_bytes", "option_guards", "option_patterns", "option_values", "coalesce_protocols", "coalesce_payloads", "generic_records", "generic_record_tags", "generic_record_layouts", "range_sum_trees", "range_sum_queries", "range_sum_tree_errors", "rectangle_snapshots", "rectangle_updates", "rectangle_errors", "rectangle_fields", "compress_api", "compress_order", "compress_errors", "compress_queries", "deque_api", "deque_operations", "deque_errors", "deque_versions", "contest_tables", "coalesce_hook_error", "option_input", "option_unwrap_error", "labeled_loops", "rep_bounds", "rep_step_error", "standard_functions", "standard_algorithms", "algorithm_preconditions", "standard_sum", "selection", "selection_errors", "numeric_sequences", "overloads", "named_arguments", "named_overloads", "named_standard_arguments", "named_input", "graph_input_rebinding", "named_enumerate", "generic_functions", "generic_order", "permutation", "permutation_cursor", "permutation_cursor_state", "permutation_cursor_errors", "permutation_rows", "iterator_protocol", "scalar_math")
    source_pairs = sorted(path.parent.parent.name for path in CASES.glob("*/v0.1/main.rusk"))
    return pinned, list(dict.fromkeys((*shared_cases, *pinned, *source_pairs, *examples)))


def check_sequence_rejections(rusk, work, reference_root):
    """Distinguish old alias violations from read-only operations in Rusk 0.2.0."""
    suite = (reference_root / "tests/standard_expansion.rs").read_text()

    def rows(test):
        body = suite.split(f"fn {test}()", 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
        return ast.literal_eval("[" + body + "]")

    reads = rows("readonly_and_value_reads_cannot_silently_mutate_copies")
    mutations = rows("mutation_during_lazy_iteration_and_callbacks_is_detected")
    if (len(reads), len(mutations)) != (8, 5):
        raise ValueError("expected eight access and five mutation cases")
    errors = [
        (reads[0], "ValueArray indexing returns a readonly copy"),
        (reads[5], "ReadonlySlice"),
        (reads[6], "ReadonlySlice"),
        (reads[7], "expected Array<Int, 3>, got Array<Int, 2>"),
        *((mutations[i][0], "captured variable 'a' is read-only") for i in (0, 3, 4)),
    ]
    source, output = work / "sequence.rusk", work / "sequence.out"
    for code, message in errors:
        source.write_text(code.replace(":=", "="))
        for backend in ("llvm-ir", "cpp"):
            result = subprocess.run([rusk, "transpile", source, "--target", backend, "-o", output],
                                    capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or message not in result.stderr or output.exists()
                    or f"{source}:1:" not in result.stderr):
                raise RuntimeError(f"{backend}: expected {message!r} for {code}: {result}")


def check_removed_multiset_erase(rusk, old, work):
    # MultiSet exposes erase_one and erase_all. Only OrderedSet has erase.
    source = work / "removed.rusk"
    for driver, binding, diagnostic in [
        ([old, "compile"], ":=", "no matching function 'erase'"),
        ([old, "compile", "--no-opt"], ":=", "no matching function 'erase'"),
        ([rusk, "transpile"], "=", "no matching overload of 'erase'"),
        ([rusk, "transpile", "--target", "cpp"], "=", "no matching overload of 'erase'"),
    ]:
        source.write_text(f"let m {binding} MultiSet::<Int>();m.erase(1);")
        target = work / "removed.out"
        result = subprocess.run([*driver, source, "-o", target], capture_output=True, text=True, timeout=30)
        if result.returncode != 1 or diagnostic not in result.stderr or target.exists():
            raise RuntimeError(f"{driver}: expected MultiSet.erase rejection, got {result}")


def check_old_compact(rusk, old, root, original, group, legacy_cases, work):
    # Two pinned tests check optimized C++ spelling even with --no-opt.
    # Exercise all their programs in both modes independently of those checks.
    cpp = work / "old-compact.cpp"
    routed = work / "routed-compact.cpp"
    binary = work / "old-compact"
    for extra in ([], ["--no-opt"]):
        args = ["compile", original, "--compact", *extra, "-o"]
        command(old, *args, cpp, cwd=root)
        command(rusk, "--compat=0.1", *args, routed, cwd=root,
                env=dict(os.environ, RUSK_LEGACY=str(old)))
        if cpp.read_bytes() != routed.read_bytes():
            raise RuntimeError(f"{group}: 0.1 compact C++ differs through compatibility CLI")
        command(CXX, "-std=c++20", "-O2", cpp, "-o", binary)
        for name, data, status, output, error in fixtures(group):
            expected = legacy_cases.get(name, (status, output, error))
            compare_result(f"{group}/{name} (0.1 compact {extra})", execute(binary, data), expected)


def check_binding_contracts(rusk, work, reference_root, old):
    """0.1 distinguishes rebinding from updating an object, including in IR dumps."""
    source = work / "binding.rusk"
    env = dict(os.environ, RUSK_LEGACY=str(old))

    def compare(text, stage, errors=()):
        source.write_text(text)
        results = []
        for label, driver in (("direct", [old]), ("compat", [rusk, "--compat=0.1"])):
            with TemporaryDirectory(dir=work) as tmp:
                output = Path(tmp) / "binding.out"
                result = subprocess.run([*driver, "compile", "--emit", stage, source, "-o", output],
                                        cwd=reference_root, env=env, capture_output=True, timeout=30)
                if (result.returncode != int(bool(errors)) or output.exists() == bool(errors)
                        or any(msg.encode() not in result.stderr for msg in errors)):
                    raise RuntimeError(f"{label} {stage}: {text}: {result}")
                results.append((result.stdout, result.stderr, None if errors else output.read_bytes()))
        if results[0] != results[1]:
            raise RuntimeError(f"0.1 binding output differs via compatibility CLI: {stage}: {text}")
        return results[0][2]

    for stage in ("ast", "hir", "lir"):
        dump = compare("fixed let x:=1;rebindable let y:=x;y:=2;wt x,y;", stage)
        if (b"Fixed" not in dump or b"Rebindable" not in dump
                or (stage != "ast" and b"AnnotateBinding" not in dump)):
            raise RuntimeError(f"{stage}: missing binding annotations")
    for stage in ("hir", "lir", "cpp"):
        compare("fixed let x: Int;\nif true {x := 1;}\nx := 2;\n", stage,
                (f"{source}:3:", f"{source}:1:", "binding declared here", "fixed modifier is here"))

    suite = (reference_root / "tests/bindings.rs").read_text()
    for prefix, count in (("initialized_fixed_bindings", 9), ("conditional_initialization", 8)):
        body = suite.split("fn " + prefix, 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
        cases = ast.literal_eval("[" + body + "]")
        if len(cases) != count:
            raise ValueError(f"unexpected pinned {prefix} case count")
        for case in cases:
            compare(case, "cpp", (f"{source}:1:", "cannot rebind fixed variable"))
    for modifiers, reason in (("fixed fixed", "duplicate"), ("rebindable rebindable", "duplicate"),
                              ("fixed rebindable", "conflicting"), ("rebindable fixed", "conflicting")):
        compare(f"{modifiers} let x:=1;", "cpp", (f"{source}:1:", reason + " binding modifier"))
    compare("fn f(fixed x:Int){}fn f(rebindable x:Int){}f(1);", "cpp", ("ambiguous call",))


def check_captured_set_update(rusk, work):
    # In 0.1 the callback mutates the iterated set and invalidates its cursor.
    # A 0.2 capture cannot be passed as a mutable ref. Use an explicit loop.
    source = work / "captured-set.rusk"
    source.write_text("let s=Set::<Int>();s.insert(1);wt s.map((x:Int)=>s.insert(2)).to_vec();")
    for backend in ("llvm-ir", "cpp"):
        output = work / "captured-set.out"
        result = subprocess.run([rusk, "transpile", source, "--target", backend, "-o", output],
                                capture_output=True, text=True, timeout=30)
        if (result.returncode != 1 or output.exists() or f"{source}:1:" not in result.stderr
                or "argument 1 of 'insert' must be a variable for a 'ref' parameter" not in result.stderr):
            raise RuntimeError(f"{backend}: expected captured set mutation rejection: {result}")


def check_minmax_rejections(rusk, work, reference_root):
    suite = (reference_root / "tests/minmax.rs").read_text()
    body = suite.split("fn invalid_operands_targets", 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
    cases = ast.literal_eval("[" + body + "]")
    messages = ["requires ordered operands", "before initialization", 'unexpected "<?="',
                "do not support ordering", "expects Bool from '__lt__'"]
    for (case, message), native in zip(cases, messages, strict=True):
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-minmax.rusk",
                                    case, case.replace(":=", "="), message, native)


def check_generic_specializations(rusk, work, reference_root, old):
    compare_invalid_programs(rusk, work, reference_root, "generics",
                             "generic_specialization_failures_have_source_context", 12)
    source = work / "bad-specialization.rusk"
    source.write_text("fn bad<T>(value:T)->Int { return value.missing; }\nwt bad(1);")
    for driver in ([old, "compile"], [rusk, "transpile"], [rusk, "transpile", "--target", "cpp"]):
        output = work / "bad-specialization.out"
        result = subprocess.run([*driver, source, "-o", output], capture_output=True, text=True, timeout=30)
        if (result.returncode != 1 or output.exists() or "while instantiating" not in result.stderr
                or not all(f"{source}:{line}:" in result.stderr for line in (1, 2))):
            raise RuntimeError(f"{driver}: missing specialization context: {result}")


def check_value_signature(rusk, work, old):
    source = work / "value-signature.rusk"
    original = (CASES / "value_signature/v0.1/main.rusk").read_bytes()
    for compiler in (old, rusk):
        source.write_bytes(original)
        formatted = command(compiler, "fmt", source, capture_output=True).stdout
        if b"Slots<T, N: Int, B: Bool>" not in formatted or b"offset::<-7>" not in formatted:
            raise RuntimeError(f"{compiler}: incorrect value arguments in {formatted!r}")
        source.write_bytes(formatted)
        info = json.loads(command(compiler, "doc", "--file", source, "--json", capture_output=True).stdout)
        slots = [entry for entry in info["entries"] if entry["name"] == "Slots"]
        if len(slots) != 1 or slots[0]["type_parameters"] != ["T", "N: Int", "B: Bool"]:
            raise RuntimeError(f"{compiler}: incorrect value parameter metadata: {slots}")


def check_local_declarations(rusk, work, reference_root, old):
    source = work / "local-declarations.rusk"
    suite = (reference_root / "tests/local_functions.rs").read_text()
    body = suite.split("fn unreachable_capture_initializers", 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
    cases = ast.literal_eval("[" + body + "]")
    if len(cases) != 5:
        raise ValueError("unexpected unreachable capture corpus")
    for case in cases:
        native = case.replace(":=", "=").replace("<T>(x:T)", "(x:Int)")
        compare_migrated_diagnostic(rusk, reference_root, source, case, native,
                                    "used before initialization", "used before initialization: 'n'")
    for case, before, after in [
        ("{fn f(x:Int){} fn f(x:Int){} f(1);}", "ambiguous call", "duplicate local function 'f'"),
        ("{fn f(){} let f:=1;}", "conflicts with function", "duplicate variable 'f'"),
        ("fn outer(f:Int){fn f(){} }", "conflicts with variable", "conflicts with variable"),
        ("{fn unused(){wt missing;} }", "unknown variable", "undefined variable 'missing'"),
    ]:
        compare_migrated_diagnostic(rusk, reference_root, source, case, case.replace(":=", "="), before, after)

    # The old overload set was legal until called. Rusk 0.2.0 diagnoses it at declaration.
    source.write_text("{fn f(x:Int){} fn f(x:Int){} } wt 1;")
    cpp = work / "unused-overload.cpp"
    compile_reference(rusk, old, reference_root, source, cpp, "unused local overload")
    program = work / "unused-overload"
    command(CXX, "-std=c++20", cpp, "-o", program)
    compare_result("unused local overload", execute(program, b""), (0, b"1\n", b""))
    result = subprocess.run([rusk, "transpile", source, "-o", program.with_suffix(".ll")],
                            capture_output=True, text=True, timeout=30)
    if result.returncode != 1 or "duplicate local function 'f'" not in result.stderr:
        raise RuntimeError(f"expected duplicate local function: {result}")


def check_callback_errors(rusk, work, reference_root):
    suite = (reference_root / "tests/higher_order.rs").read_text()
    body = suite.split("fn mutation_and_invalid_callback_signatures_fail_safely()", 1)[1].split("#[test]", 1)[0]
    mutations, signatures = [
        ast.literal_eval("[" + rows + "]")
        for rows in re.findall(r"for source in \[(.*?)\] \{", body, re.S)
    ]
    if len(mutations) != 3 or len(signatures) != 4:
        raise ValueError("unexpected pinned callback corpus")
    # Mutating a captured input used to fail when the iterator noticed a
    # structural change. The new compiler rejects the write during lowering.
    cases = [(code, "captured variable 'a' is read-only") for code in mutations]
    cases.extend(zip(signatures, ["no matching overload of 'map'", "expected Bool, got Int",
                                  "expected Bool, got Int", "cannot assign Bool"], strict=True))
    cases.extend([
        ("fn choose(x:Int){}fn choose(x:Int){}let operation:=choose;operation(0);",
         "ambiguous call to 'choose'"),
        ("{let n:=0;let operation:=next;fn next(value:Int)->Int{return n;}operation(0);}",
         "before initialization: 'next'"),
        ("fn apply<F,R>(f:F,x:Int)->R{return f(x);}fn select<T>(x:T)->Int{return 1;}"
         'fn select<T>(x:T)->Str{return "a";}let result:Int=apply(select,0);',
         "ambiguous generic call to 'select'"),
    ])
    source, output = work / "callback.rusk", work / "callback.out"
    for code, message in cases:
        source.write_text(code.replace(":=", "="))
        for backend in ("llvm-ir", "cpp"):
            result = subprocess.run([rusk, "transpile", source, "--target", backend, "-o", output],
                                    capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or output.exists() or f"{source}:1:" not in result.stderr
                    or message not in result.stderr):
                raise RuntimeError(f"{backend}: expected {message!r} for {code}: {result}")


def check_grammar_boundaries(rusk, old, work):
    source = work / "invalid-grammar.rusk"
    for code in [
        "wt [1,2,];", "fn f(x:Int){}f(1,);", "fn f(x:Int,){}", "fn f<T,>(){}",
        "fn f<T>(){}f::<Int,>();", "let x:(Int,Int,):=(1,2);", "wt (1,);", "wt ();",
        "for (a,b,) in [(1,2)] {wt a,b;}", "wt (1,2),;", "wt 0xFF;", "wt 1_000;",
        "let 名前:=1;", "/* block */ wt 1;", "let x:=1;x++;", "let x:=1;x--;",
        "loop{break 42;}", "outer:{break outer;}",
    ]:
        for compiler, mode, program in [(old, "compile", code), (rusk, "transpile", code.replace(":=", "="))]:
            source.write_text(program)
            output = work / "unexpected-output"
            result = subprocess.run([compiler, mode, source, "-o", output], capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or output.exists() or str(source) not in result.stderr
                    or "syntax error" not in result.stderr):
                raise RuntimeError(f"{compiler}: expected syntax error for {program}: {result.stderr}")


def check_type_operations(rusk, reference_root, work):
    for code, old_message, message in [
        ('wt "あ";', "ASCII", "ASCII"),
        ("wt 1+2.0;", "__add__", "unsupported operand types"),
        ("let x:=None;", "None", "cannot infer"),
        ("let x:=[1];wt x[0..1];", "__getitem__", "expected Int"),
        ("wt 1<=>2<=>3;", "cannot be chained", "syntax error"),
        ("wt 1..2..3;", "cannot be chained", "syntax error"),
        ("in x:Vec<Int>;", "array input requires", "array input requires"),
        *((f"in x:{t};", "no input reader", "no input reader") for t in ("Unit", "Option<Int>")),
        *((f"if {x} {{}}", "__bool__", "no truth conversion") for x in ("1.0", "(1,2)", "{}")),
        *((f"wt {x};", "__write__", "no output writer")
          for x in ("Some(1)", "Dict::<Int,Int>()", "Set::<Int>()", "{}")),
        *((f"wt {x}=={x};", "__eq__", "do not support equality")
          for x in ("{}", "Some({})", "Dict::<Int,Int>()", "Set::<Int>()", "Some(Set::<Int>())")),
        ("struct R{d:Dict<Int,Int>;}let v:=R{d:Dict::<Int,Int>()};wt v==v;", "__eq__", "do not support equality"),
        ("let s:=Set::<Int>();wt s!=s;", "__ne__", "do not support equality"),
    ]:
        compare_migrated_diagnostic(rusk, reference_root, work / "type-operation.rusk",
                                    code, code.replace(":=", "="), old_message, message)


def compare_regressions(rusk, work, reference_root, groups=None, shard=None):
    old = reference_compiler(reference_root)
    examples = published_examples(reference_root)
    pinned, available = regression_groups(examples)
    selected = select(groups or available, shard)
    if "tuple_trailing_commas" in selected:
        check_grammar_boundaries(rusk, old, work)
    if "aggregate_equality_hooks" in selected:
        check_type_operations(rusk, reference_root, work)
    if "lazy_token" in selected:
        compare_migrated_diagnostic(
            rusk, reference_root, work / "unit-result.rusk",
            "let unused:=[1].map((x:Int)=>{});", "let unused=[1].map((x:Int)=>{});",
            "native nonunit reference", "no matching overload of 'map'")
    if "hash_token" in selected:
        compare_migrated_diagnostic(
            rusk, reference_root, work / "unit-key.rusk",
            "let unused:Dict<Unit,Int>;", "let unused=Dict::<Unit,Int>();",
            "__hash__", "__hash__")
    if "tuple_writers" in selected:
        source = "struct NoWriter{value:Int;}wt (1,NoWriter{value:2});"
        compare_migrated_diagnostic(rusk, reference_root, work / "tuple-write.rusk",
                                    source, source, "__write__", "no output writer for NoWriter")
    if "tuple_overloads" in selected:
        for name, hook, old_message, message in [
            ("NoOrder", "", "no matching native callable '__lt__'", "NoOrder values do not support ordering"),
            ("WrongOrder", "fn __lt__(a:WrongOrder,b:WrongOrder)->Int{return 1;}",
             "type mismatch", "expects Bool from '__lt__', got Int"),
        ]:
            source = f"struct {name}{{value:Int;}}{hook}wt (1,{name}{{value:2}})<(1,{name}{{value:3}});"
            compare_migrated_diagnostic(rusk, reference_root, work / "tuple-order.rusk",
                                        source, source, old_message, message)
    if "hash_constructor_overloads" in selected:
        for case, message in [
            ("struct Dict{value:Int;}", "duplicate type 'Dict'"),
            ("enum Set{Empty}", "duplicate type 'Set'"),
            ('extern type<K,V> Dict{cpp_name:"std::int64_t",}', "syntax error"),
        ]:
            compare_migrated_diagnostic(rusk, reference_root, work / "duplicate-hash.rusk",
                                        case, case, "duplicate type", message)
    if "record_recursive_types" in selected:
        compare_migrated_diagnostic(
            rusk, reference_root, work / "bad-copy.rusk",
            "struct Item{value:Int;}fn __copy__(x:Item)->Int{return 1;}let b=Item{value:2};",
            "struct Item{value:Int;}fn __copy__(x:Item)->Int{return 1;}let b=copy(Item{value:2});",
            "type mismatch", "return expects Item, got Int")
        declarations = work / "recursive.rusk"
        declarations.write_text("struct Direct{next:Direct;}enum Endless{Again(Endless)}"
                                "{struct Local{next:Local;}}struct A{next:B;}struct B{next:A;}")
        command(old, "compile", declarations, "-o", work / "old-recursive.cpp", cwd=reference_root)
        command(rusk, "transpile", declarations, "-o", work / "recursive.ll")
    if "family_lazy" in selected:
        check_callback_errors(rusk, work, reference_root)
    if "named_local_scope" in selected:
        check_local_declarations(rusk, work, reference_root, old)
    if "local_generic_forward" in selected:
        suite = (reference_root / "tests/local_generics.rs").read_text()
        body = suite.split("fn generic_capture_readiness", 1)[1].split(" in [", 1)[1].split("] {", 1)[0]
        cases = ast.literal_eval("[" + body + "]")
        if len(cases) != 3:
            raise ValueError("unexpected local generic capture corpus")
        for case in cases:
            # The three calls specialize T to Int. Keep the captured local
            # function in place to test its declaration point in Rusk 0.2.0.
            native = case.replace(":=", "=").replace("<T>(x:T)", "(x:Int)")
            compare_migrated_diagnostic(rusk, reference_root, work / "generic-capture.rusk",
                                        case, native, "capture environment", "before initialization")
    if "generic_identity" in selected:
        check_generic_specializations(rusk, work, reference_root, old)
    if "value_signature" in selected:
        check_value_signature(rusk, work, old)
    if "collection_changes" in selected:
        check_captured_set_update(rusk, work)
    if "binding_disjoint" in selected:
        check_binding_contracts(rusk, work, reference_root, old)
    if "min_string_update" in selected:
        check_minmax_rejections(rusk, work, reference_root)
    if "packed_mapping" in selected:
        check_sequence_rejections(rusk, work, reference_root)
    if "union_container_api" in selected:
        check_removed_multiset_erase(rusk, old, work)
    if "assignment_parameter_modes" in selected:
        check_assignment_effects(rusk, work, reference_root, old)
    source_cpp = work / "io.cpp"
    programs = [work / name for name in ("io-old", "io-llvm-o0", "io-llvm-o2", "io-cpp")]
    total = 0
    if groups and (unknown := set(groups).difference(available)):
        raise ValueError(f"unknown regression groups: {', '.join(sorted(unknown))}")
    for name in selected:
        group = CASES / name
        source = group / "main.rusk"
        original = reference_root / pinned[name] if name in pinned else source.resolve()
        if (legacy_source := group / "v0.1/main.rusk").is_file():
            original = legacy_source.resolve()
        if name in examples:
            original = work / (name + ".rusk")
            original.write_text(examples[name])
        if name in ("generic_order", "permutation", "scalar_math"):
            # Rusk 0.1.1 loads these standard functions implicitly.
            original = work / (name + ".rusk")
            include, body = source.read_text().split("\n", 1)
            assert include.startswith('include "../../../lib/algorithms/')
            original.write_text("\n" + body)
        compile_reference(rusk, old, reference_root, original, source_cpp, name)
        command(CXX, "-std=c++20", "-O2", source_cpp, "-o", programs[0])
        for flag, program in zip(("-O0", "-O2"), programs[1:3]):
            command(rusk, "compile", flag, source, "-o", program)
        command(rusk, "transpile", source, "--target", "cpp", "-o", source_cpp)
        if name == "record_recursive_types":
            forwards = re.findall(r"^struct Record[0-9]+;$", source_cpp.read_text(), re.M)
            if not forwards or len(forwards) != len(set(forwards)):
                raise RuntimeError(f"missing or duplicate forward declarations: {forwards}")
        command(CXX, "-std=c++20", "-O2", source_cpp, "-o", programs[3])
        if name == "format_control":
            formatted = work / "formatted.rusk"
            formatted.write_bytes(source.read_bytes())
            command(rusk, "fmt", "--write", formatted)
            command(rusk, "fmt", "--check", formatted)
            if formatted.read_bytes() == source.read_bytes():
                raise RuntimeError("formatter did not change the compact test program")
            for flag, before in zip(("-O0", "-O2"), programs[1:3]):
                after = work / "formatted"
                command(rusk, "compile", flag, formatted, "-o", after)
                expected = execute(before, b"")
                compare_result(f"{name} after fmt ({flag})", execute(after, b""),
                               (expected.returncode, expected.stdout, expected.stderr))
        # A group can record an intentional language change with 0.1-specific expectations.
        legacy_cases = {
            case: (status, output, error.replace(b"@SOURCE@", os.fsencode(original)))
            for case, _, status, output, error in fixtures(group / "v0.1")
        }
        if name in examples or name.startswith(("opt_", "binding_", "local_generic_", "named_local_", "family_")) or name in {
            "tuple_trailing_commas", "aggregate_unit_equality", "aggregate_equality_hooks", "reference_inference",
            "expression_snapshots", "operator_binding_order", "index_hooks",
            "option_generic_read", "option_unit_absent", "option_int_absent", "lazy_user_cursor",
            "aggregate_handle", "enum_owner_release", "enum_payload_detach", "enum_payload_snapshot",
            "hash_token", "hash_vector_detach", "lazy_copy_lifetime", "lazy_copy_sharing", "lazy_token",
            "option_unit_retention", "vector_score_copy", "vector_unit_copy", "iterator_shared_owners",
            "lazy_assignment_retention",
            "tuple_output_lifetime", "tuple_comparison_lifetime", "tuple_writers", "tuple_overloads", "tuple_nested_output",
            "enum_default_constructor", "record_recursive_types", "record_copy_dispatch", "hash_unit_values",
            "hash_constructor_overloads", "hash_container_copies", "hash_default_order", "lazy_cached_state",
            "shared_copy_assignment", "iterator_state_copies", "hash_collection_operations",
        }:
            unoptimized = work / "old-no-opt"
            command(old, "compile", "--no-opt", original, "-o", source_cpp, cwd=reference_root)
            command(CXX, "-std=c++20", "-O2", source_cpp, "-o", unoptimized)
            for case, data, status, output, error in fixtures(group):
                compare_result(f"{name}/{case} (0.1 --no-opt)", execute(unoptimized, data),
                               legacy_cases.get(case, (status, output, error)))
        if name.startswith("compact_") or name in ("opt_forward_ranges", "opt_mutable", "opt_local_record"):
            check_old_compact(rusk, old, reference_root, original, group, legacy_cases, work)
        for case, data, status, output, error in fixtures(group):
            for program in programs:
                result = execute(program, data)
                expected_error = error
                if program == programs[0] and status:
                    # The old compiler receives an absolute source path; its EOF wording also differs.
                    expected_error = error.replace(str(source).encode(), str(original).encode(), 1)
                    expected_error = expected_error.replace(b": unexpected EOF\n", b": unexpected end of input\n")
                expected = (status, output, expected_error)
                if program == programs[0]:
                    expected = legacy_cases.get(case, expected)
                compare_result(f"{name}/{case} ({program.name})", result, expected)
            total += 1
    print(f"legacy input and control-flow regressions: {total} cases checked with Rusk 0.1.1, LLVM -O0/-O2 and C++20", flush=True)


def compare_compile_failure(rusk, reference_root, source, diagnostic, line=None):
    old = reference_root / "target/release/rusk"
    location = f"{source}:" if line is None else f"{source}:{line}:"
    for compiler, mode, ext in [(old, "compile", ".cpp"), (rusk, "transpile", ".ll")]:
        out = subprocess.run([compiler, mode, source, "-o", source.with_suffix(ext)],
                             capture_output=True, text=True, timeout=30)
        if out.returncode == 0 or diagnostic not in out.stderr or location not in out.stderr:
            raise RuntimeError(f"{compiler}: expected {diagnostic!r} at {location}, got {out.stderr!r}")


def compare_named_call_diagnostics(rusk, work, reference_root):
    declaration = "fn f(x: Int, *, start: Int) -> Int { return x + start; }"
    source = work / "named-call.rusk"
    cases = [
        ("f(1);", "missing required named argument 'start'"),
        ("f(1, stop: 2);", "unknown named argument 'stop'"),
        ("f(1, start: 2, start: 3);", "duplicate named argument 'start'"),
        ("f(start: 2, 1);", "positional argument follows a named argument"),
        ("f(1, 2);", "no matching"),
        ("f(1, x: 2, start: 3);", "unknown named argument 'x'"),
    ]
    for call, message in cases:
        source.write_text(f"{declaration}\n{call}")
        compare_compile_failure(rusk, reference_root, source, message, line=2)
    source.write_text("fn f(x:Int, *, start:Int=0) -> Int {return x+start;}\n"
                      "fn f(x:Int, *, stop:Int=0) -> Int {return x+stop;}\nwt f(1);")
    compare_compile_failure(rusk, reference_root, source, "ambiguous", line=3)
    for program, reason in [
        ("in g(2, 1, weight: true): Graph;", "unknown named argument 'weight'"),
        ("let g = Graph(2); rd g(2, 1, weighted: true, weighted: false);", "duplicate named argument 'weighted'"),
        ("in g(2, weighted: true, 1): Graph;", "positional argument follows a named argument"),
    ]:
        source.write_text(program)
        compare_compile_failure(rusk, reference_root, source, reason, line=1)
    print("named calls: 7 function and 3 input diagnostics checked against Rusk 0.1.1", flush=True)


def compare_ambiguous_calls(rusk, work, reference_root):
    source = work / "ambiguous.rusk"
    cases = [
        ("fn f(a: Int) {} fn f(a: Int) {}", "f(1);", "ambiguous call"),
        ('fn f(a: Int) -> Int {return 1;} fn f(a: Int) -> Str {return "a";}', "let n: Int = f(1);", "ambiguous call"),
        ("fn f<T>(a:T) {} fn f<U>(b:U) {}", "f(1);", "ambiguous generic call"),
        ("fn f<T>(a:T) {} fn f<T>(b:Vec<T>) {}", "f([1]);", "ambiguous generic call"),
        ("fn f<T>(a:T,b:T) {} fn f<T,U>(a:T,b:U) {}", "f(1,2);", "ambiguous generic call"),
        ("fn f()->Int{return 1;} fn f<T>()->T{return T();}", "let n: Int = f();", "ambiguous call"),
    ]
    for declarations, call, diagnostic in cases:
        source.write_text(f"{declarations}\n{call}\n")
        compare_compile_failure(rusk, reference_root, source, diagnostic, line=2)
    suite = (reference_root / "tests/overloads.rs").read_text()
    source.write_text(suite.split("fn chosen_body_failure_does_not_fall_back", 1)[1]
                      .split('r#"\n', 1)[1].split('"#', 1)[0])
    compare_compile_failure(rusk, reference_root, source, "has no field", line=2)
    print(f"overload diagnostics: {len(cases)} ambiguous calls and a failing selected body checked", flush=True)


def compare_invalid_programs(rusk, work, reference_root, suite_name, function, count, *, accepted=None, reason=None):
    source = work / f"invalid-{suite_name}.rusk"
    old = reference_root / "target/release/rusk"
    suite = (reference_root / f"tests/{suite_name}.rs").read_text()
    body = suite.split(f"fn {function}()", 1)[1].split("#[test]", 1)[0]
    # These pinned Rust arrays use string literals with JSON-compatible escapes.
    literals = body.split("for source in [", 1)[1].split("\n    ] {", 1)[0].strip()
    cases = json.loads("[" + literals.removesuffix(",") + "]")
    if len(cases) != count:
        raise RuntimeError(f"unexpected pinned {suite_name} diagnostic corpus")
    accepted = accepted or {}
    if not set(accepted).issubset(cases):
        raise RuntimeError(f"unexpected migration cases for {function}")
    for case in cases:
        for compiler, mode, text, suffix in [(old, "compile", case, ".cpp"),
                                            (rusk, "transpile", case.replace(":=", "="), ".ll")]:
            if mode == "transpile" and case in accepted:
                probe, expected = accepted[case]
                source.write_text(text + probe)
                binary = source.with_suffix(".bin")
                for flag in ("-O0", "-O2", "cpp"):
                    if flag == "cpp":
                        generated = source.with_suffix(".probe.cpp")
                        command(rusk, "transpile", source, "--target", "cpp", "-o", generated)
                        command(CXX, "-std=c++20", "-O2", generated, "-o", binary)
                    else:
                        command(rusk, "compile", flag, source, "-o", binary)
                    compare_result(f"{function}/{text} ({flag})", execute(binary, b""), (0, expected, b""))
                continue
            artifact = source.with_suffix(suffix)
            source.write_text(text)
            result = subprocess.run([compiler, mode, source, "-o", artifact],
                                    capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or str(source) not in result.stderr or artifact.exists()
                    or (reason and (reason not in result.stderr or f"{source}:1:" not in result.stderr))):
                raise RuntimeError(f"{compiler}: expected located compile failure for {text}: {result.stderr}")
    print(f"{suite_name}::{function}: {len(cases) - len(accepted)} located errors in both versions, "
          f"{len(accepted)} migrated cases checked", flush=True)


def compare_e2e_diagnostics(rusk, work, reference_root):
    check = (rusk, work, reference_root, "e2e")
    compare_invalid_programs(*check, "embedded_assignments_require_an_explicit_group", 9,
                             reason="put parentheses around an assignment used as a value")
    compare_invalid_programs(*check, "control_flow_checks_definite_initialization", 8, accepted={
        "let x:Int; if true { x:=1; } wt x;": ("", b"1\n"),
        "let x:Int; if true { x:=1; } else { wt x; }": (" wt x;", b"1\n"),
        "let x:Int; loop { x:=1; break; } wt x;": ("", b"1\n"),
        "let x:Int; while false {} else { x:=1; } wt x;": ("", b"1\n"),
    })
    compare_invalid_programs(*check, "invalid_copy_initializers_report_rusk_errors", 7, accepted={
        "let x = [];": (" let v: Vec<Int> = x; wt v.len();", b"0\n"),
        "let x:Int; x=1;": (" wt x;", b"1\n"),
    })
    compare_invalid_programs(*check, "prototype_mutation_and_type_errors_are_diagnosed", 4, accepted={
        """let s:="a"; s[0]:='x';""": (" wt s;", b"x\n"),
    })


def compare_e2e_runtime(rusk, work, reference_root):
    compare_runtime_failures(rusk, work, reference_root, "prototype", [
        ("wt Char(128);", "", "character out of ASCII range"),
        ("wt 'a'+100;", "", "character out of ASCII range"),
        ('wt Int("12x");', "", "invalid or out of range integer conversion"),
        ("in a(-1):Vec<Int>;", "", "negative array length"),
        ("wt [9223372036854775807,1,-1].sum();", "", "integer overflow"),
    ])
    # This observer uses the old runtime's weak_ptr ABI, which does not exist
    # in LLVM. Run the actual generated compatibility program as well.
    suite = (reference_root / "tests/e2e.rs").read_text()
    body = suite.split("fn objects_release_when_the_last_owner_leaves_scope()", 1)[1]
    source = work / "observer.rusk"
    source.write_text(body.split('r#"\n', 1)[1].split('"#', 1)[0])
    old = reference_compiler(reference_root)
    cpp = work / "observer.cpp"
    compile_reference(rusk, old, reference_root, source, cpp, "observer")
    program = work / "observer"
    command(CXX, "-std=c++20", "-O2", work / "compat.cpp", "-o", program)
    compare_result("legacy weak_ptr", execute(program, b""), (0, b"0\n1\n0\n1\n0\n0\n0\n0\n", b""))
    print("e2e: 5 located runtime failures and legacy weak_ptr lifetimes checked", flush=True)


def compare_invalid_arrays(rusk, work, reference_root):
    function = "invalid_arrays_are_rejected_by_rusk"
    compare_invalid_programs(rusk, work, reference_root, "e2e", function, 8, accepted={
        "let a := [];": (" let v:Vec<Int> = a; wt v.len();", b"0\n"),
        "let a := [[],[1]];": (" let v:Vec<Vec<Int>> = a; wt v[0].len(), v[1][0];", b"0 1\n"),
    })
    suite = (reference_root / "tests/e2e.rs").read_text()
    body = suite.split(f"fn {function}()", 1)[1].split("#[test]", 1)[0]
    literals = body.split("for source in [")[2].split("\n    ] {", 1)[0].strip()
    cases = json.loads("[" + literals.removesuffix(",") + "]")
    if len(cases) != 6:
        raise RuntimeError("unexpected pinned array bounds corpus")
    compare_runtime_failures(rusk, work, reference_root, function,
                             [(case, "", "array index out of range") for case in cases])
    print("arrays: 6 out-of-range reads and writes checked across all targets", flush=True)


def compare_runtime_failures(rusk, work, reference_root, function, cases):
    old = reference_compiler(reference_root)
    source = work / f"{function}.rusk"
    cpp = source.with_suffix(".cpp")
    program = source.with_suffix(".bin")
    for case, data, reason in cases:
        source.write_text(case)
        compile_reference(rusk, old, reference_root, source, cpp, function)
        for mode in ("legacy", "-O0", "-O2", "cpp"):
            if mode != "legacy":
                source.write_text(case.replace(":=", "="))
            if mode in ("legacy", "cpp"):
                if mode == "cpp":
                    command(rusk, "transpile", source, "--target", "cpp", "-o", cpp)
                command(CXX, "-std=c++20", "-O2", cpp, "-o", program)
            else:
                command(rusk, "compile", mode, source, "-o", program)
            result = execute(program, data.encode())
            if (result.returncode != 1 or result.stdout
                    or not re.fullmatch(re.escape(os.fsencode(source)) + rb":1:[0-9]+: " + re.escape(reason.encode()) + rb"\n",
                                        result.stderr)):
                raise RuntimeError(f"{mode}: expected located {reason} for {case}: {result}")


def compare_numeric_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/numeric.rs").read_text()

    def corpus(prefix, count, arity, loop=1):
        body = suite.split("fn " + prefix, 1)[1].split("#[test]", 1)[0]
        literals = body.split(" in [")[loop].split("] {", 1)[0]
        # Each of these pinned loops contains only tuples of string literals.
        values = [json.loads(token) for token in re.findall(r'"(?:[^"\\]|\\.)*"', literals)]
        if len(values) != count * arity:
            raise RuntimeError(f"unexpected pinned {prefix} corpus")
        return [values[i:i+arity] for i in range(0, len(values), arity)]

    source = work / "invalid-number.rusk"
    for case, reason in corpus("int128_invalid_literals", 5, 2):
        native = "unsupported operand types" if reason == "no matching" else reason
        compare_migrated_diagnostic(rusk, reference_root, source, case, case.replace(":=", "="), reason, native)
    for case, in corpus("invalid_shift_spelling", 4, 1):
        compare_migrated_diagnostic(rusk, reference_root, source, case, case.replace(":=", "="),
                                    "without whitespace", "without whitespace")
    print("numeric: 5 type and literal errors, 4 split shifts checked", flush=True)
    cases = corpus("int128_overflow_input", 11, 3)
    cases.extend((case, "", reason) for case, reason in corpus("invalid_shift_spelling", 5, 2, loop=2))
    compare_runtime_failures(rusk, work, reference_root, "numeric", cases)
    print("numeric: 16 runtime errors checked across all targets", flush=True)


def compare_migrated_diagnostic(rusk, reference_root, source, case, native, message, native_message):
    for compiler, mode, program, suffix, reason in [
        (reference_root / "target/release/rusk", "compile", case, ".cpp", message),
        (rusk, "transpile", native, ".ll", native_message),
    ]:
        source.write_text(program)
        artifact = source.with_suffix(suffix)
        result = subprocess.run([compiler, mode, source, "-o", artifact],
                                capture_output=True, text=True, timeout=30)
        if result.returncode != 1 or f"{source}:1:" not in result.stderr or reason not in result.stderr or artifact.exists():
            raise RuntimeError(f"{compiler}: expected located {reason!r} for {program}: {result.stderr}")


def compare_hash_key_diagnostics(rusk, work, reference_root):
    source = 'struct Key{x:Int;}fn __eq__(a:Key,b:Key)->Bool{return true;}let values:=Set::<Key>();'
    suite = (reference_root / "tests/records.rs").read_text()
    if source not in suite:
        raise RuntimeError("unexpected pinned hash key diagnostic")
    compare_migrated_diagnostic(rusk, reference_root, work / "invalid-key.rusk",
                                source, source.replace(":=", "="), "__hash__", "requires __hash__")
    print("structural hashing: missing custom hash rejected at container construction", flush=True)


def compare_local_function_diagnostics(rusk, work, reference_root):
    cases = [
        ("fn f(x:Int){} { fn f(x:Str){} f(1); }", "no matching function 'f'", "expects Str, got Int"),
        ("{fn hidden(){} } hidden();", "no matching function 'hidden'", "undefined function 'hidden'"),
        ("fn f(x:Int){} let f:=1; f(2);", "not callable", "not callable"),
        ("fn outer(){fn f(){} return; let f:=1;}", "conflicts with function", "duplicate variable 'f'"),
    ]
    suite = (reference_root / "tests/local_functions.rs").read_text()
    readiness = suite.split("fn capture_readiness_is_checked_through_calls_and_function_values()", 1)[1].split("#[test]", 1)[0]
    captures = re.findall(r'^        "((?:let|[{])[^"]+)",', readiness, re.MULTILINE)
    if len(captures) != 6:
        raise RuntimeError("unexpected pinned local capture corpus")
    for case in captures:
        old = "before initialization" if "let n:Int;" in case else "capture environment"
        new = "before initialization"
        cases.append((case, old, new))
    for case, old, new in cases:
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-local.rusk",
                                    case, case.replace(":=", "="), old, new)
    print(f"local functions: {len(cases)} scope and shadowing errors checked", flush=True)


def compare_postfix_diagnostics(rusk, work, reference_root):
    cases = [
        ("wt (1)(2);", "not callable", "not callable"),
        ("wt ((x:Int)=>x)(true);", "expected Int, found Bool", "expects Int, got Bool"),
        ("let a:=[(x:Int)=>x];wt a[0]();", "argument count mismatch", "expects 1 arguments"),
        ("wt ((x:Int)=>x)(1)(2);", "not callable", "not callable"),
    ]
    for case, old, new in cases:
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-postfix.rusk",
                                    case, case.replace(":=", "="), old, new)
    print(f"postfix calls: {len(cases)} invalid receivers and argument lists checked", flush=True)


def compare_enum_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/enums.rs").read_text()
    body = suite.split("fn invalid_enums_patterns_and_inference_have_source_locations()", 1)[1].split("];", 1)[0]
    cases = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', body)
    if len(cases) != 20:
        raise RuntimeError("unexpected pinned enum diagnostic corpus")
    messages = {
        "argument type mismatch": "invalid enum payload type",
        "argument count mismatch": "wrong number of enum variant arguments",
        "payload count mismatch": "wrong number of enum pattern fields",
        "expected a tuple": "tuple pattern requires a tuple",
        "type mismatch": "match arms must have the same type",
        "another enum": "pattern expects E",
        "cannot infer enum type parameter": "cannot infer enum type arguments",
        "type argument count mismatch": "wrong number of enum type arguments",
        "unknown": "undefined",
    }
    source = work / "invalid-enum.rusk"
    for case, message in cases:
        native = case.replace(":=", "=")
        compare_migrated_diagnostic(rusk, reference_root, source, case, native, message, messages.get(message, message))
    print(f"enums: {len(cases)} diagnostics checked against Rusk 0.1.1", flush=True)


def compare_loop_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/blocks_labels.rs").read_text()
    messages = {"outside a loop": "only allowed inside a loop", "unknown": "undefined variable",
                "__range__": "range end must be Int"}
    for name, count in [
        ("do_while_conditions_have_their_own_scope_and_require_initialization", 5),
        ("do_while_else_requires_a_block_and_has_no_inner_loop_label", 8),
        ("rep_obeys_loop_labels_and_keeps_its_index_local_to_the_body", 3),
        ("rrep_obeys_loop_labels_and_requires_an_index_binding", 4),
    ]:
        body = suite.split(f"fn {name}()", 1)[1].split("for (source, diagnostic) in [", 1)[1].split("] {", 1)[0]
        cases = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', body)
        if len(cases) != count:
            raise RuntimeError(f"unexpected pinned diagnostic corpus for {name}")
        for source, message in cases:
            compare_migrated_diagnostic(rusk, reference_root, work / "invalid-do-while.rusk",
                                        source, source.replace(":=", "="), message, messages.get(message, message))
    body = suite.split("fn rep_and_rrep_with_both_endpoints_follow_existing_loop_control()", 1)[1]
    forms = re.findall(r'"([^"]+)"', body.split("for source in [", 1)[1].split("] {", 1)[0])
    if len(forms) != 2:
        raise RuntimeError("unexpected number of invalid rep/rrep forms")
    for source in forms:
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-rep.rusk",
                                    source, source, "syntax", "syntax")
    print("loops: 22 diagnostics checked against Rusk 0.1.1", flush=True)


def compare_default_constructor_diagnostic(rusk, work, reference_root):
    suite = (reference_root / "tests/conditional_expressions.rs").read_text()
    body = suite.split("fn contextual_constructors_and_values_without_default_constructors()", 1)[1]
    case = re.search(r'Case::new\("([^"]+)"\)\.compile\(\)', body)[1]
    compare_migrated_diagnostic(rusk, reference_root, work / "missing-default.rusk",
                                case, case.replace(":=", "="), "zero-argument constructor", "zero-argument constructor")


def compare_legacy_binding_error(rusk, reference_root, source, case, message):
    old = reference_compiler(reference_root)
    source.write_text(case)
    artifact = source.with_suffix(".cpp")
    args = ["compile", source, "-o", artifact]
    expected = subprocess.run([old, *args], capture_output=True, text=True, timeout=30)
    actual = subprocess.run([rusk, "--compat=0.1", *args], capture_output=True, text=True,
                            env=dict(os.environ, RUSK_LEGACY=str(old)), timeout=30)
    if (expected.returncode != 1 or actual.returncode != 1 or artifact.exists()
            or message not in expected.stderr or f"{source}:1:" not in expected.stderr
            or actual.stderr != expected.stderr):
        raise RuntimeError(f"unexpected {message} binding diagnostic: {actual.stderr}")


def compare_read_diagnostics(rusk, work, reference_root):
    source = work / "invalid-rd.rusk"
    case = "rd missing;"
    compare_migrated_diagnostic(rusk, reference_root, source, case, case,
                                "unknown variable 'missing'", "undefined variable 'missing'")
    compare_legacy_binding_error(rusk, reference_root, source, "fixed let x: Int; rd x; rd x;",
                                 "cannot rebind fixed variable")
    print("rd: undefined target and legacy fixed target checked", flush=True)


def compare_let_else_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/conditional_expressions.rs").read_text()
    body = suite.split("fn let_else_rejects_fallthrough", 1)[1].split("] {", 1)[0]
    cases = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', body)
    if len(cases) != 7:
        raise RuntimeError("unexpected pinned let-else diagnostics")
    for i, (case, message) in enumerate(cases):
        source = work / f"invalid-let-else-{i}.rusk"
        if message not in ("readonly", "fixed"):
            reason = "undefined variable" if message == "unknown" else message
            compare_migrated_diagnostic(rusk, reference_root, source, case, case.replace(":=", "="),
                                        message, reason)
            continue
        # The old binding qualifiers only have their original meaning in 0.1.
        compare_legacy_binding_error(rusk, reference_root, source, case, message)
    print("let-else: 5 scope and control errors and 2 legacy qualifier errors checked", flush=True)


def compare_conditional_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/conditional_expressions.rs").read_text()
    body = suite.split("fn invalid_types_and_uninitialized_paths_report_compile_errors()", 1)[1].split("] {", 1)[0]
    cases = re.findall(r'^\s*"([^"]+)",', body, re.M)
    reasons = [
        ("type mismatch", "branches must have the same type"),
        ("coalesce value", "Option operand"),
        ("__unwrap__", "__unwrap__"),
        ("type mismatch", "incompatible Option fallback"),
        ("None", "cannot infer the element type"),
        ("__setitem__", "__setitem__"),
        ("__setitem__", "__setitem__"),
        ("no input reader", "no input reader"),
        ("one length per array dimension", "requires 2 lengths"),
        ("no input reader", "requires 1 length"),
        ("before initialization", None),
        ("before initialization", "before initialization"),
        ("one length per array dimension", "no input reader"),
        ("before initialization", "before initialization"),
        ("ambiguous call", "ambiguous call"),
        ("type mismatch", "expects Bool"),
    ]
    for i, (case, (old, new)) in enumerate(zip(cases, reasons, strict=True)):
        source = work / f"invalid-conditional-{i}.rusk"
        native = case.replace(":=", "=")
        if new is not None:
            compare_migrated_diagnostic(rusk, reference_root, source, case, native, old, new)
            continue

        # A literal true in 0.2 excludes the uninitialized else path.
        source.write_text(case)
        cpp = source.with_suffix(".cpp")
        rejected = subprocess.run([reference_root / "target/release/rusk", "compile", source, "-o", cpp],
                                  text=True, capture_output=True, timeout=30)
        if rejected.returncode != 1 or old not in rejected.stderr or f"{source}:1:" not in rejected.stderr or cpp.exists():
            raise RuntimeError(f"expected the pinned definite-initialization error: {rejected.stderr}")
        source.write_text(native)
        program = source.with_suffix(".bin")
        for flag in ("-O0", "-O2", "cpp"):
            if flag == "cpp":
                command(rusk, "transpile", source, "--target", "cpp", "-o", cpp)
                command(CXX, "-std=c++20", "-O2", cpp, "-o", program)
            else:
                command(rusk, "compile", flag, source, "-o", program)
            compare_result(f"literal conditional ({flag})", execute(program, b""), (0, b"1\n", b""))
    print(f"conditional expressions: {len(cases)} pinned cases, including the literal-condition migration", flush=True)


def compare_pattern_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/patterns.rs").read_text()
    body = suite.split("fn invalid_patterns_and_guards_report_source_errors()", 1)[1].split("\n    ] {", 1)[0]
    quoted = r'"(?:[^"\\]|\\.)*"'
    cases = re.findall(rf'\(\s*({quoted}),\s*({quoted}),?\s*\)', body)
    if len(cases) != 24:
        raise RuntimeError("unexpected pinned pattern diagnostic corpus")
    messages = {
        "unknown": "undefined variable",
        "type mismatch": "same type",
        "unknown enum variant": "expected an Option in pattern",
    }
    for program, diagnostic in cases:
        case, message = json.loads(program), json.loads(diagnostic)
        compare_migrated_diagnostic(rusk, reference_root, work / "invalid-pattern.rusk",
                                    case, case.replace(":=", "="), message, messages.get(message, message))
    # A product of alternatives exhausts the search budget. The wide record
    # reaches the depth bound without depending on generated tuple helpers.
    subject = ",".join(["true"] * 17)
    pattern = ",".join(["true | false"] * 17)
    fields = "".join(f"x{i}:Bool;" for i in range(257))
    values = ",".join(f"x{i}:true" for i in range(257))
    for program in [
        f"wt match ({subject}){{({pattern})=>1,}};",
        f"struct Row{{{fields}}}wt match Row{{{values}}}{{Row{{x256:true,..}}=>1,_=>0,}};",
    ]:
        message = "pattern analysis limit exceeded"
        compare_migrated_diagnostic(rusk, reference_root, work / "pattern-limit.rusk",
                                    program, program, message, message)
    print(f"patterns: {len(cases)} diagnostics and two analysis limits checked against Rusk 0.1.1", flush=True)


def compare_ordering_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/ordering.rs").read_text()
    body = suite.split("fn missing_invalid_and_ambiguous_ordering_is_diagnosed()", 1)[1].split("] {", 1)[0]
    cases = re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', body)
    if len(cases) != 9:
        raise RuntimeError("unexpected pinned ordering diagnostic corpus")
    messages = {
        "no matching function '__cmp__'": "no matching overload of '__cmp__'",
        "no matching native callable '__cmp__'": "no matching overload of '__cmp__'",
        "tuple field 0 of type 'Float' has no total order": "no matching overload of '__cmp__' for (Float, Float)",
        "cannot be chained": 'syntax error: unexpected "<=>"',
        "expected Ordering": "expects Ordering",
        "expected Bool": "expects Bool",
    }
    source = work / "invalid-ordering.rusk"
    for case, message in cases:
        for compiler, mode, program, suffix, reason in [
            (reference_root / "target/release/rusk", "compile", case, ".cpp", message),
            (rusk, "transpile", case.replace(":=", "="), ".ll", messages.get(message, message)),
        ]:
            source.write_text(program)
            artifact = source.with_suffix(suffix)
            result = subprocess.run([compiler, mode, source, "-o", artifact],
                                    capture_output=True, text=True, timeout=30)
            if (result.returncode != 1 or f"{source}:1:" not in result.stderr
                    or reason not in result.stderr or artifact.exists()):
                raise RuntimeError(f"{compiler}: expected located {reason!r} for {case}: {result.stderr}")
    print(f"ordering: {len(cases)} invalid programs rejected at their source by both compilers", flush=True)


def compare_value_argument_diagnostics(rusk, work, reference_root):
    suite = (reference_root / "tests/value_arguments.rs").read_text()
    body = suite.split("fn invalid_value_arguments_and_writes_fail_before_cpp()", 1)[1].split("] {", 1)[0]
    cases = re.findall(r'^\s*"([^"]+)",$', body, re.M)
    if len(cases) != 9:
        raise RuntimeError("unexpected pinned value-argument diagnostic corpus")
    source = work / "value-argument.rusk"
    for program in cases:
        native = program.replace(":=", "=").replace("let x:S<9223372036854775808>;", "type Bad=S<9223372036854775808>;")
        for compiler, mode, text, extension in [
            (reference_root / "target/release/rusk", "compile", program, ".cpp"),
            (rusk, "transpile", native, ".ll"),
        ]:
            source.write_text(text)
            output = source.with_suffix(extension)
            result = subprocess.run([compiler, mode, source, "-o", output], capture_output=True, text=True, timeout=30)
            if result.returncode != 1 or f"{source}:1:" not in result.stderr or output.exists():
                raise RuntimeError(f"{compiler}: expected a located diagnostic for {text}: {result.stderr}")
    print("value arguments: 9 invalid programs rejected by both compilers", flush=True)


def compare_type_alias_errors(rusk, work, reference_root):
    source = work / "type_alias.rusk"
    cases = [
        ("type A = Vec<B>; type B = A;", "cyclic type alias"),
        ("type A = Missing;", "unknown type 'Missing'"),
        ("type A = Int; let a: A<Str> = 1;", "does not take type arguments"),
        ("type Vec = Int;", "duplicate type"),
        ("{ type A = Int; type A = Str; }", "duplicate type"),
        ("{ struct S {} type S = Int; }", "duplicate type"),
        ("{ type A = Int; } let a: A = 1;", "unknown type 'A'"),
    ]
    for program, diagnostic in cases:
        source.write_text(program)
        compare_compile_failure(rusk, reference_root, source, diagnostic)
    print(f"type aliases: {len(cases)} invalid programs checked against Rusk 0.1.1", flush=True)


def number_theory_result(source, op, x, y):
    # Columns refer to the public call expressions in the shared test program.
    def failure(reason):
        line, column = [(2, 19), (3, 24), (4, 24), (5, 24)][op]
        return 1, b"", f"{source}:{line}:{column}: {reason}\n".encode()

    if op == 0:
        result = gcd(x, y)
    elif op == 1:
        result = lcm(x, y)
    elif op == 2:
        if not y:
            return failure("division by zero")
        result = -(-x // y)
    elif op == 3:
        if x < 0:
            return failure("assertion failed")
        result = isqrt(x)
    else:
        prime = x >= 2 and all(x % d for d in range(2, isqrt(x) + 1))
        return 0, b"Yes\n" if prime else b"No\n", b""
    if result >= 2**63:
        return failure("integer overflow")
    return 0, f"{result}\n".encode(), b""


def compare_shared_integer_sources(rusk, work, reference_root):
    old = reference_root / "target/release/rusk"
    cpp = work / "integers.cpp"
    expected_program = work / "old-int"
    native_o0, native_o2, native_cpp = (work / name for name in ("new-int-o0", "new-int-o2", "new-int-cpp"))
    bounds = [-2**63, -65, -64, -63, -1, 0, 1, 63, 64, 65, 2**63 - 1]
    rng = random.Random(20261205)
    inputs = {
        "number_theory": [(op, x, y) for op in range(3) for x in bounds for y in bounds]
                         + [(3, n, 0) for n in bounds + [3037000499**2 + d for d in (-1, 0, 1)]]
                         + [(4, n, 0) for n in bounds + list(range(100)) + [2147483647]],
        "prime_sieve": [(256, n) for n in range(257)] + [(-1, 1), (0, 0), (10, -1), (10, 11)],
        "string_conversion": [(n, token) for n in bounds for token in
                              ("0", "-0000", "+012", "9223372036854775807", "-9223372036854775808",
                               "9223372036854775808", "-9223372036854775809", "+", "-", "++1", "1x", "empty", "space", "nul")]
                             + [(n, str(n)) for n in (rng.randrange(-2**63, 2**63) for _ in range(60))],
        "characters": [(kind, n) for kind in range(4)
                       for n in (-2**63, -128, -66, -65, -62, -1, 0, 1, 62, 65, 127, 128, 2**63 - 1)],
        "comparisons": [(x, y) for x in bounds for y in bounds],
        "bitwise": [(x, y) for x in bounds for y in bounds]
                   + [(1 << bit, -(1 << bit)) for bit in range(63)] + [
            (rng.randrange(-2**63, 2**63), rng.randrange(-70, 71)) for _ in range(100)
        ],
        "integer_power": [(x, y) for x in (-2**63, -10, -2, -1, 0, 1, 2, 10, 2**63 - 1)
                          for y in (-1, 0, 1, 2, 3, 31, 32, 62, 63, 64, 2**63 - 1)],
    }
    for name, cases in inputs.items():
        source = CASES / name / "main.rusk"
        reference_source = source.resolve()
        if name == "number_theory":
            # Exercise implicit imports and caller locations in both compilers.
            reference_source = work / "number-theory.rusk"
            reference_source.write_text(source.read_text().split("\n", 1)[1])
            source = reference_source
        elif name == "prime_sieve":
            reference_source = work / "sieve.rusk"
            reference_source.write_text("""in limit: Int, n: Int;
let sieve := PrimeSieve(limit);
wt sieve.is_prime(n);
for (prime, exponent) in sieve.factorize(n) { wt prime, exponent; }
for d in sieve.divisors(n) { wt d; }
""")
            # Exercise the tuple-returning public API on both compilers.
            source = work / "sieve-native.rusk"
            source.write_text(reference_source.read_text().replace("let sieve :=", "let sieve ="))
        command(old, "compile", reference_source, "-o", cpp, cwd=reference_root)
        command(CXX, "-std=c++20", "-O2", cpp, "-o", expected_program)
        for flag, program in (("-O0", native_o0), ("-O2", native_o2)):
            command(rusk, "compile", flag, source, "-o", program)
        command(rusk, "transpile", source, "--target", "cpp", "-o", cpp)
        command(CXX, "-std=c++20", "-O2", cpp, "-o", native_cpp)
        for case in cases:
            stdin = (" ".join(map(str, case)) + "\n").encode()
            expected = execute(expected_program, stdin)
            if name == "number_theory":
                oracle = number_theory_result(source, *case)
                compare_result(f"{name} {case} (Rusk 0.1.1)", expected, oracle)
            for program in (native_o0, native_o2, native_cpp):
                actual = execute(program, stdin)
                if name == "number_theory":
                    compare_result(f"{name} {case} ({program.name})", actual, oracle)
                    continue
                if (actual.returncode, actual.stdout) != (expected.returncode, expected.stdout):
                    raise RuntimeError(f"{name} {stdin!r}: {expected!r} != {actual!r}")
                if expected.returncode and expected.stderr.split(b": ")[-1] != actual.stderr.split(b": ")[-1]:
                    raise RuntimeError(f"{name} {stdin!r}: error differs: {expected.stderr!r} != {actual.stderr!r}")
        print(f"{name}: {len(cases)} inputs matched Rusk 0.1.1 with LLVM -O0/-O2 and C++20 (output and exit status)", flush=True)


def benchmark_input(name, stdin, expected):
    rng = random.Random(20261205)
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


def benchmark(rusk, work, reference):
    command(CLANG, "--version")
    old = reference_compiler(reference) if reference else None
    if old:
        command(CXX, "--version")
    benchmarks = [(name, CASES / name / "main.rusk", PORTS[name])
                  for name in ("static_range_sum", "binary_search", "grid_bfs")]
    unionfind = Path("verification/library_checker/unionfind.test.rusk")
    benchmarks.append(("unionfind", unionfind, unionfind))
    coprime = Path("examples/atcoder/abc/abc177/abc177_e.rusk")
    benchmarks.append(("abc177_e", coprime, coprime))
    persistent = CASES / "persistent_versions"
    benchmarks.append(("persistent_versions", persistent / "main.rusk", (persistent / "v0.1/main.rusk").resolve()))
    for name, source, original in benchmarks:
        stdin, expected, output, memory = (work / name for name in ("input", "expected", "output", "rss"))
        with stdin.open("w") as data, expected.open("w") as answers:
            dimensions = benchmark_input(name, data, answers)
        target = digest(expected)
        program = {}
        for flag in ("-O0", "-O2"):
            executable = work / flag[1:]
            command(rusk, "compile", flag, source, "-o", executable)
            program["LLVM " + flag] = executable
        if old:
            cpp = work / "program.cpp"
            for label, compiler_command in (
                ("Rusk 0.2.0 C++20", (rusk, "transpile", source, "--target", "cpp")),
                ("0.1.1 C++20", (old, "compile", reference / original)),
            ):
                command(*compiler_command, "-o", cpp)
                executable = work / label
                command(CXX, "-std=c++20", "-O2", cpp, "-o", executable)
                program[label] = executable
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
            print(f"  {label}: {median(wall):.1f} ms, {median(rss):.1f} MiB peak RSS", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    modes = parser.add_subparsers(dest="mode", required=True)
    sanitizers = modes.add_parser("sanitizers", help="check generated executable memory access and leaks")
    sanitizers.add_argument("--backend", choices=("llvm", "cpp"), default="llvm")
    sanitizers.add_argument("--group", action="append", help="run a single sanitizer group (repeatable)")
    compare = modes.add_parser("compare", help="compare migrated examples with Rusk 0.1.1")
    compare.add_argument("reference", type=Path, help="reference checkout with target/release/rusk built")
    compare.add_argument("--group", action="append", help="run a single regression group (repeatable)")
    compact = modes.add_parser("compact", help="verify compact C++20 metadata, size and execution")
    compact.add_argument("--group", action="append", help="run a single program group (repeatable)")
    for mode in (compare, sanitizers, compact):
        mode.add_argument("--shard", type=shard_value, metavar="I/N",
                          help="run partition I of N (1-based, after group filtering)")
    bench = modes.add_parser("benchmark", help="measure executable time and peak RSS on large inputs")
    bench.add_argument("--reference", type=Path, help="also measure original 0.1.1 solutions and Rusk 0.2.0 C++20")
    args = parser.parse_args()
    rusk = args.rusk.resolve()
    reference = args.reference.resolve() if getattr(args, "reference", None) else None
    os.chdir(ROOT)
    with TemporaryDirectory(prefix="rusk-verify-") as directory:
        work = Path(directory)
        if args.mode == "compare" and (args.group or (args.shard and args.shard[0] != 1)):
            compare_regressions(rusk, work, reference, args.group, args.shard)
        elif args.mode == "compare":
            compare_regressions(rusk, work, reference, shard=args.shard)
            # Run the ungrouped judge ports and diagnostics once, on shard 1.
            compare_ports(rusk, work, reference)
            compare_ambiguous_calls(rusk, work, reference)
            compare_named_call_diagnostics(rusk, work, reference)
            compare_value_argument_diagnostics(rusk, work, reference)
            compare_type_alias_errors(rusk, work, reference)
            compare_enum_diagnostics(rusk, work, reference)
            compare_pattern_diagnostics(rusk, work, reference)
            compare_loop_diagnostics(rusk, work, reference)
            compare_default_constructor_diagnostic(rusk, work, reference)
            compare_e2e_diagnostics(rusk, work, reference)
            compare_e2e_runtime(rusk, work, reference)
            compare_invalid_arrays(rusk, work, reference)
            compare_numeric_diagnostics(rusk, work, reference)
            compare_read_diagnostics(rusk, work, reference)
            compare_let_else_diagnostics(rusk, work, reference)
            compare_conditional_diagnostics(rusk, work, reference)
            compare_invalid_programs(rusk, work, reference, "e2e", "compile_errors_are_located_and_do_not_write_output", 9)
            compare_invalid_programs(rusk, work, reference, "e2e", "invalid_function_definitions_and_returns_are_located", 19)
            compare_invalid_programs(rusk, work, reference, "e2e", "invalid_repetition_and_method_calls_are_located", 5)
            compare_invalid_programs(rusk, work, reference, "blocks_labels",
                                     "invalid_labels_types_and_escapes_are_located", 15)
            compare_invalid_programs(rusk, work, reference, "tuples", "tuple_diagnostics_are_reported_by_rusk", 13)
            compare_invalid_programs(rusk, work, reference, "callables", "callable_errors_are_rusk_diagnostics", 12)
            compare_hash_key_diagnostics(rusk, work, reference)
            compare_local_function_diagnostics(rusk, work, reference)
            compare_postfix_diagnostics(rusk, work, reference)
            compare_ordering_diagnostics(rusk, work, reference)
            compare_shared_integer_sources(rusk, work, reference)
        elif args.mode == "compact":
            verify_compact(rusk, work, args.group, args.shard)
        elif args.mode == "sanitizers":
            validate_programs(rusk, work, args.backend, args.group, args.shard)
        else:
            benchmark(rusk, work, reference)


if __name__ == "__main__":
    main()
