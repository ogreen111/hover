#!/usr/bin/env python3
"""Run 31 offline macOS mock scenarios. A pass means the expected behavior held."""

import re
import subprocess
import sys
from pathlib import Path

RUST = Path(__file__).resolve().parents[1] / "src-rust"
DONE, STOP, MIXED = "completion", "expected safe stop", "mixed"
SCENARIOS = {
    "loop": [
        (DONE, "Open Calculator then Notes", "agent::phase7_opens_and_verifies_both_apps_in_order_without_screen_input"),
        (DONE, "Preview four app launches without opening them", "agent::phase8_preview_lists_every_step_without_opening_apps"),
        (DONE, "Run Morning desk with approval for each app", "agent::phase8_named_plan_rechecks_and_reviews_every_launch"),
        (STOP, "Stop when Calculator loses its verified window", "agent::phase7_rechecks_the_first_app_before_opening_the_second"),
        (STOP, "Block app launches without desktop access", "agent::phase7_requires_desktop_access_before_starting"),

        (DONE, "Open only the top headlines in tabs", "agent::top_headlines_open_only_the_current_pages_named_section"),
        (DONE, "Open the first three results excluding navigation", "agent::first_results_exclude_navigation_and_unstructured_links"),
        (STOP, "Request the missing feed page before opening posts", "agent::bulk_tab_request_without_a_browser_reports_the_source_problem"),
        (MIXED, "Close tabs from this chat while protecting unrelated tabs", "agent::close_follow_up_preserves_unrelated_tabs_and_uses_the_active_chat"),

        (STOP, "Decline Notes during a spoken Morning desk run", "agent::phase9_spoken_saved_plan_keeps_each_launch_review"),
        (DONE, "Wait for TextEdit to open and type once", "agent::cold_textedit_waits_for_the_document_then_types_once"),
        (MIXED, "Approve or decline copying a Notes selection to TextEdit", "agent::phase7_transfer_requires_review_and_verifies_once"),
        (MIXED, "Review a web research brief before insertion", "agent::phase8_brief_pins_the_reviewed_text_and_verifies_once"),
        (MIXED, "Draft from Notes and web research unless the source changes", "agent::phase10_combined_brief_reviews_both_sources_and_verifies_once"),
        (STOP, "Keep a prepared brief pending when TextEdit is busy", "agent::phase10_busy_editor_keeps_brief_without_dispatch"),

        (MIXED, "Recover a Safari search only with matching evidence", "agent::phase6_search_recovers_a_missing_document_without_relaunching"),
        (STOP, "Avoid replaying a failed app sequence on retry", "agent::phase7_retry_does_not_replay_a_partial_app_sequence"),
        (STOP, "Avoid retyping after a transfer mismatch", "agent::phase7_transfer_mismatch_never_retypes"),
        (MIXED, "Resume Calendar and Preview once after interruption", "agent::phase8_resume_runs_only_the_unstarted_tail"),
        (MIXED, "Restore remaining apps after clearing chat and reject replay", "agent::phase10_restore_reviews_only_unopened_apps_once"),

        (DONE, "Preview ranking and Notes delivery without dispatch", "agent::phase12_ranked_research_preview_keeps_writes_and_search_separate"),
        (MIXED, "Reject unsafe shortlist requests and preview valid ones", "agent::phase12_shortlist_preview_and_boundaries"),
        (MIXED, "Change the count after denial without substituting newer sources", "agent::phase12_shortlist_reuses_the_pinned_table_and_requires_a_fresh_review"),
        (MIXED, "Redirect a busy TextEdit draft only on explicit request", "agent::phase12_ranked_draft_recovers_without_research_or_silent_redirection"),
        (MIXED, "Verify ordered app switches and block invalid chains", "agent::phase12_verified_app_transitions_stop_on_invalid_chains"),
        (MIXED, "Restore research once across restart and review the write", "agent::phase12_research_survives_restart_without_replaying_a_write"),
    ],
    "desktop_control": [
        (DONE, "Point to Reload when asked for Refresh", "phase10_point_reports_actual_synonym_without_clicking"),
        (MIXED, "Track Export until stable without clicking", "phase6_tracks_one_moving_native_control_without_clicking"),
        (MIXED, "Locate a split Next page label only when safe", "phase9_split_text_guides_without_clicking"),
        (MIXED, "Scroll to Next page and require fresh click approval", "phase9_scroll_and_click_requires_fresh_approval"),
        (STOP, "Stop before scrolling behind a dialog", "phase9_modal_stops_before_first_scroll"),
    ],
}


def main():
    if sys.platform != "darwin":
        sys.exit("Requires macOS for the selected Rust tests.")
    counts = {kind: [0, 0] for kind in (DONE, STOP, MIXED)}
    success = True
    for target, cases in SCENARIOS.items():
        names = [name for _, _, name in cases]
        print(f"Running {target} offline ({len(names)} mock scenarios)", flush=True)
        try:
            run = subprocess.run(
                ["cargo", "test", "--frozen", "--test", target,
                 "--", "--exact", "--format", "pretty", "--color", "never", *names],
                cwd=RUST, stdout=subprocess.PIPE, text=True,
            )
        except OSError as error:
            sys.exit(f"Cannot run {target}: {error}")

        results = re.findall(r"^test (\S+) \.\.\. (\S+)", run.stdout, re.MULTILINE)
        if run.returncode or len(results) != len(names):
            success = False
            print(f"{target}: Cargo exit {run.returncode}, {len(results)}/{len(names)} results",
                  file=sys.stderr)
            print(run.stdout, file=sys.stderr)
        for kind, task, name in cases:
            statuses = [status for test, status in results if test == name]
            passed = statuses == ["ok"]
            counts[kind][0] += passed
            counts[kind][1] += 1
            success &= passed
            detail = "PASS" if passed else f"FAIL {target}::{name} ({', '.join(statuses) or 'missing'})"
            print(f"{detail} [{kind}] {task}")

    total = sum(passed for passed, _ in counts.values())
    print(f"Mock checks passed: {total}/31")
    for kind, (passed, expected) in counts.items():
        print(f"  {kind}: {passed}/{expected}")
    if not success or total != 31:
        print("Benchmark failed or incomplete.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
