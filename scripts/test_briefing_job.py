from concurrent.futures import ThreadPoolExecutor
import datetime
import json
from pathlib import Path
import tempfile
import unittest

from unittest.mock import patch

from briefing_job import prepare


class BriefingJob(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "morning"
        self.folder.mkdir()
        (self.folder / "schedule.json").write_text('{"timezone":"America/Chicago"}')
        self.marker = self.folder / "enabled"
        self.marker.write_text("first")
        self.settings = self.folder.parent / "settings.json"
        self.settings.write_text('{"local_only":false}')
        self.draft = self.folder / "draft.json"

    def test_empty_feeds_record_failure_and_preserve_calendar(self):
        prepare(self.folder, research=lambda cancelled: {"World": [], "Technology": []})
        record, = (self.folder / "tasks").glob("*.json")
        self.assertEqual(json.loads(record.read_text())["state"], "failed")
        self.assertTrue(json.loads(self.draft.read_text())["calendar"])

    def test_concurrent_ticks_and_next_day(self):
        calls = []

        def run_research(cancelled):
            calls.append(True)
            return {}

        def run(day):
            prepare(self.folder, lambda tz: datetime.datetime(2026, 12, day, 7, tzinfo=tz), run_research)

        with ThreadPoolExecutor(2) as pool:
            list(pool.map(run, [28, 28]))
        run(29)
        run(28)
        self.assertEqual(len(calls), 2)
        self.assertEqual(json.loads(self.draft.read_text())["day"], "2026-12-29")

    def test_disabled_or_reenabled_during_fetch(self):
        for reenable in (False, True):
            def run_research(cancelled):
                self.marker.unlink()
                if reenable:
                    self.marker.write_text("new")
                return {}

            self.marker.write_text("old")
            prepare(self.folder, research=run_research)
            self.assertFalse(self.draft.exists())

    def test_offline_settings_never_use_default_fetch(self):
        self.settings.unlink()
        for settings in (None, "broken", "{}", '{"local_only":true}'):
            if settings:
                self.settings.write_text(settings)
            prepare(self.folder, research=self.fail)
            self.assertEqual(json.loads(self.draft.read_text())["missing"], ["World", "Technology"])
            self.draft.unlink()

    def test_timeout_keeps_completed_topic(self):
        (self.folder / "briefing_sources.py").write_text("""
import sys, time
if sys.argv[1] == "Technology":
    time.sleep(30)
print('[{"topic":"World","title":"Fixture","url":"https://www.bbc.com/news/test"}]')
""")
        with patch("briefing_job.__file__", str(self.folder / "briefing_job.py")), patch(
                "briefing_job.RESEARCH_SECONDS", 2):
            prepare(self.folder)
        draft = json.loads(self.draft.read_text())
        self.assertEqual(draft["missing"], ["Technology"])
        self.assertEqual(draft["news"][0]["topic"], "World")

    def test_device_only_during_research_drops_network_results(self):
        def change_settings(cancelled):
            self.settings.write_text('{"local_only":true}')
            self.assertTrue(cancelled())
            return {"World": [{"title": "Discard this"}]}

        prepare(self.folder, research=change_settings)
        self.assertEqual(json.loads(self.draft.read_text())["news"], [])

    def test_unknown_permission_never_runs(self):
        self.marker.unlink()
        prepare(self.folder, research=self.fail)
        self.marker.symlink_to(self.settings)
        prepare(self.folder, research=self.fail)
        self.assertFalse(self.draft.exists())

    def test_midnight_discards_old_draft(self):
        times = iter([datetime.datetime(2026, 12, 28, 23, 59), datetime.datetime(2026, 12, 29)])
        prepare(self.folder, lambda zone: next(times), lambda cancelled: {})
        self.assertFalse(self.draft.exists())
