"""Release inventory completeness checks."""
import unittest

from compatibility import require_complete


class Completeness(unittest.TestCase):
    def test_reports_both_missing_and_partial_items(self):
        with self.assertRaises(RuntimeError) as error:
            require_complete({"features": {"a", "b"}, "stdlib": {"f"}},
                             {"features": {"a": {"status": "partial"}}})
        self.assertEqual(str(error.exception).splitlines(), [
            "3 incomplete inventory items", "features/a: partial",
            "features/b: pending", "stdlib/f: pending",
        ])

    def test_migrations_count_as_reviewed(self):
        require_complete({"features": {"a", "b"}}, {"features": {
            "a": {"status": "equivalent"},
            "b": {"status": "migration", "route": "compat=0.1"},
        }})
