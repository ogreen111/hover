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

Compare a Hermes-generated skill with a [saved Hover workflow](../README.md#saved-workflows) for the same task. After restarting, repeat it with different inputs. Check that the user can inspect and remove the skill and that another profile cannot recall it.

Keep the integration only where it saves repeated instructions without duplicating saved workflows or carrying approvals forward.

## Phase 23 — Schedule a morning briefing

Prepare a daily draft from sample calendar entries and public news. Verify that a restart produces no duplicate briefing, a missed source is reported, and disabling the schedule prevents future runs. Leave desktop actions pending for local review.

## Phase 24 — Delegate independent research

Have two agents research separate topics for one briefing. Verify that the combined report preserves sources, identifies partial failures and stops both tasks when cancelled.

## Phase 25 — Add remote requests and notifications

Pilot one messaging channel with an authorized account. Verify that an unknown sender cannot start a task, results return only to the requesting account and remote replies cannot grant desktop approval.

## Phase 26 — Manage background work in Hover

Show running jobs, pending approvals, results and failures in Hover. Test starting a briefing by voice, checking progress by text and cancelling from the interface. Disconnect Hermes and verify that ordinary Hover requests still work.
