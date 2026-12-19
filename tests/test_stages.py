"""Check that a failed build never falls back to a stale compiler."""
from pathlib import Path
import unittest
from unittest.mock import patch

from tools import test as stages


class Stages(unittest.TestCase):
    def invoke(self, fail, revision=stages.PIN, suites=stages.SUITES):
        commands = []

        def execute(cmd, cwd, env):
            commands.append(cmd)
            return stages.subprocess.CompletedProcess(cmd, int(fail(cmd, cwd)))

        with patch.object(stages.subprocess, "run", execute), \
                patch.object(stages.subprocess, "check_output", return_value=revision), \
                patch("builtins.print"):
            errors = stages.run_stages(suites, Path("old"), Path("problems"))
        self.assertTrue(errors)
        return commands

    def test_native_failure(self):
        commands = self.invoke(lambda cmd, cwd: cmd[:2] == ["cargo", "build"] and cwd == stages.ROOT)
        self.assertFalse(any("tests/run.sh" in cmd or "tests/verify.py" in cmd for cmd in commands))

    def test_wrong_reference(self):
        commands = self.invoke(lambda *_: False, "wrong", ("reference", "public"))
        self.assertFalse(any("compare" in cmd for cmd in commands))
        self.assertEqual(sum("atcoder" in cmd for cmd in commands), 3)
        self.assertEqual(sum("aoj" in cmd for cmd in commands), 3)

    def test_independent_checks_and_complete_public_inputs(self):
        commands = self.invoke(lambda cmd, cwd: "fmt" in cmd)
        self.assertFalse(any("compare" in cmd or "--reference" in cmd or "tests/compatibility.py" in cmd for cmd in commands))
        for suite in ("atcoder", "aoj", "tests/library_checker.py", "sanitizers", "compact"):
            runs = [cmd for cmd in commands if suite in cmd]
            expected = ["cpp", "llvm"] if suite in ("compact", "sanitizers") else ["cpp", "llvm", "llvm-compact"]
            self.assertEqual(sorted(cmd[-1] for cmd in runs), expected)
            self.assertFalse(any("--allow-missing" in cmd for cmd in runs))
