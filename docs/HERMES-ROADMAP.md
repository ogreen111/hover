# Hover roadmap for optional Hermes integration

**Phases 21–27** follow [Phase 20 subscription-first answers](../CUSTOM.md#phase-20-subscription-first-answers). Review each phase before starting the next. Hover must remain usable with Hermes disabled or offline.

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

The Phase 25 [Telegram listener](../scripts/briefing_telegram.py) accepts exactly `/briefing` in a private chat. The sender and chat must both match the one numeric user ID supplied at launch. A request runs the Phase 24 World and Technology workers and returns one plain-text notification to that account with BBC headlines and source links. Missing topics are named. There is no desktop command, approval, calendar, model, saved draft or scheduled delivery path.

### Run a private pilot

1. Use one dedicated bot on one Mac. Create it through [BotFather](https://t.me/BotFather) and keep its token private. Use your own verified numeric Telegram user ID, separate from the bot ID. Avoid sharing a bot with another listener, webhook or Hermes gateway. Starting the listener discards the bot’s queued messages using the [Telegram polling offset](https://core.telegram.org/bots/api#getupdates).
2. Use the Phase 23 Python environment, an existing briefing profile and this checkout’s scripts. The daily schedule can stay off. From the repository root, replace the example ID and check the profile path.

```sh
profile="${HOVER_DATA_DIR:-$HOME/Library/Application Support/ReflexDesk}"
python="$HOME/.local/share/hover-briefing/venv/bin/python"
"$python" -B scripts/briefing_telegram.py --profile "$profile" --account 123456789
```

3. Enter the bot token only at the hidden terminal prompt. The listener keeps it in memory. Wait for **Ready**, then send a new `/briefing` directly to the bot. Telegram carries both the command and public results. The bot requests protected content and disables link previews.
4. Press Control-C to stop. The foreground listener operates independently of the daily switch and exits when it detects Device only. A request already transmitted cannot be recalled. Phase 26 retries temporary polling failures. It never retries an uncertain send. Restart and send a fresh command.

The listener ignores unknown users, groups, stale messages older than 90 seconds, forwarded or edited messages, replies and arbitrary text. Requests run one at a time. Closing Hover leaves this terminal process running. No login service is installed.

### Verify without a token

Run `"$python" -B -m unittest discover -s scripts -p 'test_briefing*.py'`. The suite exercises the CLI with simulated Telegram responses, real worker processes and fixture stories. It verifies sender and destination checks, rejected approvals, duplicate suppression, Device only cancellation, source filtering, size limits and partial results. A real Telegram phone round trip requires separate activation.

## Phase 26 — Manage background work in Hover

**Workspace → Background tasks** shows one-time desktop briefings, scheduled runs and private Telegram tasks. The panel refreshes while open and indicates when Hover has a local approval pending. Review that approval on the desktop. Task status and cancellation never approve actions.

### Desktop briefing

Run the Phase 23 companion with `serve`. This also handles one-time requests when the daily schedule is off. For an existing installation, stop the companion and listener before replacing their scripts. Update `briefing_job.py` and `briefing_sources.py` together in the dedicated Hermes scripts folder as in Phase 24. In the companion directory keep the matching versions of `hermes-briefing.py`, `briefing_job.py`, `briefing_sources.py`, `briefing_message.py`, `briefing_tasks.py`, `briefing_telegram.py` and `briefing_startup.py`. No new Python dependencies are needed.

1. Say or type “Start a briefing” in Hover, or choose **Run news briefing**. This requests public BBC news and requires network access. Guide and preview modes cannot start a briefing.
2. Ask “Briefing status” or open Workspace. One-time public results appear in the task list. Scheduled drafts stay in the morning panel.
3. Choose **Cancel** on the desired job or say “Cancel my briefing” for an active one-time desktop briefing. A cancellation cannot recall a message already sent. A queued request expires after 45 seconds. After 30 seconds without a companion heartbeat Hover stops accepting new one-time requests.

### Telegram commands and delivery

The Phase 25 private sender restrictions still apply. Each request gets a start notification and a final response. One task runs at a time per listener.

| Send privately | Expected response |
| --- | --- |
| `/briefing` | BBC headlines from World and Technology |
| `/research solar power` | Up to three English Wikipedia search excerpts with article links |
| `/weather New Hartford, New York` | Current local temperature and wind from Open-Meteo |
| `/status` | Whether this listener has an active task |
| `/cancel` | Request cancellation of the active Telegram task |

In Phase 26, use a full state or country name after the comma to disambiguate a city. Otherwise the first geocoding match is used. Check the place name in the reply. Telegram receives commands and replies. Wikipedia receives the research query and Open-Meteo receives the city and coordinates. Avoid sensitive queries. Switching to Device only prevents new requests and suppresses results when detected. In-flight network requests can finish.

The local task directory retains up to 30 recent records including one-time desktop news. Telegram records contain task type, time, origin, random identifier, state and final delivery status. They omit account IDs, queries and replies. Sent means Telegram accepted the response. Failed delivery may indicate a lost acknowledgement. Transient polling failures retry after 1, 2, 4, 8, 16 and then 30 seconds until recovery. A restart discards pending updates.

[Optional login startup](BRIEFING-STARTUP.md) applies to the Telegram listener on one Mac. The Hermes desktop companion still needs its own foreground process. Use the Phase 23 offline tests to check worker cancellation, simulated account isolation, connection resets and login setup. The startup tests use simulated launchctl and Keychain executables. The Rust test `background::tests::local_voice_to_dashboard` injects a transcript without using a microphone.

## Phase 27 — Private conversations and morning delivery

Keep `briefing_conversation.py`, `briefing_delivery.py`, `briefing_ai.py` and `briefing_weather.py` alongside the matching Phase 26 companion files and updated `briefing_telegram.py`. Restart the single listener after upgrading. No new Python packages are needed. Keep the work Mac listener off when using the personal bot. Run the Phase 23 checks above before rollout.

Send fresh messages in the paired private chat. Telegram replies using the Reply button, forwarded messages and group messages are ignored. For examples send `/help`. The listener recognizes a limited set of phrases. Unsupported commands may be ignored.

1. Send “What's the weather in Charleston, SC this weekend?” If several towns match, include the state or country. Forecasts use local dates, Fahrenheit and precipitation probability. On Sunday the weekend covers Sunday only.
2. Send “What about New Hartford, New York?” followed by “Compare weather in both cities and prepare a note”. Use “compare” or “versus” for two places because a single place name can contain “and”. A comparison uses the current temperature or each location’s highest forecast temperature for the period. A partial result identifies the missing location. Try “What about tomorrow?” or “Compare weather in New Hartford, NY and Charleston, SC through Saturday”.
3. Send “Prepare a note” to reuse the last successfully delivered answer. Even “save in Notes” returns a text draft in Telegram. Nothing is saved to Apple Notes. Desktop approvals remain local.
4. Send “Research solar power” for Wikipedia excerpts. For a summary, explicitly send “Ask Claude to research solar power”, `/claude solar power` or `/codex solar power`. The named CLI must be installed and signed in with its subscription. The query goes to Wikipedia and then with public excerpts to the named provider. CLI requests use subscription quota. A failed provider produces an unavailable message. There is no automatic provider switch. Research follow-ups use Wikipedia alone.
5. Use “What's running?” or “Cancel my task” while a task runs. Send `/forget` to clear the last answer and recent locations. Context expires after 15 minutes or a restart. Clearing context does not cancel an active task, remove Telegram history or erase provider records.

### Daily private BBC headlines

Delivery starts off. Use `/daily status`, `/daily on` and `/daily off`. “Send me my morning briefing every day” and “Stop daily briefings” also work. This opt-in follows the configured Hermes time and time zone independently of the desktop daily switch. It sends public World and Technology news only. No calendar, personal files or model requests are included.

The listener must be running, allowed to use the network and idle during the scheduled minute. An empty poll triggers the check. The listener records a claim before starting and makes at most one attempt per local date. Sleep, downtime, a busy listener, cancellation or a lost acknowledgement can result in a missed day. There is no late replay. Turning delivery off suppresses pending results but cannot recall an in-flight send. The private profile file `morning/telegram-delivery.json` holds the numeric account, opt-in and last claimed date. Removing a login agent does not clear this preference. Send `/daily off` before removing it.

### Research retries and diagnostics

Install `briefing_research.py` alongside the matching listener, tasks, job and AI scripts before restarting the listener. A research request retries only the failed stage for timeouts, interrupted connections and recognized temporary service failures. Wikipedia gets up to three attempts with one and two second waits. Claude or Codex gets up to two attempts with a one second wait, reusing the Wikipedia excerpts. A second model attempt can consume subscription quota. Hover never switches providers or resends a Telegram reply after a lost acknowledgement.

Cancellation and Device only stop further attempts. Sign-in issues, rate limits, requests to wait, missing results, invalid responses and safety rejections stop immediately. The final failure reply names the stage, attempt count and a suggested next step. Finished task records under `morning/tasks` include a `research` entry keyed by stage, with attempt counts and the last error category if any. A completed task with a last error recovered on retry. These records omit queries, excerpts, responses, account identifiers and CLI output.
