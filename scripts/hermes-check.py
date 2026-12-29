"""Run only from the isolated Rust integration test."""
import json
import os
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

home = Path(os.environ["HERMES_HOME"])
home.mkdir(mode=0o700)
bridge = json.loads(Path(sys.argv[1]).read_text())
server = {
    "sampling": {"enabled": False},
    "elicitation": {"enabled": False},
    "supports_parallel_tool_calls": True,
    "url": f"http://127.0.0.1:{bridge['port']}/mcp",
    "headers": {"Authorization": "Bearer " + bridge["token"]},
}
(home / "config.yaml").write_text(json.dumps({"mcp_servers": {"hover": server}}))

from tools.mcp import discover_mcp_tools, shutdown_mcp_servers
from tools.registry import registry


def call(tool, **args):
    reply = json.loads(registry.dispatch("mcp__hover__" + tool, args))
    if "error" in reply:
        return reply
    result = reply["result"]
    return json.loads(result) if isinstance(result, str) else result


def check():
    names = discover_mcp_tools()
    assert set(names) == {
        "mcp__hover__status", "mcp__hover__stop", "mcp__hover__run_desktop_task"
    }, names
    status = call("status")
    assert status["state"] == "idle" and status["mode"] == "drive", status
    assert status["desktop"] and status["localReview"] and not status["research"]
    goal = "Click refresh"
    with ThreadPoolExecutor(max_workers=1) as pool:
        for action in ("deny", "cancel", "approve"):
            task = pool.submit(call, "run_desktop_task", goal=goal)
            try:
                while call("status")["state"] != "review":
                    assert not task.done(), task.result()
                    time.sleep(0.05)
                if action == "deny":
                    # Exercise Hover even when Hermes rejects extra fields before dispatch.
                    assert "not a parameter" in call("run_desktop_task", goal=goal, allow=True)["error"]
                    handler = registry.get_entry("mcp__hover__run_desktop_task").handler
                    rejected = json.loads(handler({"goal": goal, "allow": True}))
                    assert "Unsupported tool or arguments" in rejected["error"], rejected
                    assert call("status")["state"] == "review"
                print(action, flush=True)
                assert input() == "continue"
                if action == "cancel":
                    assert call("stop") == {"stopped": True}
            except Exception:
                call("stop")
                raise
            reply = task.result(timeout=15)
            if action == "approve":
                assert reply["steps"] == 1, reply
            else:
                assert "declined or stopped" in reply["error"], reply
            assert call("status")["state"] == "idle"
            print("idle", flush=True)
            assert input() == "continue"


try:
    check()
finally:
    shutdown_mcp_servers()
