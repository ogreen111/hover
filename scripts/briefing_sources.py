"""Morning draft data for plain-text display. No calendar access or model calls."""
import datetime
from http.client import HTTPSConnection
import re
import unicodedata
from xml.etree import ElementTree

MAX_BYTES = 512 * 1024
ARTICLE = re.compile(r"https://www\.bbc\.(?:com|co\.uk)/news/[a-zA-Z0-9_./?&=%+#~-]+")


def _calendar(day):
    return [f"Sample · {day.isoformat()} · {event}" for event in (
        "09:00 Team check-in", "11:00 Project review", "14:00 Focus time",
    )]


def _fetch():
    connection = HTTPSConnection("feeds.bbci.co.uk", timeout=5)
    try:
        connection.request("GET", "/news/world/rss.xml")
        response = connection.getresponse()
        if response.status != 200:
            return b""
        return response.read(MAX_BYTES + 1)
    finally:
        connection.close()


def _news(data):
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
        title = re.sub(r"<[^<>]*>", " ", item.findtext("title", ""))
        title = "".join(" " if unicodedata.category(c).startswith("C") else c for c in title)
        title = " ".join(title.split())
        if title and "<" not in title and ">" not in title:
            news.append({"title": f"BBC News — {title}"[:180].rstrip(), "url": url})
            if len(news) == 6:
                break
    return news


def build_draft(day: datetime.date, fetch=_fetch):
    """Call fetch() once for RSS bytes. Each unavailable source yields an empty list."""
    try:
        calendar = _calendar(day)
    except Exception:
        calendar = []
    try:
        news = _news(fetch())
    except Exception:
        news = []
    draft = {"calendar": calendar, "news": news}
    draft["missing"] = [name for name, entries in draft.items() if not entries]
    return draft
