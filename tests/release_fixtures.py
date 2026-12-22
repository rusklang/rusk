"""Check paired regression cases on their own revision, including generated inputs."""
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from checks.fixtures import fixtures
from release_baseline import ROOT, VERSION


def cases(root, source):
    group = root / source.parent
    for stem, data, status, out, err in fixtures(group):
        # Generated errors use the group path. Library errors use @ROOT@.
        err = err.replace(os.fsencode(group) + b"/", os.fsencode(source.parent) + b"/")
        err = err.replace(os.fsencode(ROOT) + b"/lib/", os.fsencode(root) + b"/lib/")
        yield stem, data, status, out, err


def check_migrations(old_root, sources):
    changes = json.loads((ROOT / f"compatibility/{VERSION}/outputs.json").read_text())
    found = set()
    for source in sources:
        for old, new in zip(cases(old_root, source), cases(ROOT, source), strict=True):
            key = f"{source.parent.name}/{old[0]}"
            if old[:3] != new[:3]:
                raise ValueError(f"{key}: input or exit status changed")
            old_err = old[4].replace(os.fsencode(old_root), os.fsencode(ROOT))
            for extension, previous, expected in [("out", old[3], new[3]), ("err", old_err, new[4])]:
                if previous == expected:
                    continue
                path = f"{key}.{extension}"
                change = changes.get(path, {})
                if not change.get("reason") or change.get("expected") != expected.decode():
                    raise ValueError(f"{path}: unrecorded expectation change")
                found.add(path)
    if set(changes) != found:
        raise ValueError(f"stale migration entries: {set(changes) - found}")


def execute(target, generated, root, source):
    with TemporaryDirectory() as folder:
        exe = Path(folder) / "main"
        cmd = ([os.getenv("CLANG", "clang"), "-Wno-override-module", "-x", "ir", "-", "-lm"] if target.startswith("llvm")
               else [os.getenv("CXX", "c++"), "-x", "c++", "-std=c++20", "-"])
        subprocess.run([*cmd, "-o", exe], input=generated, timeout=120, check=True, cwd=root)
        count = 0
        for stem, data, status, out, err in cases(root, source):
            result = subprocess.run([exe], input=data, cwd=root, capture_output=True, timeout=30)
            if (result.returncode, result.stdout, result.stderr) != (status, out, err):
                raise ValueError((root, source, target, stem, result.returncode,
                                  result.stdout[:300], result.stderr[:300], out[:300], err[:300]))
            count += 1
        if not count:
            raise ValueError(f"no cases for {source}")
        return count
