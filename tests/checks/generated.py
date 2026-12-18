import os
import re
from partitions import select
from .common import (
    CASES,
    CLANG,
    CC,
    CXX,
    command,
    execute,
)
from .fixtures import fixtures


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
