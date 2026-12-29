# Hover roadmap for optional Hermes integration

**Proposed phases 21–26** follow [Phase 20 subscription-first answers](../CUSTOM.md#phase-20-subscription-first-answers). Review each phase before starting the next. Hover must remain usable with Hermes disabled or offline.

Hover owns voice input, desktop control, local approvals and verification. Evaluate Hermes for background work and reusable skills. Keep personal and business credentials, history and learned skills separate.

## Phase 21 — Test the MCP connection

Connect [Hermes](https://hermesagent.com/docs/user-guide/features/mcp) to [Hover’s MCP bridge](../INTEGRATIONS.md#client-requests) in a test profile. Start with `status`, then request a harmless desktop action in Safety mode. Test approval, denial and cancellation.

Proceed only if Hover verifies the approved result, denied or cancelled requests leave the target unchanged, and Hermes cannot approve its own requests.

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
