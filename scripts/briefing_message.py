"""Plain-text news reply for the private phone briefing."""
from itertools import zip_longest

from briefing_sources import ARTICLE, TOPICS, _plain


def _stories(topic, rows):
    for row in rows:
        if not isinstance(row, dict) or row.get("topic") != topic:
            continue
        url = row.get("url")
        title = row.get("title")
        if not isinstance(url, str) or len(url) > 1000 or not ARTICLE.fullmatch(url):
            continue
        if isinstance(title, str):
            headline = _plain(title).removeprefix("BBC News —").strip()
            if headline:
                yield f"{topic}\nBBC News — {headline[:180]}\n{url}"


def format_briefing(results) -> str:
    stories = {topic: list(_stories(topic, results.get(topic, []))) for topic in TOPICS}
    if not any(stories.values()):
        return "BBC News unavailable for World and Technology. Please try again later."

    message = "\n".join(f"{topic} unavailable." for topic in TOPICS if not stories[topic])
    # The source limits on headlines and URLs leave room for both first stories.
    for group in zip_longest(*stories.values()):
        for story in group:
            if story:
                candidate = f"{message}\n\n{story}" if message else story
                if len(candidate.encode("utf-16-le")) // 2 <= 3900:
                    message = candidate
    return message
