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

    def test_language_contracts(self):
        from tools.operator_contract import accepted, verify
        from tools.operator_matrix import COMMON_TYPES, TYPES

        for legacy, types, count in [(True, COMMON_TYPES, 267), (False, TYPES, 365)]:
            expected = accepted(types, legacy)
            self.assertEqual(len(expected), count)
            keys = {row[:3] for row in probes(common=legacy)}
            self.assertTrue(expected <= keys)
            rows = [(*key, "accepted", "") for key in expected]
            verify(rows, types, legacy)
            with self.assertRaisesRegex(ValueError, "unexpected rejection: .*Int"):
                verify([row for row in rows if row[:3] != ("Int", "+", "Int")], types, legacy)
            with self.assertRaisesRegex(ValueError, "unexpected acceptance: .*Bool"):
                verify([*rows, ("Bool", "+", "Bool", "accepted", "")], types, legacy)
