import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from uuid import uuid4

from briefing_tasks import Task, desktop_tick, run_task


class BackgroundTasks(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "morning"
        self.folder.mkdir()
        self.settings = self.folder.parent / "settings.json"
        self.settings.write_text('{"local_only":false}')
        self.jobs = self.folder / "tasks"
        desktop_tick(self.folder)

    def request(self):
        file = self.jobs / (uuid4().hex + ".request")
        file.touch()
        return file

    @patch("briefing_tasks.run_task", return_value="Public news")
    def test_dashboard_handoff_and_cancellation(self, run):
        request = self.request()
        desktop_tick(self.folder)
        desktop_tick(self.folder)
        run.assert_called_once()
        row = json.loads(request.with_suffix(".json").read_text())
        self.assertEqual((row["origin"], row["state"], row["result"]),
                         ("desktop", "completed", "Public news"))
        request = self.request()
        request.with_suffix(".cancel").touch()
        desktop_tick(self.folder)
        self.assertEqual(json.loads(request.with_suffix(".json").read_text())["state"], "cancelled")
        expired = self.request()
        os.utime(expired, (1, 1))
        desktop_tick(self.folder)
        self.assertEqual(json.loads(expired.with_suffix(".json").read_text())["state"], "failed")
        self.settings.write_text('{"local_only":true}')
        self.request()
        desktop_tick(self.folder)
        run.assert_called_once()

    def test_cancel_during_handoff_and_no_replay(self):
        request = self.request()
        unlink = Path.unlink

        def observe(path, *args, **kwargs):
            if path == request:
                self.assertTrue(path.with_suffix(".json").is_file())
                path.with_suffix(".cancel").touch()
            return unlink(path, *args, **kwargs)

        with patch("briefing_tasks.run_task", side_effect=self.fail), patch.object(Path, "unlink", observe):
            desktop_tick(self.folder)
        record = request.with_suffix(".json")
        self.assertEqual(json.loads(record.read_text())["state"], "cancelled")
        request.touch()
        with patch("briefing_tasks.run_task", side_effect=self.fail):
            desktop_tick(self.folder)
        self.assertFalse(request.exists())

    def test_delivery_history_is_bounded_and_private(self):
        for _ in range(35):
            with Task(self.folder, "weather") as task:
                task.finish("completed", "sent", "private city")
        rows = list(self.jobs.glob("*.json"))
        self.assertEqual(len(rows), 30)
        for path in rows:
            self.assertNotIn("private", path.read_text())
            self.assertEqual(json.loads(path.read_text())["delivery"], "sent")

    @patch("briefing_tasks._get")
    def test_weather_and_cancel(self, get):
        city = {"name": "New Hartford", "admin1": "New York", "latitude": 43, "longitude": -75}
        get.side_effect = [{"results": [dict(city, admin1="Iowa"), city]},
                           {"current": {"time": "12:00", "temperature_2m": 52, "wind_speed_10m": 5}}]
        reply = run_task("weather", "New Hartford, New York", lambda: False)
        self.assertIn("New Hartford, New York", reply)
        self.assertIn("52 °F", reply)
        self.assertEqual(get.call_args.args[0], "api.open-meteo.com")
        with self.assertRaises(ValueError):
            run_task("weather", "city", lambda: True)
        self.assertEqual(get.call_count, 2)

    @patch("briefing_tasks._get")
    def test_research_is_plain_text_and_bound_to_wikipedia(self, get):
        get.return_value = {"query": {"search": [
            {"pageid": 12, "title": "Solar", "snippet": "<b>Solar</b> power"}]}}
        answer = run_task("research", "solar power", lambda: False)
        self.assertIn("Solar power", answer)
        self.assertIn("https://en.wikipedia.org/?curid=12", answer)
        self.assertEqual(get.call_args.args[0], "en.wikipedia.org")
        for kind, query in [("research", "a" * 161), ("approve", "yes"), ("weather", "x\ny")]:
            with self.assertRaises(ValueError):
                run_task(kind, query, lambda: False)
        get.assert_called_once()
