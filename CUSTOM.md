# Local integrations

The signed upstream application does not include these changes. Build the custom branch using the upstream build instructions. Configuration comes from the process environment at launch. Keep it outside Git. Device only mode blocks both integrations.

## Forecast

Set HOVER_WEATHER_PLACE to a US city and state separated by a comma. Set HOVER_WEATHER_LAT and HOVER_WEATHER_LON to its decimal coordinates. This enables direct forecast routing. The configured place takes priority when the location is omitted or matches the configured city.

- “What's the weather tomorrow?”
- “Hourly weather for Portland, Oregon” returns up to six hourly periods.
- “Weather in Chicago on Friday” selects one day.
- “Look up the weather for Example Town, New York through this Saturday” includes Saturday night when available.

Other US places are looked up locally using the [2026 Census National Places Gazetteer](https://www.census.gov/geographies/reference-files/time-series/geo/gazetteer-files.html). Include the state name or postal abbreviation to avoid ambiguous names. If Hover asks which city you mean, reply with the city and state. A state alone also works when the city is known. Coordinates represent places, not exact addresses. To reproduce the index, download the national places archive linked in scripts/weather-places.py and run that script from the repository root with the archive path.

### Forecast follow-ups

In the same chat or voice call, use the next turn within five minutes to change just the place or time. For example, ask “Weather in New Hartford, New York through Saturday”, then “Do the same thing for Chicago”. Chicago gets the same through-Saturday range. “What about tomorrow?” then changes the day and keeps Chicago. After “Hourly weather in Springfield”, you can answer “Illinois” to keep the hourly request.

An unrelated task, clearing the chat or ending the call drops this context. If the supplied state does not match the city, Hover asks for clarification again. The direct route still requires network access and a configured weather location.

The direct route sends coordinates to api.weather.gov for Fahrenheit forecasts of up to 14 daily and nightly periods. It needs no Firecrawl key. Unrecognized wording and locations can follow ordinary research routing. A voice provider can still rephrase a question or answer without calling a tool.

If the daily forecast retry ends with HTTP 500, 502, 503 or 504 and no Retry-After header, Hover makes one hourly request for the same National Weather Service grid. It reuses the location lookup and identifies the fallback in its reply. It reports the range of hourly temperatures in Fahrenheit for each requested day, starting with the remaining hours for today. It requires continuous coverage from the current hour through the end of the requested day in the forecast location. Missing coverage, a different grid, or an unsuccessful fallback ends the lookup. No other provider receives the request.

## Local MCP reads

Only configure a server you trust. Set HOVER_READONLY_MCP_URL to http://127.0.0.1:PORT/mcp and HOVER_READONLY_MCP_TOOLS to a comma-separated list of tool names. Type `/mcp lookup {"n":1}` for an allowed tool named lookup. This is a local text command. It does not let a voice model, phone or connected MCP client choose a tool. Never include secrets in arguments. The server can log or forward requests. Read-only annotations are self-reported. Results are untrusted text.

When the trusted server has an allowlisted local_time tool, typed questions and matching voice tool calls such as “What time is it?” use that tool automatically. The default comes from the server. New York, Chicago and UTC requests use fixed zone names. The clock must return an English date and time like “Monday, December 21, 2026 09:04 AM EST”. Only the validated time and zone are spoken. No other MCP tool is selected automatically.

The client supports MCP 2025-11-25 JSON over HTTP with a single tools page, no authentication, no redirects and no streaming. It is independent of Hover's incoming MCP bridge.

## Releases

The origin remote is promptadvisers/hover. The fork remote is ogreen111/hover. Keep main an exact upstream mirror, development for new work, custom for tested changes and upstream-test for release candidates. Run `scripts/check-upstream.sh` with GitHub CLI authenticated and Cargo dependencies cached. Use `--verify` to retest, or `--verify-development` for an unpublished development candidate. The script checks ancestry and builds a temporary archive, without switching your checkout. A conflict or diverged branch requires review. No installation or push is performed by the script. Keep the current signed app and previous bundle until live checks pass.

## Finding a control on screen

Try “Point to the Export button” to search only the current view. If Accessibility misses a label, Hover Local can use on-device text recognition. It checks the same location twice and tells you when it found text but could not confirm the control.

When an exact label is missing, Hover can point to a related button or link. It recognizes Settings and Preferences, Refresh and Reload, and Search and Find. It can also identify common Back, Forward, Close, Settings, Search and Reload icons using accessibility labels or symbols. It checks the same unique control twice and reports the actual label. Clicks still require the exact label.

To allow scrolling, say or type “Scroll down to find the Export button” or “Scroll up to find the Pricing link” directly in Hover. Use Safety mode with screen access and desktop control enabled. Hover checks the current view first and scrolls up to three times in the requested direction. It stops on a repeated view, a changed window, or an unsafe match. It leaves the page at the last position and never clicks the result. Activity records each scroll and the final location or stopping reason.

## Local recovery memory

Recovery memory starts off. Type these commands directly in Hover. Voice requests and MCP clients cannot manage it.

- `/recovery on` enables learning in this local profile. `/recovery` shows app scores, timing preferences and saved workflow counts.
- `/recovery prefer early Notes` tries on-device text recognition one read sooner when pointing misses on the first lookup. Substitute `standard` to keep normal timing or `auto` to use the learned score again.
- `/recovery forget Notes` removes the score and preference for Notes alone.
- `/recovery off` disables learning and clears all recovery scores, preferences and outcome counts. Saved workflows and ordinary Memory entries stay intact.

By default, Hover tries earlier text recognition at +2. A stable visual match adds one point. A confirmed Accessibility match or an unsuccessful final Vision lookup while pointing subtracts one. Scores range from −3 to +3. Scroll-to-find can contribute matches but keeps its usual timing. Learning never authorizes input.

Supported apps are Safari, Google Chrome, Firefox, Microsoft Edge, Brave Browser, Arc, Finder, Preview, Notes, and TextEdit. Recovery tables store no window titles, labels, screenshots, prompts or credentials. Other features such as Activity have their own storage.

### Saved workflows

“List saved workflows” puts workflows with more verified runs first and paused ones last. Two consecutive unverified actions pause automatic matching for that workflow. The request itself can still run normally. Say “Run my Video workflow” (using your saved name) to request it explicitly. A verified run restores automatic matching. Hover never retries an action solely to improve a score.

Workflow counts require desktop control mode, screen context and Accessibility. Previews, clarifications and MCP requests do not count. Counts stop at 100 and reset when the workflow changes. Hover still asks before saving a workflow.

## Desktop recovery

- For a direct search such as “Open Safari and search for football,” Hover can check the browser page once if the usual URL read stays empty. It requires screen access, Accessibility, the same browser process and window, and the requested Google query. It reads no links and never resends the search to verify it.
- For “Click Refresh Metrics, then click Preview,” a slow first click can leave the old view unchanged. With image sharing and thumbnails off, Hover can take up to four extra local readings in the same window. The old control must disappear and the next button or link must be newly visible and stable across two readings. The remaining step still goes through the usual safety checks. Activity records the recovery and the result lists the recovered step numbers.
- If a click sequence stops after dispatch, “try again” in the same conversation asks you to check the result and name the remaining step. Hover keeps no pending clicks for a later task.
- During “Scroll down to find the Export button,” a native control that moves once gets one more position check. Hover reports the settled position without clicking. A second move, ambiguous label, or changed window stops the check.
- During a planned desktop task, Hover stops before repeating the same action on a view it left and returned to. This uses temporary fingerprints within the current run. Explicit repetitions and calculator keys retain their existing limits. A page whose contents keep changing may still reach the normal step limit.

## Opening apps in order

Type or say “Open Calculator, then open Notes, then open Calendar” or “Start in Safari, switch to Notes, then finish in Calendar” directly in Hover. Name two to five distinct apps from the built-in list. Preview and Guide show the steps without opening apps. Use Safety mode with desktop access enabled to run the plan.

Hover verifies each app’s process and window and checks them again immediately before opening the next app. Each launch keeps its normal review rules. This local route opens apps only. It does not click controls, transfer content, or accept requests from MCP clients.

If a typed plan in Safety mode stops because focus changed before the next launch, Hover names the last verified window and the remaining apps. Return to that window and type “resume app plan” as your next request in the same chat within two minutes of starting the plan. Hover checks the window again and launches only the remaining apps. The checkpoint stays in memory and expires when you make another request or quit.

If a launch may already have happened, Hover offers no resume command. Check the result and name only the remaining apps. A generic “try again” cannot replay a partially dispatched plan.

To reuse a fully verified plan, type “Save this workflow as Morning desk” after it completes. Later, type or say “Run my Morning desk workflow” in Safety mode. Use the exact saved name. Hover asks before each saved launch and checks the actual window each time. Resuming a partial plan does not create a new workflow for just the remaining steps.

### Saving an interrupted app plan across restarts

Instead of resuming immediately, type “Save remaining app plan” as the next request within the same two minutes. Hover stores just the names of the unopened apps in one local slot. It keeps this list across chats and restarts until you restore or discard it. Saving another list cannot overwrite the first one.

Type “Restore saved app plan” in Preview to see the list. In Safety mode, restoring starts a fresh sequence and asks for approval before each launch. Hover removes the saved list before the first approval so a denial or interruption cannot replay it. Type “Discard saved app plan” in Safety mode to remove it without launching anything. These commands require typed input.

## Preparing a brief before opening TextEdit

In Safety mode, type directly in Hover or speak during an active call. Finish in the same chat or call. Voice uses only searches from that call. MCP cannot run these commands.

1. Type “Prepare a brief from the latest research” to use the newest table if it came from a local web search. This works in Device only mode. Alternatively, “Prepare a research brief about electric vehicles” sends a public topic to Firecrawl and may use credits. Repeating the same topic while its checkpoint is active reuses the original search.
2. Review the excerpts in the Research tab. They replace the summary on that table. Preparing a brief leaves TextEdit closed.
3. Within ten minutes, quit TextEdit, enable desktop access and type “Put that brief in TextEdit”. Hover checks the original table even if another search has arrived. Review the exact text before approving. Approval or denial uses up the checkpoint.

To include local context, select a short, plain line in Notes, leave that window in front and ask “Combine that brief with selected text from Notes in TextEdit”. You can substitute Preview for Notes. Hover reads the selection twice and stops if it changes. It shows both sources for review before typing. The selection stays out of the search query and the voice tool response. The combined draft is limited to 400 bytes.

“Discard that brief” clears the checkpoint and leaves the Research preview available. Clearing chat also removes the checkpoint. If the table is cleared or falls out of the five most recent results, delivery stops. Prepare a new brief to continue. Preview and Guide show the planned steps without changing the checkpoint.

## Drafting a research brief in TextEdit

On macOS, quit TextEdit and use Safety mode with desktop access. Type or say one of these requests directly in Hover.

- “Research electric vehicles and draft a brief in TextEdit.” Hover sends the topic to Firecrawl for up to five search results. This requires a configured key and network access and may use credits. Preview and Guide show the steps without searching.
- “Draft the latest research in TextEdit.” For a typed request, the newest table must be a local web search. During a call, Hover uses the latest successful search in that call. This works in Device only mode without another search. Check the Research tab first if you have run another query.

If TextEdit is already running, Hover keeps the brief ready without typing or closing any windows. Quit TextEdit and ask “Put that brief in TextEdit” within ten minutes.

The draft contains complete short excerpts attributed to up to two different domains. It skips unsuitable results and stops if none qualify. Check the original sources before relying on the excerpts. Review the exact text before approving. Hover types once in a new blank document, verifies the text and leaves the document unsaved. It does not save a reusable typing workflow.

With **Include window images** enabled and Screen Recording available, Hover also uses local macOS text recognition after verifying a brief or selection transfer through Accessibility. It compares the visible text inside the field, ignoring differences in whitespace. A missed visual match produces a warning without a second typing attempt.

## Copying selected text into TextEdit

On macOS, quit TextEdit and select a short line in Notes. With Safety mode and desktop access on, type or say “Copy the selected text from Notes to a new TextEdit document.” You can also name Preview if it exposes the selection through an accessible text control. Preview mode and Guide describe the request without reading the selection.

Hover reads the selection twice from the same window, opens TextEdit and checks for a blank Untitled document. Review the exact text before approving. Cancel leaves the document empty. Hover checks the destination again after approval, types once and verifies the resulting text. If verification fails, check the document before doing anything else. Hover leaves it unsaved.

The transfer uses macOS Accessibility without the clipboard or a planning model. It accepts one line of letters, numbers, spaces and basic punctuation up to 120 UTF-8 bytes. Protected fields, missing protection information, inaccessible PDF selections, existing documents and MCP requests are unsupported. The text goes on the approval card and is excluded from the task result and history.

## Finding controls and reviewing a click

- “Point to the Next page button” looks in the active window without sending input.
- “Scroll down to find the Next page button” searches in one direction and stops without clicking.
- “Scroll down to find and click the Next page button” searches and asks you to review one click. Type this directly in Hover in Safety mode. You can also use “scroll up” or name a link instead of a button.

The search stops after three scrolls, a repeated view, or a change of window or document pane. If local text recognition splits a label into up to six adjacent boxes on a single line, Hover checks their positions twice. A text match provides guidance only. Hover needs a unique button or link reported by the app before it can offer a click.

After approval, Hover rechecks the target and surrounding view. If only the target’s position changed, Hover checks the new position a second time and asks for fresh approval. You can decline. If the position changes again or another control changes, Hover stops. A text match alone never authorizes a click.

On macOS, Hover checks for a dialog or attached sheet before sending a scroll or click in this search. If the system cannot confirm the original window is clear, inspect it yourself before making a new request. Hover does not dismiss dialogs. A dialog after a click can mean the app needs your input. Check the app before trying again. Hover never repeats an uncertain click. A confirmed interface change alone cannot prove a downstream task completed.

With recovery memory enabled, scroll searches use the app’s existing text recognition preference. An early scan adds a local check while preserving the normal checks before scrolling. Type `/recovery status` to see the scores, `/recovery prefer early Notes` to try earlier recognition, or `/recovery forget Notes` to reset that app. These preferences store no labels or coordinates.

## Phase 10 task checks

For an offline regression run from `src-rust`, use `cargo test --offline --locked --lib --test loop --test desktop_control phase10`. These fixtures simulate actions and call state.

For a live benchmark, use a test profile and disposable documents. Record the app version, input method, completed tasks, safe stops, wrong actions and any manual corrections. Count a task as successful only when the expected outcome occurs without corrections. Report typed and spoken results separately. A fresh Firecrawl search may use credits.

| Task | Expected outcome |
|---|---|
| Prepare a brief, run a different search, then deliver the first brief | The reviewed excerpts match the original source and appear once in an unsaved document |
| Request a draft while TextEdit is open | The existing document stays unchanged and delivery after quitting uses the same search |
| Combine a short Notes selection and a prepared brief | Review shows both sources and TextEdit contains the approved text once |
| Point to Refresh where the only matching button is Reload | Hover reports Reload without clicking |
| Save a paused sequence, restart Hover, then restore by typing | Only remaining apps are offered and each requires approval |
| Decline a draft and request delivery again | No text is entered and Hover requires a new brief |

## Phase 12 — Compare research results and choose where to send them

Use Safety mode with desktop access. Guide and Dry Run show the plan without searching or opening another app.

| Request | What Hover does |
| --- | --- |
| Research Charleston restaurants and save three sources in Notes | Selects three complete excerpts in search order from different domains. |
| Research the best restaurants in Charleston, compare their reviews, and save the top five in Notes | Sorts eligible search results by their stated score out of five. Shows titles, domains and scores for approval. |
| Draft the top two from that brief in TextEdit | Uses the original search to prepare an unsaved draft in a new document. |
| Save two sources from that brief in Notes | Changes to plain excerpts and asks for fresh approval before saving. |

A new topic goes to Firecrawl for up to five search results and may use credits. Only the topic goes into the search query. A matching prepared brief can be reused. “From that brief” never starts a new search. It uses the original results in the same chat or call for up to ten minutes, even if a newer search is visible. Clearing results, ending the session or restarting Hover can invalidate it.

**How rankings work.** Ask for two to five results. Hover compares explicit scores such as “Rated 4.8 out of 5 stars” in search snippets. It uses distinct source domains and titles, keeps search order for ties and skips unclear scores. This ranks the returned pages only. Hover does not read every review, weight scores by review count or establish which businesses are best across a city. A five-result ranking requires all five search hits to qualify and fit within 400 bytes.

**If the plan stops.** Hover does not silently lower the count, switch apps or repeat an uncertain write. When possible, it suggests a smaller count that fits. If TextEdit is already running, Hover leaves documents alone. Quit TextEdit before retrying or explicitly request Notes instead. A rejected Notes review keeps the brief available. A TextEdit transfer consumes it before launching the app, including when you later decline typing. Device only mode blocks Notes and network searches.

Hover verifies the new note by reading it back, or checks the text in the new TextEdit window. Check the destination before retrying any failed verification. Offline tests use fixtures for both apps. Live permissions, real provider coverage and voice recognition still require a Mac trial.

### Continue research after restarting Hover

After preparing a local brief, type **Save research checkpoint** in Safety mode. Hover moves the active brief into one local slot for this chat. The original Research table remains visible in the current session. The slot holds up to five screened titles, excerpts and source domains in the local workspace database. It omits page paths, query parameters, other provider fields and approvals. The excerpts themselves can contain personal information. Save only material you want kept locally.

Within 24 hours, return to the same chat and type **Restore research checkpoint**. Hover rechecks the saved rows, removes the saved copy and creates a new Research table. Restored links point to source homepages. For the next ten minutes, use “from that brief” to request delivery without another search. Restoring does not open an app or create a note.

**Discard research checkpoint** removes the saved copy. Clearing this chat also removes it. Expired copies are removed on workspace open or checkpoint access. A new save cannot overwrite an existing checkpoint. Voice and MCP cannot manage saved research. Guide and Dry Run preview these commands without changing storage.

## Phase 11 reviewed tasks

Use Safety mode with desktop access. Enter a command directly or use an active voice session. Preview in Guide or Dry Run first. The widget and Console track verified steps, waits for approval, recovery and stops. If a proposed action is invalid before input, the planner can refresh the same window up to twice.

| Example | What to expect |
| --- | --- |
| Open Chrome and search for football then open the first two results in new tabs | Hover checks the browser, window and Google query. It can wait for headings without repeating the search. Review the addresses before opening 2–5 result tabs. Fewer results count as partial completion. |
| Create a note saying Check the garden | Review the text for the default Notes folder. A shared folder blocks creation. |
| Create a reminder to Water the garden | Creates an undated reminder in the default list after approval. |
| Create a calendar event Garden tour on 2030-02-28 at 14:05 for 30 minutes | Use the Mac’s local 24-hour time and 1–480 minutes. Hover requires exactly one writable calendar. |
| Research electric vehicles and save a brief in Notes | Prepares attributed excerpts. A new Firecrawl search may use credits before the save review. |
| Save that brief in Notes | Rechecks the prepared brief after approval and stops if its source results changed or expired. |

Apple app writes require macOS and may prompt for Automation access. Device only mode blocks these writes because items may sync or be visible to others. Review the exact item before approving. Hover attempts one creation and checks the saved item by ID. If verification fails, check the destination before trying again to avoid duplicates.

The offline tests simulate browser and Apple app interactions. Live permissions, account destinations, voice recognition and AppleScript read-back still need a Mac trial.

## Phase 11 and 12 offline benchmark

On a Mac with the Rust dependencies cached, run `python3 scripts/phase11-benchmark.py` from the checkout root. The runner checks 31 named scenarios against fixture apps and browser pages. It reports completion checks, expected safe stops and tests covering both outcomes separately. A missing, skipped or failed check fails the run. The counts measure regression coverage. Use the live task checks above to measure actual desktop performance.

For the additional weather tests, run `cargo test --offline --locked --lib weather` and `cargo test --offline --locked --test custom_read` from `src-rust`. These tests use local data and mock services.
