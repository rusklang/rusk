import os
import random
from .common import (
    CASES,
    REFERENCE,
    PORTS,
    CXX,
    command,
    execute,
)
from .fixtures import fixtures
from .generated import compare_result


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
    command(compiler, "compile", source, "-o", cpp, cwd=reference_root)
    if name == "resource_dependencies":
        generated = cpp.read_bytes()
        for marker in (b"inline int zeta()", b"inline int alpha()"):
            if generated.count(marker) != 1:
                raise RuntimeError(f"{name}: expected one definition of {marker!r}")
        if generated.index(b"inline int zeta()") > generated.index(b"inline int alpha()"):
            raise RuntimeError(f"{name}: generated C++ uses alpha before its dependency")
        migrated = (CASES / name / "main.rusk").resolve()
        for entry, driver, suffix in [(source, compiler, ".hpp"), (migrated, rusk, ".rusk")]:
            paths = command(driver, "dependencies", entry, capture_output=True).stdout.splitlines()
            expected = [entry, *(entry.parent / "lib" / file for file in
                                ["defs.rusk", "alpha" + suffix, "zeta" + suffix])]
            if sorted(paths) != sorted(map(os.fsencode, expected)):
                raise RuntimeError(f"{name}: missing or repeated dependency: {paths!r}")
    if name == "block_chars":
        for stage in ("hir", "lir"):
            direct = cpp.with_suffix("." + stage)
            command(compiler, "compile", source, "--emit", stage, "-o", direct, cwd=reference_root)
            dump = direct.read_bytes()
            if not dump or b"Probe" in dump or b"<diverged>" in dump:
                raise RuntimeError(f"{name}: invalid compatibility {stage} dump")
    if name == "packed_tree_actions":
        # The 0.1 regression also checks the storage ABI of the generated C++.
        # Only the compatibility target retains the original runtime classes.
        generated = cpp.read_text()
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
