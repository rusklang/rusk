"""Exercise the two independently installed compilers outside either checkout."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory


def verify(rusk, crumb):
    with TemporaryDirectory(prefix="rusk installed ") as tmp:
        root = Path(tmp)
        project = root / "project"
        project.mkdir()
        for tool, name in [(rusk, "rusk"), (crumb, "crumb")]:
            folder = root / name / "bin"
            folder.mkdir(parents=True)
            shutil.copy2(tool, folder / name)

        def run(*args, data=b"", **env):
            return subprocess.check_output(args, cwd=project, input=data, timeout=60,
                                           env={**os.environ, **env})

        compiler = root / "rusk/bin/rusk"
        backend = root / "crumb/bin/crumb"
        missing = root / "missing"
        (project / "main.rusk").write_text('include "read.rusk"; wt [a, b].sum();\n')
        (project / "read.rusk").write_text("in a, b: Int;\n")
        ir = run(compiler, "transpile", "main.rusk", "--target", "crumb",
                 CRUMB=missing, CLANG=missing)
        if not run(backend, "-", data=ir).strip():
            raise ValueError("installed Crumb returned empty LLVM IR")
        path = str(backend.parent) + os.pathsep + os.environ["PATH"]
        for mode, env in [("path", {"CRUMB": "", "PATH": path}), ("explicit", {"CRUMB": backend})]:
            run(compiler, "compile", "main.rusk", "--backend", "crumb", "-o", mode, **env)
            if run(project / mode, data=b"17 25\n") != b"42\n":
                raise ValueError(f"incorrect output using {mode}")
        print("Installed Rusk and Crumb passed (pipes, PATH, CRUMB)")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rusk", type=Path)
    parser.add_argument("crumb", type=Path)
    args = parser.parse_args()
    verify(args.rusk, args.crumb)
