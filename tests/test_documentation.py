"""Compile every Rusk code block in the user guides and check its output."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
CASES = {
    "cli": [("", "abc abX\n")],
    "collections": [("", output) for output in [
        "0 0 2 1\n3 2 2\n",
        "8\n", "1 2 3\n5 2 7\n", "14\nabab\n", "8 9\n", "3000000000 3000000002\n0 6\n",
        "1 3 4\n", "4 16\n-12\n20\n", "3\n2\n1\n",
    ]],
    "practice": [
        ("4 5\n0 0 1\n1 0 2\n0 2 1\n1 0 2\n1 3 3\n", "0\n1\n1\n"),
        ("4 4 0 3\n0 1 2\n0 2 7\n1 2 1\n2 3 4\n", "7 3\n0 1\n1 2\n2 3\n"),
        ("", "37\n11\n"),
    ],
    "modules": [("", "1 2 3 6\n7\n"), ("", "12\n10\n40\n"),
                ("", "0 3 7\n"), ("", "0 1 2\n2 1\n1 0\n")],
    "patterns": [("", "zero\nsmall\ndone\n"), ("", "6\n8\n0\n"), ("", "3 1 Yes 100\n")],
    "compiler": [("", "42\n")],
    "extending": [("", "3\n")],
    "semantics": [
        ("", "6 2 0 10\n"), ("", "0\nYes 48 0 -2\n"), ("", "0 3\n"),
        ("", "12 2\n1 2 9 2\n"), ("", "30 25 80\n"), ("", "7\n"),
    ],
    "tutorial": [
        ("4 7\n", "11\nYes\n"),
        ("5\n3 1 4 1 5\n1 4\n", "6\n"),
        ("5 4\n3 1 4 1 5\n1 4\n0 5\n2 2\n4 5\n", "6\n14\n0\n5\n"),
        ("5 4\n3 1 4 1 5\n1 1 4\n0 2 6\n1 1 4\n1 0 5\n", "6\n12\n20\n"),
    ],
    "README": [("10 32\n", "42\n")],
    "index": [("4\n3 1 4 2\n", "10\n")],
    "language": [("", "1\n42\n"), ("", "Yes Less\n")],
    "operators": [
        ("", "-4 4 512\n-3 2 -3 -2\n8 3 1\n3 d\n"),
        ("", "-9223372036854775808\nYes\n-9223372036854775808 Yes\n9223372036854775807\n"),
        ("", "No\n1 3 2\nNo Yes\n7\n"),
        ("", "8 12 13\n"), ("", "Yes Yes\n"), ("", "Yes No\n"), ("", "4 8\n"),
    ],
    "io": [("3 -2\n", "1\n"), ("9\n", "Enter a number:\n18\n"), ("1 2 3 4\n", "1 2\n3 4\n"),
           ("4\n", "13\n"), ("", "42 42 42\n")],
    "control-flow": [("", "0\n"), ("48 18\n", "6\n"), ("3 1 2 3\n", "6\n"),
                     ("1 7 4\n", "1 7\n"), ("", "end of input\n")],
    "traits": [("", "2 Yes\n"), ("", "3 3\n"), ("", "3 3\n")],
    "functions": [("", "5\n4\n"), ("", "5\n5 9\n"), ("", "Yes\n6\n"), ("", "5\n12\n"), ("", "3\n"), ("", "20\n"), ("", "2 1\n")],
    "types": [("", "1 a\n2 b\na updated\n"), ("", "2 7\n")],
    "migration-0.3.1": [("", "1\n"), ("", "6\n"), ("", "3\n"), ("", "20\n"), ("", "30 40 5\n")],
    "migration-0.3": [("", "10 14\n"), ("", "12 abab\n")],
    "migration-0.2": [("", output) for output in [
        "4\n", "12 1 2 3\n", "1 Yes\n", "10 6\n", "17\n", "0\n2 4\n2\n2 4\n",
        "3 1 4\n", "15\n", "",
    ]],
}


def run_example(compiler, source, binary, backend, stdin, compile_error=False):
    cpp = source.with_suffix(".cpp")
    options = (["compile", source, "-o", binary] if backend == "llvm" else
               ["transpile", source, "--target", "cpp", "--compact", "-o", cpp])
    output = binary if backend == "llvm" else cpp
    output.unlink(missing_ok=True)
    result = subprocess.run([*compiler, *options], cwd=ROOT, capture_output=True,
                            text=True, timeout=600)
    if compile_error:
        if output.exists():
            raise AssertionError("invalid source produced an output file")
        return result
    if result.returncode:
        raise AssertionError(result.stderr)
    if backend == "cpp":
        subprocess.run([os.environ.get("CXX") or "c++", "-std=c++20", "-O2", cpp, "-o", binary],
                       check=True, timeout=120)
    return subprocess.run([binary], input=stdin, capture_output=True, text=True, timeout=10)


class Guides(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.compiler = [os.environ["RUSK"]] if os.environ.get("RUSK") else [
            "cargo", "run", "--locked", "--quiet", "--",
        ]

    def test_published_programs(self):
        pages = [ROOT / "README.md", *sorted((ROOT / "docs").rglob("*.md"))]
        seen = set()
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "main.rusk"
            binary = Path(tmp) / "main"
            shutil.copytree(ROOT / "lib", Path(tmp) / "lib")
            for page in pages:
                if page == ROOT / "docs/errors.md":
                    continue
                blocks = re.findall(r"^```rusk\n(.*?)^```", page.read_text(), re.M | re.S)
                cases = CASES.get(page.stem, [])
                self.assertEqual(len(blocks), len(cases), str(page))
                if blocks:
                    seen.add(page.stem)
                for number, (code, (stdin, expected)) in enumerate(zip(blocks, cases), 1):
                    source.write_text(code)
                    for backend in ("llvm", "cpp"):
                        with self.subTest(page=page.name, example=number, backend=backend):
                            result = run_example(self.compiler, source, binary, backend, stdin)
                            self.assertEqual((result.returncode, result.stdout, result.stderr),
                                             (0, expected, ""))
        self.assertEqual(seen, set(CASES))

    def test_diagnostics(self):
        text = (ROOT / "docs/errors.md").read_text()
        before, runtime = text.split("## 実行時エラー\n")
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "main.rusk"
            binary = Path(tmp) / "main"
            for section, compile_error in [(before, True), (runtime, False)]:
                cases = re.findall(r"^```rusk\n(.*?)^```\n\n```text\n(main\.rusk:.*?\n)^```",
                                   section, re.M | re.S)
                self.assertGreater(len(cases), 0)
                self.assertEqual(len(cases), section.count("```rusk\n"))
                for code, diagnostic in cases:
                    source.write_text(code)
                    expected = diagnostic.replace("main.rusk:", f"{source}:")
                    stdin = "xyz\n" if "invalid integer input" in diagnostic else ""
                    for backend in ("llvm", "cpp"):
                        with self.subTest(diagnostic=diagnostic, backend=backend):
                            result = run_example(self.compiler, source, binary, backend, stdin,
                                                 compile_error=compile_error)
                            self.assertEqual((result.returncode, result.stdout, result.stderr),
                                             (1, "", expected))

    def test_grammar_and_operators(self):
        from tools import grammar_reference
        page = grammar_reference.PAGE.read_text()
        self.assertEqual(page.split("<!-- generated from rusk.par -->\n\n")[1],
                         grammar_reference.reference())
        productions = list(grammar_reference.productions((ROOT / "rusk.par").read_text()))
        names = [name for name, _ in productions]
        self.assertEqual(len(names), len(set(names)))
        self.assertEqual(names, re.findall(r"^([A-Za-z]+)\s*:", (ROOT / "rusk.par").read_text(), re.M))
        table = (ROOT / "docs/operators.md").read_text().split("## 数値")[0]
        expressions = {
            "a[i]", "a.field", "f(...)", "a.f(...)", "?!", "**", "+x", "-x", "~", "!",
            "*", "/", "%", "+", "-", "<<", ">>", "<?", ">?", "a <=> b", "==", "!=",
            "<", "<=", ">", ">=", "&", "^", "|", "&&", "||", "start..end", "start..=end", "??", "=",
        }
        expressions.update(op + "=" for op in "+ - * / % ** & ^ | << >> <? >?".split())
        cells = [line.split(" | ")[1] for line in table.splitlines() if re.match(r"^\| \d+ ", line)]
        syntax = [token for cell in cells for token in re.findall(r"`([^`]+)`", cell.replace(r"\|", "|"))]
        self.assertCountEqual(syntax, expressions)

    def test_cli_reference_tracks_help(self):
        guide = (ROOT / "docs/cli.md").read_text()

        def help_text(*args):
            return subprocess.check_output([*self.compiler, *args, "--help"], cwd=ROOT,
                                           text=True, timeout=600)

        root = help_text()
        commands = re.findall(r"^  ([a-z]+) +", root.split("Options:")[0], re.M)
        self.assertIn("compile", commands)
        for command in commands:
            self.assertIn("rusk " + command, guide)
        for command in ["", *commands]:
            if command == "help":
                continue
            text = help_text(command) if command else root
            options = text.split("Options:")[1]
            for flag in re.findall(r"(?<!\S)(--[a-z][a-z-]*|-[a-zA-Z])\b", options):
                self.assertIn(flag, guide, command)
            for choices in re.findall(r"\[possible values: (.*?)\]", options):
                for choice in choices.split(", "):
                    self.assertIn(choice, guide, command)
        self.assertNotIn("--compat", guide)
        self.assertNotIn("--compat", root)
