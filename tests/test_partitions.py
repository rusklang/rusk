"""Exercise the same group selection used by the shell and reference checks."""
import argparse
from collections import Counter
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

from partitions import program_names, select, shard_value
import verify


class Partitions(unittest.TestCase):
    def check_coverage(self, expected):
        for count in (1, 3, 6, len(expected)):
            combined = [name for i in range(1, count + 1)
                        for name in select(expected, (i, count))]
            self.assertEqual(Counter(combined), Counter(expected))

    def test_programs(self):
        names = sorted(p.parent.name for p in Path("tests/cases").glob("*/main.rusk"))
        self.assertEqual(names, program_names())
        self.check_coverage(names)

    def test_reference(self):
        examples = sorted(p.name for p in Path("tests/cases").glob("example_*"))
        pinned, names = verify.regression_groups(examples)
        self.assertTrue(set(pinned).union(examples, {"assignment_parameter_modes"}) <= set(names))
        self.check_coverage(names)

    def test_defaults(self):
        names = program_names()
        self.assertEqual(select(names), names)
        self.assertEqual(select(names, (1, 1)), names)
        self.assertEqual(select(["a", "b", "a", "c"], (2, 2)), ["b"])

    def test_singleton_checks(self):
        # The diagnostics and judge programs outside the named groups must
        # run exactly once. Stop at the first such check to avoid compiling.
        for shard in ([], ["--shard", "1/2"], ["--shard", "2/2"], ["--group", "functions"]):
            argv = ["verify.py", "compare", "reference", *shard]
            with patch("sys.argv", argv), patch.object(verify, "compare_regressions") as groups, \
                    patch.object(verify, "compare_ports", side_effect=StopIteration) as ports:
                if not shard or shard[-1] == "1/2":
                    with self.assertRaises(StopIteration):
                        verify.main()
                    ports.assert_called_once()
                else:
                    verify.main()
                    ports.assert_not_called()
                groups.assert_called_once()

    def test_invalid_shards(self):
        for text in ("0/3", "4/3", "1/0", "1/-2", "1", "1/2/3", "a/b"):
            with self.assertRaises(argparse.ArgumentTypeError):
                shard_value(text)
        with self.assertRaises(ValueError):
            select(["one"], (1, 2))
        result = subprocess.run(["bash", "tests/run.sh", "--shard", "1/10000"],
                                capture_output=True, timeout=10)
        self.assertEqual(result.returncode, 2)
        self.assertIn(b"nonempty shards", result.stderr)


if __name__ == "__main__":
    unittest.main()
