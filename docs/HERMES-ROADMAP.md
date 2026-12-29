# Hover roadmap for optional Hermes integration

**Phases 21–26** follow [Phase 20 subscription-first answers](../CUSTOM.md#phase-20-subscription-first-answers). Review each phase before starting the next. Hover must remain usable with Hermes disabled or offline.

Hover owns voice input, desktop control, local approvals and verification. Evaluate Hermes for background work and reusable skills. Keep personal and business credentials, history and learned skills separate.

## Phase 21 — Test the MCP connection

**Passed with a synthetic desktop.** Run `scripts/hermes-check.sh` from the repository root with Rust, uv, curl and tar. The script downloads [Hermes Agent 1.0.6](https://github.com/NousResearch/hermes-agent/tree/c98e35b56dda6fa0adb2e53a305ca515446567bd) and installs its MCP dependencies in a temporary Python 3.14 environment. Ordinary Hover builds and tests skip this optional check.

The [Rust test](../src-rust/tests/interop/hermes.rs) starts [Hover’s MCP bridge](../INTEGRATIONS.md#client-requests) on loopback with an in-memory Refresh Metrics button and a simulated decision engine. The [client](../scripts/hermes-check.py) uses Hermes discovery and tool dispatch over Streamable HTTP. It runs with an empty temporary home and only the fixture’s short-lived bridge token. Parallel calls let Hermes check status and stop a pending request. Sampling and elicitation are disabled. No model, user credentials or desktop permissions are needed.

- `status` reports idle in Safety mode with local review required. Only status, stop and desktop requests are exposed.
- Hermes rejects an extra `allow` field. Sending it directly through the Hermes MCP handler also produces the expected Hover error `Unsupported tool or arguments`. The original review remains pending.
- Local denial and a separate Hermes `stop` during review each leave the button untouched. Hover returns to idle and rejects the old approval.
- Local approval dispatches exactly one click. Hermes receives one completed step and Hover records `verified` with the reason `Control changed`.

The fixture answers local review cards through Hover’s runtime. This check does not exercise the graphical prompt or physical input.

## Phase 22 — Evaluate memory and learning

**Phase 22B decision — keep [saved Hover workflows](../README.md#saved-workflows) for desktop procedures.** Both paths reused the same instruction with a new report name. Hermes added a second copy of the procedure and a separate profile to manage. This task showed no additional savings that justify a permanent integration.

Run [`scripts/hermes-learning.sh`](../scripts/hermes-learning.sh) from the repository root with the Phase 21 prerequisites. Setup downloads the same pinned Hermes source and installs its Python dependencies. The optional check uses disposable profiles and runs each stage in a fresh process.

1. The [Hover test](../src-rust/tests/hermes_learning.rs) clicks **Send Amber** on an in-memory Reports screen, verifies the change and saves **Report delivery** through the ordinary workflow command. The [Hermes fixture](../scripts/hermes-learning.py) replaces Amber in the observed action with `{report}` and asks `skill_manage` to create the skill.
2. Before deletion, a second home can neither list nor open the skill. In the original home, `skills_list` finds it and `skill_view` prints the stored instructions, which match the file and omit Amber.
3. After restart, Hover loads the saved click and verification step for **Report Indigo**. Separately, the fixture fills in Indigo from the current request using the retrieved skill and passes the goal to Hover as an MCP-origin request with an empty workflow store. Both buttons remain available at the start of each run. Each path selects **Send Indigo** exactly once after local approval and verifies the change.
4. Denial dispatches nothing. Each retry needs fresh review. Hover rejects consumed review identifiers, including the original approval presented during workflow replay. After `skill_manage` deletes the skill, a new process confirms the file, listing and lookup are gone.

The fixture supplies deterministic skill text and planner decisions. This checks persistence, retrieval and local review. It does not measure autonomous model learning, automatic skill selection or time saved. Phase 21 covers MCP transport. Separate homes test ordinary lookup isolation, without establishing an OS security boundary or secure erasure. No live provider, physical desktop or real delivery is involved.

## Phase 23 — Schedule a morning briefing

The optional macOS companion stores one daily Hermes script job in a dedicated home under the selected Hover profile. The script prepares a sample calendar and up to three stories each from BBC World and Technology. Hover displays plain text for local review. No model, calendar account, desktop request, notification or delivery account is involved. To act on a draft, make a separate request in Hover with normal local review.

### Install and check the companion

From the repository root, use a new directory for the pinned Hermes checkout and Python environment. Installation downloads Hermes and its dependencies. The checks use temporary data and an offline feed.

```sh
base="$HOME/.local/share/hover-briefing"
mkdir -p "$base" && mkdir "$base/hermes"
revision=c98e35b56dda6fa0adb2e53a305ca515446567bd
curl -fsSL "https://github.com/NousResearch/hermes-agent/archive/$revision.tar.gz" |
  tar -xz -C "$base/hermes" --strip-components=1
uv venv --python 3.14 "$base/venv"
python="$base/venv/bin/python"
uv pip install --python "$python" -e "$base/hermes"
"$python" -B -m unittest discover -s scripts -p 'test_briefing*.py'
"$python" -B scripts/hermes-briefing-check.py
```

### Run on one Mac

Use the existing data directory for that copy of Hover. Verify the path before setup, especially with a custom build. The example uses the standard macOS default. Run setup once. It refuses to overwrite an existing morning folder.

```sh
profile="${HOVER_DATA_DIR:-$HOME/Library/Application Support/ReflexDesk}"
"$python" -B scripts/hermes-briefing.py --profile "$profile" setup --at 07:00 --timezone America/Chicago
"$python" -B scripts/hermes-briefing.py --profile "$profile" serve
```

The schedule starts off. In **Workspace → Morning briefing**, select **Enable briefing**. The companion checks once per minute. Keep it running and restart the serve command after login. No login service is installed. For one check of due work, replace serve with tick. Refresh in Hover reads local state. A check-in older than three minutes triggers a warning. Closing Hover leaves the separate companion running.

Hermes has a three-hour catch-up window. The latest draft stays in `morning/draft.json`. Concurrent checks and restarts skip a saved date, including partial drafts. Missing or unreadable settings, Device only mode and feed failures leave news marked missing. The companion needs a saved `local_only` value of false to fetch news. It never reads the real calendar. Disabling hides the draft and blocks further dispatch. Disabling also cancels both active workers. A completed request cannot publish using permission from before disable or re-enable. The existing draft stays on disk. Use Control-C to stop the foreground companion.

The [scheduler check](../scripts/hermes-briefing-check.py) forces due times in a temporary Hermes profile across fresh processes. It checks initial opt-out, delivery of a local draft, duplicate suppression, missing news and disable. The browser audit uses a simulated Hover bridge. Neither check exercises live news or an unattended overnight run.

## Phase 24 — Delegate independent research

The scheduled Hermes job starts one independent Python process per topic. Each reads a fixed BBC RSS feed, filters article URLs, removes duplicate links within that topic and returns the first three eligible headlines with publisher descriptions and source links. These workers use no language model or private context. Workspace renders the results as plain text in World and Technology sections. Earlier drafts remain readable under Public news.

The workers share a 15-second deadline. If one fails, times out or has no usable stories, its topic appears under Missing and the other topic survives. Device only stops research and keeps the sample calendar. **Disable briefing** stops both workers, prevents publication and leaves the schedule off. It cannot retract a request already sent.

For an existing Phase 23 installation, disable the briefing and stop the companion before upgrading. Update both `briefing_job.py` and `briefing_sources.py` together in the companion directory and in the selected profile’s `morning/hermes/scripts` directory from this checkout’s `scripts` folder. Keep the existing schedule and draft. Restart the companion and opt in again when ready. The next scheduled date uses both feeds.

Run the Phase 23 checks above. The offline Hermes check verifies source attribution, partial success, restart deduplication and cancellation by blocking both workers, withdrawing permission and checking both process IDs and the absence of a new draft. The unit suite also simulates a stalled topic and a switch to Device only during research.

## Phase 25 — Add remote requests and notifications

Pilot one messaging channel with an authorized account. Verify that an unknown sender cannot start a task, results return only to the requesting account and remote replies cannot grant desktop approval.

## Phase 26 — Manage background work in Hover

Show running jobs, pending approvals, results and failures in Hover. Test starting a briefing by voice, checking progress by text and cancelling from the interface. Disconnect Hermes and verify that ordinary Hover requests still work.
