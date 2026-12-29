"""Open-Meteo forecasts for one or two resolved cities."""
from datetime import date, datetime
from http.client import HTTPException
from math import isfinite

import briefing_tasks


_STATES = dict(zip(
    "AL AK AZ AR CA CO CT DE DC FL GA HI ID IL IN IA KS KY LA ME MD MA MI MN MS MO MT "
    "NE NV NH NJ NM NY NC ND OH OK OR PA RI SC SD TN TX UT VT VA WA WV WI WY".split(),
    ("Alabama|Alaska|Arizona|Arkansas|California|Colorado|Connecticut|Delaware|District of Columbia|"
     "Florida|Georgia|Hawaii|Idaho|Illinois|Indiana|Iowa|Kansas|Kentucky|Louisiana|Maine|Maryland|"
     "Massachusetts|Michigan|Minnesota|Mississippi|Missouri|Montana|Nebraska|Nevada|New Hampshire|"
     "New Jersey|New Mexico|New York|North Carolina|North Dakota|Ohio|Oklahoma|Oregon|Pennsylvania|"
     "Rhode Island|South Carolina|South Dakota|Tennessee|Texas|Utah|Vermont|Virginia|Washington|"
     "West Virginia|Wisconsin|Wyoming").split("|")))
_WEEK = "monday tuesday wednesday thursday friday saturday sunday".split()


class _Cancelled(ValueError):
    pass


class _Ambiguous(ValueError):
    pass


def _resolve(query):
    city, _, region = query.partition(",")
    region = region.strip()
    state = _STATES.get(region.upper())
    data = briefing_tasks._get("geocoding-api.open-meteo.com", "/v1/search",
                               name=city.strip(), count=100)
    matches = []
    for place in data["results"]:
        if (place["name"].casefold() != city.strip().casefold() or
                not place.get("feature_code", "PPL").startswith("PPL")):
            continue
        if state:
            if place.get("country_code", "US") != "US" or place.get("admin1") != state:
                continue
        elif region and region.casefold() not in (
                place.get(key, "").casefold() for key in ("admin1", "country", "country_code")):
            continue
        matches.append(place)
    if len(matches) > 1:
        raise _Ambiguous(f"Ambiguous location {query}. Specify a more precise city and region.")
    if not matches:
        raise ValueError
    return matches[0]


def _days(period, weekday):
    if period == "today":
        return [0]
    if period == "tomorrow":
        return [1]
    if period == "weekend":
        return range(max(0, 5 - weekday), 7 - weekday)
    return range((_WEEK.index(period[len("through "):]) - weekday) % 7 + 1)


def _number(value):
    if type(value) not in (int, float) or not isfinite(value):
        raise ValueError
    return round(value)


def _report(place, period):
    label = ", ".join(place[key][:100] for key in ("name", "admin1", "country") if place.get(key))
    fields = ({"current": "temperature_2m,wind_speed_10m"} if period == "now" else
              {"daily": "temperature_2m_max,temperature_2m_min,precipitation_probability_max"})
    data = briefing_tasks._get("api.open-meteo.com", "/v1/forecast", latitude=place["latitude"],
                               longitude=place["longitude"], timezone="auto",
                               temperature_unit="fahrenheit", wind_speed_unit="mph", **fields)
    if period == "now":
        current = data["current"]
        stamp = datetime.fromisoformat(current["time"])
        temp = _number(current["temperature_2m"])
        wind = _number(current["wind_speed_10m"])
        return f"{label} · {stamp:%Y-%m-%d %H:%M} local\n{temp} °F · Wind {wind} mph", temp

    # With timezone=auto the first daily record is today at the forecast location.
    daily = data["daily"]
    today = date.fromisoformat(daily["time"][0])
    lines = [label]
    highs = []
    for i in _days(period, today.weekday()):
        day = date.fromisoformat(daily["time"][i])
        if (day - today).days != i:
            raise ValueError
        high = _number(daily["temperature_2m_max"][i])
        low = _number(daily["temperature_2m_min"][i])
        highs.append(high)
        line = f"{day:%a %Y-%m-%d} · High {high} °F · Low {low} °F"
        chances = daily.get("precipitation_probability_max")
        if chances and chances[i] is not None:
            line += f" · Precipitation {_number(chances[i])}%"
        lines.append(line)
    return "\n".join(lines), max(highs)


def forecast(cities, period, cancelled) -> str:
    if (len(cities) not in (1, 2) or
            any(not city.strip() or len(city) > 160 or not city.isprintable() for city in cities) or
            period not in ("now", "today", "tomorrow", "weekend") and
            period not in [f"through {day}" for day in _WEEK]):
        raise ValueError("Invalid forecast request")
    sections = []
    temps = []
    if cancelled():
        raise ValueError("Cancelled")
    for city in cities:
        try:
            place = _resolve(city)
            if cancelled():
                raise _Cancelled("Cancelled")
            report, temp = _report(place, period)
            sections.append(report)
            temps.append(temp)
        except _Cancelled:
            raise
        except _Ambiguous as error:
            sections.append(str(error))
        except (HTTPException, OSError, LookupError, AttributeError, TypeError, ValueError, OverflowError):
            sections.append(f"{city} · Forecast unavailable")
        if cancelled():
            raise ValueError("Cancelled")
    if not temps:
        raise ValueError("\n".join(sections))
    if len(temps) == 2:
        metric = "Current temperature" if period == "now" else "Highest forecast temperature"
        delta = temps[0] - temps[1]
        comparison = "Same in both cities"
        if delta:
            warmer = cities[0] if delta > 0 else cities[1]
            comparison = f"{warmer} is {abs(delta)} °F warmer"
        sections.append(f"{metric} · {comparison}")
    sections.append("https://open-meteo.com/")
    return "\n\n".join(sections).encode("utf-16-le")[:7000].decode("utf-16-le", "ignore")
