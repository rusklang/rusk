


def io_token_boundary(group):
    token = b"x" * 131100
    ends = b"9223372036854775807 " + token + b" -9223372036854775808"
    yield "cross-buffer", b" " * 65530 + b"+" + ends, 0, ends + b"\n", b""


def io_integer_boundary(group):
    zeros = b"0" * 40
    yield "long-integers", b" " * 65529 + b"+" + zeros + b"42 -" + zeros + b"7", 0, b"42 -7\n", b""
    error = f"{group}/main.rusk:1:4: invalid integer input\n".encode()
    yield "long-invalid", zeros + b"x", 1, b"", error


def io_integer_edge(group):
    for index, (token, message) in enumerate([
        (b"9223372036854775808", "integer input out of range"),
        (b"-9223372036854775809", "integer input out of range"),
        (b"+", "invalid integer input"), (b"--1", "invalid integer input"),
        (b"12x", "invalid integer input"),
        (b"", "unexpected EOF"),
    ]):
        error = f"{group}/main.rusk:1:4: {message}\n".encode()
        yield f"invalid-at-edge-{index}", b" " * 65530 + token, 1, b"", error


def rebind_slots(group):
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


def rep_bounds(group):
    low, high = -2**63, 2**63 - 1
    bounds = [(a, b, step) for a, b in [(low, low + 7), (high - 7, high), (-8, 11),
                                           (high, low), (7, 7)]
              for step in (1, 2, 3, 6, high)]
    bounds += [(low, high, high - k) for k in range(4)]
    for a, b, step in bounds:
        values = range(a, b, step)
        output = "".join(" ".join(map(str, seq)) + "\n" for seq in (values, reversed(values)))
        yield f"bounds-{a}-{b}-{step}", f"{a} {b} {step}".encode(), 0, output.encode(), b""


def boolean_input(group):
    flags = [b"Yes", b"No", b"true", b"false", b"1", b"0"]
    n = 2048
    tokens = [flags[i % len(flags)] for i in range(n)]
    data = f"{n} ".encode() + b"1 " + b" ".join(tokens) + b" No\n"
    output = f"Yes {n}\n".encode() + b" ".join([b"Yes", b"No"] * (n // 2)) + b"\nNo\n\n"
    yield "many-tokens", data, 0, output, b""
    for name, token in [("non-ascii", b"\xff"), ("suffix-nul", b"No\x00"), ("padding", b"00001")]:
        error = f"{group}/main.rusk:1:12: invalid boolean input\n".encode()
        yield name, b"0 " + token, 1, b"", error


def mixed_input(group):
    yield "empty-lines", b"0\r\nA\r\n\r\n", 0, b"0  A  \n", b""


def token_then_line(group):
    yield "embedded-nul", b"abc\t\x00x\r\nend\r", 0, b"abc 3 3\n\t\x00x end", b""
    yield "internal-cr", b"a\nq\rr\n", 0, b"a 0 3\n q\rr", b""
