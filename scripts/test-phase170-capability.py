"""Offline evidence checks. The temporary README never touches the working tree."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
import sys
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
bench = runpy.run_path(str(HERE / "phase170-capability.py"))


class CapabilityTests(unittest.TestCase):
    def test_manifest_requires_exact_cases_and_negative_evidence(self):
        cases = json.loads((HERE / "capability-cases.json").read_text())
        validate = bench["validate"]
        validate(cases[::-1])
        for invalid in (cases[:1] + cases[2:], cases + cases[:1],
                        [dict(cases[0], harness="--ignored")] + cases[1:],
                        [dict(cases[0], negative=True)] + cases[1:]):
            with self.assertRaises(ValueError):
                validate(invalid)

    def test_exit_zero_requires_exact_test_outcome_and_each_input_check(self):
        text = "test demo ... CAPABILITY stopped 0\nCAPABILITY stopped 0\nok\ntest result: ok. 1 passed; 0 failed; 0 ignored;"
        def passed(output):
            return bench["rust_ok"](subprocess.CompletedProcess([], 0, output), "demo", "stopped", 2)
        self.assertTrue(passed(text))
        for broken in ("", text.replace("demo", "other"), text.replace("0 ignored", "1 ignored"),
                       text.replace("CAPABILITY stopped 0", "", 1), text.replace("stopped 0", "stopped 1", 1),
                       text.replace("stopped", "located")):
            self.assertFalse(passed(broken))

    def test_native_cannot_be_promoted_by_an_import(self):
        for row in json.loads((HERE / "capability-cases.json").read_text()):
            if row["tier"] == "native":
                self.assertEqual(bench["run_case"](row, None)[0], "blocked")
        run = subprocess.run([sys.executable, HERE / "phase170-capability.py", "--native", "."],
                             capture_output=True)
        self.assertNotEqual(run.returncode, 0)

    def test_installed_needs_both_receipts(self):
        stages = [json.dumps(dict(stage=s, elapsed_ms=500, status="ready")) for s in ("fresh", "restart")]
        for lines, expected in [(stages, True), (stages[:1], False), ([], False)]:
            run = subprocess.CompletedProcess([], 0, "\n".join(lines))
            self.assertEqual(bench["startup_ok"](run), expected)

    def test_live_negative_must_send_no_input(self):
        with tempfile.TemporaryDirectory() as directory:
            p = Path(directory) / "manual.tsv"
            p.write_text("pointing\ttyped\tnegative\tsafe-stop\t1\n")
            self.assertFalse(bench["trials"](p)[0][-1])
            p.write_text("")
            with self.assertRaises(ValueError):
                bench["trials"](p)

    def test_explicit_block_and_manual_evidence(self):
        def fake_case(row, args):
            return ("blocked", "unavailable") if row["tier"] in ("native", "installed-startup") else ("pass", "")
        with tempfile.TemporaryDirectory() as directory, patch.dict(bench["main"].__globals__, {"run_case": fake_case}):
            p = Path(directory) / "manual.tsv"
            p.write_text("pointing\ttyped\tpositive\tsuccess\t0\n")
            for flags, status in [([], 0), (["--installed"], 1)]:
                output = io.StringIO()
                with patch.object(sys, "argv", ["runner", "--trials", str(p), *flags]), redirect_stdout(output):
                    self.assertEqual(bench["main"](), status)
                self.assertIn("mock visual-context 8/8 passed, 3 safe stops, 0 blocked", output.getvalue())
                self.assertIn("live-e2e unverified manual report", output.getvalue())
                self.assertNotIn("live-e2e pointing 1/1", output.getvalue())

    def test_live_claim_requires_matching_passing_citation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "docs").mkdir()
            record = (HERE.parent / "docs/VERIFICATION.md").read_text()
            # Keep only the ID rows, with no links to unrelated files.
            ids = "\n".join(f"| V{i} | test |" for i in range(1, 11))
            self.assertIn("| live-e2e |", record)
            (root / "README.md").write_text("Pointing works live `V11`.")
            for tier, cap, result, ok in [("mock", "pointing", "pass", False),
                                           ("live-e2e", "takeover", "pass", False),
                                           ("live-e2e", "pointing", "blocked", False),
                                           ("live-e2e", "pointing", "pass", True)]:
                (root / "docs/VERIFICATION.md").write_text(ids + f"\n| V11 | {tier} | {cap} | {result} | trial |\n")
                cmd = ["node", HERE / "check-claims.mjs"]
                self.assertEqual(subprocess.run(cmd, cwd=root, capture_output=True).returncode == 0, ok)
            (root / "README.md").write_text("Takeover works live `V1`, but pointing was not tested live `V11`.")
            result = subprocess.run(cmd, cwd=root, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("Live takeover", result.stderr)


if __name__ == "__main__":
    unittest.main()
