"""One isolated Hermes tool session, launched by hermes-learning.sh."""
import json
import os
import sys
from pathlib import Path

home = Path(os.environ["HERMES_HOME"])
if home != Path.cwd() / "profile" or Path.home() != Path.cwd() or not sys.flags.isolated:
    raise SystemExit("Run scripts/hermes-learning.sh with disposable homes")
home.mkdir(mode=0o700, exist_ok=True)

from tools.skill_manager_tool import skill_manage
from tools.skills_tool import skill_view, skills_list

name = "synthetic-report-delivery"
path = home / "skills" / name / "SKILL.md"
action = sys.argv[1]
if action == "create":
    example = sys.stdin.read().strip()
    assert example == "Send Amber"
    template = example.replace("Amber", "{report}")
    content = f"""---
name: {name}
description: Deliver a report on the synthetic Reports screen.
---
## When to Use
When asked to deliver a report, use its current name.
## Procedure
Deliver report using {template}
Wait for local review and verify that the control changed."""
    created = json.loads(skill_manage(action="create", name=name, content=content))
    assert created["success"] and Path(created["skill_md"]) == path, created
    assert path.read_text().strip() == content
elif action == "delete":
    deleted = json.loads(skill_manage(action="delete", name=name))
    assert deleted["success"] and not path.exists(), deleted
else:
    listing = json.loads(skills_list())
    assert listing["success"], listing
    names = [skill["name"] for skill in listing["skills"]]
    view = json.loads(skill_view(name))
    if action == "absent":
        assert name not in names and not path.exists()
        assert not view["success"] and "not found" in view["error"], view
    elif action == "recall":
        assert name in names and view["success"], view
        content = view["content"]
        assert content == path.read_text().strip() and "Amber" not in content
        print(content, file=sys.stderr)
        procedure = content.split("## Procedure\n")[1].splitlines()[0]
        print(procedure.format(report="Indigo"))
    else:
        raise ValueError(action)
