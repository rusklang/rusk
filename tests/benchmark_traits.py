"""Profile HIR trait resolution, inference and specialization on Linux."""
import argparse
import json
import os
from pathlib import Path
import platform
from statistics import median
from tempfile import TemporaryDirectory

from benchmark_stages import build_probe, output
from benchmark_compiler import generate
from release_baseline import REVISION, ROOT, VERSION, extract_source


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


def unused_definitions(count):
    # Each body must resolve its own associated equality without producing
    # code or retaining type parameters for an unrequested specialization.
    return "\n".join(
        f"fn a{i}<T:Add<T, Output=T>>(x:T)->T{{return (x+x)+(x+x);}}" for i in range(count)
    )


def measure(exe, source, count, rss):
    log = output("/usr/bin/time", "-f", "%M", "-o", rss, exe, "--exact",
                 "compiler::profile::measure", "--ignored", "--nocapture", "--test-threads", "1",
                 env={**os.environ, "RUSK_PROFILE_INPUT": str(source)})
    rows = [json.loads(line.split(b"RUSK_PROFILE ", 1)[1])
            for line in log.splitlines() if b"RUSK_PROFILE " in line]
    if len(rows) != 1 or (count is not None and rows[0]["functions"] != count):
        raise ValueError(f"expected {count} specializations, got {log!r}")
    row = rows[0]
    if count:
        for phase in ("prove", "infer", "instantiate"):
            if row[phase]["calls"] < count or not row[phase]["ns"]:
                raise ValueError(f"missing {phase} measurements: {row}")
        if "template_hits" in row and row["template_hits"] != count - 1:
            raise ValueError("expected a single template for all specializations")
    for key in ("ns", "allocations", "requested_bytes"):
        row["hir_" + key] = sum(v[key] for v in row.values() if isinstance(v, dict))
    row["process_rss_kib"] = int(rss.read_text())
    return row


def compare(probes, source, repeats, rss, *, count=None, reference=None):
    samples = {name: [] for name in probes}
    for trial in range(repeats + 1):
        for name in (list(probes) if trial % 2 == 0 else reversed(probes)):
            path = reference if name == "baseline" and reference else source
            row = measure(probes[name], path, count, rss)
            if trial:
                samples[name].append(row)
    for name, rows in samples.items():
        peak = max(r["process_rss_kib"] for r in rows)
        print(source.name, name, f"peak process RSS {peak} KiB")
        for phase, sample in rows[0].items():
            if isinstance(sample, dict):
                print(" ", phase, {k: median(r[phase][k] for r in rows) for k in sample})
        print("  totals", {k: median(r[k] for r in rows) for k, v in rows[0].items()
                           if not isinstance(v, dict)}, flush=True)
    return samples


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeats", type=int, default=7)
    parser.add_argument("--report", type=Path, default=ROOT / "target/traits.json")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("repeats must be positive")
    flags = ("--features", "profile-hir")
    report = {
        "revision": output("git", "rev-parse", "HEAD").decode().strip(),
        "modified": bool(output("git", "status", "--porcelain")),
        "baseline": REVISION, "rustc": output("rustc", "-Vv").decode(),
        "platform": platform.platform(), "samples": {},
    }
    with TemporaryDirectory() as tmp:
        work = Path(tmp)
        old = work / "baseline"
        extract_source(old)
        probes = {
            "baseline": build_probe(old, ROOT / "target" / f"probe-{VERSION}", flags=flags),
            "candidate": build_probe(ROOT, flags=flags),
        }
        rss = work / "peak.rss"
        for count in (1, 16, 64, 256):
            source = work / f"traits-{count}.rusk"
            source.write_text(program(count))
            report["samples"][source.name] = compare(probes, source, args.repeats, rss, count=count)
        source = work / "functions-3000.rusk"
        source.write_text(generate(3000))
        report["samples"][source.name] = compare(probes, source, args.repeats, rss)
        source = work / "unused-6000.rusk"
        source.write_text(unused_definitions(6000))
        samples = compare(probes, source, args.repeats, rss, count=0)
        if any(row["definition"]["calls"] != 6000 for row in samples["candidate"]):
            raise ValueError("expected 6000 definition checks and no specializations")
        report["samples"][source.name] = samples
        source = ROOT / "tests/benchmarks/range_affine_range_sum.rusk"
        report["samples"][source.name] = compare(probes, source, args.repeats, rss,
                                                   reference=old / source.relative_to(ROOT))
    args.report.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
