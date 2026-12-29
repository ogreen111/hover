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

Prepare a daily draft from sample calendar entries and public news. Verify that a restart produces no duplicate briefing, a missed source is reported, and disabling the schedule prevents future runs. Leave desktop actions pending for local review.

## Phase 24 — Delegate independent research

Have two agents research separate topics for one briefing. Verify that the combined report preserves sources, identifies partial failures and stops both tasks when cancelled.

## Phase 25 — Add remote requests and notifications

Pilot one messaging channel with an authorized account. Verify that an unknown sender cannot start a task, results return only to the requesting account and remote replies cannot grant desktop approval.

## Phase 26 — Manage background work in Hover

Show running jobs, pending approvals, results and failures in Hover. Test starting a briefing by voice, checking progress by text and cancelling from the interface. Disconnect Hermes and verify that ordinary Hover requests still work.
