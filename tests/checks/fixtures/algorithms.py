from collections import Counter, deque
from itertools import permutations, product
import random


def iterator_states(group):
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


def callback_heap(group):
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


def callback_boundaries(group):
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


def permutation_rows(group):
    arrays = [xs for n in range(5) for xs in product((-1, 0, 1), repeat=n)]
    data, output = [str(len(arrays))], []
    for values in arrays:
        data.append(" ".join(map(str, (len(values), *values))))
        rows = sorted(set(permutations(values)))
        output.extend(" ".join(map(str, row)) for row in rows)
        output.append(str(len(rows)))
    yield "all-small-arrays", ("\n".join(data) + "\n").encode(), 0, ("\n".join(output) + "\n").encode(), b""


def graph_partitions(group):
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


def contains(group):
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


def suffix_bytes(group):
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


def suffix_array(group):
    rng = random.Random(141)
    for n in [0, 1, 2, 7, 31, 64, 127, 256]:
        for label, values in [("equal", [7] * n), ("mixed", rng.choices(range(-5, 5), k=n))]:
            order = sorted(range(n), key=lambda i: values[i:])
            common = [next((k for k, (a, b) in enumerate(zip(values[i:], values[j:])) if a != b),
                           n - max(i, j)) for i, j in zip(order, order[1:])]
            output = "".join(" ".join(map(str, seq)) + "\n" for seq in (order, common))
            yield (f"{label}-{n}", " ".join(map(str, [n, *values])).encode(), 0,
                   output.encode() + b"5 3 1 0 4 2\n1 3 0 0 2\n0 0 0\n", b"")


def search_callbacks(group):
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


def grid_bfs(group):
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


def pinned_sort_search(group):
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


def selection(group):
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


def permutation_steps(group):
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


def permutation(group):
    rng = random.Random(213)
    fixed_lines = (group / "mixed.out").read_bytes().splitlines(keepends=True)[2:]
    for length in [0, 1, 2, 3, 7, 8, 15, 16, 31, 32, 127, 128]:
        keys = rng.choices(["z", "a", "aaa", "b"], k=length)
        order = sorted(range(length), key=keys.__getitem__)
        inverse = sorted(range(length), key=order.__getitem__)
        lines = [" ".join(map(str, row)).encode() + b"\n" for row in (order, inverse)]
        stdin = " ".join([str(length), *keys]).encode()
        yield f"stable-{length}", stdin, 0, b"".join(lines + fixed_lines), b""


def nested_order(group):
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
