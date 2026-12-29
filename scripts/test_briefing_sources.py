import datetime
import unittest
from unittest.mock import patch

import briefing_sources as sources

DAY = datetime.date(2026, 12, 29)
LINK = "https://www.bbc.com/news/articles/example"


def feed(*items):
    body = "".join(f"<item><title>{title}</title><link>{url}</link></item>"
                   for title, url in items)
    return f"<rss><channel>{body}</channel></rss>".encode()


RSS = feed(("<![CDATA[<b>World</b>\n news\u202e]]>", LINK))


class BriefingSources(unittest.TestCase):
    def test_repeatable_dated_samples_and_attributed_news(self):
        results = {topic: sources._news(topic, RSS) for topic in sources.TOPICS}
        draft = sources.build_draft(DAY, results)
        self.assertEqual(draft, sources.build_draft(DAY, results))
        self.assertEqual(draft["missing"], [])
        self.assertTrue(0 < len(draft["calendar"]) <= 6)
        for entry in draft["calendar"]:
            self.assertIn("Sample", entry)
            self.assertIn(DAY.isoformat(), entry)
            self.assertLessEqual(len(entry), 180)
        self.assertEqual(draft["news"], [{"topic": topic, "title": "BBC News — World news", "summary": "", "url": LINK}
                                         for topic in sources.TOPICS])

    def test_limits_and_invalid_items(self):
        invalid = ["http://www.bbc.com/news/a", "https://www.bbc.com.evil.org/news/a",
                   "https://user@www.bbc.com/news/a", "https://[", LINK + " " + LINK,
                   LINK + "x" * 1000, "javascript:alert(1)"]
        data = feed(("", LINK), *(("Bad", url) for url in invalid),
                    *(("a" * 200, LINK + str(i)) for i in range(8)))
        news = sources._news("World", data)
        self.assertEqual([item["url"] for item in news], [LINK + str(i) for i in range(3)])
        self.assertTrue(all(len(item["title"]) == 180 for item in news))

    def test_news_failure_preserves_calendar(self):
        for data in (feed(), b"<rss>", RSS + b" " * 600000, b'<!DOCTYPE rss>' + RSS,
                     (b'<!DOCTYPE rss>' + RSS).decode().encode("utf-16")):
            with patch.object(sources, "_fetch", return_value=data):
                draft = sources.build_draft(DAY, {t: sources.research(t) for t in sources.TOPICS})
            self.assertTrue(draft["calendar"])
            self.assertEqual(draft["news"], [])
            self.assertEqual(draft["missing"], ["World", "Technology"])

    def test_calendar_failure_and_both_missing(self):
        results = {topic: sources._news(topic, RSS) for topic in sources.TOPICS}
        with patch.object(sources, "_calendar", side_effect=ValueError):
            draft = sources.build_draft(DAY, results)
            self.assertEqual(draft["calendar"], [])
            self.assertTrue(draft["news"])
            self.assertEqual(draft["missing"], ["calendar"])
            self.assertEqual(sources.build_draft(DAY, {})["missing"],
                             ["calendar", "World", "Technology"])

    @patch.object(sources, "HTTPSConnection")
    def test_bounded_fetch_and_no_redirects(self, connection):
        client = connection.return_value
        response = client.getresponse.return_value
        response.status = 200
        response.read.return_value = RSS
        self.assertTrue(sources.research("World"))
        connection.assert_called_once_with("feeds.bbci.co.uk", timeout=5)
        client.request.assert_called_once_with("GET", "/news/world/rss.xml")
        response.read.assert_called_once_with(512 * 1024 + 1)
        client.close.assert_called_once()
        response.status = 302
        self.assertEqual(sources.research("Technology"), [])
        client.request.assert_called_with("GET", "/news/technology/rss.xml")
        self.assertEqual(connection.call_count, 2)


if __name__ == "__main__":
    unittest.main()
