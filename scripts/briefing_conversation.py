"""Bounded private requests. No model output is interpreted as a command."""
from dataclasses import dataclass
import re
import time


@dataclass(frozen=True)
class Plan:
    kind: str
    query: str = ""
    cities: tuple = ()
    period: str = "now"
    provider: str = ""
    draft: bool = False


HELP = ("Try: Give me a briefing · Weather in Charleston, SC this weekend · "
        "Research solar power · Prepare a note · /status · /cancel · /forget.\n"
        "For subscription summaries use /claude topic or /codex topic. "
        "The topic and Wikipedia excerpts go to that provider.\n"
        "Daily BBC headlines: /daily on, /daily off or /daily status.")
COMMANDS = {
    "/briefing": "briefing", "/status": "status", "/cancel": "cancel",
    "/help": "help", "/forget": "forget", "forget that": "forget",
    "give me a briefing": "briefing", "send me my morning briefing": "briefing",
    "morning briefing": "briefing", "what's running": "status",
    "what is running": "status", "cancel my task": "cancel",
    "send me my morning briefing every day": "on", "stop daily briefings": "off",
    "/daily on": "on", "/daily off": "off", "/daily status": "daily",
}
PERIOD = r"(?:^| )(?:for )?(?:this )?(today|tomorrow|weekend|now|through (?:mon|tues|wednes|thurs|fri|satur|sun)day)$"
NOTE = (r"(?:(?:prepare|draft|make|write) (?:me )?a note|"
        r"(?:put|save)(?: it| that| the information| the results)? in notes)")


# Protect compound region names while splitting a two-city comparison.
REGION = re.compile(r"\b(?:Trinidad and Tobago|Antigua and Barbuda|Bosnia and Herzegovina|"
                    r"Saint Kitts and Nevis|Saint Vincent and the Grenadines|S[aã]o Tom[eé] and Pr[ií]ncipe|"
                    r"Jammu and Kashmir|Brighton and Hove|Wallis and Futuna|Turks and Caicos Islands|Newfoundland and Labrador)\b", re.I)


class Conversation:
    def __init__(self):
        self.clear()

    def clear(self):
        self.last = None
        self.answer = ""
        self.recent = ()
        self.expires = 0

    def remember(self, plan, answer):
        if time.monotonic() >= self.expires:
            self.clear()
        self.last, self.answer = plan, answer
        if len(plan.cities) == 1:
            others = tuple(c for c in self.recent if c.casefold() != plan.cities[0].casefold())
            self.recent = others[-1:] + plan.cities
        else:
            self.recent = plan.cities
        self.expires = time.monotonic() + 900

    def parse(self, text):
        if time.monotonic() >= self.expires:
            self.clear()
        if not isinstance(text, str) or len(text) > 320 or not text.isprintable():
            return None
        slash = text.startswith("/")
        if not slash:
            text = re.sub(r"^(?:please |can you |could you )", "", text.strip().rstrip("?.!"), flags=re.I)
        key = text if slash else text.casefold().replace("’", "'")
        if key in COMMANDS:
            return Plan(COMMANDS[key])
        if re.fullmatch(NOTE + r"(?: from that)?", key):
            return Plan("note" if self.answer else "missing")
        suffix = re.search(r" and " + NOTE + "$", text, re.I)
        if suffix:
            text = text[:suffix.start()]
        draft = bool(suffix)
        research = re.fullmatch(r"(?:/(claude|codex|research)|(?:(?:ask|use) (claude|codex) to )?research) (.+)", text, re.I)
        if research:
            name, provider, topic = research.groups()
            provider = (provider or name or "").lower()
            if 0 < len(topic.strip()) <= 160:
                return Plan("research", topic.strip(), provider="" if provider == "research" else provider, draft=draft)
            return None

        text = re.sub(r"^(?:what|how) about (?:the )?(?=(?:weather|forecast) (?:in|for) )", "", text, flags=re.I)
        match = re.fullmatch(r"(?:(?:what['’]s|what is|compare|show me) (?:the )?)?"
                             r"(weather|forecast|/weather|what about|how about|compare)"
                             r"(?: in| for| between)? (.+)", text, re.I)
        if not match:
            return None
        mode, places = match[1].lower(), match[2].strip()
        follow = mode in ("what about", "how about", "compare")
        if follow and not self.last and mode != "compare":
            return Plan("missing")
        if mode in ("what about", "how about") and self.last.kind == "briefing":
            return Plan("missing")
        if mode in ("what about", "how about") and self.last.kind == "research":
            if 0 < len(places) <= 160:
                return Plan("research", places, draft=draft)
            return Plan("missing")
        period = self.last.period if follow and self.last else "now"
        date = re.search(PERIOD, places, re.I)
        if date:
            places, period = places[:date.start()].strip(), date[1].lower()
        if places.lower() in ("both cities", "them", "both"):
            if len(self.recent) != 2:
                return Plan("missing")
            cities = self.recent
            if not date:
                period = self.last.period
        elif not places and follow and self.last and self.last.cities:
            cities = self.last.cities
        else:
            protected = REGION.sub(lambda m: m[0].replace(" ", "\t"), places)
            # In a qualified pair only a conjunction between the commas
            # separates locations. Explicit "versus" takes precedence.
            pair = re.split(r" (?:vs\.?|versus) ", protected, flags=re.I)
            if len(pair) == 1:
                if protected.count(",") == 2:
                    left, middle, right = protected.split(",")
                    halves = re.split(" and ", middle, flags=re.I)
                    if len(halves) != 2:
                        return Plan("clarify")
                    pair = [left + "," + halves[0], halves[1] + "," + right]
                elif re.match(r"compare |.*? between ", text, re.I):
                    pair = re.split(" and ", protected, flags=re.I)
                    if len(pair) > 2:
                        return Plan("clarify")
                elif protected.lower().count(" and ") > 1:
                    return None
            cities = tuple(c.replace("\t", " ") for c in pair)
        if mode == "compare" and len(cities) != 2:
            return None
        if (len(cities) > 2 or any(not c or len(c) > 160 or not c[0].isalpha()
                or not all(ch.isalpha() or ch in " .,'’-" for ch in c) for c in cities)):
            return None
        query = cities[0] if mode == "/weather" and not date and len(cities) == 1 and "," not in places else ""
        return Plan("weather", query, cities, period, draft=draft)
