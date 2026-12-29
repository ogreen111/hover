"""Installed in morning/hermes/scripts. A Hermes script job has no model or desktop."""
import datetime
import fcntl
import json
import os
from pathlib import Path
import tempfile
from zoneinfo import ZoneInfo

from briefing_sources import build_draft


def publish(path, value):
    with tempfile.NamedTemporaryFile("w", dir=path.parent, delete_on_close=False) as tmp:
        json.dump(value, tmp)
        tmp.close()
        os.replace(tmp.name, path)


def permission(folder):
    try:
        marker = folder / "enabled"
        if marker.is_symlink() or not marker.is_file():
            return None
        return marker.read_text().strip()
    except FileNotFoundError:
        return None


def news_allowed(folder):
    try:
        return json.loads((folder.parent / "settings.json").read_bytes()).get("local_only") is False
    except (OSError, ValueError, AttributeError):
        return False


def prepare(folder, now=datetime.datetime.now, build=build_draft):
    schedule = json.loads((folder / "schedule.json").read_text())
    zone = ZoneInfo(schedule["timezone"])
    today = now(zone).date()
    final = folder / "draft.json"

    def already_saved():
        return final.exists() and json.loads(final.read_text())["day"] >= today.isoformat()

    # Serialize duplicate ticks, but never make the disable switch wait on a feed.
    with (folder / "worker.lock").open("a") as worker:
        fcntl.flock(worker, fcntl.LOCK_EX)
        token = permission(folder)
        if not token or already_saved():
            return
        draft = build(today) if news_allowed(folder) else build(today, fetch=lambda: b"")
        with (folder / "control.lock").open("a") as control:
            fcntl.flock(control, fcntl.LOCK_EX)
            if permission(folder) != token or now(zone).date() != today or already_saved():
                return
            publish(final, {"day": today.isoformat(), **draft})


if __name__ == "__main__":
    os.umask(0o077)
    prepare(Path(__file__).resolve().parents[2])
