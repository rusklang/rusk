"""Bounded, restartable partitions for the generated-program checks."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys
from tempfile import NamedTemporaryFile


def fingerprint(root, env):
    """Hash the actual compiler, toolchains, drivers, inputs and expected outputs."""
    digest = hashlib.sha256()

    def add(value):
        digest.update(len(value).to_bytes(8, "big"))
        digest.update(value)

    def file(path):
        add(os.fsencode(path))
        with path.open("rb") as stream:
            add(hashlib.file_digest(stream, "sha256").digest())

    add(os.fsencode(root))
    file(Path(env["RUSK"]))
    for name, default in (("CC", "cc"), ("CXX", "c++"), ("CLANG", "clang"),
                          ("SHELL_DRIVER", "bash"), ("PYTHON_DRIVER", sys.executable)):
        command = env.get(name) if name in ("CC", "CXX", "CLANG") else None
        tool = shutil.which(command or default, path=env["PATH"])
        if not tool:
            raise FileNotFoundError(command or default)
        file(Path(tool))
    for key in ("PATH", "CPATH", "CPLUS_INCLUDE_PATH", "LIBRARY_PATH", "LD_LIBRARY_PATH",
                "ASAN_OPTIONS", "LSAN_OPTIONS", "UBSAN_OPTIONS", "LANG", "LC_ALL"):
        add(os.fsencode(env.get(key, "")))
    for directory in ("tests", "tools", "lib", "examples", "verification"):
        for path in sorted((root / directory).rglob("*")):
            if path.is_file() and "__pycache__" not in path.parts:
                file(path)
    return digest.hexdigest()


def partitions(command, count):
    if count == 1:
        return [command]
    return [[*command, "--shard", f"{i}/{count}"] for i in range(1, count + 1)]


def run_partitions(run, command, jobs, checkpoint=None):
    # Keep the partition size independent of worker count on resumed runs.
    commands = partitions(command, 32 if checkpoint else min(jobs, 32))

    def check(args):
        if checkpoint:
            key = hashlib.sha256(json.dumps(list(map(str, args))).encode()).hexdigest()
            marker = checkpoint / key
            if marker.is_file() and marker.read_bytes() == b"passed\n":
                print(f"Resuming: already passed {args}", flush=True)
                return
        if run(*args) and checkpoint:
            checkpoint.mkdir(parents=True, exist_ok=True)
            with NamedTemporaryFile(dir=checkpoint, delete=False) as tmp:
                tmp.write(b"passed\n")
            os.replace(tmp.name, marker)

    with ThreadPoolExecutor(max_workers=jobs) as pool:
        futures = [pool.submit(check, args) for args in commands]
        try:
            for future in futures:
                future.result()
        finally:
            for future in futures:
                future.cancel()
