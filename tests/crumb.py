"""Check Crumb output against Rusk fixtures, including runtime diagnostics."""

import argparse
import os
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import sys
import tempfile

from checks.common import CASES, CLANG, command, execute
from checks.fixtures import fixtures


def check_driver(args, tmp):
    source = tmp / "hello world.rusk"
    source.write_text("wt 42;")
    output = tmp / "hello world"
    compile_args = [args.rusk, "compile", source, "--backend", "crumb", "-o", output]
    for level in ("-O0", "-O2"):
        command(*compile_args, level, env={**os.environ, "CRUMB": args.crumb})
        result = execute(output, b"")
        assert (result.returncode, result.stdout, result.stderr) == (0, b"42\n", b"")

    missing = tmp / "missing crumb"
    standalone = {**os.environ, "CRUMB": missing}
    command(args.rusk, "compile", source, "-o", output, env=standalone)
    assert execute(output, b"").stdout == b"42\n"
    ir = command(args.rusk, "transpile", source, "--target", "crumb", capture_output=True,
                 env={**standalone, "CLANG": tmp / "missing clang"})
    assert ir.stdout.strip()
    output.write_bytes(b"keep")

    def expect_failure(crumb, message):
        result = subprocess.run(compile_args, capture_output=True, timeout=30,
                                env={**os.environ, "CRUMB": crumb, "CLANG": tmp / "missing clang"})
        assert result.returncode == 1 and message in result.stderr, result
        assert b"missing clang" not in result.stderr and not result.stdout, result
        assert output.read_bytes() == b"keep"

    expect_failure(missing, b"check CRUMB or PATH")
    if os.name == "posix":
        stub = tmp / "stub crumb"
        for body, message in [
            ("echo failed-conversion >&2; echo partial; exit 1", b"failed-conversion"),
            ("echo", b"empty LLVM IR"),
            (r"printf '\377'", b"invalid LLVM IR"),
        ]:
            stub.write_text("#!/bin/sh\ncat >/dev/null\n" + body + "\n")
            stub.chmod(0o700)
            expect_failure(stub, message)

    source.write_text("let x: Int; wt x;")
    expect_failure(missing, b"hello world.rusk:1:")


def check_diagnostics(args, tmp):
    entry = tmp / "entry.rusk"
    included = tmp / "included.rusk"
    entry.write_text('include "included.rusk";')
    output = tmp / "preserved"
    output.write_bytes(b"original")
    for source, message in [
        ("let x:Int; wt x;", b"before initialization"),
        ("struct P { n:Int; } let x:P; x.n=2;", b"before initialization"),
        ("fn f()->Int { return false; }", b"return expects Int"),
        ("struct Grow<T>{next:Grow<(T,T)>;}let v:Grow<Int>;", b"struct specialization limit"),
    ]:
        included.write_text("\n" + source)
        errors = []
        for backend in ("llvm", "crumb"):
            result = subprocess.run(
                [args.rusk, "compile", entry, "--backend", backend, "-o", output],
                capture_output=True, timeout=30,
                env={**os.environ, "CRUMB": tmp / "missing crumb", "CLANG": tmp / "missing clang"},
            )
            assert result.returncode == 1 and not result.stdout, result
            assert message in result.stderr and b"included.rusk:2:" in result.stderr, result
            assert output.read_bytes() == b"original"
            errors.append(result.stderr)
        assert errors[0] == errors[1], (source, errors)


def check_case(args, path, tmp):
    ir = tmp / "main.crumb"
    llvm = tmp / "main.ll"
    exe = tmp / "main"
    command(args.rusk, "transpile", path / "main.rusk", "--target", "crumb", "-o", ir)
    command(args.crumb, ir, "-o", llvm)
    cases = list(fixtures(path))
    if not cases:
        raise ValueError(f"no expected outputs for {path}")
    for level in ("-O0", "-O2"):
        if level == "-O2" and llvm.stat().st_size > 1_000_000:
            # Full-module verification after every LLVM pass takes minutes on
            # large BigInt/Float specializations. The -O0 run verified the input.
            # Verify the optimized IR separately, then run the normal -O2 build.
            optimized = tmp / "optimized.ll"
            command(CLANG, level, "-S", "-emit-llvm", llvm, "-o", optimized)
            command(CLANG, "-Xclang", "-llvm-verify-each", "-O0", "-c", optimized,
                    "-o", tmp / "verified.o")
            command(CLANG, level, llvm, "-lm", "-o", exe)
        else:
            command(CLANG, "-Xclang", "-llvm-verify-each", level, llvm, "-lm", "-o", exe)
        for name, data, code, stdout, stderr in cases:
            result = execute(exe, data)
            expected = (code, stdout, stderr)
            actual = (result.returncode, result.stdout, result.stderr)
            if actual != expected:
                raise AssertionError(f"{path}/{name} {level}: expected {expected!r}, got {actual!r}")
    return len(cases)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", default="target/debug/rusk")
    parser.add_argument("--crumb", default=os.getenv("CRUMB") or "crumb")
    parser.add_argument("--jobs", "-j", type=int, default=1, help="concurrent program groups")
    parser.add_argument("groups", nargs="*", help="program group names (default: all)")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    paths = sorted(
        source.parent
        for root in (CASES, Path("tests/crumb"))
        for source in root.glob("*/main.rusk")
    )
    if args.groups:
        unknown = set(args.groups).difference(path.name for path in paths)
        if unknown:
            parser.error(f"unknown program groups: {', '.join(sorted(unknown))}")
        paths = [path for path in paths if path.name in args.groups]
    if not paths:
        parser.error("no test programs found (run from the repository root)")

    with tempfile.TemporaryDirectory() as tmp:
        check_driver(args, Path(tmp))
        check_diagnostics(args, Path(tmp))

    def check(path):
        try:
            with tempfile.TemporaryDirectory() as tmp:
                return check_case(args, path, Path(tmp))
        except (subprocess.SubprocessError, AssertionError, ValueError) as error:
            print(f"{path}: {error}", file=sys.stderr, flush=True)
            return 0

    with ThreadPoolExecutor(args.jobs) as pool:
        counts = list(pool.map(check, paths))
    failures = counts.count(0)
    print(f"{len(paths) - failures}/{len(paths)} groups passed, "
          f"{sum(counts)} cases passed at -O0 and -O2")
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
