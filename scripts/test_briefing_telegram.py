import json
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

from briefing_telegram import listen, main, telegram

OWNER = 123456789123


def message(**fields):
    return {"from": {"id": OWNER, "is_bot": False},
            "chat": {"type": "private", "id": OWNER},
            "date": int(time.time()), "text": "/briefing", **fields}


def update(number, **fields):
    return [{"update_id": number, "message": message(**fields)}]


class TelegramPilot(unittest.TestCase):
    def run_queue(self, batches, research, permitted=lambda: True):
        sent = []
        polls = []

        def call(method, payload):
            if method == "getUpdates":
                polls.append(payload["offset"])
                return batches.pop(0)
            self.assertEqual(method, "sendMessage")
            sent.append(payload)

        # Leave one empty poll at the end so the final request may reply.
        batches.append([])
        listen(OWNER, call, lambda: bool(batches) and permitted(), research)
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
            {"text": "/approve"}, {"text": "Allow"}, {"text": "/briefing; open Notes"},
            {"text": "/briefing 456"}, {"text": "/briefing\n/approve"}, {"text": "yes"},
        ]
        batches = [[]] + [update(i, **item) for i, item in enumerate(rejected, 1)]
        batches += [[{"update_id": 30, "edited_message": message()}],
                    [{"update_id": 31, "callback_query": {"data": "allow"}}]]
        sent, _ = self.run_queue(batches, self.fail)
        self.assertEqual(sent, [])

    def test_private_partial_reply_and_replay(self):
        url = "https://www.bbc.com/news/articles/test"
        research = Mock(return_value={"World": [{"topic": "World", "title": "Story", "url": url}],
                                      "calendar": ["private"]})
        sent, offsets = self.run_queue([update(7), update(8), update(8), update(9, text="yes")], research)
        self.assertEqual(offsets, [-1, 8, 9, 9, 10])
        research.assert_called_once()
        self.assertEqual(len(sent), 1)
        reply = sent[0]
        self.assertEqual(reply["chat_id"], OWNER)
        self.assertTrue(reply["protect_content"])
        self.assertTrue(reply["link_preview_options"]["is_disabled"])
        self.assertNotIn("parse_mode", reply)
        self.assertIn("Technology unavailable", reply["text"])
        self.assertIn(url, reply["text"])
        self.assertNotIn("private", reply["text"])

    def test_device_only_during_poll_or_research(self):
        listen(OWNER, self.fail, lambda: False, self.fail)
        allowed = True

        def revoke(cancelled):
            nonlocal allowed
            allowed = False
            self.assertTrue(cancelled())
            return {}

        sent, _ = self.run_queue([[], update(1)], revoke, lambda: allowed)
        self.assertFalse(allowed)
        self.assertFalse(sent)

    @patch("briefing_telegram.getpass", return_value="1:fixture")
    @patch("briefing_telegram.HTTPSConnection")
    def test_listener_with_real_worker_processes(self, https, prompt):
        with tempfile.TemporaryDirectory() as root:
            profile = Path(root)
            folder = profile / "morning"
            folder.mkdir()
            (folder / "schedule.json").write_text("{}")
            (profile / "settings.json").write_text('{"local_only":false}')
            (profile / "briefing_sources.py").write_text("""
import json, sys
topic = sys.argv[1]
print(json.dumps([{"topic": topic, "title": topic + " report",
                   "url": "https://www.bbc.com/news/" + topic}]))
""")
            connection = https.return_value
            response = connection.getresponse.return_value
            response.status = 200
            results = [[], update(1, text="approve"), update(2), {"message_id": 70}]
            response.read.side_effect = [
                json.dumps({"ok": True, "result": result}).encode() for result in results
            ] + [KeyboardInterrupt()]
            args = ["listener", "--profile", root, "--account", str(OWNER)]
            with patch("sys.argv", args), patch("briefing_job.__file__", str(profile / "briefing_job.py")):
                with self.assertRaises(KeyboardInterrupt):
                    main()
            prompt.assert_called_once()
            replies = [json.loads(c.args[2]) for c in connection.request.call_args_list
                       if c.args[1].endswith("/sendMessage")]
            self.assertEqual(len(replies), 1)
            self.assertEqual(replies[0]["chat_id"], OWNER)
            for topic in ("World", "Technology"):
                self.assertIn("https://www.bbc.com/news/" + topic, replies[0]["text"])
            self.assertEqual(list(folder.iterdir()), [folder / "schedule.json"])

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
        response.status = 302
        with self.assertRaises(ValueError):
            telegram("1:fixture", "sendMessage", {})
        self.assertEqual(connection.close.call_count, 2)
