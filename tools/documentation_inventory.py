"""Build the release documentation crosswalk from the pinned tree and current compiler."""
import argparse
from collections import defaultdict
import csv
import json
import os
from pathlib import Path
import re
import subprocess

import grammar_reference

ROOT = Path(__file__).resolve().parents[1]
PIN = "053343c923d511be2cb94cc07d18a0c5c71cb151"
OLD = ROOT / "compatibility/0.1.1"

# A historical plan is retained in the versioned archive. Its design must not
# silently become a promise about the native language.
ROUTES = {
    "README": "index cli", "index": "index tutorial", "future": "migration-0.2",
    "getting-started/index": "index tutorial", "getting-started/tutorial": "tutorial practice",
    "getting-started/cli": "cli compiler migration-0.2",
    "getting-started/formatting": "cli extending",
    "development/architecture": "compiler", "development/doc-comments": "extending",
    "development/documentation": "extending release-candidate",
    "development/enums": "patterns types compiler", "development/extern": "migration-0.2",
    "development/history": "migration-0.2", "development/index": "compiler extending release-candidate",
    "development/performance": "release-candidate compiler",
    "development/pipeline-history": "compiler migration-0.2",
    "development/pipeline": "compiler", "development/plan": "migration-0.2",
    "development/release": "release-candidate", "development/stdlib-api": "extending library/api",
    "development/verification": "release-candidate practice",
    "library/algorithms": "algorithms collections practice library/api",
    "library/collections": "collections io library/api",
    "library/data-structures": "collections tutorial practice library/api",
    "library/extended": "types collections algorithms library/api",
    "library/index": "collections algorithms extending library/api",
    "library/input-output": "io algorithms", "library/sequences": "types collections algorithms",
    "library/api": "library/api",
    "reference/access": "functions semantics migration-0.2",
    "reference/bindings": "language semantics migration-0.2",
    "reference/blocks-labels": "control-flow functions semantics",
    "reference/closures": "functions semantics collections migration-0.2",
    "reference/control-flow": "control-flow patterns",
    "reference/enums": "types patterns semantics",
    "reference/errors": "errors cli patterns",
    "reference/escape": "semantics migration-0.2",
    "reference/expressions": "control-flow operators semantics",
    "reference/functions": "functions types semantics",
    "reference/grammar": "grammar operators patterns migration-0.2",
    "reference/index": "language io types control-flow functions",
    "reference/minmax": "operators algorithms",
    "reference/operators": "operators language semantics",
    "reference/patterns": "patterns control-flow",
    "reference/records": "types modules semantics extending",
    "reference/semantics": "semantics operators functions patterns",
    "reference/status": "errors migration-0.2",
    "reference/types": "types semantics language collections functions",
}
ARCHIVED = {"future", "development/extern", "reference/escape", "reference/access", "development/history", "development/plan", "development/pipeline-history"}
COMPONENTS = {
    "api": "extending cli", "cli.rs": "cli", "toolchain.rs": "compiler cli", "crumb": "compiler cli", "codegen": "compiler cli",
    "compiler": "compiler modules extending", "compiler.rs": "compiler",
    "diagnostics": "errors", "diagnostics.rs": "errors", "format": "cli",
    "hir": "compiler semantics functions types patterns operators control-flow traits errors",
    "hooks.rs": "compiler extending operators", "lir": "compiler errors io",
    "main.rs": "cli compiler", "metadata.rs": "cli release-candidate",
    "source.rs": "modules errors", "syntax": "grammar compiler", "types.rs": "types compiler",
}
# Standalone native regression groups without a counterpart in the old evidence.
NATIVE = {
    "types": "derive_default trait_default trait_copy trait_assign trait_conversion trait_conversion_table array_literals array_length_error slice_copy slice_bounds inclusive_range",
    "compiler": "optional_shared_record inline_record_vectors", "collections": "range_queries dynamic_sequence dynamic_sequence_errors persistent_dynamic lazy_foldable sparse_foldable foldable_array array_reassignment monoid_laws sequence_traits sequence_algorithms sequence_cursors sparse_array sparse_array_errors persistent_array persistent_array_errors persistent_array_versions iterator_reduce iterator_dispatch modint_product_boundary collection_sizes readonly_subslice",
    "algorithms": "binary_search coin_change gcd longest_common_subsequence floor_sum bit_operations two_sat",
    "semantics": "borrowed_arguments deferred_initialization library_function_shadow library_type_shadow nested_order nested_updates sequence_iteration_copy index_timing index_observers conditional_index_result specialized_places",
    "traits": "trait_named trait_inherited_item trait_methods trait_result_inference derive_order trait_hash default_templates",
    "functions": "trait_inherited_item trait_methods trait_result_inference lambda_inference call_statements read_into_ref callback_results match_reachable",
    "errors": "caller_locations failure_cleanup ref_index_error value_array_error",
    "io": "trait_output readable_dispatch integer_input interactive_io vector_input write_bool write_character write_escaped_character write_integer",
    "operators": "derive_order trait_add_sub trait_bits trait_equality trait_extrema trait_hash trait_index index_replacement trait_mul_div trait_order trait_pow_rem trait_truth trait_unary scalar_updates generic_updates wide_overloads integer_overflow_modes checked_arithmetic", "patterns": "pattern_forms", "control-flow": "conditionals",
    "migration-0.3.1": "index_timing index_observers index_replacement callback_results match_reachable default_templates",
    "modules": "dijkstra int_dictionary", "tutorial": "static_range_sum",
}


def table(name):
    with (OLD / (name + ".tsv")).open() as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


def require(ok, label):
    if not ok:
        raise ValueError(label)


def inventory(binary, history):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=history, text=True)

    docs = {p.relative_to(ROOT / "docs").with_suffix("").as_posix(): p.read_text()
            for p in (ROOT / "docs").rglob("*.md")}
    entries = json.loads(subprocess.check_output([binary, "doc", "--json"]))["entries"]
    docs["library/api"] = subprocess.check_output([binary, "doc"], text=True)
    paths = (OLD / "pages.txt").read_text().splitlines()
    if history:
        pinned = git("ls-tree", "-r", "--name-only", PIN, "docs", "README.md").splitlines()
        require(paths == [p for p in pinned if p.endswith(".md")], "historical page list differs")
    archive, routes = {}, {}
    for path in [p for p in paths if p.endswith(".md")] + ["docs/library/api.md"]:
        key = path.removeprefix("docs/").removesuffix(".md")
        historical = key in ARCHIVED or "/beta" in key
        targets = ROUTES.get(key, "migration-0.2" if historical else "").split()
        require(targets and all(docs[t] for t in targets), path)
        routes[path] = dict(pages=targets, historical=historical)
        if history and path in paths:
            archive[path] = git("show", PIN + ":" + path).splitlines()
    require(len(set(paths)) == 70, "incomplete 0.1.1 document list")
    evidence = json.loads((OLD / "evidence.json").read_text())
    cases = defaultdict(set)
    features = {}
    for row in table("feature-reference"):
        key = row["source"]
        path, line = key.rsplit(":", 1)
        if history:
            require(row["section"] in archive[path][int(line) - 1], key)
        features[key] = dict(section=row["section"], pages=routes[path]["pages"])
    require(set(features) == set(evidence["features"]), "missing section evidence")
    current, by_name = {}, defaultdict(list)
    for entry in entries:
        key, desc = entry["id"], entry["description"]
        require(desc and all(token in desc for token in ("前提条件　", "計算量　", "```rusk\n", "出力\n")), key)
        require("{ #" + key + " }" in docs["library/api"], key)
        current[key] = dict(signature=entry["signature"], file=entry["file"],
                            name=entry["qualified_name"], page="library/api#" + key)
        by_name[entry["qualified_name"]].append(key)
    require(len(current) == len(entries), "duplicate API identifier")
    # Match every overload separately, even if a new type reuses an old name.
    migration = {}
    with (ROOT / "compatibility/0.2.4/stdlib.tsv").open() as stream:
        for row in csv.DictReader(stream, delimiter="\t"):
            old_id, new_id = row["id"], row["target_id"]
            require(old_id not in migration, row)
            if row["change"] == "非公開":
                require(new_id == row["target"] == "-" and
                        row["name"].split(".")[0] in docs["migration-0.3"], row)
            else:
                require(new_id in current and current[new_id]["name"] == row["target"], row)
                if row["change"] == "同一宣言":
                    require(old_id == new_id and row["signature"] == current[new_id]["signature"], row)
            migration[old_id] = row
    require(len(migration) == 691, "incomplete 0.2.4 public API")
    renamed = {r["name"] for r in migration.values()} - by_name.keys()
    prior = {}
    for row in table("stdlib"):
        key, name = row["id"], row["name"]
        ids = by_name.get(name, [])
        public = row["visibility"] == "public"
        migrated = public and name in renamed
        if public and not ids and not migrated:
            removed = name if name == "Slice.version" else name.split(".")[0]
            require(removed in {"Slice.version", "ValueArray", "IntArray", "ValueArrayIter",
                                "IntArrayIter", "IntSegTree", "ValueSegTree", "IntLazySegTree",
                                "ValueLazySegTree"} and removed in docs["migration-0.2"], row)
        prior[key] = dict(name=name, signature=row["signature"], public=public,
                          same_name=ids if public else [],
                          pages=["library/api"] if public and ids else
                          ["migration-0.3", "collections"] if migrated else ["migration-0.2", "collections"])
    require(set(prior) == set(evidence["stdlib"]), "missing library evidence")
    for group, records in evidence.items():
        for key, item in records.items():
            require(item["status"] in {"migration", "equivalent"} and item["note"], key)
            if group == "features":
                dest = features[key]
            elif group == "stdlib":
                dest = prior[key]
            else:
                dest = {"pages": {"operators": ["operators"], "verification": ["practice", "release-candidate"],
                                  "regressions": ["migration-0.2", "release-candidate"]}[group]}
            dest.update(item)
            for test in item["tests"]:
                if test.startswith("tests/cases/"):
                    cases[test.split("/")[2]].update(dest["pages"])
    for page, names in NATIVE.items():
        for name in names.split():
            cases[name].add(page)
    fixture_names = {p.name for p in (ROOT / "tests/cases").iterdir() if p.is_dir()}
    require(set(cases) == fixture_names, sorted(set(cases) ^ fixture_names))
    require(all(t in docs for names in cases.values() for t in names), "unknown case destination")
    sources = sorted(p.relative_to(ROOT / "src") for p in (ROOT / "src").rglob("*") if p.is_file())
    missing = [str(p) for p in sources if p.parts[0] not in COMPONENTS]
    require(not missing, f"Add missing src/ entries to COMPONENTS: {', '.join(missing)}")
    src = {f"src/{p}": COMPONENTS[p.parts[0]].split() for p in sources}
    require(all(t in docs for names in src.values() for t in names), "unknown compiler destination")
    library = {}
    for path in (ROOT / "lib").rglob("*.rusk*"):
        name = str(path.relative_to(ROOT / "lib"))
        ids = [i for i, e in current.items() if e["file"] == "<stdlib/" + name + ">"]
        if ids:
            library[name] = ids
        elif name in {"collections/option.rusk", "core/arithmetic.rusk", "core/logic.rusk"}:
            library[name] = ["operators", "control-flow"]
        else:
            require(name in docs["modules"], name)
            library[name] = ["modules"]
    require(grammar_reference.reference() in docs["grammar"], "stale grammar")
    rules = dict(grammar_reference.productions((ROOT / "rusk.par").read_text()))
    operators = table("operators")
    for row in operators:
        require("`" + row["syntax"] + "`" in docs["migration-0.2" if row["syntax"] == ":=" else "operators"].replace(r"\|", "|"), row)
    cli = {}
    def help_text(*args):
        return subprocess.check_output([binary, *args, "--help"], text=True)
    top = help_text()
    for cmd in ["", *re.findall(r"^  ([a-z]+) +", top.split("Options:")[0], re.M)]:
        require("rusk " + cmd in docs["cli"], cmd)
        text = help_text(cmd) if cmd and cmd != "help" else top
        flags = re.findall(r"(?<!\S)(--[a-z][a-z-]*|-[a-zA-Z])\b", text.split("Options:")[1])
        require(all(f in docs["cli"] for f in flags), cmd)
        cli[cmd or "rusk"] = flags
    return dict(pages=routes, sections=features, legacy_api=prior, migration_api=migration, public_api=current,
                grammar=rules, operators=operators, commands=cli, compiler=src,
                library=library, tests={k: sorted(v) for k, v in cases.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--history", type=Path, help="also check archived page locations against a full Git history")
    parser.add_argument("--rusk", type=Path, default=Path(os.environ.get("RUSK", ROOT / "target/release/rusk")))
    parser.add_argument("--output", type=Path, default=ROOT / "target/documentation-inventory.json")
    args = parser.parse_args()
    data = inventory(args.rusk.resolve(), args.history)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(data, ensure_ascii=False, sort_keys=True, indent=2) + "\n")
    print(", ".join(f"{key}={len(group)}" for key, group in data.items()))
