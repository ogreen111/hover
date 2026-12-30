"""Public data tasks shared by the desktop companion and private listener."""
from contextlib import ExitStack
import fcntl
import os
from http.client import HTTPSConnection, HTTPException
import json
import time
from urllib.parse import urlencode

from briefing_job import Task, news_allowed, publish, research_topics
from briefing_message import format_briefing
from briefing_research import ResearchError
from briefing_sources import _plain


def _get(host, path, **params):
    connection = HTTPSConnection(host, timeout=5)
    try:
        connection.request("GET", path + "?" + urlencode(params),
                           headers={"User-Agent": "HoverBriefing/1.0 (https://github.com/ogreen111/hover)"})
        response = connection.getresponse()
        if host == "en.wikipedia.org":
            if response.status == 429:
                raise ResearchError("rate_limit")
            if response.status in (408, 500, 502, 503, 504):
                if response.getheader("Retry-After") is not None:
                    raise ResearchError("deferred")
                raise ResearchError("temporary")
        if response.status != 200:
            raise ValueError
        data = response.read(512001)
        if len(data) > 512000:
            raise ValueError
        return json.loads(data)
    finally:
        connection.close()


def _weather(query, cancelled):
    city, _, region = query.partition(",")
    places = _get("geocoding-api.open-meteo.com", "/v1/search", name=city.strip(), count=20)
    matches = [p for p in places["results"] if not region.strip() or
               region.strip().casefold() in (p.get("admin1", "").casefold(),
                                             p.get("country", "").casefold())]
    if not matches or cancelled():
        raise ValueError
    place = matches[0]
    forecast = _get("api.open-meteo.com", "/v1/forecast", latitude=place["latitude"],
                    longitude=place["longitude"], current="temperature_2m,wind_speed_10m",
                    temperature_unit="fahrenheit", wind_speed_unit="mph", timezone="auto")
    current = forecast["current"]
    name = ", ".join(place[key] for key in ("name", "admin1", "country") if key in place)
    return (f"{name} · {current['time']} local\n{current['temperature_2m']} °F · "
            f"Wind {current['wind_speed_10m']} mph\nhttps://open-meteo.com/")


def run_task(kind, query, cancelled):
    if cancelled():
        raise ValueError("Cancelled")
    if kind == "briefing":
        results = research_topics(cancelled)
        if not any(results.values()):
            raise ValueError("BBC News unavailable")
        return format_briefing(results)
    if not query.strip() or len(query) > 160 or not query.isprintable():
        raise ValueError("Invalid query")
    try:
        if kind == "weather":
            return _weather(query, cancelled)
        if kind == "research":
            data = _get("en.wikipedia.org", "/w/api.php", action="query", format="json",
                        list="search", srsearch=query, srlimit=3)
            code = data.get("error", {}).get("code")
            if code in ("ratelimited", "maxlag"):
                raise ResearchError("rate_limit")
            if data["query"]["search"] == []:
                raise ResearchError("no_results")
            rows = [f"{_plain(item['title'])[:150]}\n{_plain(item['snippet'])[:340]}\n"
                    f"https://en.wikipedia.org/?curid={int(item['pageid'])}"
                    for item in data["query"]["search"][:3]]
            if rows:
                return "Wikipedia\n" + "\n\n".join(rows)
    except ResearchError:
        raise
    except (HTTPException, OSError):
        if kind == "research":
            raise
    except (KeyError, AttributeError, TypeError, ValueError, OverflowError, RecursionError):
        if kind == "research":
            raise ResearchError("invalid_response") from None
    raise ValueError("No public result available")


def desktop_tick(folder):
    jobs = folder / "tasks"
    jobs.mkdir(mode=0o700, exist_ok=True)
    if jobs.is_symlink():
        raise ValueError("Invalid task directory")
    now = int(time.time())
    heartbeat = jobs / "heartbeat"
    if not heartbeat.exists() or abs(now - heartbeat.stat().st_mtime) >= 5:
        publish(heartbeat, now)
    for request in jobs.glob("*.request"):
        if not request.stem.isalnum() or len(request.stem) != 32 or request.is_symlink():
            continue
        # Match Hover's directory lock. Publish before removing the queue entry
        # so even lock-free status and cancellation can always find this ID.
        with ExitStack() as stack:
            fd = os.open(jobs, os.O_RDONLY)
            try:
                fcntl.flock(fd, fcntl.LOCK_EX)
                if not request.is_file() or request.is_symlink():
                    continue
                if request.with_suffix(".json").exists():
                    request.unlink()  # Interrupted after publishing. Never replay.
                    continue
                queued = int(request.stat().st_mtime)
                task = stack.enter_context(Task(folder, "briefing", "desktop", request.stem))
                request.unlink()
            finally:
                os.close(fd)

            def cancelled():
                return task.cancelled() or not news_allowed(folder)

            if cancelled():
                task.finish("cancelled", "none")
            elif 0 <= now - queued < 45:
                try:
                    result = run_task("briefing", "", cancelled)
                except ValueError:
                    result = None
                if cancelled():
                    task.finish("cancelled", "none")
                elif result:
                    task.finish("completed", "none", result)
