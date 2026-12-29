import unittest
from unittest.mock import patch

from briefing_weather import forecast


NY = "New Hartford, New York"
SC = "Charleston, SC"


def location(name="New Hartford", state="New York"):
    return dict(name=name, admin1=state, country="United States", country_code="US",
                latitude=43, longitude=-75, feature_code="PPL")


def weather(temp=50):
    return {"current": {"time": "2026-12-25T23:45", "temperature_2m": temp,
                        "wind_speed_10m": 12},
            "daily": {"time": [f"2026-12-{day}" for day in range(25, 32)],
                      "temperature_2m_max": list(range(temp, temp + 7)),
                      "temperature_2m_min": [30] * 7,
                      "precipitation_probability_max": [40] * 7}}


class Weather(unittest.TestCase):
    def setUp(self):
        mock = patch("briefing_tasks._get")
        self.get = mock.start()
        self.addCleanup(mock.stop)
        self.ny = {"results": [location()]}
        self.sc = {"results": [location("Charleston", "West Virginia"),
                               location("Charleston", "South Carolina")]}

    def test_current_comparison(self):
        self.get.side_effect = [self.ny, weather(), self.sc, weather(62)]
        result = forecast((NY, SC), "now", lambda: False)
        for value in (NY, "Charleston, South Carolina", "23:45", "12 mph", "12 °F warmer"):
            self.assertIn(value, result)
        self.assertEqual(self.get.call_args.kwargs["timezone"], "auto")

    def test_local_periods(self):
        for period, days in [("today", [25]), ("tomorrow", [26]), ("weekend", [26, 27]),
                             ("through friday", [25]), ("through saturday", [25, 26]),
                             ("through thursday", range(25, 32))]:
            with self.subTest(period=period):
                self.get.side_effect = [self.ny, weather()]
                result = forecast((NY,), period, lambda: False)
                self.assertIn("40%", result)
                for day in range(25, 32):
                    self.assertEqual(f"2026-12-{day}" in result, day in days)

    def test_different_local_dates(self):
        sunday = weather(60)
        sunday["daily"]["time"] = sunday["daily"]["time"][2:]
        self.get.side_effect = [self.ny, weather(), self.sc, sunday]
        result = forecast((NY, SC), "weekend", lambda: False)
        self.assertEqual(result.count("2026-12-26"), 1)
        self.assertEqual(result.count("2026-12-27"), 2)
        self.assertIn("warmer", result)

    def test_overlapping_country_and_state_codes(self):
        berlin = dict(location("Berlin", "Berlin"), country_code="DE", country="Germany")
        self.get.side_effect = [{"results": [berlin]}, weather(),
                                {"results": [berlin, location("Berlin", "Delaware")]}]
        self.assertIn("Germany", forecast(("Berlin, DE",), "today", lambda: False))
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            forecast(("Berlin, DE",), "today", lambda: False)

    def test_ambiguous_and_fuzzy(self):
        self.get.return_value = self.sc
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            forecast(("Charleston",), "today", lambda: False)
        with self.assertRaises(ValueError):
            forecast(("Charles",), "now", lambda: False)
        self.assertEqual(self.get.call_count, 2)

    def test_partial_failure_and_no_result(self):
        self.get.side_effect = [self.ny, TimeoutError(), self.sc, weather()]
        result = forecast((NY, SC), "today", lambda: False)
        self.assertIn("unavailable", result)
        self.assertIn("South Carolina", result)
        self.get.side_effect = [{}, self.sc, {"daily": {"time": []}}]
        with self.assertRaises(ValueError):
            forecast((NY, SC), "tomorrow", lambda: False)

    def test_cancel_around_each_request(self):
        for count in range(5):
            self.get.reset_mock()
            self.get.side_effect = [self.ny, weather(), self.sc, weather()]
            with self.assertRaisesRegex(ValueError, "Cancelled"):
                forecast((NY, SC), "today", lambda: self.get.call_count >= count)
            self.assertEqual(self.get.call_count, count)

    def test_utf16_limit(self):
        self.ny["results"][0]["country"] = "🌎" * 2000
        self.get.side_effect = [self.ny, weather(), self.sc, weather()]
        result = forecast((NY, SC), "through thursday", lambda: False)
        self.assertLessEqual(len(result.encode("utf-16-le")), 7000)
        self.assertIn("South Carolina", result)

    def test_partial_ambiguity_and_missing_precipitation(self):
        data = weather()
        data["daily"]["precipitation_probability_max"][0] = None
        self.get.side_effect = [self.sc, self.ny, data]
        result = forecast(("Charleston", NY), "today", lambda: False)
        self.assertIn("Ambiguous location Charleston", result)
        self.assertIn("High 50 °F", result)
        self.assertNotIn("None", result)

    def test_invalid_requests_do_not_fetch(self):
        for cities, period in [((), "today"), ((NY, SC, NY), "today"), ((NY,), "through someday")]:
            with self.assertRaises(ValueError):
                forecast(cities, period, lambda: False)
        self.get.assert_not_called()
