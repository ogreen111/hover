"""Exercise real Hermes in fresh processes with an offline fixture and temporary home."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

script = Path(__file__).resolve().with_name("hermes-briefing.py")


def check(profile):
    folder = profile / "morning"
    home = folder / "hermes"
    env = dict(HOME=str(folder), HERMES_HOME=str(home), PATH="/usr/bin:/bin")

    def run(*args):
        subprocess.run([sys.executable, "-B", *args], cwd=profile, env=env, check=True, timeout=60)

    def companion(command):
        run(str(script), "--profile", str(profile), command)

    (profile / "settings.json").write_text('{"local_only":false}')
    companion("setup")
    job_id = json.loads((folder / "schedule.json").read_text())["id"]
    source = home / "scripts" / "briefing_sources.py"
    # Replace the network implementation in this disposable copy before enabling.
    code = source.read_text()
    source.write_text(code[:code.index("def _fetch()")] + '''
def _fetch():
    from pathlib import Path
    with Path(__file__).with_name("calls").open("a") as f:
        f.write("x")
    return Path(__file__).with_name("feed").read_bytes()

''' + code[code.index("def _news("):])
    calls = source.with_name("calls")
    feed = source.with_name("feed")
    feed.write_bytes(b"<rss><channel><item><title>Fixture</title><link>https://www.bbc.com/news/test</link></item></channel></rss>")
    marker = folder / "enabled"
    draft = folder / "draft.json"

    def trigger():
        run("-c", f"from cron.jobs import trigger_job; assert trigger_job({job_id!r})")
        companion("tick")

    trigger()
    assert not draft.exists() and not calls.exists()
    marker.write_text("first")
    companion("tick")
    assert json.loads(draft.read_text())["news"][0]["title"].endswith("Fixture")
    saved = draft.stat().st_mtime_ns
    trigger()
    assert draft.stat().st_mtime_ns == saved and calls.read_text() == "x"
    draft.unlink()
    feed.unlink()
    trigger()
    assert json.loads(draft.read_text())["missing"] == ["news"]
    marker.unlink()
    draft.unlink()
    trigger()
    assert not draft.exists() and calls.read_text() == "xx"
    print("Passed Hermes briefing setup, restart, duplicate suppression, missing news and disable.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as root:
        check(Path(root).resolve())
