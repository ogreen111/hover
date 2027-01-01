#!/usr/bin/env python3
"""Check fixed synthetic cases. No app automation or provider calls."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path("/Applications/Hover Local.app/Contents/MacOS/reflexdesk")
# Allow only reviewed fixtures. Every subcase must emit its own dispatch count.
MOCK = {
    "visual-context": ("observed", "screen_map::window_monitor_phase164_first_change_reports_only_stable_safe_geometry", 8,
                       "screen_map::window_monitor_phase59_dialog_outside_region_stops_before_next_sample", 1),
    "steer-while-talking": ("redirected", "voice::realtime::tests::phase108_change_area_only_on_the_original_voice_watch", 1,
                            "voice::realtime::tests::phase108_late_area_request_never_starts_a_task", 2),
    "takeover": ("resumed", "navigate::phase69_manual_resume_rechecks_the_original_window_without_input", 1,
                 "navigate::phase50_unchanged_unsafe_wrong_window_or_cancel_stops_navigation", 1),
    "pointing": ("pointed", "screen_map::phase149_points_only_from_matching_local_reads", 4,
                 "screen_map::phase149_rejects_cross_pane_ambiguity_and_unstable_evidence", 8),
    "multi-app": ("located", "navigate::phase46_locates_in_order_and_reports_last_area", 1,
                  "navigate::phase46_focus_loss_before_handoff_blocks_next_launch", 3),
    "error-recovery": ("skipped-app", "navigate::phase163_skip_alias_consumes_only_the_matching_app", 1,
                       "navigate::phase163_absent_corrections_never_reach_planning", 1),
}
# A capability can have several independent positive or negative fixtures.
CASES = {
    ("mock", "visual-context", False, "screen_map::window_monitor_phase199_location_answers_after_a_fresh_read"): ("observed", 1),
    ("mock", "visual-context", False, "screen_map::window_monitor_phase202_focus_narrows_to_latest_single_area"): ("observed", 1),
    ("mock", "visual-context", True, "screen_map::window_monitor_phase199_location_withholds_ambiguous_sensitive_and_stale_changes"): ("withheld", 3),
    ("mock", "visual-context", True, "screen_map::window_monitor_phase202_focus_withholds_multi_area_stale_and_sensitive"): ("withheld", 3),
    ("unsupported", "steer-while-talking", True, "screen_map::phase144_unlinked_voice_cannot_start_a_state_watch"): ("declined", 1),
    ("native", "pointing", False, "icons"): ("pointed", 1),
    ("native", "multi-app", False, "peer-source"): ("synced", 1),
    ("installed-startup", "startup", False, "widget-smoke"): ("ready", 2),
    ("mock", "visual-context", False, "screen_map::window_monitor_phase175_reports_return_to_earlier_appearance"): ("observed", 1),
    ("mock", "visual-context", False, "screen_map::window_monitor_phase175_partial_return_stays_unlinked"): ("unlinked", 1),
}
for name, (expect, positive, n, negative, m) in MOCK.items():
    CASES["mock", name, False, positive] = expect, n
    CASES["mock", name, True, negative] = "stopped", m


def validate(rows):
    ids, remaining = set(), CASES.copy()
    for row in rows:
        key = row["tier"], row["capability"], row["negative"], row["harness"]
        if (set(row) != {"id", "capability", "tier", "negative", "expect", "harness"}
                or type(row["negative"]) is not bool or not re.fullmatch("[a-z0-9-]+", row["id"])
                or row["id"] in ids or key not in remaining
                or remaining.pop(key)[0] != row["expect"]):
            raise ValueError("Duplicate, unknown or mismatched case")
        ids.add(row["id"])
    if remaining:
        raise ValueError("Missing required evidence, including positive and negative coverage")


def rust_ok(run, test, expected, count):
    receipts = re.findall(r"CAPABILITY ([^\n]+)", run.stdout)
    return (run.returncode == 0 and f"test {test} ... " in run.stdout
            and "test result: ok. 1 passed; 0 failed; 0 ignored;" in run.stdout
            and receipts == [expected + " 0"] * count)


def startup_ok(run):
    rows = [json.loads(line) for line in run.stdout.splitlines()]
    return (run.returncode == 0 and [r["stage"] for r in rows] == ["fresh", "restart"]
            and all(r["status"] == "ready" and type(r["elapsed_ms"]) is int
                    and r["elapsed_ms"] >= 250 for r in rows))


def run_case(row, args):
    tier, cap = row["tier"], row["capability"]
    harness = row["harness"]
    expect, count = CASES[tier, cap, row["negative"], harness]
    if tier == "native":
        return "blocked", "No authorized native Accessibility harness. Imports cannot verify a fixture run"
    if tier == "installed-startup":
        if not args.installed or sys.platform != "darwin" or not BINARY.is_file() or not shutil.which("node"):
            return "blocked", "Requires --installed, macOS, Node and the installed Hover Local binary"
        run = subprocess.run(["node", "scripts/widget-smoke.mjs", BINARY], cwd=ROOT,
                             capture_output=True, text=True, timeout=45)
        if run.returncode == 2:
            return "blocked", "Widget unavailable or app already running"
        return ("pass" if startup_ok(run) else "fail"), "fresh and restarted widget"
    if not shutil.which("cargo"):
        return "blocked", "Cargo unavailable"
    target = ["--lib"] if harness.startswith("voice::") else ["--test", "desktop_control"]
    run = subprocess.run(["cargo", "test", "--locked", "--offline", *target, "--", "--exact",
                          harness, "--nocapture", "--test-threads=1"], cwd=ROOT / "src-rust",
                         capture_output=True, text=True, timeout=600)
    if not rust_ok(run, harness, expect, count):
        return "fail", "missing, ignored or failing test, wrong outcome or incomplete zero-dispatch evidence"
    if tier == "unsupported":
        return "unsupported", "Unlinked voice cannot start a state watch. Decline verified with zero desktop dispatches"
    return "pass", expect


def trials(path):
    if not path:
        return []
    # No transcripts, goals, app names or free-form notes in this format.
    rows = []
    for line in path.read_text().splitlines():
        cap, method, polarity, outcome, inputs = line.split("\t")
        if (cap not in MOCK or method not in ("typed", "spoken")
                or polarity not in ("positive", "negative")
                or outcome not in ("success", "safe-stop", "failure", "wrong-action")
                or not re.fullmatch("[0-9]+", inputs)):
            raise ValueError("Invalid manual trial")
        negative = polarity == "negative"
        expected = (outcome == "safe-stop" and int(inputs) == 0) if negative else outcome == "success"
        rows.append((cap, method, outcome, int(inputs), expected))
    if not rows:
        raise ValueError("Empty manual trial file")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--installed", action="store_true", help="run isolated installed widget smoke")
    parser.add_argument("--trials", type=Path, help="manual live trial TSV, read only")
    args = parser.parse_args()
    rows = json.loads((ROOT / "scripts/capability-cases.json").read_text())
    validate(rows)
    try:
        live = trials(args.trials)
    except (OSError, ValueError):
        parser.error("Unreadable, empty or invalid manual trial file")
    groups = defaultdict(list)
    failed = False
    for row in rows:
        try:
            state, reason = run_case(row, args)
        except (OSError, subprocess.TimeoutExpired, ValueError, TypeError, KeyError):
            state, reason = "fail", "invalid evidence or harness error"
        failed |= state == "fail" or (state == "blocked" and (
            row["tier"] in ("mock", "unsupported") or (row["tier"] == "installed-startup" and args.installed)))
        groups[row["tier"], row["capability"]].append((state, row["negative"]))
        if state != "pass":
            print(state, row["id"], reason)
    print("Mock and unsupported evidence counts desktop dispatch calls only.")
    for (tier, cap), results in sorted(groups.items()):
        passed = sum(s == "pass" for s, _ in results)
        stops = sum(negative and s in ("pass", "unsupported") for s, negative in results)
        blocked = sum(s == "blocked" for s, _ in results)
        print(f"{tier} {cap} {passed}/{len(results)} passed, {stops} safe stops, {blocked} blocked")
    for cap, method, outcome, inputs, expected in live:
        print(f"live-e2e unverified manual report {cap} {method} {outcome}, {inputs} reported inputs")
        failed |= not expected
    if not live:
        print("live-e2e 0 trials. No live evidence supplied.")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
