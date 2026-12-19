"""Audit diagnostic fixtures and exercise allocation failures on Linux with GNU ld."""
import argparse
import csv
from pathlib import Path
import re
import tempfile

from checks.common import ROOT, CLANG, CXX, command, execute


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


def allocations(rusk, work):
    def build(*args):
        command(*args, cwd=work)

    (work / "fail.cpp").write_text(WRAPPERS)
    build(CXX, "-std=c++20", "-c", "fail.cpp")
    for source, data, expected, diagnostic in [
        ("in n: Int;\nlet a = [0; n];\nwt a[n / 2];", b"100\n", b"0\n", "main.rusk:2:9: array allocation failed"),
        ("in a: Str;\nwt a.len();", b"a" * 100 + b"\n", b"100\n", "main.rusk:1:4: string allocation failed"),
    ]:
        (work / "main.rusk").write_text(source + "\n")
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
    args = parser.parse_args()
    inventory()
    with tempfile.TemporaryDirectory() as directory:
        allocations(args.rusk.resolve(), Path(directory))
