"""Run Rusk verification stages, continuing independent checks after a failure."""
import argparse
import os
from pathlib import Path
import shlex
import subprocess
import sys

if __package__:
    from .verification import fingerprint, run_partitions
else:
    from verification import fingerprint, run_partitions

ROOT = Path(__file__).resolve().parents[1]
SUITES = ("checks", "tests", "sanitizers", "public")
PIN = "053343c923d511be2cb94cc07d18a0c5c71cb151"


def run_stages(suites, reference, problems, jobs=1, resume=False):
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
        run("cargo", "test", "--locked", "grammar_coverage", "--", "--ignored", "--nocapture")
    native = run(*build)
    old = False
    if "reference" in suites:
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
    checkpoint = None
    if resume:
        checkpoint = ROOT / "target/verification" / fingerprint(ROOT, env)

    def partitioned(*command):
        run_partitions(run, list(command), jobs, checkpoint)

    if "checks" in suites:
        run(*py, "tools/check_format.py", "--rusk", env["RUSK"])
        run(*py, "tools/api_contracts.py", "--rusk", env["RUSK"])
        run(*py, "tools/documentation_inventory.py", "--rusk", env["RUSK"])
    if "tests" in suites:
        run(*py, "-m", "unittest", "discover", "-s", "tests", "-p", "test_*.py")
        for check in ("native_cli", "native_api", "definition_checks", "renamed_library", "allocation_counts"):
            run(*py, f"tests/{check}.py", env["RUSK"])
        run(*py, "tests/runtime_errors.py")
        run(*py, "tests/differential.py", "--jobs", str(jobs))
        partitioned("bash", "tests/run.sh")
        for backend in ("cpp", "llvm"):
            partitioned(*py, "tests/verify.py", "compact", "--backend", backend)
    if "reference" in suites and old:
        run(*py, "tests/compatibility.py", "check", reference, "--require-complete")
        # The external reference compiler is not part of the local fingerprint.
        # Always rerun all reference shards, including the diagnostics on shard 1.
        run_partitions(run, [*py, "tests/verify.py", "compare", reference], jobs)
    if "sanitizers" in suites:
        for backend in ("llvm", "cpp"):
            partitioned(*py, "tests/verify.py", "sanitizers", "--backend", backend)
    if "public" in suites:
        for backend in ("llvm", "llvm-compact", "cpp"):
            run(*py, "tests/library_checker.py", "--problems", problems, "--backend", backend)
            run(*py, "tests/judge_samples.py", "aoj", "--backend", backend)
            run(*py, "tests/judge_samples.py", "atcoder", "--backend", backend)
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--suite", choices=("all", "local", "reference", *SUITES), default="all")
    parser.add_argument("--reference", type=Path, default=ROOT / "target/rusk-c-reference")
    parser.add_argument("--problems", type=Path, default=Path.home() /
                        ".cache/online-judge-tools/library-checker-problems")
    parser.add_argument("--jobs", type=int, default=min(4, os.cpu_count() or 1),
                        help="parallel generated-program checks (default: up to four)")
    parser.add_argument("--resume", action="store_true",
                        help="reuse successful test, compact and sanitizer shards for identical inputs")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    suites = {"all": SUITES, "local": SUITES[:2]}.get(args.suite, (args.suite,))
    failures = run_stages(suites, args.reference.resolve(), args.problems.resolve(), args.jobs, args.resume)
    if failures:
        sys.exit("Failed stages:\n" + "\n".join(failures))


if __name__ == "__main__":
    main()
