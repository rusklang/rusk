from bisect import bisect_left, bisect_right
from collections import deque
from itertools import product
import random


def persistent_versions(group):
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


def ordered_set_operations(group):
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


def multiset(group):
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


def lazy_range_updates(group):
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


def mex_updates(group):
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


def deque_operations(group):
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


def hash_operations(group):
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


def ordered_operations(group):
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


def compress_queries(group):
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


def scalar_vectors(group):
    for name, data, detail in [("char-eof", b"2 A", "unexpected EOF"),
                               ("char-non-ascii", b"2 A\xff", "non-ASCII input")]:
        error = f"{group}/main.rusk:1:12: {detail}\n".encode()
        yield name, data, 1, b"", error


def index_timing(group):
    """Freeze with the old length, then check at the actual read and store."""
    probes = [
        # Old length, signed index, replacement length
        (2, 2, 3), (2, 2, 2), (2, -1, 3), (2, -1, 1), (2, -2, 1),
        (2, -3, 4), (2, -(2**63), 3), (2, 2**63 - 1, 3),
        (0, 0, 1), (0, -1, 1), (0, 0, 0), (2, 1, 0),
        (2, 0, 2), (2, -1, 2), (2, -3, 2), (2, -(2**63), 2), (2, 2**63 - 1, 2),
    ]
    fixed = [(2, i, 2) for i in (0, -1, -2, 2, -3, -(2**63), 2**63 - 1)]
    for kind in range(6):
        for op in range(4 if kind < 2 else 2):
            for initial, key, size in (fixed if kind == 5 else probes):
                if op >= 2 and size != initial:
                    continue
                case = f"kind-{kind}-op-{op}-n-{initial}-key-{key}-size-{size}"
                data = f"{kind} {op} {key} {initial} {size}\n".encode()
                original = [10, 20][:initial]
                position = initial + key if key < 0 else key
                compound = op % 2 == 1
                output = f"key {key}\n"
                readable = 0 <= position < initial
                if not compound or readable:
                    output += "rhs\n"
                    values = original.copy() if op >= 2 else [100] * size
                    if 0 <= position < len(values):
                        result = 5 + (original[position] if compound else 0)
                        values[position] = result
                        total = [sum(values)] if kind == 2 else []
                        output += " ".join(map(str, [result, *values, *total])) + "\n"
                        output += "original " + " ".join(map(str, original)) + "\n"
                        yield case, data, 0, output.encode(), b""
                        continue
                if kind < 2:
                    line, column = 28 + 13 * kind + 2 * op, 20
                else:
                    line, column = 15 + 3 * op, 14
                reason = {2: "assertion failed", 3: "sequence index out of range"}.get(
                    kind, "array index out of range")
                message = f"{group}/main.rusk:{line}:{column}: {reason}\n"
                yield case, data, 1, output.encode(), message.encode()
