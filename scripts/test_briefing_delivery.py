from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from briefing_delivery import Delivery


class MorningDelivery(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.schedule = self.folder / "schedule.json"
        self.schedule.write_text(json.dumps({"at": "07:00", "timezone": "America/Chicago"}))
        self.state = self.folder / "telegram-delivery.json"
        self.delivery = Delivery(self.folder, 123)
        self.clock = self.enterContext(patch("briefing_delivery.datetime"))
        self.clock.now.side_effect = lambda zone: self.now.astimezone(zone)
        self.now = datetime(2026, 12, 29, 13, 0, 59, tzinfo=timezone.utc)

    def test_opt_in_and_restart(self):
        self.assertFalse(self.delivery.claim())
        self.assertIn("off", self.delivery.status())
        self.assertIn("07:00", self.delivery.configure(True))
        restarted = Delivery(self.folder, 123)
        self.assertIn("America/Chicago", restarted.status())
        self.assertTrue(restarted.due())
        self.assertTrue(restarted.claim())
        self.assertTrue(restarted.enabled())
        self.assertEqual(self.state.stat().st_mode & 0o777, 0o600)
        self.assertIn("off", self.delivery.configure(False))
        self.assertFalse(restarted.enabled())
        self.delivery.configure(True)
        self.assertFalse(Delivery(self.folder, 123).claim())
        self.now = self.now.replace(day=30)
        self.assertTrue(restarted.claim())

    def test_only_scheduled_minute_and_owner(self):
        self.delivery.configure(True)
        other = Delivery(self.folder, 456)
        self.assertFalse(other.enabled())
        self.assertFalse(other.claim())
        self.now = self.now.replace(hour=12, minute=59)
        self.assertFalse(self.delivery.due())
        self.now = self.now.replace(hour=13, minute=0)
        self.assertTrue(self.delivery.due())
        self.now = self.now.replace(minute=1)
        self.assertFalse(self.delivery.claim())
        self.assertFalse(Delivery(self.folder, 123).due())

    def test_concurrent_claims(self):
        self.delivery.configure(True)
        with ThreadPoolExecutor(8) as pool:
            results = list(pool.map(lambda _: Delivery(self.folder, 123).claim(), range(16)))
        self.assertEqual(sum(results), 1)

    def test_disable_with_broken_schedule(self):
        self.delivery.configure(True)
        original = self.schedule.read_text()
        for value in ("{}", '{"at":"07:00","timezone":"Invalid/Zone"}', "null"):
            self.schedule.write_text(value)
            self.assertFalse(self.delivery.claim())
            self.assertFalse(self.delivery.enabled())
        self.assertIn("off", self.delivery.configure(False))
        self.schedule.write_text(original)
        self.assertFalse(self.delivery.enabled())

    def test_unsafe_files(self):
        self.delivery.configure(True)
        for path in (self.schedule, self.state):
            target = path.with_suffix(".saved")
            path.rename(target)
            original = target.read_bytes()
            for link in (os.symlink, os.link):
                link(target, path)
                self.assertFalse(self.delivery.claim())
                self.delivery.configure(True)
                self.assertTrue(path.samefile(target))
                self.assertEqual(target.read_bytes(), original)
                path.unlink()
            target.rename(path)
        self.state.write_text('{"enabled":true,"account":123}')
        self.assertFalse(self.delivery.claim())
        self.delivery.configure(True)
        self.assertFalse(self.delivery.due())

    def test_repeated_hour_is_one_local_date(self):
        self.schedule.write_text(json.dumps({"at": "01:30", "timezone": "America/Chicago"}))
        self.now = datetime(2026, 11, 1, 6, 30, tzinfo=timezone.utc)
        self.delivery.configure(True)
        self.assertTrue(self.delivery.claim())
        self.now = self.now.replace(hour=7)
        self.assertFalse(Delivery(self.folder, 123).claim())

    def test_failed_write_does_not_authorize_send(self):
        self.delivery.configure(True)
        with patch("briefing_delivery.publish", side_effect=OSError):
            self.assertFalse(self.delivery.claim())
        self.assertTrue(self.delivery.due())

    def test_unsafe_directory_and_permissions(self):
        self.delivery.configure(True)
        alias = self.folder / "alias"
        alias.symlink_to(self.folder, target_is_directory=True)
        self.assertFalse(Delivery(alias, 123).claim())
        self.state.chmod(0o666)
        self.assertFalse(self.delivery.enabled())
        self.assertFalse(self.delivery.claim())
