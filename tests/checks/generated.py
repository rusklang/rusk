import os
import re
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory
from partitions import select
from .common import (
    CASES,
    CLANG,
    CC,
    CXX,
    build_compact,
    command,
    execute,
    generated_pair,
    link_generated,
)
from .fixtures import fixtures


def compare_result(label, result, expected):
    actual = (result.returncode, result.stdout, result.stderr)
    if actual != expected:
        raise RuntimeError(f"{label}\nexpected {expected!r}\nreceived {actual!r}")


def selected_sources(groups, shard):
    sources = {p.parent.name: p for p in sorted(CASES.glob("*/main.rusk"))}
    if groups and (unknown := set(groups).difference(sources)):
        raise ValueError(f"unknown program groups: {', '.join(sorted(unknown))}")
    return [(group, sources[group]) for group in select(groups or sources, shard)]


def verify_matrix(rusk, work, groups, shard, jobs):
    """Run every fixture, including generated inputs, with all eight output configurations."""
    selected = selected_sources(groups, shard)

    def check(entry):
        group, source = entry
        with TemporaryDirectory(dir=work, prefix=group + "-") as folder:
            return run(group, source, Path(folder) / "main")

    def run(group, source, program):
        cases = list(fixtures(source.parent))
        if not cases:
            raise ValueError(f"no cases for {group}")
        for backend, suffix in (("llvm", ".ll"), ("cpp", ".cpp")):
            generated = program.with_suffix(suffix)
            pair = generated_pair(rusk, source, generated, backend)
            for mode, data in zip(("normal", "compact"), pair, strict=True):
                generated.write_bytes(data)
                for opt in ("-O0", "-O2"):
                    link_generated(generated, program, backend, opt)
                    for name, stdin, status, stdout, stderr in cases:
                        result = execute(program, stdin)
                        compare_result(f"{group}/{name} ({backend} {mode} {opt})", result,
                                       (status, stdout, stderr))
        return group, len(cases)

    total = 0
    with ThreadPoolExecutor(jobs) as pool:
        for group, count in pool.map(check, selected):
            print(f"matrix: {group} ({count} cases x 8)", flush=True)
            total += count
    print(f"matrix: {len(selected)} programs, {total} cases x 8 = {total * 8} executions")


def verify_compact(rusk, work, groups, shard, backend):
    program = work / "compact"
    checked = 0
    for group, source in selected_sources(groups, shard):
        before, after = build_compact(rusk, source, program, backend)
        for name, stdin, status, stdout, stderr in fixtures(source.parent):
            compare_result(f"{group}/{name} (compact)", execute(program, stdin), (status, stdout, stderr))
            checked += 1
        print(f"compact: {group} ({before} -> {after} bytes)", flush=True)
    print(f"compact {backend}: {checked} cases", flush=True)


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
