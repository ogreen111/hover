"""Bounded research retries. Only fixed labels and counts enter task records."""
from http.client import HTTPException, IncompleteRead
import time


REASONS = {
    "connection": "Connection interrupted. Check the Mac’s network.",
    "timeout": "Timed out. Try again later.",
    "temporary": "Service temporarily unavailable. Try again later.",
    "deferred": "The service requested a longer wait. Try again later.",
    "rate_limit": "Request limit reached. Wait before trying again.",
    "auth": "Check the subscription sign-in on the Mac.",
    "missing_cli": "The subscription app’s CLI is missing on the Mac.",
    "no_results": "No matches. Try different search terms.",
    "blocked": "The safety check blocked this request or answer.",
    "invalid_response": "Could not verify the response.",
    "unavailable": "Request failed. Check the service on the Mac.",
}


class ResearchError(ValueError):
    def __init__(self, code):
        self.code = code if code in REASONS else "unavailable"
        super().__init__(self.code)


def attempt(report, stage, operation, cancelled):
    entry = report[stage] = {"attempts": 0}
    limit = 3 if stage == "wikipedia" else 2
    for number in range(1, limit + 1):
        if cancelled():
            raise ValueError("Cancelled")
        entry["attempts"] = number
        try:
            return operation()
        except ResearchError as error:
            code = error.code
        except TimeoutError:
            code = "timeout"
        except (ConnectionError, IncompleteRead):
            code = "connection"
        except (ValueError, HTTPException, OSError):
            code = "unavailable"
        entry["last_error"] = code
        if number == limit or code not in ("timeout", "connection", "temporary"):
            raise ResearchError(code)
        # Check desktop cancellation and Device only during the 1s / 2s waits.
        for _ in range(10 * number):
            if cancelled():
                raise ValueError("Cancelled")
            time.sleep(0.1)


def failure_message(report):
    stage = next(reversed(report))
    entry = report[stage]
    count = entry["attempts"]
    reason = REASONS[entry["last_error"]]
    return f"{stage.capitalize()} unavailable after {count} attempt{'s' if count != 1 else ''}. {reason}"
