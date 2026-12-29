"""Private Telegram news opt-in and daily claim, independent of desktop jobs."""
from contextlib import contextmanager
from datetime import date, datetime, time
import fcntl
import json
import os
import stat
from zoneinfo import ZoneInfo

from briefing_job import publish


UNAVAILABLE = "Telegram morning news unavailable. Check the local schedule and delivery settings."
ERRORS = (OSError, ValueError, KeyError, TypeError, RecursionError)


def _read(path):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    try:
        info = os.fstat(fd)
        if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_uid != os.getuid()
                or info.st_mode & 0o022 or info.st_size > 4096):
            raise ValueError("Unsafe settings")
        return json.loads(os.read(fd, 4096))
    finally:
        os.close(fd)


def _account(value):
    return type(value) is int and 0 < value < 2**52


class Delivery:
    def __init__(self, folder, account):
        if not _account(account):
            raise ValueError("Invalid Telegram account")
        self.folder = folder
        self.account = account
        self.path = folder / "telegram-delivery.json"

    @contextmanager
    def _locked(self):
        # Lock the stable directory inode because publishing replaces the state file.
        fd = os.open(self.folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            info = os.fstat(fd)
            if info.st_uid != os.getuid() or info.st_mode & 0o022:
                raise ValueError("Unsafe morning folder")
            fcntl.flock(fd, fcntl.LOCK_EX)
            try:
                state = _read(self.path)
            except FileNotFoundError:
                state = dict(account=self.account, enabled=False, claimed=None)
            if (not _account(state["account"]) or type(state["enabled"]) is not bool
                    or set(state) != {"account", "enabled", "claimed"}):
                raise ValueError("Invalid delivery settings")
            claimed = state["claimed"]
            if claimed is not None and date.fromisoformat(claimed).isoformat() != claimed:
                raise ValueError("Invalid claim date")
            yield state
        finally:
            os.close(fd)

    def _schedule(self):
        schedule = _read(self.folder / "schedule.json")
        at = schedule["at"]
        if time.fromisoformat(at).strftime("%H:%M") != at:
            raise ValueError("Invalid morning time")
        return at, ZoneInfo(schedule["timezone"])

    def configure(self, enabled):
        try:
            with self._locked() as state:
                if not enabled and state["account"] != self.account:
                    return "Telegram morning news is off."
                if enabled:
                    at, zone = self._schedule()
                state.update(account=self.account, enabled=enabled)
                publish(self.path, state)
                if enabled:
                    return f"Telegram morning news is on at {at} {zone}."
                return "Telegram morning news is off."
        except ERRORS:
            return UNAVAILABLE

    def status(self):
        try:
            with self._locked() as state:
                if state["account"] != self.account or not state["enabled"]:
                    return "Telegram morning news is off."
                at, zone = self._schedule()
                return f"Telegram morning news is on at {at} {zone}."
        except ERRORS:
            return UNAVAILABLE

    def enabled(self):
        try:
            with self._locked() as state:
                self._schedule()
                return state["account"] == self.account and state["enabled"]
        except ERRORS:
            return False

    def _check(self, claim):
        try:
            with self._locked() as state:
                if state["account"] != self.account or not state["enabled"]:
                    return False
                at, zone = self._schedule()
                now = datetime.now(zone)
                today = now.date().isoformat()
                if now.strftime("%H:%M") != at or (state["claimed"] or "") >= today:
                    return False
                if claim:
                    state["claimed"] = today
                    publish(self.path, state)
                return True
        except ERRORS:
            return False

    def due(self):
        return self._check(False)

    def claim(self):
        return self._check(True)
