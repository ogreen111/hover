"""Installed in morning/hermes/scripts. A Hermes script job has no model or desktop."""
import datetime
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from uuid import uuid4
from zoneinfo import ZoneInfo

from briefing_sources import TOPICS, build_draft

RESEARCH_SECONDS = 15


def publish(path, value):
    with tempfile.NamedTemporaryFile("w", dir=path.parent, delete_on_close=False) as tmp:
        json.dump(value, tmp)
        tmp.close()
        os.replace(tmp.name, path)


class Task:
    """One status record per job. Only desktop public news may include text."""
    def __init__(self, folder, kind, origin="telegram", identifier=None):
        self.jobs = folder / "tasks"
        self.kind = kind
        self.origin = origin
        self.id = identifier or uuid4().hex
        self.record = self.jobs / (self.id + ".json")
        self.stop = self.jobs / (self.id + ".cancel")
        self.research = {}
        self.outcome = ("failed", "none", None)

    def write(self, state, delivery, result=None):
        record = dict(id=self.id, origin=self.origin, kind=self.kind, state=state,
                      delivery=delivery, at=int(time.time()),
                      result=result if self.origin == "desktop" else None)
        if self.research:
            record["research"] = self.research
        publish(self.record, record)

    def __enter__(self):
        self.jobs.mkdir(mode=0o700, exist_ok=True)
        if self.jobs.is_symlink():
            raise ValueError("Invalid task directory")
        self.write("running", "none")
        return self

    def cancelled(self):
        return self.stop.exists()

    def finish(self, state, delivery, result=None):
        self.outcome = (state, delivery, result)

    def __exit__(self, exc_type, *_):
        self.write(*self.outcome)
        self.stop.unlink(missing_ok=True)
        records = []
        for path in self.jobs.glob("*.json"):
            if len(path.stem) != 32 or not path.stem.isalnum() or path.is_symlink():
                continue
            try:
                records.append((path.stat().st_mtime_ns, path))
            except FileNotFoundError:
                continue
        for _, path in sorted(records, reverse=True)[30:]:
            path.unlink(missing_ok=True)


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


def research_topics(cancelled):
    # Each fixed worker can be stopped even while blocked in DNS or TLS.
    script = Path(__file__).with_name("briefing_sources.py")
    workers = {}
    results = {}
    deadline = time.monotonic() + RESEARCH_SECONDS
    try:
        for topic in TOPICS:
            if cancelled():
                return {}
            out = tempfile.TemporaryFile()
            try:
                proc = subprocess.Popen([sys.executable, "-I", str(script), topic], stdout=out)
            except OSError:
                out.close()
                continue
            workers[topic] = proc, out
        while any(proc.poll() is None for proc, _ in workers.values()):
            if cancelled():
                return {}
            if time.monotonic() >= deadline:
                break
            time.sleep(0.1)
        for topic, (proc, out) in workers.items():
            if proc.poll() == 0:
                out.seek(0)
                try:
                    results[topic] = json.load(out)
                except ValueError:
                    continue
        return results
    finally:
        for proc, out in workers.values():
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            out.close()


def prepare(folder, now=datetime.datetime.now, research=research_topics):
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

        with Task(folder, "briefing", "schedule") as task:
            def cancelled():
                return task.cancelled() or permission(folder) != token or not news_allowed(folder)

            results = {} if cancelled() else research(cancelled)
            draft = build_draft(today, results if not cancelled() else {})
            with (folder / "control.lock").open("a") as control:
                fcntl.flock(control, fcntl.LOCK_EX)
                if task.cancelled() or permission(folder) != token or now(zone).date() != today or already_saved():
                    task.finish("cancelled", "none")
                    return
                publish(final, {"day": today.isoformat(), **draft})
                task.finish("completed" if draft["news"] else "failed", "none")


if __name__ == "__main__":
    os.umask(0o077)
    prepare(Path(__file__).resolve().parents[2])
