from decimal import Decimal
from itertools import product
from math import gcd
import random
import struct


def float_decimal(group):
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


def bigint_arithmetic(group):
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


def int128_checked(group):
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


def modular_operations(group):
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


def integer_extrema_division(group):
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


def modular_power(group):
    limit = 2**63 - 1
    for base in (-2**63, -2, 0, 3037000500, limit - 1, limit):
        for exponent in (0, 1, 2, limit):
            for modulus in (1, 17, 3037000501, limit):
                data = f"{base} {exponent} {modulus}\n".encode()
                expected = f"{pow(base, exponent, modulus)}\n".encode()
                yield f"pow-{base}-{exponent}-{modulus}", data, 0, expected, b""


def scalar_math(group):
    extremes = (-2**63, -2**63 + 1, -1, 0, 1, 2**63 - 1)
    for a, b in product(extremes, extremes[1:]):
        low, high = min(a, b), max(a, b)
        output = f"{low} {high} {low} {high}\n{abs(b)}\n"
        yield f"extremes-{a}-{b}", f"{a} {b}\n".encode(), 0, output.encode(), b""


def integer_overflow_modes(group):
    # Python integers provide an independent exact result before narrowing.
    rng = random.Random(0x0F10)
    for width in (64, 128):
        limit = 1 << (width - 1)
        edges = [-limit, -limit + 1, -2, -1, 0, 1, 2, limit - 2, limit - 1]
        pairs = list(product(edges, repeat=2))
        for _ in range(128):
            pairs.append((rng.randrange(-limit, limit), rng.randrange(-limit, limit)))
        rows, expected = [], []
        for a, b in pairs:
            rows.append(f"{width} {a} {b}")
            for exact in (a + b, a - b, a * b):
                wrapped = (exact + limit) % (2 * limit) - limit
                saturated = min(limit - 1, max(-limit, exact))
                fits = wrapped == exact
                present, overflow = ("Yes", "No") if fits else ("No", "Yes")
                expected.append(f"{wrapped} {present} {exact if fits else 0} {wrapped} {overflow} {saturated}")
        data = "\n".join([str(len(rows)), *rows]) + "\n"
        yield f"i{width}", data.encode(), 0, ("\n".join(expected) + "\n").encode(), b""


def checked_arithmetic(group):
    def option(value):
        return "No 0" if value is None else f"Yes {value}"

    for width in (64, 128):
        limit = 1 << (width - 1)
        edges = [-limit, -limit + 1, -3, -2, -1, 0, 1, 2, 3, limit - 1]
        rows, expected = [], []
        for a, b, exponent in product(edges, edges, (-1, 0, 1, 2, 3, width - 1, width)):
            rows.append(f"{width} {exponent} {a} {b}")
            quotient = a // b if b and a // b < limit else None
            remainder = a % b if b else None
            power = a ** exponent if exponent >= 0 else limit
            overflow = a == -limit
            wrapped = a if overflow else -a
            expected.append(f"{option(quotient)} {option(remainder)}")
            expected.append(f"{option(power if -limit <= power < limit else None)} "
                            f"{option(None if overflow else abs(a))}")
            expected.append(f"{option(None if overflow else -a)} {wrapped} "
                            f"{'Yes' if overflow else 'No'} {wrapped} {min(-a, limit - 1)}")
        data = "\n".join([str(len(rows)), *rows]) + "\n"
        yield f"i{width}", data.encode(), 0, ("\n".join(expected) + "\n").encode(), b""
