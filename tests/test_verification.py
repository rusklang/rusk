import tempfile
from pathlib import Path
import unittest

from tools.verification import run_partitions


class Checkpoints(unittest.TestCase):
    def test_failed_or_incomplete_shards_are_retried_after_worker_change(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            seen = []

            def run(*args):
                seen.append(args[-1])
                return args[-1] != "2/32"

            run_partitions(run, ["test"], 3, root)
            self.assertEqual(len(set(seen)), 32)
            self.assertEqual(len(list(root.iterdir())), 31)
            next(root.iterdir()).write_bytes(b"")
            seen.clear()
            run_partitions(run, ["test"], 2, root)
            self.assertEqual(len(seen), 2)
            self.assertIn("2/32", seen)
            seen.clear()
            run_partitions(run, ["other"], 2, root)
            self.assertEqual(len(set(seen)), 32)
