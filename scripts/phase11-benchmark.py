#!/usr/bin/env python3
"""Run 110 offline macOS mock scenarios. A pass means the expected behavior held."""

import re
import subprocess
import sys
from pathlib import Path

RUST = Path(__file__).resolve().parents[1] / "src-rust"
DONE, STOP, MIXED = "completion", "expected safe stop", "mixed"
SCENARIOS = {
    "loop": [
        (DONE, "Preview research costs and provider boundaries", "agent::phase17_preview_search_and_provider_boundaries"),
        (STOP, "Reject remote, private and uncredentialed research", "agent::phase17_rejects_remote_private_and_uncredentialed_searches"),
        (MIXED, "Review research and reject stale reports", "agent::phase17_report_approval_and_stale_sources"),
        (DONE, "Review whole paragraphs from Markdown and verify a note", "agent::phase16_markdown_excerpt_review_and_verified_note"),
        (STOP, "Offer titles separately and honor refusal", "agent::phase16_reading_list_requires_opt_in"),
        (STOP, "Offer fewer unranked sources without writing", "agent::phase16_partial_sources_after_missing_ratings"),
        (DONE, "Rank five attributed scores and verify one note", "agent::phase16_realistic_ratings_review_top_five"),
        (DONE, "Keep ranking and destination after clarifying the city", "agent::phase15_place_reply_keeps_ranking_and_destination"),
        (STOP, "Reject a private or ambiguous area", "agent::phase15_private_area_never_becomes_a_search"),
        (MIXED, "Review a shorter list and write once only if approved", "agent::phase15_smaller_list_needs_explicit_review_and_writes_once"),
        (STOP, "Invalidate an offer on stop", "agent::phase15_stop_invalidates_recovery_offer"),
        (STOP, "Require consent to switch to unranked excerpts", "agent::phase15_unranked_sources_require_explicit_consent"),
        (DONE, "Resume only the remaining link", "agent::phase14_resume_site_only_reviews_remaining_link"),
        (STOP, "Reject changed tabs and expire the pause", "agent::phase14_resume_site_changed_tabs_consumes_checkpoint"),
        (STOP, "Require independent Notes approval after resume", "agent::phase14_resume_site_requires_fresh_notes_approval"),
        (MIXED, "Preview weather notes and reject ambiguous or remote requests", "agent::phase14_weather_note_previews_and_blocks_remote_or_ambiguous_requests"),
        (STOP, "Stop when a late link leads outside the site", "agent::phase14_site_stops_on_late_external_link_before_detour"),
        (DONE, "Skip a detour when the direct link loads late", "agent::phase14_site_skips_detour_when_direct_link_loads_late"),
        (MIXED, "Return focus only after approval and stop on refusal", "agent::phase13_form_focus_handoff"),
        (DONE, "Check empty fields without writing", "agent::phase13_form_check_read_only"),
        (STOP, "Check the original page after each entry", "agent::phase13_form_page_changed_after_write"),
        (STOP, "Catch autofill before the first approval", "agent::phase13_form_initial_recheck"),
        (STOP, "Stop on autofill during a field check", "agent::phase13_form_check_detects_autofill"),
        (STOP, "Reject unsupported field checks", "agent::phase13_form_check_refuses_unsafe"),
        (STOP, "Keep preview and remote checks off the page", "agent::phase13_form_check_preview_and_remote"),
        (DONE, "Save only the final destination after a detour", "agent::phase13_site_save_after_detour"),
        (MIXED, "Require approval and a stable page for Notes", "agent::phase13_site_save_requires_separate_approval_and_stable_destination"),
        (DONE, "Review a unique longer link label", "agent::phase13_site_find_reviews_unique_whole_word_warranty_match"),
        (DONE, "Prefer the exact label to a longer match", "agent::phase13_site_find_prefers_exact_warranty_policy"),
        (STOP, "Reject ambiguous longer labels", "agent::phase13_site_find_rejects_ambiguous_expanded_warranty_links"),
        (STOP, "Reject a relabeled link even at the reviewed address", "agent::phase13_site_find_stops_on_warranty_relabel_at_same_url"),
        (STOP, "Keep open requests exact with multiword labels", "agent::phase13_site_open_warranty_policy_stays_literal"),
        (DONE, "Review each step in a conversational site request", "agent::phase13_site_conversational_navigation_reviews_each_observed_link"),
        (STOP, "Reject risky and external phrase matches", "agent::phase13_site_phrase_never_uses_risky_or_external_links"),
        (DONE, "Prefer a direct FAQ synonym", "agent::phase13_site_find_prefers_direct_faq_alias_over_support"),
        (DONE, "Review two intermediate pages and the destination", "agent::phase13_site_find_reviews_support_help_center_and_faqs_individually"),
        (STOP, "Reject conflicting FAQ destinations", "agent::phase13_site_find_rejects_conflicting_faq_aliases_before_review"),
        (STOP, "Catch a changed second destination", "agent::phase13_site_find_stops_on_changed_route_after_second_review"),
        (STOP, "Keep explicit open requests literal", "agent::phase13_site_open_faq_does_not_use_alias"),
        (DONE, "Skip unnecessary steps in a named route", "agent::phase13_site_named_route_skips_unneeded_steps"),
        (STOP, "Bound discovery to two detours", "agent::phase13_site_stops_before_a_third_detour"),
        (STOP, "Reject invalid named routes offline", "agent::phase13_site_named_route_rejects_invalid_plans_offline"),
        (STOP, "Detect pending autofill during approval", "agent::phase13_form_stops_on_pending_autofill"),
        (STOP, "Detect autofill caused by an approved entry", "agent::phase13_form_stops_before_review_of_autofilled_field"),
        (STOP, "Stop before writing if an earlier value changed", "agent::phase13_form_changed_before_next_write"),
        (STOP, "Detect an earlier value reset by a later entry", "agent::phase13_form_changed_after_later_write"),
        (MIXED, "Review each field and stop on partial completion", "agent::phase13_form_prepares_both_fields_then_reviews_each_write"),
        (STOP, "Reject duplicate labels and unsafe later values", "agent::phase13_form_rejects_duplicate_labels_or_invalid_later_values_before_prepare"),
        (DONE, "Prepare three fields and verify each approved write", "agent::phase13_form_checks_the_whole_group_before_writing"),
        (STOP, "Reject incomplete or oversized field groups", "agent::phase13_form_unavailable_later_field_or_fourth_step_blocks_all_input"),
        (DONE, "Review and verify one focused field", "agent::phase13_form_reviews_field_value_and_origin_then_verifies_one_write"),
        (STOP, "Block changed forms or refusal", "agent::phase13_form_decline_or_changed_document_prevents_write"),
        (STOP, "Reject occupied or unsafe fields", "agent::phase13_form_rejects_nonempty_or_unsafe_fields_before_review"),
        (STOP, "Never repeat an uncertain field write", "agent::phase13_form_failed_readback_never_retries"),
        (STOP, "Keep preview and remote requests away from fields", "agent::phase13_form_preview_and_mcp_never_prepare_or_write"),
        (STOP, "Reject sensitive and compound form requests", "agent::phase13_form_blocks_sensitive_values_and_compound_commands"),
        (DONE, "Verify each reviewed same-site step", "agent::phase13_site_reviews_and_verifies_each_new_tab"),
        (DONE, "Prefer direct links or discover one intermediate", "agent::phase13_site_prefers_direct_link_or_discovers_one_intermediate"),
        (DONE, "Wait for a new tab without duplicating it", "agent::phase13_site_waits_for_blank_tab_without_reopening"),
        (STOP, "Stop on refusal, replacement or redirect", "agent::phase13_site_stops_on_decline_changed_link_or_redirect"),
        (STOP, "Reject ambiguous and off-site targets", "agent::phase13_site_stops_before_review_for_ambiguous_or_off_site_links"),
        (STOP, "Avoid ambiguous routes and cycles", "agent::phase13_site_never_guesses_between_routes_or_follows_a_cycle"),
        (STOP, "Keep remote and preview requests off the site", "agent::phase13_site_preview_and_remote_requests_do_not_open_tabs"),
        (STOP, "Stop when the route changes during review", "agent::phase13_site_stops_if_a_shorter_path_appears_during_review"),
        (MIXED, "Save only approved links that remain unchanged", "agent::phase13_search_reviews_links_before_saving_one_note"),
        (STOP, "Reject a changed query or too few links", "agent::phase13_changed_query_or_insufficient_links_never_write"),
        (STOP, "Keep previews and invalid requests offline", "agent::phase13_link_preview_and_invalid_goals_never_search"),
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
        (DONE, "Map and locate native roles with identical names", "phase13_maps_and_points_to_distinct_native_roles"),
        (DONE, "Locate text in one region with two local scans", "phase13_points_to_exact_ocr_text_in_region"),
        (MIXED, "Resolve repeated OCR phrases by region", "phase13_split_phrase_regions"),
        (STOP, "Reject duplicate visual text", "phase13_duplicate_ocr_text_in_region_stops"),
        (STOP, "Stop visual search on a changed window", "phase13_changed_window_stops_text_point"),
        (STOP, "Reject moving visual text", "phase13_unstable_ocr_position_stops_text_point"),
        (STOP, "Reject unsafe visual text", "phase13_rejects_unsafe_text_matches"),
        (DONE, "Count controls by area and distinguish duplicate labels", "phase13_maps_and_disambiguates_without_sending_text_or_input"),
        (DONE, "Locate a late control after opening one verified app", "phase13_launch_waits_for_control_without_reopening_or_clicking"),
        (STOP, "Refuse unsafe, ambiguous and changed windows", "phase13_protected_ambiguous_or_changed_windows_never_point"),
        (STOP, "Keep previews and unauthorized requests off the desktop", "phase13_preview_and_untrusted_requests_never_launch_or_observe"),
        (MIXED, "Point only after a moving control settles", "phase13_moving_control_needs_two_consecutive_matching_positions"),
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
    print(f"Mock checks passed: {total}/110")
    for kind, (passed, expected) in counts.items():
        print(f"  {kind}: {passed}/{expected}")
    if not success or total != 110:
        print("Benchmark failed or incomplete.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
