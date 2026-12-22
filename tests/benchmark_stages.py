"""Compare internal stage times using the same test-only probe on both source trees."""
import argparse
import io
import json
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import tarfile
import tempfile

from compare_release import REVISION, ROOT


def output(*args, **kw):
    return subprocess.check_output(args, cwd=ROOT, timeout=900, **kw)


def build_probe(root):
    messages = subprocess.check_output(
        ["cargo", "test", "--release", "--locked", "--offline", "--bin", "rusk",
         "--no-run", "--message-format=json-render-diagnostics", "--target-dir", ROOT / "target"],
        cwd=root, timeout=900)
    for line in messages.splitlines():
        message = json.loads(line)
        if message.get("executable") and message["target"]["name"] == "rusk":
            return Path(message["executable"])
    raise RuntimeError("missing stage probe")


def baseline(work):
    # Only introduce the test module in the archived tree. Do not patch compiler code.
    archive = output("git", "archive", REVISION)
    with tarfile.open(fileobj=io.BytesIO(archive)) as source:
        source.extractall(work, filter="data")
    tests = work / "src/compiler/tests.rs"
    with tests.open("a") as stream:
        stream.write("\nmod stages;\n")
    probe = Path("src/compiler/tests/stages.rs")
    (work / probe).write_bytes((ROOT / probe).read_bytes())
    return build_probe(work)


def program(count):
    # The total number of calls and source size stay constant. Each distinct
    # integer argument must generate one HIR function before LIR optimization.
    lines = ["fn step<N:Int>(n:Int)->Int { return n + 1; }", "in n:Int;"]
    lines.extend(f"n = step::<{i % count:3}>(n);" for i in range(256))
    return "\n".join([*lines, "wt n;", ""])


def measure(exe, path):
    log = output(exe, "--exact", "compiler::tests::stages::measure_stages", "--ignored",
                 "--nocapture", "--test-threads", "1", env={**os.environ, "RUSK_STAGE_INPUT": str(path)})
    rows = [json.loads(line.split(b"RUSK_STAGES ", 1)[1])
            for line in log.splitlines() if b"RUSK_STAGES " in line]
    if len(rows) != 1:
        raise ValueError(log)
    return rows[0]


def sample_pair(probes, path, repeats, count):
    samples = {"baseline": [], "candidate": []}
    for trial in range(repeats + 1):
        for name in (list(probes) if trial % 2 == 0 else reversed(probes)):
            sample = measure(probes[name], path)
            version = sample.pop("version")
            if version != {"baseline": "0.2.3", "candidate": "0.2.4"}[name]:
                raise ValueError(f"{name}: unexpected compiler version {version}")
            if count is not None and sample["functions"] != count:
                raise ValueError(f"{name}: expected {count} specializations, got {sample}")
            if trial:
                samples[name].append(sample)
    for name, rows in samples.items():
        print(path.name, name, "functions", rows[0]["functions"], "median ms",
              {key: round(median(r[key] for r in rows) / 1e6, 4)
               for key in rows[0] if key != "functions"}, flush=True)
    return samples


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeats", type=int, default=7)
    parser.add_argument("--report", type=Path, default=ROOT / "target/stages.json")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("repeats must be positive")
    report = {
        "revision": output("git", "rev-parse", "HEAD").decode().strip(),
        "modified": bool(output("git", "status", "--porcelain")),
        "baseline": REVISION, "units": "ns", "rustc": output("rustc", "-Vv").decode(),
        "platform": platform.platform(), "samples": {},
    }
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        probes = {"baseline": baseline(work / "baseline"), "candidate": build_probe(ROOT)}
        for count in (1, 16, 64, 256):
            path = work / f"generic-{count}.rusk"
            path.write_text(program(count))
            report["samples"][path.name] = sample_pair(probes, path, args.repeats, count)
        path = ROOT / "tests/benchmarks/range_affine_range_sum.rusk"
        report["samples"][path.name] = sample_pair(probes, path, args.repeats, None)
    args.report.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
