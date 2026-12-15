"""Check the native Rusk source tree, preserving pinned solutions and diagnostic fixtures."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/debug/rusk")
    parser.add_argument("--write", action="store_true", help="update the library and standalone examples")
    args = parser.parse_args()
    binary = args.rusk.resolve()
    if not binary.is_file():
        parser.error(f"missing compiler {binary}, build with cargo build --locked or use --rusk")
    editable, fixtures = [], []
    for folder in ("lib", "examples", "verification", "tests/cases"):
        for path in sorted((ROOT / folder).rglob("*.rusk")):
            relative = path.relative_to(ROOT)
            if "v0.1" in relative.parts:
                continue
            if folder in ("lib", "examples") and not relative.is_relative_to("examples/atcoder"):
                editable.append(relative)
            else:
                fixtures.append(relative)
    if not editable or not fixtures:
        parser.error("expected both editable sources and regression inputs")

    # Some sources deliberately preserve the reference compiler's exact bytes,
    # or supply line/column numbers to a matching .err. Exercise --write on copies.
    with tempfile.TemporaryDirectory(prefix="rusk-format-") as directory:
        for relative in fixtures:
            copy = Path(directory) / relative
            copy.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / relative, copy)
        for flag in ["--write", "--check"]:
            result = subprocess.run([binary, "fmt", flag, *fixtures], cwd=directory)
            if result.returncode:
                return result.returncode
    result = subprocess.run([binary, "fmt", "--write" if args.write else "--check", *editable], cwd=ROOT)
    if result.returncode == 0:
        print(f"Checked {len(editable)} library/example sources and {len(fixtures)} temporary fixture copies")
    return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
