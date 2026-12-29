from concurrent.futures import ThreadPoolExecutor
import datetime
import json
from pathlib import Path
import tempfile
import unittest

from briefing_job import prepare
from briefing_sources import build_draft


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

    def test_concurrent_ticks_and_next_day(self):
        calls = []

        def build(day):
            calls.append(day)
            return build_draft(day, fetch=lambda: b"")

        def run(day):
            prepare(self.folder, lambda tz: datetime.datetime(2026, 12, day, 7, tzinfo=tz), build)

        with ThreadPoolExecutor(2) as pool:
            list(pool.map(run, [28, 28]))
        run(29)
        run(28)
        self.assertEqual([day.day for day in calls], [28, 29])
        self.assertEqual(json.loads(self.draft.read_text())["day"], "2026-12-29")

    def test_disabled_or_reenabled_during_fetch(self):
        for reenable in (False, True):
            def build(day):
                self.marker.unlink()
                if reenable:
                    self.marker.write_text("new")
                return build_draft(day, fetch=lambda: b"")

            self.marker.write_text("old")
            prepare(self.folder, build=build)
            self.assertFalse(self.draft.exists())

    def test_offline_settings_never_use_default_fetch(self):
        def offline(day, *, fetch):
            self.assertEqual(fetch(), b"")
            return build_draft(day, fetch=fetch)

        self.settings.unlink()
        for settings in (None, "broken", "{}", '{"local_only":true}'):
            if settings:
                self.settings.write_text(settings)
            prepare(self.folder, build=offline)
            self.assertEqual(json.loads(self.draft.read_text())["missing"], ["news"])
            self.draft.unlink()

    def test_unknown_permission_never_runs(self):
        self.marker.unlink()
        prepare(self.folder, build=self.fail)
        self.marker.symlink_to(self.settings)
        prepare(self.folder, build=self.fail)
        self.assertFalse(self.draft.exists())

    def test_midnight_discards_old_draft(self):
        times = iter([datetime.datetime(2026, 12, 28, 23, 59), datetime.datetime(2026, 12, 29)])
        prepare(self.folder, lambda zone: next(times), lambda day: {})
        self.assertFalse(self.draft.exists())
