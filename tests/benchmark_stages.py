"""Compare internal stage times using the same test-only probe on both source trees."""
import argparse
import json
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import tempfile

from release_baseline import CANDIDATE, REVISION, ROOT, VERSION, extract_source


def output(*args, **kw):
    return subprocess.check_output(args, cwd=ROOT, timeout=900, **kw)


def build_probe(root, target=ROOT / "target", *, flags=()):
    messages = subprocess.check_output(
        ["cargo", "test", "--release", "--locked", "--offline", "--bin", "rusk",
         *flags, "--no-run", "--message-format=json-render-diagnostics", "--target-dir", target],
        cwd=root, timeout=900)
    for line in messages.splitlines():
        message = json.loads(line)
        if message.get("executable") and message["target"]["name"] == "rusk":
            return Path(message["executable"])
    raise RuntimeError("missing stage probe")


def baseline(work):
    extract_source(work)
    probe = Path("src/compiler/tests/stages.rs")
    if (work / probe).read_bytes() != (ROOT / probe).read_bytes():
        raise ValueError("the baseline and candidate must use the same probe")
    # Cargo can reuse the other tree's generated parser for identical package versions.
    return build_probe(work, ROOT / "target" / f"probe-{VERSION}")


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


def sample_pair(probes, path, repeats, count, baseline_path=None):
    samples = {"baseline": [], "candidate": []}
    for trial in range(repeats + 1):
        for name in (list(probes) if trial % 2 == 0 else reversed(probes)):
            sample = measure(probes[name], baseline_path if name == "baseline" and baseline_path else path)
            version = sample.pop("version")
            if version != {"baseline": VERSION, "candidate": CANDIDATE}[name]:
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
        old_path = work / "baseline" / path.relative_to(ROOT)
        report["samples"][path.name] = sample_pair(probes, path, args.repeats, None, old_path)
    args.report.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
