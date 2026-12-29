"""Exercise real Hermes in fresh processes with an offline fixture and temporary home."""
import json
import os
import time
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
    source.write_text(code[:code.index("def _fetch(topic)")] + '''
def _fetch(topic):
    from pathlib import Path
    with Path(__file__).with_name("calls").open("a") as f:
        f.write("x")
    import os, time
    here = Path(__file__).parent
    if (here / "block").exists():
        (here / (topic + ".pid")).write_text(str(os.getpid()))
        time.sleep(30)
    return (here / topic).read_bytes()

''' + code[code.index("def _plain("):])
    calls = source.with_name("calls")
    for topic in ("World", "Technology"):
        source.with_name(topic).write_text(
            f"<rss><channel><item><title>{topic}</title><description>{topic} detail</description>"
            f"<link>https://www.bbc.com/news/{topic}</link></item></channel></rss>")
    marker = folder / "enabled"
    draft = folder / "draft.json"

    def trigger():
        run("-c", f"from cron.jobs import trigger_job; assert trigger_job({job_id!r})")
        companion("tick")

    trigger()
    assert not draft.exists() and not calls.exists()
    marker.write_text("first")
    companion("tick")
    data = json.loads(draft.read_text())
    assert not data["missing"]
    assert [row["topic"] for row in data["news"]] == ["World", "Technology"]
    for row in data["news"]:
        assert row["url"].endswith("/" + row["topic"])
        assert row["summary"] == row["topic"] + " detail"
    saved = draft.stat().st_mtime_ns
    trigger()
    assert draft.stat().st_mtime_ns == saved and calls.read_text() == "xx"
    draft.unlink()
    source.with_name("World").unlink()
    trigger()
    partial = json.loads(draft.read_text())
    assert partial["missing"] == ["World"] and partial["news"] == data["news"][1:]
    marker.unlink()
    draft.unlink()
    trigger()
    assert not draft.exists() and calls.read_text() == "xxxx"

    source.with_name("block").touch()
    marker.write_text("second")
    pidfiles = [source.with_name(topic + ".pid") for topic in ("World", "Technology")]
    with subprocess.Popen([sys.executable, "-B", str(script), "--profile", str(profile), "tick"],
                          cwd=profile, env=env) as tick:
        try:
            deadline = time.monotonic() + 12
            while not all(path.exists() and path.stat().st_size for path in pidfiles):
                assert time.monotonic() < deadline and tick.poll() is None
                time.sleep(0.05)
        finally:
            marker.unlink()
        assert tick.wait(timeout=6) == 0
    for path in pidfiles:
        try:
            os.kill(int(path.read_text()), 0)
        except ProcessLookupError:
            continue
        raise AssertionError("Research worker survived cancellation")
    assert not draft.exists() and calls.read_text() == "xxxxxx"
    print("Passed Hermes briefing setup, restart, duplicate suppression, partial research, disable and two-worker cancellation.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as root:
        check(Path(root).resolve())
