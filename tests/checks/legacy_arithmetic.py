from math import gcd, isqrt, lcm
import random
from .common import (
    CASES,
    CXX,
    command,
    execute,
)
from .generated import compare_result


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
                if name == "string_conversion" and expected.returncode:
                    reason = (b"integer conversion out of range" if case[1] in
                              ("9223372036854775808", "-9223372036854775809")
                              else b"invalid integer conversion")
                    if not actual.stderr.endswith(b": " + reason + b"\n"):
                        raise RuntimeError(f"{name} {stdin!r}: {actual.stderr!r}")
                    continue
                if expected.returncode and expected.stderr.split(b": ")[-1] != actual.stderr.split(b": ")[-1]:
                    raise RuntimeError(f"{name} {stdin!r}: error differs: {expected.stderr!r} != {actual.stderr!r}")
        print(f"{name}: {len(cases)} inputs matched Rusk 0.1.1 with LLVM -O0/-O2 and C++20 (output and exit status)", flush=True)
