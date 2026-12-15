"""Snapshot the fixed Rusk 0.1.1 release and track reviewed replacements."""
import argparse
import collections
import csv
import io
import json
from pathlib import Path
import re
import subprocess

from regression_inventory import case_digest, regression_rows

ROOT = Path(__file__).resolve().parent.parent
INVENTORY = ROOT / "compatibility/0.1.1"
REVISION = "053343c923d511be2cb94cc07d18a0c5c71cb151"
EVIDENCE = INVENTORY / "evidence.json"
STATUS = ("equivalent", "migration", "partial")
FEATURE_DOCUMENTS = (
    "docs/reference",
    "docs/library",
    "docs/getting-started/index.md",
    "docs/getting-started/cli.md",
    "docs/getting-started/formatting.md",
    "docs/development/extern.md",
    "docs/development/verification.md",
    "docs/development/release.md",
    "docs/development/doc-comments.md",
    "docs/development/documentation.md",
)


def table(columns, rows):
    buffer = io.StringIO(newline="")
    writer = csv.writer(buffer, delimiter="\t", lineterminator="\n")
    writer.writerow(columns)
    writer.writerows(rows)
    return buffer.getvalue()


def reference_api(reference, *flags):
    command = [reference / "target/release/rusk", "doc", *flags, "--json"]
    result = subprocess.run(command, cwd=reference, capture_output=True, check=True)
    return json.loads(result.stdout)


def stdlib_tables(reference):
    visible = reference_api(reference)
    full = reference_api(reference, "--all")
    public = {entry["id"] for entry in visible["entries"]}
    all_entries = {entry["id"]: entry for entry in full["entries"]}
    if (len(public), len(all_entries), len(full["files"])) != (683, 1193, 87):
        raise RuntimeError("the reference compiler does not expose the expected API inventory")
    if not public <= all_entries.keys():
        raise RuntimeError("an API entry is missing from doc --all")
    modules = ((file["file"],) for file in full["files"])
    rows = (
        (key, "public" if key in public else "internal", entry["kind"], entry["file"],
         entry["qualified_name"], entry["signature"])
        for key, entry in sorted(all_entries.items())
    )
    return {
        "stdlib.tsv": table(("id", "visibility", "kind", "source", "name", "signature"), rows),
        "stdlib-files.tsv": table(("source",), sorted(modules)),
    }


def operator_rows(reference):
    document = "docs/reference/operators.md"
    lines = (reference / document).read_text().splitlines()
    start = lines.index("## 一覧")
    stop = lines.index("## 整数・文字・連結", start)
    for index, line in enumerate(lines[start:stop], start + 1):
        if not line.startswith("| ") or chr(96) not in line:
            continue
        category, syntax, _description = re.split(r"(?<!\\)\|", line)[1:4]
        for token in re.findall(r"\x60([^\x60]+)\x60", syntax):
            yield (token.replace(r"\|", "|"), category.strip(), f"{document}:{index}")


def feature_table(reference):
    documents = []
    for resource in FEATURE_DOCUMENTS:
        path = reference / resource
        if path.is_dir():
            documents.extend(path.glob("*.md"))
        else:
            documents.append(path)
    features = []
    for document in sorted(set(documents)):
        content = document.read_text()
        if "<!-- rusk-docs: redirect -->" in content:
            continue
        lines = content.splitlines()
        # Some specifications, including the release checklist, are single-section pages.
        headings = ("## ", "### ") if any(line.startswith("## ") for line in lines) else ("# ", "### ")
        for line_number, text in enumerate(lines, 1):
            if text.startswith(headings):
                heading = text.lstrip("# ").partition(" { #")[0]
                relative = document.relative_to(reference).as_posix()
                features.append((f"{relative}:{line_number}", heading))
    return {
        "operators.tsv": table(("syntax", "category", "source"), operator_rows(reference)),
        "feature-reference.tsv": table(("source", "section"), features),
    }


def verification_table(reference):
    targets = []
    areas = (
        ("library_checker", "verification/library_checker", "*.test.rusk"),
        ("aoj", "verification/aoj", "*.test.rusk"),
        ("regression_suite", "tests", "*.rs"),
        ("fixture", "tests/fixtures", "*.rusk"),
    )
    for group, directory, pattern in areas:
        for path in sorted((reference / directory).rglob(pattern)):
            target = path.relative_to(reference).as_posix()
            problem = re.search(r"(?m)^// verification-helper: PROBLEM (\S+)", path.read_text())
            targets.append((group, target, problem[1] if problem else "-", "-"))
    atcoder = reference / "examples/atcoder"
    for samples in sorted(atcoder.rglob("samples.json")):
        for key, tests in sorted(json.loads(samples.read_text()).items()):
            source = samples.with_name(f"{key}.rusk")
            if not source.is_file():
                raise RuntimeError(f"sample cases have no source at {source}")
            targets.append(("atcoder", source.relative_to(reference).as_posix(),
                            tests["url"], len(tests["samples"])))
    counts = collections.Counter(row[0] for row in targets)
    counts.update(atcoder_samples=sum(row[3] for row in targets if row[0] == "atcoder"))
    expected = dict(library_checker=18, aoj=53, regression_suite=53, fixture=49,
                    atcoder=128, atcoder_samples=377)
    if counts != expected:
        raise RuntimeError(f"unexpected verification inventory: {counts}")
    samples = [row[1] for row in targets if row[0] == "atcoder"]
    return {
        "verification.tsv": table(("group", "source", "problem", "samples"), targets),
        "regression-cases.tsv": table(("case", "group", "suite", "selection", "sample_source"),
                                      regression_rows(reference, samples)),
    }


def inventory_from(reference):
    actual = subprocess.check_output(
        ["git", "-C", reference, "rev-parse", "HEAD"], text=True
    ).strip()
    if actual != REVISION:
        raise RuntimeError(f"expected base {REVISION}, found {actual}")
    return stdlib_tables(reference) | feature_table(reference) | verification_table(reference)


def read_keys(filename, column):
    with (INVENTORY / filename).open(newline="") as file:
        return {row[column] for row in csv.DictReader(file, delimiter="\t")}


def print_counts(label, keys, evidence):
    counts = collections.Counter(evidence.get(key, {}).get("status", "pending") for key in keys)
    output = ", ".join(f"{status}={counts[status]}" for status in (*STATUS, "pending"))
    print(f"{label}: {len(keys)} ({output})")


def packaged_fixtures():
    snapshot = json.loads((INVENTORY / "package-sanitizers.json").read_text())
    if snapshot["compilers"]["rusk-0.1"]["revision"] != REVISION:
        raise ValueError("sanitizer evidence uses a different reference compiler")
    with (INVENTORY / "verification.tsv").open() as table:
        fixtures = {row["source"] for row in csv.DictReader(table, delimiter="\t") if row["group"] == "fixture"}
    covered = snapshot["fixtures"]
    if set(covered) != fixtures or any(not ids or any(n < 1 or n > snapshot["passed_cases"] for n in ids)
                                      for ids in covered.values()):
        raise ValueError("packaged sanitizer evidence does not cover the pinned fixture inventory")
    return covered


def packaged_regressions(keys):
    """Reconstruct each mode's passing test IDs and check against the archived run."""
    report = json.loads((INVENTORY / "package-regressions.json").read_text())
    if report["compilers"]["rusk-0.1"]["revision"] != REVISION or report["unexpected_failures"]:
        raise ValueError("invalid packaged regression baseline")
    suites = {case.split("::", 1)[0] for case in keys}
    no_opt = set(report["no_opt_suites"])
    if not no_opt <= suites:
        raise ValueError("unknown packaged no-opt suite")
    failures = report["baseline_failures"]
    selections = {"default": keys, "no-opt": {k for k in keys if k.split("::", 1)[0] in no_opt}}
    for key, modes in failures.items():
        if not modes or any(key not in selections.get(mode, ()) for mode in modes):
            raise ValueError(f"unexpected packaged failure entry: {key}")
    for mode, selected in selections.items():
        passed = {key for key in selected if mode not in failures.get(key, {})}
        if report["results"][mode] != {
            "total": len(selected), "passed": len(passed),
            "failed_with_same_pinned_diagnostic": len(selected) - len(passed),
            "passed_ids_sha256": case_digest(passed),
        }:
            raise ValueError(f"packaged regression coverage mismatch for {mode}")
    return keys.difference(failures), suites.difference(k.split("::", 1)[0] for k in failures)


def check_solution_sources(reference):
    evidence = json.loads(EVIDENCE.read_text())["verification"]
    counts = collections.defaultdict(collections.Counter)
    with (INVENTORY / "verification.tsv").open() as table:
        for row in csv.DictReader(table, delimiter="\t"):
            group, path = row["group"], row["source"]
            if group not in {"aoj", "atcoder", "library_checker"}:
                continue
            old, current = (reference / path).read_bytes(), (ROOT / path).read_bytes()
            form = ("original" if current == old else
                    "copy-syntax" if current == old.replace(b":=", b"=") else "adapted")
            if evidence[path].get("source_form") != form:
                raise ValueError(f"{path}: expected source_form={form} for the pinned source")
            counts[group][form] += 1
    for group, forms in sorted(counts.items()):
        print(f"{group} solution sources: " + ", ".join(
            f"{form}={forms[form]}" for form in ("original", "copy-syntax", "adapted")))


def require_complete(tables, evidence):
    incomplete = []
    for section, keys in tables.items():
        entries = evidence.get(section, {})
        for key in sorted(keys):
            status = entries.get(key, {}).get("status", "pending")
            if status not in ("equivalent", "migration"):
                incomplete.append(f"{section}/{key}: {status}")
    if incomplete:
        raise RuntimeError(f"{len(incomplete)} incomplete inventory items\n" + "\n".join(incomplete))


# Historical test drivers were retired with the dual-compiler distribution.
# The archived reports describe their results and keep their original path names.
ARCHIVED_DRIVERS = {
    "tests/legacy_package.py": "package-regressions.json",
    "tests/legacy_sanitizers.py": "package-sanitizers.json",
    "tests/compat_resources.py": "resource-tests.json",
}


def evidence_file(path):
    return INVENTORY / ARCHIVED_DRIVERS[path] if path in ARCHIVED_DRIVERS else ROOT / path


def report(strict=False):
    tables = {
        "stdlib": read_keys("stdlib.tsv", "id"),
        "operators": read_keys("operators.tsv", "syntax"),
        "features": read_keys("feature-reference.tsv", "source"),
        "verification": read_keys("verification.tsv", "source"),
        "regressions": read_keys("regression-cases.tsv", "case"),
    }
    evidence = json.loads(EVIDENCE.read_text())
    fixtures = packaged_fixtures()
    passed, passed_suites = packaged_regressions(tables["regressions"])
    for section, entries in evidence.items():
        if section not in tables:
            raise RuntimeError(f"unknown evidence section {section}")
        for key, record in entries.items():
            if key not in tables[section]:
                raise RuntimeError(f"{section}/{key}: unknown inventory item")
            if record.get("status") not in STATUS or not record.get("note"):
                raise RuntimeError(f"{section}/{key}: invalid status or missing note")
            route = record.get("route")
            if route is not None:
                if route != "compat=0.1" or record["status"] != "migration":
                    raise RuntimeError(f"{section}/{key}: invalid compatibility route")
                if section == "regressions" and key not in passed:
                    raise RuntimeError(f"missing packaged regression evidence for {key}")
                if section == "verification" and key.endswith((".rs", ".py")) and key not in passed_suites:
                    raise RuntimeError(f"missing packaged suite evidence for {key}")
                if key.startswith("tests/fixtures/") and key not in fixtures:
                    raise RuntimeError(f"missing packaged fixture evidence for {key}")
            pinned = record.get("pinned_cases", [])
            if not isinstance(pinned, list) or len(set(pinned)) != len(pinned) or not set(pinned) <= passed:
                raise RuntimeError(f"{section}/{key}: invalid or failing pinned regression reference")
            paths = record.get("tests", [])
            if not paths or not all(evidence_file(path).is_file() for path in paths):
                raise RuntimeError(f"{section}/{key}: missing test evidence")
    # Each generated AtCoder test runs exactly its task's pinned official samples.
    # Its assertions (exit, empty stderr, token equality) are checked by judge_samples.py.
    regressions = evidence.setdefault("regressions", {})
    with (INVENTORY / "regression-cases.tsv").open(newline="", encoding="utf-8") as file:
        for row in csv.DictReader(file, delimiter="\t"):
            solution = evidence.get("verification", {}).get(row["sample_source"], {})
            if "tests/judge_samples.py" in solution.get("tests", []):
                regressions.setdefault(row["case"], {"status": "equivalent"})
    for section, keys in tables.items():
        entries = evidence.get(section, {})
        print_counts(section, keys, entries)
        routed = sum(record.get("route") == "compat=0.1" for record in entries.values())
        if routed:
            print(f"  {section}/explicit-compat=0.1: {routed} (included in migration)")
        if section == "stdlib":
            filename, key, group = "stdlib.tsv", "id", "visibility"
        elif section == "regressions":
            filename, key, group = "regression-cases.tsv", "case", "group"
        elif section == "verification":
            filename, key, group = "verification.tsv", "source", "group"
        else:
            continue
        groups = collections.defaultdict(list)
        with (INVENTORY / filename).open(newline="", encoding="utf-8") as file:
            for row in csv.DictReader(file, delimiter="\t"):
                groups[row[group]].append(row[key])
        for name in sorted(groups):
            print_counts(f"  {section}/{name}", groups[name], entries)

    if strict:
        require_complete(tables, evidence)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    modes.add_parser("report")
    modes.add_parser("snapshot").add_argument("reference", type=Path)
    check = modes.add_parser("check")
    check.add_argument("reference", type=Path)
    check.add_argument("--require-complete", action="store_true",
                       help="fail if any inventory entry is pending or only partially verified")
    args = parser.parse_args()
    try:
        if args.mode != "report":
            for filename, content in inventory_from(args.reference.resolve()).items():
                target = INVENTORY / filename
                if args.mode == "snapshot":
                    target.write_bytes(content.encode("utf-8"))
                elif target.read_bytes() != content.encode("utf-8"):
                    raise RuntimeError(f"inventory mismatch: {target}")
        if args.mode == "check":
            check_solution_sources(args.reference.resolve())
        report(strict=args.mode == "check" and args.require_complete)
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
