# Local integrations

The signed upstream application does not include these changes. Build the custom branch using the upstream build instructions. Configuration comes from the process environment at launch. Keep it outside Git. Device only mode blocks both integrations.

## Forecast

Set HOVER_WEATHER_PLACE to a US city and state separated by a comma. Set HOVER_WEATHER_LAT and HOVER_WEATHER_LON to its decimal coordinates. This enables direct forecast routing. The configured place takes priority when the location is omitted or matches the configured city.

- “What's the weather tomorrow?”
- “Hourly weather for Portland, Oregon” returns up to six hourly periods.
- “Weather in Chicago on Friday” selects one day.
- “Look up the weather for Example Town, New York through this Saturday” includes Saturday night when available.

Other US places are looked up locally using the [2026 Census National Places Gazetteer](https://www.census.gov/geographies/reference-files/time-series/geo/gazetteer-files.html). Include the state name or postal abbreviation to avoid ambiguous names. If asked to clarify, repeat the complete request with the state. Coordinates represent places, not exact addresses. To reproduce the index, download the national places archive linked in scripts/weather-places.py and run that script from the repository root with the archive path.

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

Type or say “Open Calculator, then open Notes, then open Calendar” directly in Hover. Name two to five distinct apps from the built-in list. Preview and Guide show the steps without opening apps. Use Safety mode with desktop access enabled to run the plan.

Hover verifies each app’s process and window and checks them again immediately before opening the next app. Each launch keeps its normal review rules. This local route opens apps only. It does not click controls, transfer content, or accept requests from MCP clients.

If a typed plan in Safety mode stops because focus changed before the next launch, Hover names the last verified window and the remaining apps. Return to that window and type “resume app plan” as your next request in the same chat within two minutes of starting the plan. Hover checks the window again and launches only the remaining apps. The checkpoint stays in memory and expires when you make another request or quit.

If a launch may already have happened, Hover offers no resume command. Check the result and name only the remaining apps. A generic “try again” cannot replay a partially dispatched plan.

To reuse a fully verified plan, type “Save this workflow as Morning desk” after it completes. Later, type or say “Run my Morning desk workflow” in Safety mode. Use the exact saved name. Hover asks before each saved launch and checks the actual window each time. Resuming a partial plan does not create a new workflow for just the remaining steps.

## Drafting a research brief in TextEdit

On macOS, quit TextEdit and use Safety mode with desktop access. Type one of these requests directly in Hover.

- “Research electric vehicles and draft a brief in TextEdit.” Hover sends the topic to Firecrawl for up to five search results. This requires a configured key and network access and may use credits. Preview and Guide show the steps without searching.
- “Draft the latest research in TextEdit.” Hover uses the most recent table only if it came from a local user’s web search. This works in Device only mode without another search. Check the Research tab first if you have run another query.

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
