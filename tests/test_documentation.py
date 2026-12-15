"""Compile every Rusk code block in the user guides and check its output."""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
CASES = {
    "README": [("10 32\n", "42\n")],
    "index": [("4\n3 1 4 2\n", "10\n")],
    "language": [("", "1\n42\n")],
    "io": [("3 -2\n", "1\n"), ("9\n", "Enter a number:\n18\n")],
    "control-flow": [("", "0\n"), ("48 18\n", "6\n"), ("3 1 2 3\n", "6\n"),
                     ("1 7 4\n", "1 7\n"), ("", "end of input\n")],
    "functions": [("", "5\n4\n"), ("", "5\n5 9\n"), ("", "Yes\n6\n"), ("", "2 1\n")],
    "types": [("", "1 a\n2 b\na updated\n"), ("", "2 7\n")],
    "migration-0.2": [("", output) for output in [
        "4\n", "12 1 2 3\n", "1 Yes\n", "10 6\n", "17\n", "0\n2 4\n2\n2 4\n",
        "3 1 4\n", "15\n", "",
    ]],
}


class Guides(unittest.TestCase):
    def test_published_programs(self):
        compiler = [os.environ["RUSK"]] if os.environ.get("RUSK") else [
            "cargo", "run", "--locked", "--quiet", "--",
        ]
        pages = [ROOT / "README.md", *sorted((ROOT / "docs").rglob("*.md"))]
        seen = set()
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "main.rusk"
            binary = Path(tmp) / "main"
            for page in pages:
                blocks = re.findall(r"^```rusk\n(.*?)^```", page.read_text(), re.M | re.S)
                cases = CASES.get(page.stem, [])
                self.assertEqual(len(blocks), len(cases), str(page))
                if blocks:
                    seen.add(page.stem)
                for number, (code, (stdin, expected)) in enumerate(zip(blocks, cases), 1):
                    with self.subTest(page=page.name, example=number):
                        source.write_text(code)
                        subprocess.run([*compiler, "compile", source, "-o", binary],
                                       cwd=ROOT, check=True, timeout=600)
                        result = subprocess.run([binary], input=stdin, capture_output=True,
                                                text=True, timeout=10, check=True)
                        self.assertEqual((result.stdout, result.stderr), (expected, ""))
        self.assertEqual(seen, set(CASES))
