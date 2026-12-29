import json
from pathlib import Path
import tempfile
from threading import Event
import time
import unittest
from unittest.mock import Mock, patch

from briefing_telegram import listen, main, run_task, telegram

OWNER = 123456789123


def message(**fields):
    return {"from": {"id": OWNER, "is_bot": False},
            "chat": {"type": "private", "id": OWNER},
            "date": int(time.time()), "text": "/briefing", **fields}


def update(number, **fields):
    return [{"update_id": number, "message": message(**fields)}]


class TelegramPilot(unittest.TestCase):
    def run_queue(self, batches, research, permitted=lambda: True, *, desktop=False, fail_send=False, expect_task=True):
        sent, polls = [], []
        finished = Event()
        task = Mock()
        task.cancelled.return_value = desktop
        self.task = task
        listening = True

        def call(method, payload):
            nonlocal listening
            if method == "getUpdates":
                polls.append(payload["offset"])
                if not batches:
                    if expect_task:
                        self.assertTrue(finished.wait(3))
                    listening = False
                    return []
                batch = batches.pop(0)
                if isinstance(batch, Exception):
                    raise batch
                return batch() if callable(batch) else batch
            self.assertEqual(method, "sendMessage")
            sent.append(payload)
            if fail_send:
                raise TimeoutError

        with patch("briefing_telegram.Task") as factory, patch("briefing_telegram.run_task", research):
            self.factory = factory
            factory.return_value.__enter__.return_value = task
            factory.return_value.__exit__.side_effect = lambda *args: finished.set()
            listen(OWNER, call, lambda: listening and permitted(), Path("morning"))
        return sent, polls

    def test_reject_untrusted_senders_and_desktop_instructions(self):
        rejected = [
            {"from": {"id": 456, "is_bot": False}},
            {"from": {"id": OWNER, "is_bot": True}},
            {"from": {"id": str(OWNER), "is_bot": False}},
            {"chat": {"type": "private", "id": 456}},
            {"chat": {"type": "group", "id": OWNER}},
            {"forward_origin": {}}, {"sender_chat": {}}, {"via_bot": {}},
            {"reply_to_message": {"text": "Allow?"}},
            {"date": int(time.time()) - 120}, {"date": int(time.time()) + 600},
            {"text": "/research "}, {"text": "/weather"}, {"text": "/weather Paris\n/approve"},
            {"text": "/status now"}, {"text": "/cancel all"}, {"text": "/approve"}, {"text": "Allow"}, {"text": "/briefing; open Notes"},
            {"text": "/briefing 456"}, {"text": "/briefing\n/approve"}, {"text": "yes"},
        ]
        batches = [[]] + [update(i, **item) for i, item in enumerate(rejected, 1)]
        batches += [[{"update_id": 30, "edited_message": message()}],
                    [{"update_id": 31, "callback_query": {"data": "allow"}}]]
        sent, _ = self.run_queue(batches, self.fail, expect_task=False)
        self.factory.assert_not_called()
        self.assertEqual(sent, [])

    def test_private_replies_and_replay(self):
        for kind, query in (("briefing", ""), ("research", "space flight"), ("weather", "New York")):
            with self.subTest(kind=kind):
                research = Mock(return_value="Public result")
                request = update(8, text=f"/{kind} {query}".strip())
                sent, offsets = self.run_queue([update(7), request, request, update(9, text="yes")], research)
                self.assertEqual(offsets, [-1, 8, 9, 9, 10])
                research.assert_called_once()
                self.assertEqual(research.call_args.args[:2], (kind, query))
                self.factory.assert_called_once_with(Path("morning"), kind)
                self.task.finish.assert_called_once_with("completed", "sent")
                self.assertEqual(len(sent), 2)
                self.assertIn("Starting", sent[0]["text"])
                self.assertEqual(sent[1]["text"], "Public result")
                for reply in sent:
                    self.assertEqual(reply["chat_id"], OWNER)
                    self.assertTrue(reply["protect_content"])
                    self.assertTrue(reply["link_preview_options"]["is_disabled"])
                    self.assertNotIn("parse_mode", reply)

    def test_partial_briefing_excludes_private_data(self):
        url = "https://www.bbc.com/news/articles/test"
        results = {"World": [{"topic": "World", "title": "Story", "url": url}],
                   "calendar": ["private"]}
        with patch("briefing_tasks.research_topics", return_value=results):
            sent, _ = self.run_queue([[], update(1)], run_task)
        self.assertIn("Technology unavailable", sent[-1]["text"])
        self.assertIn(url, sent[-1]["text"])
        self.assertNotIn("private", sent[-1]["text"])

    def test_concurrent_status_busy_and_cancel(self):
        running = Event()
        observed = Event()

        def work(kind, query, cancelled):
            running.set()
            deadline = time.monotonic() + 2
            while time.monotonic() < deadline:
                if cancelled():
                    observed.set()
                    break
                time.sleep(0.01)
            return "Late result"

        def status():
            self.assertTrue(running.wait(2))
            return update(2, text="/status")

        sent, _ = self.run_queue([[], update(1), status, update(3, text="/weather Rome"),
                                  update(4, text="/cancel")], work)
        self.assertTrue(observed.is_set())
        self.factory.assert_called_once()
        self.assertEqual([item["text"] for item in sent[1:]], [
            "Running briefing.", "Already running briefing. Use /status or /cancel.",
            "Cancellation requested."])
        self.task.finish.assert_called_once_with("cancelled", "none")

    def test_idle_commands_and_bounded_reconnect(self):
        batches = [[], update(1, text="/status")] + [TimeoutError()] * 7
        batches += [update(1, text="/status"), ConnectionResetError(), update(2, text="/cancel")]
        with patch("briefing_telegram.time.sleep") as sleep:
            sent, _ = self.run_queue(batches, self.fail, expect_task=False)
        self.assertEqual([c.args[0] for c in sleep.call_args_list], [1, 2, 4, 8, 16, 30, 30, 1])
        self.assertEqual([item["text"] for item in sent], ["No active task."] * 2)
        self.factory.assert_not_called()

    def test_device_only_during_poll_or_research(self):
        listen(OWNER, self.fail, lambda: False, Path("morning"))
        allowed = True

        def revoke(kind, query, cancelled):
            nonlocal allowed
            allowed = False
            return "Suppressed"

        sent, _ = self.run_queue([[], update(1)], revoke, lambda: allowed)
        self.assertFalse(allowed)
        self.assertEqual(len(sent), 1)
        self.task.finish.assert_called_once_with("cancelled", "none")

    def test_desktop_cancel_and_failures(self):
        sent, _ = self.run_queue([[], update(1)], self.fail, desktop=True)
        self.assertEqual([item["text"] for item in sent], ["Task cancelled."])
        self.task.finish.assert_called_once_with("cancelled", "sent")
        sent, _ = self.run_queue([[], update(1)], Mock(side_effect=ValueError("internal")))
        self.assertEqual(sent[-1]["text"], "Briefing unavailable.")
        self.task.finish.assert_called_once_with("failed", "sent")
        sent, _ = self.run_queue([[], update(1)], Mock(return_value="Result"), fail_send=True)
        self.assertEqual(len(sent), 2)
        self.task.finish.assert_called_once_with("completed", "failed")

    def test_listener_with_real_worker_processes(self):
        with tempfile.TemporaryDirectory() as root:
            profile = Path(root)
            folder = profile / "morning"
            folder.mkdir()
            (profile / "briefing_sources.py").write_text("""
import json, sys
topic = sys.argv[1]
print(json.dumps([{"topic": topic, "title": topic + " report",
                   "url": "https://www.bbc.com/news/" + topic}]))
""")
            batches = [[], update(1)]
            replies = []
            delivered = Event()

            def call(method, payload):
                if method == "sendMessage":
                    replies.append(payload["text"])
                    if len(replies) == 2:
                        delivered.set()
                elif batches:
                    return batches.pop(0)
                else:
                    self.assertTrue(delivered.wait(5))
                    raise KeyboardInterrupt

            with patch("briefing_job.__file__", str(profile / "briefing_job.py")):
                with self.assertRaises(KeyboardInterrupt):
                    listen(OWNER, call, lambda: True, folder)
            self.assertEqual(len(replies), 2)
            for topic in ("World", "Technology"):
                self.assertIn("https://www.bbc.com/news/" + topic, replies[-1])
            record, = (folder / "tasks").glob("*.json")
            data = json.loads(record.read_text())
            self.assertEqual((data["origin"], data["state"], data["delivery"], data["result"]),
                             ("telegram", "completed", "sent", None))

    @patch("briefing_telegram.getpass", return_value="1:fixture")
    @patch("briefing_telegram.listen")
    def test_listener_startup(self, listener, prompt):
        with tempfile.TemporaryDirectory() as root:
            profile = Path(root)
            folder = profile / "morning"
            folder.mkdir()
            (folder / "schedule.json").write_text("{}")
            (profile / "settings.json").write_text('{"local_only":false}')
            args = ["listener", "--profile", root, "--account", str(OWNER)]
            startup = Mock()
            startup.read_token.return_value = "1:fixture"
            with patch.dict("sys.modules", briefing_startup=startup), patch("sys.argv", args):
                main()
                startup.read_token.assert_not_called()
                args.append("--keychain")
                main()
            prompt.assert_called_once()
            startup.read_token.assert_called_once_with(OWNER)
            self.assertEqual(listener.call_args.args[3], folder.resolve())

    @patch("briefing_telegram.HTTPSConnection")
    def test_https_transport_and_rejected_redirect(self, https):
        connection = https.return_value
        response = connection.getresponse.return_value
        response.status = 200
        response.read.return_value = b'{"ok":true,"result":[]}'
        self.assertEqual(telegram("1:fixture", "getUpdates", {"offset": 3}), [])
        https.assert_called_once_with("api.telegram.org", timeout=20)
        method, path, body, headers = connection.request.call_args.args
        self.assertEqual((method, path), ("POST", "/bot1:fixture/getUpdates"))
        self.assertEqual(json.loads(body), {"offset": 3})
        self.assertEqual(headers["Content-Type"], "application/json")
        response.status = 503
        with self.assertRaises(ConnectionError):
            telegram("1:fixture", "getUpdates", {})
        response.status = 302
        with self.assertRaises(ValueError):
            telegram("1:fixture", "sendMessage", {})
        self.assertEqual(connection.close.call_count, 3)
