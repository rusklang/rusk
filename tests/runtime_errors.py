"""Audit diagnostic fixtures and exercise allocation failures on Linux with GNU ld."""
import argparse
import csv
import os
from pathlib import Path
import re
import tempfile

from checks.common import ROOT, CC, CLANG, CXX, command, execute


def inventory():
    errors = (ROOT / "src/lir/ir.rs").read_text().split("enum RuntimeError {")[1].split("\n}")[0]
    variants = re.findall(r"^    (\w+)\(", errors, re.M)
    messages = dict(re.findall(r'RuntimeError::(\w+)\(position\) => [^{]*?\(\s*position,\s*"([^"]+)"',
                               (ROOT / "src/codegen/mod.rs").read_text().replace("=> {", "=> ")))
    messages.update(AssertionFailed="assertion failed", FloatConversion="Float cannot be converted to Int")
    fixtures = {}
    for path in sorted((ROOT / "tests/cases").glob("*/*.err")):
        for line in path.read_text().splitlines():
            match = re.fullmatch(r"(.+?):([1-9]\d*):([1-9]\d*): (.+)", line)
            if not match:
                raise ValueError(f"{path}: {line}")
            fixtures.setdefault(match[4], []).append(str(path.relative_to(ROOT)))
    out = ROOT / "target/runtime-errors.tsv"
    out.parent.mkdir(exist_ok=True)
    requirements = set()
    for path in (ROOT / "lib").rglob("*.rusk"):
        requirements.update(re.findall(r'__require__\([^;]*?"([^"]+)"\s*\)', path.read_text()))
    missing = sorted(requirements.difference(fixtures))
    if "Float cannot be converted to Int128" not in fixtures:
        missing.append("FloatConversion(Int128)")
    with out.open("w", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t")
        writer.writerow(["variant", "message", "count", "example"])
        for variant in variants:
            message = messages[variant]
            cases = fixtures.pop(message, [])
            if variant in ("StringAllocation", "VectorAllocation"):
                writer.writerow([variant, message, len(cases), "tests/runtime_errors.py (fault injection)"])
            elif not cases:
                missing.append(variant)
            else:
                writer.writerow([variant, message, len(cases), cases[0]])
        for message, cases in sorted(fixtures.items()):
            variant = "FloatConversion" if message == "Float cannot be converted to Int128" else "library / assertion"
            writer.writerow([variant, message, len(cases), cases[0]])
    if missing:
        raise RuntimeError(f"Missing fixtures: {missing}")
    print(f"{len(variants)} RuntimeError variants, {len(requirements)} library messages, inventory: {out}")


# Fail only calls linked from generated objects. No memory pressure on the host.
WRAPPERS = """
#include <new>
extern "C" void *__wrap_calloc(std::size_t, std::size_t) { return nullptr; }
extern "C" void *__wrap_realloc(void *, std::size_t) { return nullptr; }
extern "C" void *__wrap__Znwm(std::size_t) { throw std::bad_alloc(); }
"""


# Crumb implements alloc, calloc and realloc via malloc. Also wrap calloc
# because Clang can combine a malloc and a subsequent zero fill.
CRUMB_WRAPPERS = """
#include <stddef.h>
#include <stdlib.h>
void *__real_malloc(size_t);
void *__real_calloc(size_t, size_t);
static int fail(void) {
    static unsigned calls;
    const char *n = getenv("FAIL_AT");
    return n && ++calls == strtoul(n, NULL, 10);
}
void *__wrap_malloc(size_t size) {
    return fail() ? NULL : __real_malloc(size);
}
void *__wrap_calloc(size_t n, size_t size) {
    return fail() ? NULL : __real_calloc(n, size);
}
"""


def allocations(rusk, work, crumb=None):
    def build(*args):
        command(*args, cwd=work)

    if crumb:
        (work / "fail.c").write_text(CRUMB_WRAPPERS)
        build(CC, "-c", "fail.c")
    else:
        (work / "fail.cpp").write_text(WRAPPERS)
        build(CXX, "-std=c++20", "-c", "fail.cpp")
    for source, data, expected, diagnostic, allocations_count in [
        ("in n: Int;\nlet a = [0; n];\nwt a[n / 2];", b"100\n", b"0\n", "main.rusk:2:9: array allocation failed", 2),
        ("in a: Str;\nwt a.len();", b"a" * 100 + b"\n", b"100\n", "main.rusk:1:4: string allocation failed", 4),
    ]:
        (work / "main.rusk").write_text(source + "\n")
        if crumb:
            build(rusk, "transpile", "main.rusk", "--target", "crumb", "-o", "main.crumb")
            command(crumb, work / "main.crumb", "-o", work / "main.ll")
            for opt in ("-O0", "-O2"):
                build(CLANG, opt, "main.ll", "fail.o", "-Wl,--wrap=malloc,--wrap=calloc",
                      "-lm", "-o", "program")
                for n in range(allocations_count + 1):
                    result = execute(work / "program", data, env={**os.environ, "FAIL_AT": str(n)})
                    actual = result.returncode, result.stdout, result.stderr
                    want = (1, b"", (diagnostic + "\n").encode()) if n else (0, expected, b"")
                    if actual != want:
                        raise RuntimeError(f"crumb {opt} allocation {n}: expected {want}, got {actual}")
            print(f"crumb: {diagnostic} (-O0 and -O2)")
            continue
        for backend, name, compiler in [
            ("llvm-ir", "main.ll", [CLANG, "-Wno-override-module"]),
            ("cpp", "main.cpp", [CXX, "-std=c++20"]),
        ]:
            build(rusk, "transpile", "main.rusk", "--target", backend, "-o", name)
            for opt in ("-O0", "-O2"):
                build(*compiler, opt, "-c", name, "-o", "main.o")
                for fail in (False, True):
                    extra = ["fail.o", "-Wl,--wrap=calloc,--wrap=realloc,--wrap=_Znwm"] if fail else []
                    build(CXX, "main.o", *extra, "-lm", "-o", "program")
                    result = execute(work / "program", data)
                    actual = result.returncode, result.stdout, result.stderr
                    if fail:
                        print(backend, opt, actual)
                        if actual != (1, b"", (diagnostic + "\n").encode()):
                            raise RuntimeError(actual)
                    elif actual != (0, expected, b""):
                        raise RuntimeError(actual)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    parser.add_argument("--backend", choices=("legacy", "crumb"), default="legacy")
    parser.add_argument("--crumb", default=os.getenv("CRUMB") or "crumb")
    args = parser.parse_args()
    inventory()
    with tempfile.TemporaryDirectory() as directory:
        allocations(args.rusk.resolve(), Path(directory), args.crumb if args.backend == "crumb" else None)
