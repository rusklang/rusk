"""Check the published matrix sizes and preserve the 0.2.4 comparison set."""
import unittest

from tools.operator_matrix import probes


class OperatorMatrix(unittest.TestCase):
    def test_matrices(self):
        full = list(probes())
        common = list(probes(common=True))
        for rows, size in ((full, 16100), (common, 2536)):
            self.assertEqual(len(rows), size)
            self.assertEqual(len({row[:3] for row in rows}), size)
        self.assertTrue(set(common) < set(full))
        self.assertFalse(any(op == "..=" for _, op, _, _ in common))
        self.assertEqual(sum(op == "..=" for _, op, _, _ in full), 400)
