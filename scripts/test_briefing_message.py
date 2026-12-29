import unittest

from briefing_message import format_briefing


def story(topic, slug, title="Headline"):
    return {"topic": topic, "title": f"BBC News — {title}",
            "url": f"https://www.bbc.com/news/{slug}", "summary": "unused"}


class BriefingMessage(unittest.TestCase):
    def test_news_only(self):
        world = story("World", "world", "World update")
        tech = story("Technology", "tech", "Chip update")
        tech["url"] = "https://www.bbc.co.uk/news/articles/abc?x=1&y=2"
        tech["private"] = "secret"
        message = format_briefing({"World": [world], "Technology": [tech],
                                   "calendar": ["meeting"]})
        for row in (world, tech):
            self.assertIn(row["title"] + "\n" + row["url"], message)
        for text in ("secret", "meeting", "calendar", "unused", "unavailable"):
            self.assertNotIn(text, message)

    def test_partial_with_invalid_stories(self):
        world = story("World", "valid", "<b>Update</b>\ntoday")
        bad = story("Technology", "bad")
        bad["url"] = "https://www.bbc.com.example/news/bad"
        message = format_briefing({"World": [world], "Technology": [
            bad, story("Technology", "a" * 1000), world, {}]})
        self.assertIn("Technology unavailable", message)
        self.assertIn("Update today", message)
        self.assertEqual(message.count("https://"), 1)

    def test_missing_world(self):
        message = format_briefing({"Technology": [story("Technology", "tech")]})
        self.assertIn("World unavailable", message)
        self.assertIn("https://www.bbc.com/news/tech", message)

    def test_total_failure(self):
        for results in ({}, {"World": [], "Technology": []}):
            self.assertIn("BBC News unavailable", format_briefing(results))

    def test_complete_links_and_both_topics_before_extras(self):
        rows = [story("World", str(i) * 970, "🌍" * 169) for i in range(3)]
        tech = story("Technology", "t" * 970, "📱" * 169)
        message = format_briefing({"World": rows, "Technology": [tech]})
        self.assertLessEqual(len(message.encode("utf-16-le")) // 2, 3900)
        links = [line for line in message.splitlines() if line.startswith("https://")]
        self.assertEqual(links, [rows[0]["url"], tech["url"]])

    def test_extras_when_space_permits(self):
        rows = [story("World", str(i)) for i in range(3)]
        message = format_briefing({"World": rows})
        for row in rows:
            self.assertIn(row["url"], message)
