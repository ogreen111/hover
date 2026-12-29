"""Morning draft data for plain-text display. No calendar access or model calls."""
import datetime
from http.client import HTTPSConnection
import json
import re
import sys
import unicodedata
from xml.etree import ElementTree

TOPICS = {"World": "/news/world/rss.xml", "Technology": "/news/technology/rss.xml"}
MAX_BYTES = 512 * 1024
ARTICLE = re.compile(r"https://www\.bbc\.(?:com|co\.uk)/news/[a-zA-Z0-9_./?&=%+#~-]+")


def _calendar(day):
    return [f"Sample · {day.isoformat()} · {event}" for event in (
        "09:00 Team check-in", "11:00 Project review", "14:00 Focus time",
    )]


def _fetch(topic):
    connection = HTTPSConnection("feeds.bbci.co.uk", timeout=5)
    try:
        connection.request("GET", TOPICS[topic])
        response = connection.getresponse()
        if response.status != 200:
            return b""
        return response.read(MAX_BYTES + 1)
    finally:
        connection.close()


def _plain(value):
    text = re.sub(r"<[^<>]*>", " ", value)
    text = "".join(" " if unicodedata.category(c).startswith("C") else c for c in text)
    return "" if "<" in text or ">" in text else " ".join(text.split())


def _news(topic, data):
    if len(data) > MAX_BYTES:
        return []
    xml = data.decode("utf-8")
    # Reject DTDs before parsing, including alternate encodings with NUL bytes.
    if "<!DOCTYPE" in xml or "\x00" in xml:
        return []
    root = ElementTree.fromstring(xml)
    news = []
    for item in root.iterfind("./channel/item"):
        url = item.findtext("link", "").strip()
        if len(url) > 1000 or not ARTICLE.fullmatch(url):
            continue
        title = _plain(item.findtext("title", ""))
        if title and not any(row["url"] == url for row in news):
            news.append({"topic": topic, "title": f"BBC News — {title}"[:180].rstrip(),
                         "summary": _plain(item.findtext("description", ""))[:320], "url": url})
            if len(news) == 3:
                break
    return news


def research(topic):
    try:
        return _news(topic, _fetch(topic))
    except (OSError, ValueError, ElementTree.ParseError):
        return []


def build_draft(day: datetime.date, results):
    try:
        calendar = _calendar(day)
    except Exception:
        calendar = []
    missing = [] if calendar else ["calendar"]
    news = []
    for topic in TOPICS:
        if results.get(topic):
            news.extend(results[topic])
        else:
            missing.append(topic)
    return {"calendar": calendar, "news": news, "missing": missing}


if __name__ == "__main__":
    print(json.dumps(research(sys.argv[1])))
