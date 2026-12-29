"""Opt-in Hermes companion. Never run the user's ordinary Hermes profile."""
import argparse
import datetime
import json
import os
from pathlib import Path
import shutil
import time
from zoneinfo import ZoneInfo

from briefing_job import permission, publish


def setup(folder, at, zone):
    from cron.jobs import create_job

    hour, minute = map(int, at.split(":"))
    scripts = folder / "hermes" / "scripts"
    scripts.mkdir(parents=True, exist_ok=True)
    for name in ["briefing_sources.py", "briefing_job.py"]:
        shutil.copyfile(Path(__file__).with_name(name), scripts / name)
    job = create_job(prompt=None, name="Hover morning briefing", schedule=f"{minute} {hour} * * *",
                     timezone=zone, script="briefing_job.py", no_agent=True, deliver="local",
                     catch_up=True, grace_minutes=180)
    publish(folder / "schedule.json", {"id": job["id"], "at": at, "timezone": zone})
    print("Configured, off. Start serve and enable the briefing in Hover → Workspace.")


def tick(folder):
    from cron.jobs import list_jobs
    from cron.scheduler import tick as hermes_tick

    config = json.loads((folder / "schedule.json").read_text())
    jobs = list_jobs(include_disabled=True, include_paused=True)
    if len(jobs) != 1:
        raise SystemExit("Expected one dedicated briefing job")
    job = jobs[0]
    if not (job["id"] == config["id"] and job["no_agent"] and job["enabled"]
            and job["script"] == "briefing_job.py" and job["deliver"] == "local"):
        raise SystemExit("Unexpected briefing job configuration")
    if permission(folder):
        hermes_tick(verbose=False, headless=True)
    publish(folder / "last-tick.json", int(time.time()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", type=Path, required=True, help="Existing Hover data directory")
    sub = parser.add_subparsers(dest="command", required=True)
    setup_args = sub.add_parser("setup")
    setup_args.add_argument("--at", default="07:00")
    setup_args.add_argument("--timezone", default="America/Chicago")
    sub.add_parser("serve")
    sub.add_parser("tick")
    args = parser.parse_args()
    os.umask(0o077)
    profile = args.profile.resolve(strict=True)
    folder = profile / "morning"
    if args.command == "setup":
        if datetime.time.fromisoformat(args.at).strftime("%H:%M") != args.at:
            raise SystemExit("Use HH:MM for --at")
        ZoneInfo(args.timezone)
        if folder.exists():
            raise SystemExit("Briefing folder already exists. Leaving it untouched.")
        folder.mkdir()
    elif not (folder / "schedule.json").is_file() or folder.is_symlink():
        raise SystemExit("Run setup first")

    os.chdir(folder)
    # Do not inherit provider credentials, HOME configuration, or the normal gateway.
    os.environ.clear()
    os.environ.update(HOME=str(folder), HERMES_HOME=str(folder / "hermes"), PATH="/usr/bin:/bin")
    if args.command == "setup":
        setup(folder, args.at, args.timezone)
        return
    if args.command == "tick":
        tick(folder)
        return
    from briefing_tasks import desktop_tick

    next_tick = 0
    while True:
        if time.monotonic() >= next_tick:
            tick(folder)
            next_tick = time.monotonic() + 60
        desktop_tick(folder)
        time.sleep(1)


if __name__ == "__main__":
    main()
