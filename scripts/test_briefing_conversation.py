import json
from pathlib import Path
import tempfile
from threading import Event
import unittest
from unittest.mock import patch

from briefing_conversation import Conversation, Plan
from briefing_telegram import listen
from test_briefing_telegram import OWNER, update


class ConversationTests(unittest.TestCase):
    def test_followups_expire_and_are_private(self):
        chat = Conversation()
        with patch("briefing_conversation.time.monotonic", return_value=1) as clock:
            plan = chat.parse("What’s the weather in Charleston, SC this weekend?")
            self.assertEqual(plan, Plan("weather", cities=("Charleston, SC",), period="weekend"))
            chat.remember(plan, "first")
            chat.remember(chat.parse("What about New Hartford, New York?"), "second")
            pair = chat.parse("Compare weather in both cities and prepare a note")
            self.assertEqual(pair.cities, ("Charleston, SC", "New Hartford, New York"))
            self.assertEqual(pair.period, "weekend")
            self.assertTrue(pair.draft)
            chat.remember(pair, "third")
            self.assertEqual(chat.parse("What about tomorrow?").cities, pair.cities)
            self.assertEqual(Conversation().parse("Prepare a note").kind, "missing")
            clock.return_value = 901
            self.assertEqual(chat.parse("Compare them").kind, "missing")
            self.assertFalse(chat.answer)

    def test_original_notes_request_produces_only_a_draft(self):
        plan = Conversation().parse("Compare weather in New Hartford, New York and Charleston, "
                                    "South Carolina and put the information in notes.")
        self.assertEqual(plan, Plan("weather", cities=("New Hartford, New York", "Charleston, South Carolina"),
                                    draft=True))

    def test_country_with_conjunction(self):
        for name in ("Brighton and Hove, United Kingdom", "Brighton and Hove", "Mata-Utu, Wallis and Futuna", "Leh, Jammu and Kashmir"):
            self.assertEqual(Conversation().parse("Weather in " + name).cities, (name,))
        self.assertEqual(Conversation().parse("Compare weather in Srinagar, Jammu and Kashmir and Paris, France").cities,
                         ("Srinagar, Jammu and Kashmir", "Paris, France"))
        self.assertEqual(Conversation().parse("Compare weather in A, B and C and D, E").kind, "clarify")
        self.assertEqual(Conversation().parse("Compare weather in A, B and C versus D, E").cities,
                         ("A, B and C", "D, E"))
        pair = ("Brighton and Hove, United Kingdom", "Paris, France")
        for cities in (pair, pair[::-1]):
            self.assertEqual(Conversation().parse("Compare weather in " + " and ".join(cities)).cities, cities)
        city = "Port of Spain, Trinidad and Tobago"
        self.assertEqual(Conversation().parse("Weather in " + city).cities, (city,))
        self.assertEqual(Conversation().parse("Compare weather in " + city + " and Rome").cities,
                         (city, "Rome"))

    def test_no_implicit_provider_or_desktop_action(self):
        chat = Conversation()
        for text in ("open Notes", "approve", "/daily on and open Notes", "/codex",
                     "ask Claude to open Notes", "research x\n/status", "/weather A and B and C"):
            self.assertIsNone(chat.parse(text))
        chat.remember(chat.parse("Ask Claude to research solar power"), "report")
        self.assertEqual(chat.parse("What about the weather in Charleston, SC?").cities, ("Charleston, SC",))
        self.assertEqual(chat.parse("What about The Day After Tomorrow?"), Plan("research", "The Day After Tomorrow"))
        self.assertEqual(chat.parse("What about wind power?"), Plan("research", "wind power"))
        self.assertEqual(chat.parse("Use Codex to research aviation").provider, "codex")

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.sent = []
        self.done = Event()

    def exchange(self, steps, fail=False):
        self.done.clear()
        batches = iter(steps)
        number = 0

        def call(method, payload):
            nonlocal number
            if method == "sendMessage":
                self.assertEqual(payload["chat_id"], OWNER)
                text = payload["text"]
                self.sent.append(text)
                if not text.startswith("Starting"):
                    self.done.set()
                    if fail:
                        raise ConnectionResetError
                return
            if payload["offset"] == -1:
                return []
            step = next(batches, "end")
            if step == "wait":
                self.assertTrue(self.done.wait(3))
                self.done.clear()
                step = next(batches, "end")
            if step == "end":
                raise KeyboardInterrupt
            number += 1
            if isinstance(step, str):
                return update(number, text=step)
            return step() if callable(step) else step

        with self.assertRaises(KeyboardInterrupt):
            listen(OWNER, call, lambda: True, self.folder)

    @patch("briefing_telegram.forecast", return_value="City comparison")
    def test_draft_reuses_delivered_result_without_persistence(self, forecast):
        self.exchange(["Compare the weather in New Hartford, New York and Charleston, South Carolina "
                       "through Saturday and prepare a note.", "wait", "Prepare a note", "/forget", "Draft a note"])
        forecast.assert_called_once()
        self.assertEqual(forecast.call_args.args[:2],
                         (("New Hartford, New York", "Charleston, South Carolina"), "through saturday"))
        self.assertEqual(self.sent[1:3], ["Note draft\n\nCity comparison"] * 2)
        self.assertIn("No matching", self.sent[-1])
        record, = (self.folder / "tasks").glob("*.json")
        self.assertNotIn("City comparison", record.read_text())
        self.assertNotIn("Charleston", record.read_text())

    @patch("briefing_telegram.synthesize", return_value="Summary")
    @patch("briefing_telegram.run_task", return_value="Public sources")
    def test_explicit_provider_and_failed_delivery(self, research, synth):
        self.exchange(["Ask Claude to research solar power", "wait", "Prepare a note"], fail=True)
        self.assertEqual(research.call_args.args[:2], ("research", "solar power"))
        self.assertEqual(synth.call_args.args[:3], ("claude", "solar power", "Public sources"))
        self.assertIn("No matching", self.sent[-1])
        synth.side_effect = ValueError
        self.exchange(["/codex solar power", "wait"])
        self.assertIn("Codex unavailable after 1 attempt.", self.sent[-1])
        self.assertEqual(synth.call_count, 2)

    @patch("briefing_telegram.run_task", return_value="News")
    def test_daily_dispatch_and_restart(self, research):
        (self.folder / "schedule.json").write_text(json.dumps({"at": "07:00", "timezone": "UTC"}))
        with patch("briefing_delivery.datetime") as clock:
            from datetime import datetime
            clock.now.return_value = datetime(2026, 12, 29, 7)
            self.exchange([update(1, text="/daily on", forward_origin={}), []])
            self.assertEqual(self.sent, [])
            self.exchange(["Send me my morning briefing every day", "wait", [], "wait"])
            self.exchange([[], "/daily status", "/daily off", []])
        research.assert_called_once()
        self.assertEqual(self.sent.count("News"), 1)
        self.assertIn("off", self.sent[-1])

    @patch("briefing_telegram.Delivery")
    @patch("briefing_telegram.run_task")
    def test_revocation_during_scheduled_request(self, research, delivery):
        started = Event()
        def work(*args):
            started.set()
            self.assertTrue(self.done.wait(2))
            return "Suppressed"
        def disable():
            self.assertTrue(started.wait(2))
            return update(2, text="/daily off")
        delivery.return_value.configure.return_value = "off"
        research.side_effect = work
        self.exchange([[], disable])
        self.assertEqual(self.sent, ["off"])
