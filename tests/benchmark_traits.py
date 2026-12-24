"""Profile HIR trait resolution, inference and specialization on Linux."""
import argparse
import json
import os
from pathlib import Path
import platform
from statistics import median
from tempfile import TemporaryDirectory

from benchmark_stages import build_probe, output
from release_baseline import ROOT


def program(count):
    # 256 calls with an inferred record type and an inferred constant in the impl.
    lines = [
        "trait Tag {}",
        "struct Label<N:Int> { value:Int; }",
        "impl<N:Int> Tag for Label<N> {}",
        "fn step<T:Tag>(x:T, n:Int)->Int {return n + 1;}",
        "in n:Int;",
    ]
    lines.extend(f"n = step(Label::<{i % count:3}> {{value: n}}, n);" for i in range(256))
    return "\n".join([*lines, "wt n;", ""])


def measure(exe, source, count):
    rss = source.with_suffix(".rss")
    log = output("/usr/bin/time", "-f", "%M", "-o", rss, exe, "--exact",
                 "compiler::profile::measure", "--ignored", "--nocapture", "--test-threads", "1",
                 env={**os.environ, "RUSK_PROFILE_INPUT": str(source)})
    rows = [json.loads(line.split(b"RUSK_PROFILE ", 1)[1])
            for line in log.splitlines() if b"RUSK_PROFILE " in line]
    if len(rows) != 1 or rows[0]["functions"] != count:
        raise ValueError(f"expected {count} specializations, got {log!r}")
    row = rows[0]
    for phase in ("prove", "infer", "instantiate"):
        if row[phase]["calls"] < count or not row[phase]["ns"]:
            raise ValueError(f"missing {phase} measurements: {row}")
    row["process_rss_kib"] = int(rss.read_text())
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeats", type=int, default=7)
    parser.add_argument("--report", type=Path, default=ROOT / "target/traits.json")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("repeats must be positive")
    exe = build_probe(ROOT, flags=("--features", "profile-hir"))
    report = {
        "revision": output("git", "rev-parse", "HEAD").decode().strip(),
        "modified": bool(output("git", "status", "--porcelain")),
        "rustc": output("rustc", "-Vv").decode(),
        "platform": platform.platform(), "samples": {},
    }
    with TemporaryDirectory() as tmp:
        for count in (1, 16, 64, 256):
            source = Path(tmp) / f"traits-{count}.rusk"
            source.write_text(program(count))
            measure(exe, source, count)
            rows = [measure(exe, source, count) for _ in range(args.repeats)]
            report["samples"][source.name] = rows
            peak = max(r["process_rss_kib"] for r in rows)
            print(f"{count} specializations, peak process RSS {peak} KiB")
            for phase, sample in rows[0].items():
                if isinstance(sample, dict):
                    print(" ", phase, {k: median(r[phase][k] for r in rows) for k in sample})
    args.report.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
