"""Run Rusk verification stages, continuing independent checks after a failure."""
import argparse
import os
from pathlib import Path
import shlex
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
SUITES = ("checks", "tests", "reference", "sanitizers", "public")
PIN = "053343c923d511be2cb94cc07d18a0c5c71cb151"


def run_stages(suites, reference, problems):
    failures = []
    env = os.environ.copy()
    env.pop("CARGO_TARGET_DIR", None)
    env["RUSK"] = str(ROOT / "target/release/rusk")
    env["PATH"] = str(ROOT / ".venv-verify/bin") + os.pathsep + env["PATH"]

    def run(*args, cwd=ROOT):
        command = list(map(str, args))
        print(f"[{cwd.name}] {shlex.join(command)}", flush=True)
        try:
            if not subprocess.run(command, cwd=cwd, env=env).returncode:
                return True
        except OSError as error:
            print(error, file=sys.stderr)
        failures.append(shlex.join(command))
        return False

    py = [sys.executable, "-B"]
    build = ["cargo", "build", "--locked", "--release"]
    if "checks" in suites:
        run("cargo", "fmt", "--all", "--check")
        run("cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings")
    if "tests" in suites:
        run("cargo", "test", "--locked")
    native = run(*build)
    old = False
    if "reference" in suites or "public" in suites:
        try:
            revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=reference,
                                               text=True).strip()
        except (OSError, subprocess.CalledProcessError) as error:
            print(error, file=sys.stderr)
            revision = None
        if revision != PIN:
            failures.append(f"Expected {reference} at {PIN}, found {revision}")
        elif run("git", "diff", "--quiet", "HEAD", "--", cwd=reference):
            old = run(*build, cwd=reference)
    if not native:
        return failures
    if "checks" in suites:
        run(*py, "tools/check_format.py", "--rusk", env["RUSK"])
    if "tests" in suites:
        run(*py, "-m", "unittest", "discover", "-s", "tests", "-p", "test_*.py")
        for check in ("native_cli", "native_api", "renamed_library", "allocation_counts"):
            run(*py, f"tests/{check}.py", env["RUSK"])
        run("bash", "tests/run.sh")
        run(*py, "tests/verify.py", "compact")
    if "reference" in suites and old:
        run(*py, "tests/compatibility.py", "check", reference, "--require-complete")
        run(*py, "tests/verify.py", "compare", reference)
    for backend in ("llvm", "cpp"):
        if "sanitizers" in suites:
            run(*py, "tests/verify.py", "sanitizers", "--backend", backend)
        if "public" in suites:
            run(*py, "tests/library_checker.py", "--problems", problems, "--backend", backend)
            run(*py, "tests/judge_samples.py", "aoj", "--backend", backend)
            if old:
                run(*py, "tests/judge_samples.py", "atcoder", "--reference", reference,
                    "--backend", backend)
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--suite", choices=("all", "local", *SUITES), default="all")
    parser.add_argument("--reference", type=Path, default=ROOT / "target/rusk-c-reference")
    parser.add_argument("--problems", type=Path, default=Path.home() /
                        ".cache/online-judge-tools/library-checker-problems")
    args = parser.parse_args()
    suites = {"all": SUITES, "local": SUITES[:3]}.get(args.suite, (args.suite,))
    failures = run_stages(suites, args.reference.resolve(), args.problems.resolve())
    if failures:
        sys.exit("Failed stages:\n" + "\n".join(failures))


if __name__ == "__main__":
    main()
