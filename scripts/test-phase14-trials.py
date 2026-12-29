#!/usr/bin/env python3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().with_name("phase14-trials.py")


class Trials(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "scores.tsv"

    def cli(self, *args, valid=True):
        result = subprocess.run([sys.executable, SCRIPT, *args], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0 if valid else 2, result.stderr)
        return result.stdout if valid else result.stderr

    def test_scores(self):
        self.cli(self.path, "record", "site-navigation", "typed", "success", "--recovered")
        self.cli(self.path, "record", "site-navigation", "typed", "success", "--corrected")
        self.cli(self.path, "record", "point-refresh", "spoken", "safe-stop")
        self.cli(self.path, "record", "point-refresh", "spoken", "wrong-action", "--corrected")
        self.cli(self.path, "record", "point-refresh", "spoken", "failure")
        self.assertEqual(self.path.read_text().splitlines()[0], "site-navigation\ttyped\tsuccess\tno\tyes")
        self.assertEqual(self.cli(self.path, "summary").splitlines(), [
            "typed: success=1/2 (50.0%) safe-stop=0 wrong-action=0 failure=0 corrected=1 recovered=1",
            "spoken: success=0/3 (0.0%) safe-stop=1 wrong-action=1 failure=1 corrected=1 recovered=0",
        ])

    def test_dashboard(self):
        self.path.write_text("weather-note\ttyped\tsuccess\tno\tyes\n"
                             "weather-note\tspoken\twrong-action\tyes\tno\t1\n"
                             "resume-site\tspoken\tfailure\tno\tno\t0\n")
        self.cli(self.path, "record", "weather-note", "typed", "success",
                 "--corrected", "--retries", "2")
        self.cli(self.path, "record", "resume-site", "spoken", "safe-stop",
                 "--recovered", "--retries", "3")
        self.assertEqual(self.path.read_text().splitlines()[-1],
                         "resume-site\tspoken\tsafe-stop\tno\tyes\t3")
        lines = self.cli(self.path, "dashboard").splitlines()
        self.assertEqual([line.split() for line in lines], [
            "Task Mode Success Safe-stop Wrong-action Failure Retries Recovered Corrected".split(),
            "weather-note typed 1/2 0 0 0 2 1 1".split(),
            "weather-note spoken 0/1 0 1 0 1 0 1".split(),
            "resume-site spoken 0/2 1 0 1 3 1 0".split(),
        ])
        self.assertIn("typed: success=1/2", self.cli(self.path, "summary"))

    def test_invalid_retries(self):
        for value in ("-1", "1.5", "text", ""):
            self.cli(self.path, "record", "weather-note", "typed", "success",
                     "--retries", value, valid=False)
            row = f"weather-note\ttyped\tsuccess\tno\tno\t{value}\n"
            self.path.write_text(row)
            self.cli(self.path, "dashboard", valid=False)
            self.cli(self.path, "record", "resume-site", "spoken", "success", valid=False)
            self.assertEqual(self.path.read_text(), row)
            self.path.unlink()

    def test_reject_invalid_input(self):
        self.cli("summary", valid=False)
        for args in [("private text", "typed", "success"), ("site-navigation", "voice", "success"),
                     ("site-navigation", "typed", "almost")]:
            self.cli(self.path, "record", *args, valid=False)
        self.assertFalse(self.path.exists())

    def test_repository_alias(self):
        self.path.symlink_to(SCRIPT)
        self.assertIn("outside the repository", self.cli(self.path, "summary", valid=False))

    def test_empty_and_invalid_files(self):
        self.path.touch()
        self.assertIn("no trials", self.cli(self.path, "dashboard"))
        self.assertEqual(self.cli(self.path, "summary").count("no trials"), 2)
        self.path.write_text("unknown\ttyped\tsuccess\tno\tno\n")
        self.cli(self.path, "summary", valid=False)
        self.cli(self.path, "record", "site-navigation", "typed", "success", valid=False)
        self.assertEqual(len(self.path.read_text().splitlines()), 1)


if __name__ == "__main__":
    unittest.main()
