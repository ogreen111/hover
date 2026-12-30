import json
from unittest.mock import patch
import unittest

import test_briefing_conversation as chat
from test_briefing_ai import CODEX, SOURCES, process


class ResearchRetry(unittest.TestCase):
    setUp = chat.ConversationTests.setUp
    exchange = chat.ConversationTests.exchange

    def record(self):
        path, = (self.folder / "tasks").glob("*.json")
        data = path.read_text()
        for private in ("secret", "solar", "summary", "excerpts"):
            self.assertNotIn(private, data)
        return json.loads(data)

    @patch("briefing_research.time.sleep")
    @patch("briefing_telegram.synthesize", side_effect=[TimeoutError("secret"), "summary"])
    @patch("briefing_telegram.run_task", side_effect=[ConnectionResetError(), "excerpts"])
    def test_reuse_sources_and_send_once(self, lookup, model, sleep):
        self.exchange(["/codex solar", "wait"])
        self.assertEqual(self.sent, ["Starting research. Use /status or /cancel.", "summary"])
        self.assertEqual(lookup.call_count, 2)
        self.assertEqual([c.args[:3] for c in model.call_args_list], [("codex", "solar", "excerpts")] * 2)
        self.assertEqual(self.record()["research"], {
            "wikipedia": {"attempts": 2, "last_error": "connection"},
            "codex": {"attempts": 2, "last_error": "timeout"}})

    @patch("briefing_research.time.sleep")
    @patch("briefing_telegram.synthesize")
    @patch("briefing_tasks.HTTPSConnection")
    def test_source_exhaustion(self, connection, model, sleep):
        response = connection.return_value.getresponse.return_value
        response.status = 503
        response.getheader.return_value = None
        self.exchange(["/claude solar", "wait"])
        self.assertEqual(connection.call_count, 3)
        model.assert_not_called()
        self.assertIn("Wikipedia", self.sent[-1])
        self.assertIn("3 attempts", self.sent[-1])
        self.assertEqual(self.record()["state"], "failed")

    @patch("briefing_tasks.HTTPSConnection")
    def test_rate_limit_and_no_results_are_terminal(self, connection):
        response = connection.return_value.getresponse.return_value
        response.status = 429
        self.exchange(["/research solar", "wait"])
        self.assertEqual(self.record()["research"]["wikipedia"]["last_error"], "rate_limit")
        response.status = 200
        response.read.return_value = b'{"query":{"search":[]}}'
        self.exchange(["/research solar", "wait"])
        self.assertIn("No matches", self.sent[-1])
        self.assertEqual(connection.call_count, 2)

    @patch("briefing_telegram.synthesize", return_value="summary")
    @patch("briefing_telegram.run_task", return_value="excerpts")
    def test_lost_ack_never_repeats(self, lookup, model):
        self.exchange(["/claude solar", "wait"], fail=True)
        self.assertEqual(len(self.sent), 2)
        self.assertEqual(self.record()["delivery"], "failed")
        model.assert_called_once()
        lookup.assert_called_once()

    @patch("briefing_telegram.run_task", return_value="excerpts")
    @patch("briefing_telegram.synthesize", side_effect=TimeoutError("secret"))
    @patch("briefing_research.time.sleep")
    def test_model_timeout_is_bounded(self, sleep, model, lookup):
        self.exchange(["/claude solar", "wait"])
        self.assertEqual(model.call_count, 2)
        self.assertEqual(self.record()["research"]["claude"]["last_error"], "timeout")
        self.assertIn("Claude", self.sent[-1])
        self.assertNotIn("secret", self.sent[-1])

    @patch("briefing_tasks.HTTPSConnection")
    def test_respect_retry_after(self, connection):
        response = connection.return_value.getresponse.return_value
        response.status = 503
        response.getheader.return_value = "60"
        self.exchange(["/research solar", "wait"])
        self.assertEqual(connection.call_count, 1)
        self.assertIn("longer wait", self.sent[-1])

    @patch("briefing_ai.shutil.which", return_value="/mock/codex")
    @patch("briefing_ai.subprocess.Popen")
    @patch("briefing_telegram.run_task", return_value=SOURCES)
    @patch("briefing_research.time.sleep")
    def test_codex_live_path_simulated_disconnect(self, sleep, lookup, launch, which):
        launch.side_effect = [
            process(err=CODEX),
            process(b'{"type":"turn.failed","error":{"message":"stream disconnected secret"}}', code=1),
            process(err=CODEX),
            process(b'{"type":"item.completed","item":{"type":"agent_message","text":"summary"}}'),
        ]
        self.exchange(["/codex solar", "wait"])
        self.assertEqual(len(self.sent), 2)
        self.assertIn("summary", self.sent[-1])
        self.assertEqual(self.record()["research"]["codex"], {"attempts": 2, "last_error": "connection"})
        lookup.assert_called_once()

    def test_cancel_during_backoff(self):
        from briefing_research import attempt
        with patch("briefing_research.time.sleep") as sleep:
            def timeout():
                raise TimeoutError
            with self.assertRaises(ValueError):
                attempt({}, "wikipedia", timeout, lambda: sleep.called)
            sleep.assert_called_once()
