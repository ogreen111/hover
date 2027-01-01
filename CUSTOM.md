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

## Phase 13 — Locate controls by position

In Safety mode with screen access, try these requests directly in Hover. Guide and Dry Run show the steps without opening apps or inspecting the window.

| Request | Expected result |
| --- | --- |
| Map the controls in this window | Reports counts by control type by occupied area, omitting control labels and field contents. |
| Point to the Export button in the top right | Highlights one matching button in that area, even if another Export button is elsewhere. |
| Open Notes and point to the New Note button | Opens Notes once using the usual launch checks. Looks for the exact button in the verified window without clicking. The available label may vary by macOS version and language. |

Hover divides the window into thirds horizontally and vertically. It uses the control’s center to choose top left, top center, top right, middle left, center, middle right, bottom left, bottom center or bottom right. It counts fully contained buttons, links, tabs, checkboxes, switches and menu items exposed by accessibility. Custom drawings without accessibility labels may be missing.

Pointing needs two consecutive matching observations. Hover can read a third time if a control is late or moving. It stops on ambiguous matches, a different window, protected content or an incomplete scan. These commands do not grant permission to click, type or scroll.

### Native macOS check

With Accessibility already granted to the test host, run `cd src-rust && cargo test --offline --locked --test desktop_control phase13_native_fixture -- --ignored --nocapture` from the checkout. This opt-in check opens a temporary Cocoa window behind other windows and reads its controls twice. It verifies both Export positions and Preview without clicking. It does not exercise browser automation, voice or screen recognition.

To check local text recognition on macOS, run `cd src-rust && cargo test --offline --locked --test desktop_control phase13_vision_fixture -- --ignored` from the checkout. Apple Vision reads “River Road” twice on a synthetic image at 2× scale. The test simulates a window on a display to the left of the main display. It checks the bottom-right highlight coordinates and verifies that a request without a region stops. It uses no screen capture, live window or model provider.

With Accessibility and Screen Recording already available, run `cd src-rust && cargo test --offline --locked --test desktop_control phase13_live_vision -- --ignored` to check a real test window. Hover reads only that temporary window, matching both its process ID and window ID. The test draws “River Road” twice outside the accessibility tree and checks that two local Vision scans locate the right-hand copy. It also checks that an ambiguous request produces no highlight and that a different process cannot reuse the cached window ID. The test checks highlight coordinates without displaying an overlay, saving screenshots or sending input.

### Check the visible highlight

On macOS, run `./scripts/check-review-window.sh --overlay` from the checkout. This opens only the highlight window under a separate app identity. It uses two synthetic positions on the primary display, checks the outline, step number, position and focus, and waits for automatic dismissal. It also checks that a target outside every display hides the previous highlight. This check neither captures the desktop nor changes the display layout.

To check recognition and highlighting together, run `./scripts/check-review-window.sh --live-overlay` with existing Accessibility and Screen Recording access. The test brings its own temporary window forward and reads only that window. It sends the point event from two matching Vision scans to the staged overlay. Look for the numbered outline around the right-hand “River Road”. The check compares the outline’s center with the detected phrase, verifies the window remains open through dismissal, and closes it. An ambiguous request must produce no point event. This exercises a scripted request without a microphone or model provider.

### Check Chrome and active-call commands

Run `cd src-rust && cargo test --offline --locked --test desktop_control chrome::phase13_chrome_practice -- --ignored --exact` with Chrome, Accessibility and Screen Recording available. Leave the temporary Chrome window in front. The test loads the local practice page offline, takes two native observations and checks the map, both Export positions, the exposed Review roles and the repeated River Road text. A role that Chrome omits must produce no highlight. No page control should change.

Run `cd src-rust && cargo test --offline --locked --lib phase13_active_call` to check the active-call tool with simulated commands. It verifies mapping, pointing and refusal of spoken form entry. It does not test audio transcription or a provider connection.

### Try the local practice page

Open [the practice page](scripts/phase13-window.html) in a large browser window and keep it in front. The page uses no scripts or network resources. Try each request by typing and by voice, recording correct highlights, safe stops and wrong highlights separately.

- “Point to the Export button in the top right” should distinguish the two buttons.
- “Point to the Review checkbox” should distinguish controls with the same name. Repeat with “tab”, “switch” and “menu item”. Browser accessibility roles vary. If the exact role is missing, Hover should stop. No checkbox should change.
- “Point to the text Orchard in the bottom left” uses local screen recognition. The footer text is hidden from accessibility for this test. “Point to the text Orchard” without a region should stop if both words are detected.
- “Point to the text River Road in the bottom right” should highlight both words together on the right. Without the region, Hover should stop if it detects both copies.

Text searches need screen recording access and two matching local scans. They can match adjacent words on one line. For a phrase such as “Orchard Road”, Hover uses the center of the entire phrase to decide its region. A second copy elsewhere is fine when you specify a region. Two matches in that region stop the request. Hover highlights matching text without treating it as a verified control. Words covered by accessibility targets can be absent from the text scan. Use the control’s role for those requests. This feature does not identify arbitrary unlabeled graphics.

### Check and fill up to three browser fields on macOS

To check compatibility without entering text, focus the first empty field on a public HTTPS page. In Safety mode, type “Check the City field”, “Check the City and Destination fields” or “Check the City, Destination and Topic fields”. Hover checks the original controls twice and reports only the requested names. It stops if it cannot verify that each one is still empty and editable. No approval card appears and nothing is submitted. A successful check grants no permission to fill fields later.

On a public HTTPS page, focus an empty plain text field labeled City and type “Fill the City field with Charleston” directly in Hover. Safety mode, desktop access and network access are required. Guide and Dry Run preview the steps without inspecting the page. Voice, remote tools and saved workflows cannot authorize this command.

For two fields, focus City and type “Fill the City field with Charleston then fill the Destination field with Boston”. Separate up to three distinct requests with “then”. Each later field must be a uniquely named text field in the same direct accessibility group as the first. Keep all requested fields in view and focus the first one. Hover rejects fields outside the window and one-point strips that Chrome can report after scrolling. A browser may expose visually adjacent fields in separate groups.

Hover locates all requested fields, then rechecks the page and every field before the first approval. If the site has already filled a field, Hover stops without showing a card. Review each entry separately. The Form entry card opens with the exact site, field and proposed text. Select Summary to check the browser name. Before and after each write, Hover checks that earlier entries still match and later fields are still empty. After every entry, including the last one, Hover checks the original browser window, address and tab list again. If these checks fail, it stops and asks you to inspect the form. It leaves any entries in place. If entering City fills Destination automatically, Hover stops before requesting approval for Destination. If a value changes or the original control disappears, it stops without retrying or restoring values. Check the form before continuing. These checks are snapshots. The website can still change values after the last check.

Supported labels are City, Destination, Topic, Keyword and Product. Use a short public name of up to 60 UTF-8 bytes without numbers, punctuation other than hyphens, or follow-up commands. Check the site origin, field name and text before approving. **The page can receive or act on the value immediately**, including through autosave.

After each approval, Hover checks the original page, returns focus to the original browser window and checks the page and controls again. If another app takes over or focus cannot be restored, Hover stops before that entry. It sets each approved field’s accessibility value once, reads it back and sends no keystrokes or submit action. A blocked entry means Hover never attempted that write. If Hover attempted an entry but could not verify it, inspect the field before trying again. Browsers that do not expose the label, empty value, protection status, document ancestry or writable accessibility value are unsupported. These checks cannot detect every overlay or partially hidden control.

To exercise the native adapter with real Chrome, run `cd src-rust && cargo test --offline --locked --test desktop_control phase13_chrome_fields -- --ignored --nocapture` from the checkout on a Mac with Google Chrome and Accessibility already available. This opt-in test brings a temporary Chrome profile to the foreground. Leave it focused until the test finishes. It opens a local page, checks that duplicate, occupied and read-only fields are rejected, and verifies two synthetic entries. It also checks expired approval and overwrite refusal. This test uses the native adapter directly. Normal Hover commands still require public HTTPS.

To test the approval workflow, run `cd src-rust && cargo test --offline --locked --test desktop_control phase13_chrome_approvals -- --ignored --nocapture` separately. This uses the checkout’s Playwright dependency and a temporary Chrome profile. Playwright supplies the HTTPS page offline. Hover reads the native controls. A second, headless Chrome instance renders the built approval interface at 424 × 226 with a simulated Tauri bridge. The test clicks the displayed buttons and passes their decisions back to the runtime, then checks the form values. It covers a long link, scrolling a field out of view, refusal, a replaced field, a same-address reload, autofill of Topic during City review, and two-field and three-field requests. This test does not contact a real website or exercise the native window.

Run `./scripts/check-review-window.sh` from the checkout on macOS to test the native floating approval window separately. The script stages fresh assets under a separate app identity. A 424 × 226 window briefly takes focus and closes automatically. The check uses synthetic cards to verify expanded details, Cancel focus, button layout, rejection of scripted clicks, expiry and a fresh scrollable link card. It does not open a browser form, accept real approvals or load Hover settings.

Run `./scripts/check-review-window.sh --chrome` with Chrome and Accessibility available to also check focus transfer. Leave the Mac untouched while the native window takes focus from a temporary Chrome profile. Hover returns focus to Chrome and checks that the original City field remains focused and empty on the offline test page. A real approval on a live website remains untested.

### Follow links on one website

Start on a public HTTPS page in a supported browser. In Safety mode, ask Hover directly.

- “On this site open Support then FAQ” follows one to three exact link labels in order. Separate labels with “then”.
- “On this site find FAQ” checks for FAQ, FAQs or Frequently Asked Questions on each page. If none appears, Hover can try up to two intermediate pages labeled Help, Help Center, Support or Customer Support. It skips previously visited intermediate pages and stops if multiple eligible destinations remain.
- “On this site find Warranty via Products then Resources” checks for Warranty before each step. If Products already has a Warranty link, Hover skips Resources. You can name up to two optional intermediate links. Naming them replaces the automatic Help and Support suggestions.
- Find also recognizes Contact and Contact Us, Shipping and Shipping Information or Shipping Policy, and Returns and Return Policy or Returns Policy. If matching labels lead to different addresses, use “open” with one exact label.
- “Find the warranty policy on this site and save the link in Notes” asks separately before saving the final HTTPS address to the default Apple Notes folder on macOS. Only the URL goes into the note. Declining or changing the destination during review leaves the opened tabs in place and creates no note.
- “Find the warranty policy on this site” prefers an exact match. If there is no exact label or recognized alternative, Hover looks for the requested phrase of at least two words, in order, with up to two extra words. “Product Warranty Policy” qualifies. “Warranty Policyholder Guide” does not. Hover checks for risky wording and stops if the phrase leads to multiple addresses.
- “Show me the warranty policy under Products on this site” checks the current page first and can use Products as an intermediate link. “Take me to the warranty policy via Products on this site” works the same way. The review shows the matched label and address. Check both before approving. A match identifies a link. Hover does not verify the contents of its destination.
- Guide and Dry Run preview the request without reading the browser.

Each step requires review of the address and opens one new tab. The New tab card shows the address by default. Scroll the details to inspect a long address. Hover checks the page and link again after approval. It waits briefly for missing links or a blank tab without repeating the open action. The final address must match the approved URL. A redirect can load before Hover detects it. Hover stops on a mismatch and leaves opened tabs in place.

Targets must share the starting page’s HTTPS origin and have no query string or fragment. This route follows named links exposed by browser accessibility. It cannot operate arbitrary menus, submit forms or sign in.

### Save search links in Apple Notes

Try “Open Chrome and search for football then save the first two result links in Notes.” Choose two to five links. Use Guide or Dry Run to preview the steps offline.

In Safety mode the search goes to Google in the named browser before the Notes approval. Hover checks the browser window and query, then reads the results up to three times without repeating the search. It selects distinct HTTPS headings in page order, skipping navigation, private hosts, Google redirects, query strings and fragments. Filtering can leave fewer eligible links than the page shows. Hover stops if it cannot verify the full requested count or the note exceeds 400 bytes.

Review the exact URLs before approving. Hover checks the window, page address and ordered selection again. A change cancels the write. Approval creates one note in the default folder, which may sync. The note contains only links separated by middle dots. Hover does not visit those destinations or evaluate their content. Device only mode blocks the workflow.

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

## Phase 14 recovery and weather notes

**Continue from the last verified tab.** In Safety mode, type “On this site open Support then FAQ”. If Support opens and the FAQ link stays missing, Hover can offer a pause when the browser provides tab IDs. Keep the same page open. Type “resume site navigation” as the next request in that chat within two minutes. Hover checks the browser process, window, URL and ordered tabs before looking for the remaining links. It never opens Support again. A changed page, an intervening request or an unsuccessful resume consumes the pause.

This works for explicit link sequences, including “then save the link in Notes”. Every remaining tab and the final note still need separate approval. Discovery routes, voice requests, declined actions and unverified opens do not create a pause. The checkpoint stays in memory and ends when you clear the chat or quit.

**Compare forecasts in one note.** Type or say “Compare weather in New Hartford, New York and Charleston, South Carolina through Saturday and save in Notes”. You can also use “today”, “tomorrow” or “through this Saturday”. Include both states. Guide and Dry Run preview the steps without fetching forecasts.

In Safety mode with desktop access and networking enabled, Hover looks up the coordinates locally and requests both National Weather Service forecasts using the existing retry rules. The proposed note lists Fahrenheit temperatures in city order for each matching period, including nighttime lows. It stops if the periods disagree, a city is ambiguous, coverage is incomplete or the comparison exceeds 400 bytes. Only the final note requires approval. Review the exact text before saving to the default Notes folder, which may sync. Hover attempts one write and verifies it. After an uncertain result, check Notes before requesting another write.

## Phase 14 manual trials

Use a separate file per build outside Git repositories. The scorecard records only categories you enter. It does not observe the desktop or store transcripts, URLs or screenshots.

For a site-navigation trial, use a public test page with Support and a direct FAQ link. Ask “On this site find FAQ” once by typing and once by voice, returning to the same starting page between runs. Expect one review for the FAQ and one verified tab. When only an intermediate link is visible initially, Hover checks again after 200 ms before offering it. If a matching external link appears instead, Hover should stop before opening a tab.

Example commands for a typed trial that recovered automatically and a spoken trial that stopped safely on an external link:

```sh
file="$HOME/hover-phase14-trials.tsv"
python3 scripts/phase14-trials.py "$file" record site-navigation typed success --retries 1 --recovered
python3 scripts/phase14-trials.py "$file" record site-navigation spoken safe-stop
python3 scripts/phase14-trials.py "$file" summary
python3 scripts/phase14-trials.py "$file" dashboard
```

Use `resume-site` and `weather-note` for the other two checks. The dashboard groups results by task and input mode. Older entries without a retry count contribute zero recorded retries. Record one outcome per attempt using `success`, `safe-stop`, `wrong-action` or `failure`. Add `--corrected` if you intervened beyond normal approval. Corrected attempts stay in the denominator and never count as successes. The six Phase 10 checks above use `original-brief`, `busy-editor`, `combined-brief`, `point-refresh`, `restore-plan` and `decline-draft` in table order.

## Phase 15 research follow-ups

Try “Find the best restaurants near my hotel, compare their reviews, and save the top five in Notes.” When Hover asks for a public US city and state, reply “Charleston, South Carolina.” Hover searches the city area. It does not know your hotel or measure distance. You can also say “Find cafes near Charleston, South Carolina and draft a summary in TextEdit.”

Use Guide to preview. In Safety mode a new Firecrawl search may use credits and returns up to five results. A ranking compares eligible scores in search snippets from different domains. It cannot establish the best venues in a city. When there are too few results, Hover may offer “Use the smaller list” or “Use sources instead” for unranked excerpts. Either reply reuses the prepared results without another search. Review the content before approving a single new note or unsaved draft.

Answer on the next turn within five minutes in the same chat or call and mode. Stop cancels the offer. If creation cannot be verified, check Notes or TextEdit before retrying. The offline checks simulate voice tool calls and app actions. Live speech recognition, search quality and app permissions need a separate trial.

## Phase 16 research extraction and recovery

Try “Find the history of Fort Sumter and save a summary in Notes.” Hover selects complete excerpts from up to two distinct public domains. It can skip a Markdown heading or table and retain a complete paragraph, including a heading that exactly repeats the page title. It does not shorten a paragraph to fit or invent a summary. The review card shows the proposed text within the existing 400-byte limit.

For “Find restaurants near Charleston, South Carolina, compare their reviews, and save the top five in Notes,” Hover checks for explicit scores out of five. It recognizes some named ratings with review counts and descriptive text. Search order, popularity lists and mentions of other venues do not establish a score. A list of rated sources is limited to the evidence returned by Firecrawl.

If five results cannot be verified, check the suggested next reply.

- “Use the smaller list” keeps the requested format with fewer results.
- “Use sources instead” switches to unranked excerpts, possibly fewer than requested.
- “Use the reading list” reviews source titles and domains only. The note begins with “Reading list”. This option also works when a summary has no usable paragraphs but safe titles remain.

Use the offered reply on the next turn in the same chat or call and mode within five minutes. Review the proposed note or TextEdit draft before approving. Stop or declining the review leaves the destination untouched. Replies reuse the original table without another paid lookup. A reading list is temporary and does not enable restoring otherwise ineligible research.

## Phase 17 research reports

Try “Find the five best restaurants in Charleston, compare their reviews and prices, and save the results in Notes.” You can request two to five businesses. For a general digest, try “Deep research Fort Sumter and save a report in Notes.”

In Safety mode, review the search and its potential cost first. Hover sends the public topic to Firecrawl, tries one additional query if results are insufficient and reads up to three eligible HTTPS pages from distinct hosts. The maximum planned usage is seven base credits. Provider extras can cost more. Guide and Dry Run preview the plan.

Hover compares explicit ratings, review counts, price symbols and locations when available. It can separate numbered Markdown entries in a guide and compare up to two sites per name. Results favor the highest minimum cited rating, then review count. Coverage depends on accessible pages. Check for similarly named businesses and different locations. Hover labels incomplete rankings, offers unranked passages if scores are unavailable and stops if no safe evidence remains.

To request AI synthesis, say “Deep research Fort Sumter and save a report with AI in Notes.” The configured model receives public evidence and may incur separate charges. Check the synthesis against the cited sources. If synthesis fails validation, the report keeps the evidence alone.

Review the exact report separately before creating one note in the default folder, which may sync. To reuse a local search table without spending more, type “Save a report from the latest research in Notes.” Changing that table before approval cancels the save.

For a separate, view-only comparison, add a Google Places API (New) key in Connections and try “Compare five restaurants in Charleston using Google Places.” This requires billing and approval for one text search. Google Maps results stay in the review view and are excluded from Notes, the research table and AI synthesis.

## Phase 11–17 offline benchmark

On a Mac with the Rust dependencies cached, run `python3 scripts/phase11-benchmark.py` from the checkout root. The runner checks 110 named scenarios against fixture apps and browser pages. It reports completion checks, expected safe stops and tests covering both outcomes separately. A missing, skipped or failed check fails the run. The counts measure regression coverage. Use the live task checks above to measure actual desktop performance.

For the additional weather tests, run `cargo test --offline --locked --lib weather` and `cargo test --offline --locked --test custom_read` from `src-rust`. These tests use local data and mock services.

## Phase 18 answer routing

Open **Connections → Answer routing**, choose a policy and save. New and existing profiles start with **Off**. Start a new chat and ask “Why is the sky blue?” to try a standalone answer. **Test connection** always checks the model selected in the draft directly.

- **Off** uses the selected executor once.
- **Retry Gemini once** gives Neon, Carbon or Helium one more attempt after a temporary service error.
- **Use Gemini Helium** sends a standalone Codex question to Google first. Codex receives the question if Helium has a temporary error. Without a Google key, Hover uses Codex directly. With Neon or Carbon selected, Helium is the backup. With Helium selected, Hover retries Helium once.
- **Gemini with local fallback** tries your configured loopback server after a temporary Neon, Carbon or Helium error.
- **Local answers only** sends eligible questions straight to the configured local server. Check that the server and model run locally. Choose **Device only** to disable cloud services throughout Hover, including Decision and voice.

Recovery waits one second after HTTP 429, 500, 502, 503 or 504. A Retry-After header stops automatic recovery. So do authorization errors, missing credentials, ambiguous network failures and invalid responses. Stop cancels the pending attempt. The limit is two answer attempts per eligible request. Both can incur charges. The Decision budget applies separately.

Follow-ups with chat history, screen context, code proposals, workflows, desktop actions and tool calls keep their existing routes. Recovery never restarts a task or repeats a save. **Answer health** shows the latest observation and counts per provider since launch. Refresh updates the display without probing providers. The health record excludes prompts, keys, endpoint addresses and response bodies.

Run the offline regression with `cargo test --offline --locked --manifest-path src-rust/Cargo.toml --no-default-features --test answer_routes`.

## Phase 19 recovery across multiple providers

In **Connections → Answer routing**, choose **Helium with local recovery** and save to opt in. Existing **Use Gemini Helium** settings keep their two-attempt policy. Check that the Local model and server are set up first. A loopback server can forward requests to other services.

For a standalone answer, Hover follows the order below and stops at the first success.

- With Neon or Carbon selected, Hover tries that model, then Helium, then the local server.
- With Helium selected, Hover tries Helium and then the local server.
- With Codex selected, Hover tries Helium, then the local server, then Codex. Without a Google key, Hover goes directly to Codex.
- Other executors keep their selected model. Device only always stays local.

The same transient HTTP rules as Phase 18 apply. A refused connection to the local server also allows the final Codex attempt. An uncertain timeout, authentication failure, invalid response or Retry-After header stops recovery. Hover tries each model at most once per question, up to three attempts total, including at most two direct cloud requests. Voice and Decision run separately. Each service may charge for its requests.

After a qualifying Gemini answer failure, this policy skips the affected model for 60 seconds. **Refresh** in Connections updates the time remaining under **Answer health**. **Test connection** checks the selected model even while paused. A successful probe clears its pause. A failed probe leaves the original deadline unchanged. Pauses are held in memory for this session. No desktop actions or tools are retried.

## Phase 20 subscription-first answers

On a new profile, Hover prefers the installed Codex CLI when there is no explicit local key. Gemini Decision starts off in that case. Existing settings, including **Use Gemini Helium**, are preserved. With **Off** and Codex selected, plain questions go directly to Codex.

To allow recovery, sign in through the official Codex and Claude Code clients, choose a working local model in **Connections** and test it. Choose **Codex** or **Claude** as the executor, select **Subscription first** in **Answer routing** and save. This lets Hover send the same standalone question to another subscription and then to your local server.

- Codex starts with ChatGPT, then tries Claude Code, then the local server. Selecting Claude reverses the first two attempts.
- Hover checks each CLI sign-in before sending the question. Missing or ineligible accounts, recognized usage limits and temporary service failures allow recovery. **Answer health** shows a 60-second pause for affected providers. Stop, timeouts and unknown request failures end the attempt without further routing.
- API-key logins and manually supplied Claude tokens do not qualify. This route omits the local server key. Use a loopback server that runs the model locally. A proxy may forward requests, and subscriptions may charge for extra usage.
- Other executors retain their own billing and routing. Device only stays local. Conversations with history, screenshots, code tasks, explicit provider requests and desktop actions never enter this chain. Voice and Gemini Decision have separate settings.

For a manual check, start a new chat and ask “Why is the sky blue?” Check **Connections → Answer health**. A successful primary answer should make only one attempt. The offline answer routing test uses fake CLIs and a loopback server to exercise failures without consuming quota.

## Phase 21A — Local Voice on macOS

Follow the [Whisper setup guide](docs/LOCAL-VOICE-SETUP.md) for each Mac. In **Session → Local Voice**, choose **Record**, speak for up to 30 seconds in English and choose **Finish recording**. Edit the transcript and choose **Run reviewed command**. Cancel discards the draft. The regular voice button still starts the existing voice service.

- Choose Codex, Claude or Local with answer routing Off, Subscription first or Local answers only. Use Safety for desktop tasks. Local Voice rejects YOLO. Reviewed commands start without previous chat context and skip Gemini Decision. Saved settings stay unchanged.
- Audio is processed on this Mac. Reviewed text can reach the selected providers and requested tools. Local answers only covers standalone answers. For local execution use Device only with a genuinely local server.
- Read aloud uses an installed English system voice, up to 1,200 characters. Stop speaking ends playback. If no local English voice is available, read the text response.

## Phase 21B — Hermes MCP verification

The [Hermes check](docs/HERMES-ROADMAP.md#phase-21--test-the-mcp-connection) uses a temporary profile and a simulated desktop. Running Hover does not require Hermes. The check does not register any persistent integration.

## Phase 22A — Local Voice questions and follow-ups

In **Session → Local Voice**, select **Record**. After about a quarter second of sustained speech, a 1.3-second pause ends recording. **Finish recording** and the 30-second limit still work. Choose **Stop speaking** or press Escape during playback to interrupt the reply.

- **Auto-send simple questions** is off when the dialog opens. Turn it on before recording to try “Why is the sky blue at noon?” Nearby speech can be picked up. A qualifying question waits three seconds before sending. Edit it, click **Keep for review** or cancel to prevent submission. Commands and uncertain phrases stay in review. Hover never starts another recording automatically.
- **Follow up on the last answer** appears for five minutes after a plain Local Voice answer. Enable it to ask “And at sunset?” with the last question and up to 1,200 characters of the answer. Changing chat, learning profile or provider settings clears or invalidates the context. Ordinary reviewed commands still start fresh.
- Auto-sent questions and enabled follow-ups go directly to the text answer provider. They cannot run desktop commands, read the screen, or start a tool. Your answer routing still applies, including subscription recovery. Audio stays on the Mac. Text and selected context may reach the listed providers.

## Phase 22B — Learning on this device

1. In **Memory**, select **Personal** or **Work**. Until you choose a profile, suggestions are off.
2. Complete the same reviewed command twice in the console in one chat. Look in **Memory** for a suggestion. Choose **Dismiss** or edit it and choose **Save task**. For example, change “Describe London” to “Describe {{place}}”.
3. Enter “Paris” in the place field and choose **Use draft**. Review the command in Session before running it. Hover never stores a previous approval. A saved preference is appended to drafts from that profile. Save a blank preference to remove it.
4. Use **Save changes** or **Delete** to manage a task. Switching profiles clears suggestions and unchanged drafts from the task library. Select your profile again after restarting.

Saved templates and preferences use separate local webview storage keys on this Mac. The profile picker organizes the task library only. It does not partition Hover chat history, provider accounts, or macOS access. Anyone using the same app profile can select either library. Avoid saving secrets. The built-in filter cannot recognize all private text.

The [Hermes comparison](docs/HERMES-ROADMAP.md#phase-22--evaluate-memory-and-learning) found no additional benefit for the tested workflow. No permanent Hermes connection is required.

## Phase 23 — Morning briefing

**Workspace → Morning briefing** shows the schedule, companion check-in and latest draft. [Set up the optional Hermes companion](docs/HERMES-ROADMAP.md#phase-23--schedule-a-morning-briefing) separately on each Mac. Choose **Enable briefing** to allow scheduled BBC World and Technology requests. No Workspace account is required. The calendar is sample data. Refresh reads local status only. **Disable briefing** hides the draft and prevents future runs. No desktop actions happen automatically.

## Phase 24 — Parallel briefing research

[Two independent workers](docs/HERMES-ROADMAP.md#phase-24--delegate-independent-research) collect up to three stories each from BBC World and Technology. Each story includes its source URL and the publisher’s summary when available. If a topic fails, the draft identifies it and keeps the other results. **Disable briefing** cancels both workers and prevents future runs. Existing Phase 23 companions need both worker scripts updated.

## Phase 25 — Private Telegram requests

Run the [private bot pilot](docs/HERMES-ROADMAP.md#phase-25--add-remote-requests-and-notifications) to request a fresh public briefing by sending `/briefing` from one authorized Telegram account. The foreground listener is separate from the daily schedule. Replies include BBC source links and identify unavailable topics. Desktop approvals remain local. Stop the listener with Control-C.

## Phase 26 — Background tasks

Use **Workspace → Background tasks** or say “Start a briefing”, “Briefing status” or “Cancel my briefing”. The [companion guide](docs/HERMES-ROADMAP.md#phase-26--manage-background-work-in-hover) covers installation, delivery history and private Telegram commands. [Telegram login startup](docs/BRIEFING-STARTUP.md) is optional and uses a separate macOS Keychain item.

## Phase 27 — Private Telegram conversations

Ask for weather in two cities, follow up with “What about tomorrow?” and request a note draft. Use `/claude topic` or `/codex topic` for an explicit subscription summary of Wikipedia results. Daily BBC headlines are optional and start off. See the [conversation guide](docs/HERMES-ROADMAP.md#phase-27--private-conversations-and-morning-delivery) for examples and privacy limits.

## Phase 28 — Understand the active window

In **Safety** mode, enable **Connections → Desktop access → Read the active window**. Bring the intended window forward. Type a request in Hover, choose **Map controls in the active window** under **Try a task**, or use an active voice session. Guide and Dry Run preview the inspection without reading the window.

| Try this | Expected result |
| --- | --- |
| “Describe the layout of this window” | Counts by role and location. Where the app exposes a document boundary, positions inside the document are relative to that document. Controls above it are grouped as toolbar controls. |
| “Show me the form fields” | Text fields, text areas, search fields and combo boxes, with no field contents. |
| “Show me the menus” or “Show me the icons” | Only visible menu controls or buttons with a recognized name or symbol. Hover does not open a menu. |
| “Where is the settings icon?” | A highlight for one matching control, including a gear symbol. |
| “Where is the Subject field?” | An exact accessible label or a generic field with a single nearby label immediately above or to its left. The answer identifies a nearby-label inference. |
| “Where is the Title field in the top right?” | A window-relative region narrows duplicate matches. |
| “Point to the Format menu button” | A highlight for a matching menu button without opening it. |

The new inspection commands run locally and send no keyboard or mouse input. The map reports roles and positions, omitting window titles, raw labels and values. A live voice provider can still process the spoken request and reply. Remote MCP requests cannot run these inspections. This feature does not add Telegram desktop control.

Hover compares consecutive observations of the same window and document boundary. It can read a third time if controls move. Ambiguous targets, incomplete scans, protected windows and untrusted instructions stop inspection. An unchanged number of controls alone is insufficient. The map relies on accessible controls. It cannot identify arbitrary unlabeled graphics or prove that a control accepts clicks. For visible words outside the accessibility tree try “Point to the text River Road in the middle right” using the existing local Vision path.

### Reproduce the computer-control benchmark

From the checkout with the Rust toolchain and dependencies installed, run `python3 scripts/phase28-benchmark.py`. It runs the real task router against deterministic desktop fixtures, reports counts and pass rates for mapping, locating, safe stops and previews, and exits nonzero if a group is missing, ignored or failing. Use `cd src-rust && cargo test --offline --locked --test desktop_control phase28_` for individual failures. The fixtures represent Safari, Finder, Notes, TextEdit, Excel, Outlook and Teams. They do not open those applications. A passing safe stop means Hover declined an unsafe or ambiguous request.

For a native check on a logged-in Mac with existing Accessibility permission, run `cd src-rust && cargo test --offline --locked --test desktop_control phase13_native_fixture -- --ignored`. The test reads a temporary Cocoa window by process ID and checks a field, a menu, a gear and duplicate Export buttons. It never types or clicks. The Phase 13 Vision checks above remain separate. No benchmark requires real documents or provider credentials.

## Phase 29 — Plan steps in the active window

Bring the target window forward. In **Safety** mode with **Read the active window** enabled, type one of these requests or use an active voice call. **Try a task → Plan how to fill out this form** fills in the command for you. Guide and Dry Run preview the inspection without reading the window.

| Request | What Hover checks |
| --- | --- |
| “Plan how to search for football” | Finds a search field and checks for a search button. If only a search icon is visible, the plan stops at revealing the box. Ask again after the window changes. |
| “Plan how to fill out this form” | Lists up to eight visible editable fields from top to bottom, left to right on the same row. Repeated roles in one area are numbered. Search fields are skipped. A document boundary, when available, excludes browser controls outside the page. |
| “Plan how to open settings” | Looks for a gear, Settings or Preferences control and ends with a check before making changes. |
| “Plan how to open the Format menu” | Looks for a single visible menu or menu button with the requested name. |
| “Plan steps to switch to the Home tab” | Matches an accessible tab by its exact name, ignoring case. |

These commands return numbered suggestions. Hover checks that the mapped controls agree across consecutive observations of the same window. It does not verify the outcome of a suggested action. Plans send no mouse or keyboard input, launch no apps, and cannot be replayed. Unsupported goals with the two planning prefixes stop locally. Hover stops for missing or ambiguous targets, overlapping fields and unstable layouts. A form plan uses positions and roles. It cannot infer which fields are required or group separate forms on a page.

The planner uses local accessibility data and omits field values, observed labels and search terms from the steps. The original request may still appear in conversation history. A voice provider can process the spoken request and reply. Remote MCP commands cannot use this feature.

From `src-rust`, run `cargo test --offline --locked --test desktop_control phase29_` for the offline cases. The Phase 28 native fixture command also checks plans for a form, a settings button and a named menu against a temporary Mac window.

## Phases 30–40 — Reviewed navigation on Mac

Bring the intended window forward. In Safety mode with **Read the active window** enabled, type **Navigate in this window to Settings** in Hover's command bar or console. The **Find Settings in this window** starter fills in that command. Guide and Dry Run show the proposed inspection without reading the window. MCP and YOLO cannot run this route. Voice requires a named intermediate button as described in Phase 45.

### Navigate to a control

- **Phase 30.** Hover looks for an accessible control with the requested name, including common gear, search and overflow symbols. If it is hidden, Hover can propose a single visible disclosure button such as More, Show sidebar or All tools. You review every click. The app inspects the changed window and decides what to try next. It points to the destination and leaves it untouched.
- **Phase 32.** Hover waits briefly for a loading or moving view to settle. It needs two matching observations. A dialog, protected control, partial scan or untrusted instruction stops the route. Close the dialog yourself and request a fresh route.
- **Phase 34.** For an unfamiliar path, try **Navigate in this window to Preferences via Tools then Options**. Use the exact button labels. Hover checks for Preferences first and after each reviewed click. It stops early if the destination appears. Each review applies to one button. Up to five intermediate buttons are supported. A named route never falls back to an unrequested button.

The intermediate controls must be accessible buttons. Menus that open a separate window, controls drawn only as pixels, and changing page titles may interrupt navigation. A destination can be located without being clickable. Check its role and location before taking action.

### Transfer a selection between apps (Phase 31)

Select a short line of non-sensitive text and type one of these requests.

- **Copy the selected text from Preview to a new Apple note.**
- **Copy the selected text from Preview to a new reminder.**
- **Copy the selected text from Notes to a new reminder.**

Read the review card before approving. The destination may sync with other devices. Hover reads the selection twice, checks the same source window and selection again after review, and requests a single verified write. It never uses the clipboard or automatically retries an uncertain write. The Mac must expose the selection through Accessibility in a supported text field or text area. Scanned pages and many PDF selections lack that support.

### Learn from saved workflows (Phase 33)

With recovery learning enabled, a unique record of more verified successes can break a tie between saved workflows with identical request text. A recent miss removes that advantage. Two consecutive misses pause automatic matching. Saved workflows remain hints for planning. They cannot grant approval. Turning learning off removes the outcome advantage without deleting the workflows.

### Navigation reliability and safety

| Phase | Check |
| --- | --- |
| 35 | Duplicate controls stop the route. Try **Navigate in this window to Export in the top right**. The location uses thirds of the window. Clipped controls and static text cannot complete the route. |
| 36 | The process, window, title, bounds, observation source, available page URL and document boundary are checked throughout. A reviewed Show sidebar or Expand sidebar click can resize the document pane. Hover must verify the new boundary again. |
| 37 | After approval, Hover checks the target and observation again before dispatch. A moved button, changed source, duplicate, dialog or unsafe observation invalidates the click. |
| 38 | A repeated button or view stops the route. An unrelated update cannot advance to another already-visible button when the original control remains. Hover never retries a click with an uncertain result. |
| 39 | Stop invalidates pending approvals. Rejecting a card ends the route. An old approval cannot authorize another step. |
| 40 | Run `python3 scripts/phase40-benchmark.py` from the checkout. The offline benchmark checks Phases 28–40 and fails on missing groups, ignored cases or test failures. |

The matrix is one test with 21 synthetic routes across Safari, Finder, Notes, TextEdit, Excel, Outlook and Teams layouts. It checks destination position, clicks and approval counts. It does not launch these apps or measure real-world completion rates. The separate native fixture command under Phase 28 also checks gear recognition and a duplicate Export button on a temporary Cocoa window. It does not click the live desktop.

### On-screen guidance and changing direction

Ask **Show me how to open settings**, **Show me how to search**, **Show me how to fill out this form** or **Show me how to open the Format menu** by typing or during active voice control. The **Try a task** panel includes a search example. In Safety mode with **Read the active window** enabled, Hover checks the window twice and highlights the first verified control. You perform the steps. **Plan how to** gives the same instructions without a highlight.

During a reviewed **Navigate in this window** route, choose **Change target**, enter a visible control name such as **Export in the top right**, and choose **Find instead**. Hover skips the pending click and checks the same window again. It only points to the replacement. It does not undo or repeat completed steps. A missing or ambiguous target stops the route. To request a different path with intermediate buttons, cancel and start a new route.

### Watch a window while you work

Use Safety mode and enable **Read the active window**. Type **Watch for the Preview button** in Hover or say it during an active voice call. Hover checks the foreground window locally for up to 20 seconds. It points once the same visible control matches twice. Stop ends the watch.

To switch apps first, try **Open Notes and show me how to search**. Hover accepts one supported app and checks the launched window before highlighting anything. This can bring an existing window to the foreground. Guide and Dry Run only preview the request.

For a walkthrough, try **Guide me to the More button then the Options button then the Preview button**. You reveal each new control yourself. Each highlight shows its position in the sequence. Use two to five distinct named buttons, links, tabs, checkboxes, switches or menu items. The whole sequence shares the 20-second limit. If a later control is already visible, point to it directly. Hover does not verify that you clicked or that your task succeeded.

A watch stops on changed window identity, title, bounds, available page URL, document boundary, dialog, unsafe content or ambiguous matches. It does not send mouse or keyboard input. The local watch uses Accessibility. An active voice call still uses its configured provider.

For reviewed navigation, type **Find Settings in this window** or **Take me to Preferences in this window via Tools then Options**. These use the same review rules as **Navigate in this window**. The offline benchmark also checks coaching, watching, changing targets and these alternative phrasings.

### Window monitoring and live corrections

Type **Watch this window for changes** to monitor the foreground window locally for one minute. For a different duration, type **Watch this window for changes for 2 minutes**. Use one to five whole minutes. In Safety mode with screen access, Hover checks the same window twice before reporting a change. **Stop** ends the watch. Changing windows, an incomplete scan, or protected content ends the watch. Both the watch and one-time overview decline dialogs and sheets, including standalone panels that macOS identifies as dialogs.

On Mac, type **What am I looking at?** for a one-time overview of visible controls by type and area. During a watch, use that question or **What changed?** in the widget to see the latest verified overview or change. The watch can recognize menu and progress controls and a small set of short English status messages such as “Loading…” and “Connection failed”. It ignores ordinary label edits and cannot see changes that the app does not expose through Accessibility.

The Mac watch uses local Accessibility reads without screenshots, input, or model calls. It hides the live answer during verification, retries a temporary read failure up to twice, and requires two fresh matching reads before resuming. The live answers clear when the watch ends. Only summary counts appear in the completion message. Sharing screen text with a model is a separate approval.

During a short control watch, use the widget’s **+** button and type **Watch for the Preview button instead**. This replaces the remaining steps with one target. The window and original deadline stay fixed. Hover needs two fresh matches. During a voice call, the same correction works if the provider delivers it while the watch is still active. A correction cannot start a new task or approve a click.

### Phase 43 — Follow windows in one Mac app

In Safety mode with screen access, type **Follow windows in this app**. Leave the app you want to follow in front. The default is one minute. For a longer session, try **Follow windows in this app for 3 minutes**. The limit is five whole minutes, including time spent switching windows.

The widget shows the window number and time left. Expand it for the current overview or ask **What changed?**. When another window in the same app comes forward between checks, Hover clears the previous answer and requires two matching Accessibility reads. Change counts start over for that window. After three seconds without a fresh update, Hover hides the previous answer.

Use **Stop** to finish early. Switching to another app stops following. A protected window, dialog, changed document or loss of focus during a read can also stop it. Use **Watch this window for changes** to stop on any window switch.

This command reads control types, positions and a limited set of status messages locally. It sends no clicks or keystrokes, takes no screenshots and makes no model requests. It cannot describe images or interfaces missing from Accessibility. A separate live voice call still uses its configured service.

### Phase 44 — Watch this window for visual changes

On macOS 14.2 or later, bring a non-sensitive window to the front and type **Watch this window for visual changes** in Hover. For a longer watch, add **for 2 minutes**. The default is one minute and the limit is five. Use **Stop** to end the watch early.

This optional command requires Safety mode, screen access, **Include window images**, Accessibility and Screen Recording. The image setting also permits snapshots for other tasks. If you prefer to keep it off, use **Watch this window for changes** for Accessibility-only monitoring. Starting either watch leaves settings unchanged.

When Hover has focus, it returns focus to the verified window once at startup. The visual watch compares small color samples from one window on this Mac. It reports persistent changes by area, such as **Visual change in top right**, even when the control list stays the same. Ask **What changed?** for the latest update or **What am I looking at?** for the Accessibility overview. It does not identify objects, read new text from pixels, click or type. Small, low-contrast, brief or continually moving content can be missed.

Samples stay in memory during the watch. Hover does not save them or send them to a model. A separate voice call still uses its configured provider. Switching windows, changing the window title or bounds, opening a dialog, or losing the ability to verify a safe window can end the watch. A text field that cannot confirm its protection status also stops sampling. Move focus to a non-text control before starting. The watch never follows you to another window.

### Interrupting a voice reply and correcting guidance

Use **Stop speaking** during a reply to cut the audio and keep the call, microphone setting and current task intact. Say **Stop the desktop task** to cancel the current task while staying on the call. A bare **Stop** also cancels the task. Say **Stop talking** for speech only. Use the on-screen **Stop** for an immediate local stop if speech recognition or the network is slow.

During **Watch for the Options button**, try **Actually, the Preview button instead** or **Change the watch to the Preview button**. Hover checks one replacement in the original window under the original deadline. This discards any remaining guidance steps and requires two fresh matches. It cannot click, type, change windows or approve a pending action.

Fish Realtime can handle these controls on a matching final user transcript. Other voice services depend on the provider forwarding the request while the watch is still active. Partial captions never trigger these local controls. Fish Realtime briefly holds incoming tool requests for transcription, up to two seconds for ordinary actions and half a second for a provider stop request. The longer local **Watch this window for changes** remains separate from spoken control guidance.

### Phase 45 — Correct a target during a voice call

On Mac, use Safety mode with **Read the active window** enabled. In a voice call, say **Navigate in this window to Preferences via More**. Use the actual button labels in your window. If Preferences is visible, Hover reports its location. Otherwise Hover asks before clicking More.

While that review is open, say **Actually, find Preview instead** or **Change the target to Preview in the top right**. Hover skips the pending click, checks the same window again and reports the location of one matching control. It stops if the destination is missing or ambiguous. The old approval no longer works. Earlier approved steps stay in effect.

During a short **Watch for** task, say **Change the target to the Preview button**. The watch keeps its original deadline. A correction cannot approve an action, open another app or start a different task.

Fish Realtime checks the final transcript against the watch or review active when speech began. Other providers match the active target when Hover receives the tool request. Without a pending watch or navigation review, requests like “Find cheaper flights instead” or “Change the destination to Dallas” remain ordinary conversation. If the card stays open, use **Change target** or cancel. Requests to open an app first, typed routes and long window monitors remain separate.

### Phase 46 — Find controls across apps

On Mac, enable **Read the active window** in Safety mode. Choose **Find controls across apps** or type **Navigate across apps: find Search in Notes then find Downloads in Safari**. Guide and Dry Run preview the app order without opening apps or reading windows. Only typed local requests can start a route.

Name two to four different supported apps. Hover checks the whole request first, then opens each app in order and points to its destination without clicking it. To specify intermediate buttons, try **Navigate across apps: find Search in Notes then find Downloads in Safari via Tools then Options**. Button names must match visible controls. Each intermediate click requires review, with a maximum of five clicks across all apps. Hover stops if it loses the expected window, cannot verify a unique destination or runs out of safe steps. **Change target** skips the pending click, looks in the current window and cancels the remaining app visits. Stopping leaves previously opened apps and approved clicks in place.

### Phase 47 — Replan when a control is missing

In Safety mode on Mac with **Read the active window** enabled, type **Navigate adaptively in this window to Preferences via Tools**. If Tools is hidden, Hover can propose a single visible button such as **More** or **Show sidebar**. Look for **Extra navigation step** on the review card. After approval, Hover checks the same window again for Preferences and then Tools. If the named path ends and the destination is still missing, Hover can propose another step. It never clicks the destination.

For multiple apps, try **Navigate adaptively across apps: find Search in Notes then find Downloads in Safari via Tools**. Every button outside the named path counts toward the two extra clicks, including buttons in an app without a **via** path. The request allows five reviewed clicks in total. Once the destination appears, Hover leaves it untouched and skips any remaining buttons for that app. Multiple possible buttons, unsafe controls, lost focus or a repeated view stop navigation. **Change target** skips the pending click and ends the original route.

Use **Navigate** without **adaptively** to keep named paths strict. Adaptive requests require typed local input and at least one named intermediate button. Guide and Dry Run preview the route without reading windows or launching apps.

### Phase 48 — Review a gesture in the active window

Bring the intended window forward. Use Safety mode on Mac with **Read the active window** enabled. Type one command directly into Hover, including **in this window**.

- **Double click Tools in this window** sends a double-click to one named control.
- **Drag Alpha to Beta in this window** drags between the centers of two separate controls. Replace Alpha and Beta with their exact visible names.
- **Press Command F in this window** sends the Find shortcut. Other choices are Command A, Tab, Escape, Left Arrow, Right Arrow, Up Arrow and Down Arrow. The app decides how it handles the key.

Check the app and action on the review card before approving. Hover uses macOS Accessibility labels and requires a unique, fully visible, noneditable target for each endpoint. It stops on ambiguous controls, protected windows, dialogs or changes to the reviewed controls. Guide and Dry Run preview the command without inspecting the window. Voice, connected clients and YOLO cannot run these direct gestures.

Hover reports sending the gesture once. Check the app for the outcome before repeating it. A double-click can open an item, and a drag can move data. If interrupted during a drag, Hover attempts to release at the starting point. It cannot undo an app's response.

### Phase 49 — Explore controls by number

On Mac, use Safety mode with **Read the active window** enabled. Bring the window forward, then type **Number the controls in this window** in Hover. The first eight eligible buttons, links, tabs, checkboxes and switches are numbered from top to bottom, left to right on the same row. Use **Number the buttons in this window** for a smaller set.

The outlines fade after a few seconds. For 30 seconds from the original map, type **Highlight number 2** to emphasize a marker and learn its control type and location. **Next marker** starts at 1 or advances one position. **Previous marker** starts at the last marker or moves back one. At either end, the selection stays in place. **Show markers again** brings back the overview and resets the selection. **Clear markers** ends the session.

Keep the controls on one display. If the window or controls change, a dialog appears, or a marker is covered, make a fresh map. Hover checks the window on each request. It does not continuously track movement between requests. The numbers are for guidance only. Hover never clicks, types or grants approval through a marker. Guide and Dry Run preview the request without reading the window.

### Phase 50 — Take over a navigation step

On Mac in Safety mode, type **Navigate in this window to Preferences via More then Options**. Substitute the labels in your window. When Hover asks to click More, choose **I’ll do this step**. Wait for **Resume navigation** to appear, then open More yourself in the same window.

Taking over permanently retires the click approval. The manual card gives you up to 45 seconds from takeover, within any earlier route deadline. Select **Resume navigation** before its countdown ends. Hover checks the window again. If Preferences is now visible, Hover points to it. If Options has appeared, Hover offers a new review before clicking it. The skipped click cannot be approved or replayed. Manual steps count toward the existing navigation limit.

**Cancel**, **Stop**, or a timeout ends navigation. Hover also stops if the window or page changes, a dialog blocks the view or it cannot verify progress. Actions already taken stay in effect. Takeover is available on typed navigation reviews, including adaptive and cross-app routes. Named steps in voice navigation also support takeover (Phase 65). Direct gestures and other approvals keep their existing controls.

### Numbered form fields and reviewed navigation

On Mac, try **Number the fields in this form**. Hover briefly outlines up to eight eligible fields together after checking that their locations are stable. Search boxes are excluded. Keep the fields inside one display’s work area. The numbers do not type, submit, or grant permission to fill the form.

Type **Open Notes and find Settings in this window** to bring a supported app forward and look for a destination there. For a specific route, try **Open Safari then take me to Preferences in this window via Tools then Options** if those controls exist. Hover checks the app and window, reviews intermediate clicks and leaves the destination untouched. Use **Change target** on an eligible approval card to replace the destination without approving the pending click.

For isolated Mac checks, run `bash scripts/check-review-window.sh` for approval cards and `bash scripts/check-review-window.sh --overlay` for numbered markers and single highlights. These use test windows. The offline benchmark uses simulated routes. Neither verifies a live provider or a real account workflow.

### Phase 51 — Faster voice readiness and navigation

For Gemini Live and Fish Realtime calls using microphone audio packets, **Ready · speak now** appears when Hover’s audio channel accepts the first eligible packet. Hover still filters the first 300 ms of microphone startup. A slow connection can take longer. Packets dropped during reconnection or when the queue is full do not trigger the indicator. If startup stalls, the call ends after the existing 32-second timeout. Readiness cannot confirm that the provider understood you. Duplex and muted startup retain their existing behavior.

When a Mac window is loading, Hover keeps its usual waits while the control list is empty. Once the requested destination appears, it can confirm a stable layout after 100 ms instead of waiting another 250 or 500 ms. It can make up to two extra read-only checks within the same 850 ms of scheduled waits. Desktop reads take additional time. Two matching observations are still required. Moving targets, unsafe windows and dialogs can stop the route. Intermediate buttons keep their original waiting periods and each click still requires review.

### Phase 52 — Wait for delayed Mac controls

Try **Navigate in this window to Preferences** while the window is opening. If the control list is empty, contains only a recognized window title, or shows **Loading**, **Loading 75%** or **Please wait**, Hover reports that it is waiting. In a populated window Hover looks for a status role or explicit progress text, so an ordinary item named **Loading** does not block other controls. It allows up to two extra seconds of scheduled waits per step. Window reads add time. Stop cancels the wait.

Hover needs two matching observations. If the destination is already visible, Hover can point to it even when another item is named **Loading**. It cannot approve a click while waiting. If Vision initially sees an empty window or the requested destination and Accessibility then exposes the destination directly, Hover can point to that destination after two native reads. This transition cannot authorize a click. A changed window, document or URL still stops the route. A page with ordinary controls and no recognized loading message can still appear ready before all content arrives.

### Phase 53 — Find a centered destination after loading

Try **Navigate in this window to Preferences** while a Mac window shows a loading message. When the button appears below the toolbar, Hover may switch from reading text with Vision to reading native controls with Accessibility. Hover now handles that switch when Vision sees the title and loading text, even if the title is split into several words. If Vision misreads the title, Hover can recognize it by its position inside the matching title-bar label. It requires two matching native observations of the destination in the same window. This switch can only locate the destination. If only an intermediate button appears, the window changes, or the destination disappears, Hover stops without clicking.

### Phase 54 — Find controls when a toolbar stays visible

Try **Navigate in this window to Preferences** when the window itself is named **Preferences**. Hover can distinguish the title from the native button when a separate title-bar label confirms the position of the text Vision read. Two matching native controls in the requested area still require clarification.

If a toolbar stays visible during loading, Hover can now locate the destination when Accessibility takes over from Vision. Each existing native button or link must keep its role, label and position. Hover still requires two matching native observations of the destination in the same window. This transition can only point to the destination. It cannot click through a loading screen.

### Phase 55 — Choose between controls with the same name

If **Navigate in this window to Preferences** finds more than one match, Hover suggests positions that identify one visible control. Repeat the request with a position after the control name, for example **Navigate in this window to Preferences in the middle right** or **Find Preferences in the middle right in this window**. Hover checks the window again and points without activating the destination.

A position with two matches is omitted even if one is clipped or unverified. If no position singles out a visible control, bring one match fully into view or try **Number the controls in this window**. Suggestions do not grant permission for any clicks.

### Phase 56 — Tell a button from a link

When a button and a link share a name and position, type **Find Preferences as a link in this window** or **Navigate in this window to Preferences as a button**. You can combine the type with a position, as in **Find Preferences as a link in the top left in this window**.

Hover checks the current window again using native control types. It points only when one visible control matches. A type request cannot open an app, follow a path, or click anything. If the type is unavailable or the match is still ambiguous, try **Number the controls in this window**.

### Phase 57 — Locate buttons and links by voice

During a provider voice call on Mac, use Safety mode with **Read the active window** on. Say **Navigate in this window to Preferences as a link** or **Navigate in this window to Preferences as a button in the top right**. Use the label on your screen. If Hover needs a position, repeat the full request including both the type and position.

Hover checks the native control in the current window and points without clicking. A missing type, ambiguous match or wrong position stops the request. The provider must forward the full wording. These requests cannot include an app launch or intermediate steps. Local dictation and requests beginning with **Find** remain outside this voice shortcut.

### Phase 58 — Catch up during a visual watch

Start **Watch this window for visual changes** on Mac. During the watch, choose **Recent changes** in the expanded controls or type **What changed recently?** to see up to three verified changes, newest first. **What changed?** still shows just the latest change.

Hover keeps these summaries in memory for that watch. They describe areas, control types and status changes without saving screenshots or repeating control labels. The history hides while the window is being checked and clears when the watch ends. The question does not start a watch or call a provider.

### Phase 59 — Watch one part of a window

Try **Watch this window for visual changes in the top right for two minutes**. Pick one of nine areas. Use top, middle or bottom with left, center or right. Say **center** for the middle square. The usual one-to-five-minute limit applies. The timer shows the selected area.

Hover samples the whole window locally and reports only changes in that area. A control belongs to the area containing its center. Safety checks still cover the entire window. A dialog anywhere stops the watch. From the compact bar, open the conversation to see **Recent changes**. Expanding the panel no longer asks macOS to focus the command box.

### Phase 60 — Change the watch area while it runs

During a verified visual watch, open the conversation and choose **Watch area**. Pick a square on the grid or return to **Whole window**. The timer keeps counting down. Hover clears the previous area’s history and counts, then verifies a new baseline before reporting changes. The final counts cover only the last area. If time runs out before it settles, Hover tells you it could not verify that area. The picker is unavailable while Hover rechecks the window.

Changing the reporting area never selects another window, extends the watch or sends keyboard or mouse input. The original window, image permissions and Safety mode are still required. This control is local to Hover. It does not enable spoken or remote changes.

### Phase 61 — Find a visible control by voice

During a provider voice call in Safety mode on Mac, enable **Read the active window** and say **Find Preview in this window**. If several controls match, try **Find Preview as a link in this window** or **Find Preview in the top right in this window**. Hover points to a single verified match. If it cannot see the control, bring it into view and repeat the request.

This spoken shortcut cannot launch another app, use a **via** path or click a disclosure to search for a missing control. The provider must pass the request as a single desktop call. Local dictation is unchanged.

### Phase 62 — Clarify a spoken Find

When Hover asks which of two visible controls you mean, say **the link**, **the button**, **the one on the right**, **the left one**, **the top one** or **the bottom one**. Hover checks the window, control types and positions again before pointing. It never clicks either match.

Reply on the same provider call within a minute. Stop, a different task or a changed window can invalidate the choice. If the controls move or the choice is unclear, repeat the full Find request.

### Phase 63 — Open an app and point by voice

In a provider call with Safety mode and **Read the active window** enabled on Mac, say **Open Notes and find Search in this window**. Review the app on screen. If you approve, Hover opens the app, checks its window and points to the visible control. It does not click it or search hidden panels.

Use one supported app and one label. Keep **in this window** at the end. If two controls match, a short reply such as **the left one** checks the same window again without opening the app a second time. Denying the request stops it before launch.

### Phase 64 — Ask where a button or link is

Type or say **Show me the Downloads button in Safari** or **Where is the Preview link in this window?** Name a button or link and its app or window. You can narrow the location with **Where’s the Preview link in the top right in this window?**

In Safety mode, an app name triggers a local review before the app opens. For **this window**, Hover checks the current window directly. Both requests only point. Hover needs a visible control whose native type matches your wording. If the type is unavailable, use the numbered control map. Voice requires a provider call.

### Phase 65 — Take over a spoken navigation step

During a provider voice call in Safety mode, say **Navigate in this window to Preferences via More**. When Hover offers to click More, select **I’ll do this step** on the Mac. Wait for the card to change, open More yourself, then choose **Resume navigation** on that card. The manual countdown starts when you take over and lasts up to 45 seconds within the route’s time limit.

The assistant cannot approve or resume the step by voice. Hover checks the window and looks for the destination again. If another click is needed, it requires a new review. You can cancel the manual step or stop navigation at any time.

### Phase 66 — Locate a control by region

In Safety mode, try **Show me the Preferences link in the middle right** or **Where’s the Preferences button in the middle left?** You can also say these during a provider voice call. When you name only a region, Hover looks in the current window. It checks both the control type and its position and never clicks. If you’re unsure of the position, ask **Number the controls in this window** first.

### Phase 67 — Change the watch area by typing

During a visual watch, open the conversation and type **Watch the top right instead**. To return to the full view, type **Watch the whole window instead**. Use the same nine areas as the Watch area picker. Each switch clears the old history and keeps the original window and deadline.

These commands stay local. They cannot start a watch or change a different one. If the window is being checked, wait until the picker returns. If the area changed while you were typing, clear the draft and retype the request for the current area.

### Phase 68 — Wait for a control in part of a window

On Mac in Safety mode, enable **Read the active window** and type **Watch this window until the Preview button appears in the top right for two minutes**. Leave out the area to check the whole window. The default is one minute, with a maximum of five minutes. Hover checks immediately, so a control that’s already there can qualify.

Hover reads native controls locally once a second. It points only after two consecutive matching reads and never clicks. Moving or resizing the window requires fresh matching reads. Hover stops if two controls match in the chosen area, a dialog appears, focus leaves the window, or the title or page changes. In browsers and apps with embedded web content, it requires one visible web area with a readable address. Multiple visible frames or an address change, including a fragment change, stop the watch. Hover compares a local fingerprint of the address between reads. Same-address content updates are allowed. Use **Stop** to end the watch early.

To change the target, type **Watch for the Options button instead**. The original window, area and deadline stay fixed. Longer watches are local typed requests. The existing short **Watch for** command is still available during voice calls.

### Phase 69 — Return to a manual step after switching windows

If you choose **Resume navigation** while a different window is in front, the manual review stays open. Return to the original window yourself and choose **Resume navigation** again. Switching windows does not restart the manual countdown. You can still cancel or stop the task.

Hover does not switch windows for you. After resume, it rechecks the window and the result of your step. If focus changes again or the result is unsafe or unclear, it stops without replaying the skipped click.

### Phase 70 — Open an app and wait for a control

In Safety mode on Mac, type **Open Notes, then watch this window until the Preview button appears in the top right for two minutes**. Substitute a supported app and a control you expect to appear. Review the app and time limit before allowing the launch. Denying the request leaves the app unopened.

The timer starts after Hover verifies the opened window. Hover points without pressing the control. The same focus, web page and two-read checks as Phase 68 apply. App watches require local typed input with screen access and Device only turned off.

### Phase 71 — Keep watch history on the same web page

During a timed Mac watch for visual or layout changes, Hover checks the web address locally before comparing samples. If you switch to another page with the same window title, Hover stops. Start a new watch for the new page. A temporary read failure or a change of watch area does not reset this check.

A browser or embedded web view must expose one visible web area with a readable address. Multiple visible web areas, including embedded frames, stop the watch. A change at the same address can still appear in the history. Following windows in one app starts a fresh comparison when the window changes.

### Phase 72 — Stop after the first verified change

Type **Watch this window for the first visual change in the top right for two minutes** in Safety mode on Mac. Omit the area for the whole window or the duration for a one-minute limit. The same local sampling and permission requirements as Phase 44 apply.

Hover establishes a baseline, then ends the watch when it verifies a control layout change or a persistent visual change in the chosen area. It reports the change without clicking. A brief flash can be missed. An accepted area change takes priority over a result still being checked. It starts a fresh comparison without extending the timer, so the new area may time out before verification.

### Phase 73 — Watch for a control by position during a call

Say or type **Watch for the Preview button in the bottom left**. Use one of the nine window areas. Hover checks the current window for up to 20 seconds and points only after it sees one matching control in that area twice. It never clicks.

During that watch, **Actually, the Options button instead** on the same provider call or **Watch for the Options button instead** in the conversation changes the target and keeps the area. Use the typed Phase 70 request to open an app first.

### Phase 74 — Recover from a temporary Accessibility read failure

On Mac, short watches with a named area use Accessibility throughout, even when a loading window fills with controls. Once a scoped or timed control watch has verified its window, Hover can retry up to two temporary read failures within the original time limit. It keeps the window and page checks in place and requires two fresh matching observations before pointing. A failed first read, a focus change or a protected window stops the watch.
A scoped Mac watch requires native controls. In a browser it also requires one visible web area with a readable address. A missing or ambiguous page stops the watch.

### Phase 75 — Change the target and area during a control watch

During a watch that started with a named area, say **Actually, the Details button in the bottom right instead** on the same call or type **Watch for the Details button in the bottom right instead** in the active conversation. If you leave out the area, Hover keeps the current one.

The correction replaces any remaining guidance steps. Hover keeps the same window and time limit and waits for two new matching reads before pointing. It does not click or launch another app.

### Phase 76 — Find buttons and links across apps

Type **Find the Search button in Notes, then find the Downloads link in Safari.** Substitute visible control names from two to four distinct supported apps. Use Guide or Dry Run to preview the order.

In Safety mode on Mac, enable screen access and turn off Device only. Hover checks the full request before opening any app. Review each launch separately. Hover points to the specified type of control without clicking. A missing control, denied launch or change of focus at handoff stops the route. Apps already opened stay open. For voice, use a Safety call and exactly two different apps. Say both lookups in one request. Each launch still needs separate on-screen approval. Use typed requests for three or four apps. After all visits succeed, Hover lists the areas in order without repeating control labels. Each area describes where the control was during that visit. An edit before launch updates that visit after fresh approval. Redirecting while Hover is searching ends the route and skips the list.
Use separate requests for a web search and an app visit. Mixing them in a control route stops the whole request.

### Phase 77 — Stop at the first layout change without images

On Mac, type **Watch this window for the first layout change in the top right for two minutes** in Safety mode. Omit the area to watch the whole window. The default is one minute, with a five-minute maximum.

Hover uses Accessibility with screen access enabled. It checks the entire window for safety and compares the selected area's controls and status changes locally, including menus, loading indicators and errors. Two matching reads establish a baseline and two matching reads confirm a change. Hover reports the first verified change and stops without clicking. Color-only changes require the visual watch.

### Phase 78 — Review recent layout changes

Type **Watch this window for changes in the top right for two minutes** on Mac. Hover checks the whole window for safety and reports changes in the selected area. Leave out the area to follow the whole window.

The countdown shows how long the watch has left. Choose **Recent changes** or type **What changed recently?** for up to three verified summaries, newest first. Hover clears the display when the watch ends or updates stop arriving.

First layout change watches also show the countdown while waiting. They end as soon as the first change is verified, so the result appears directly in the final answer.

### Phase 79 — Change the layout watch area

On Mac, open the conversation and choose **Watch area** or type **Watch the top right instead**. To reset the scope, type **Watch the whole window instead**. This also works while waiting for the first layout change. Hover keeps the same window and deadline, clears the old history and verifies a fresh baseline before counting changes. Layout watches continue without images.

### Phase 80 — Open an app and watch its layout

In Safety mode on Mac, type **Open Notes and watch this window for the first layout change in the top right for two minutes**. Review the app, area and duration before opening it. For a running summary, try **Open Notes then watch this window for changes**.

Hover checks the opened window before reading its controls. Switching windows stops the watch. The watch uses Accessibility without sampling images, clicking or typing. Use the local text box for these requests.

### Phase 81 — Find a button or link by app and area

Say or type **Find the Downloads button in Safari**. If two controls have the same name, add an area such as **in the top right**. You can put the area before or after the app name. To stay in the active window, try **Find the Preview link in this window**.

Hover reviews the app launch before opening it and points without clicking. Use a button or link label, with no extra steps.

For a literal label ending in a role word, omit the article. **Find Copy link in this window** looks for the label “Copy link”. **Find the Copy link in this window** looks for a link named “Copy”.

### Phase 82 — Check the window before retrying a scan

When the agent knows both Mac process and window IDs, it checks them before each scan and retry. If the window changes while a read is queued, Hover stops. A transient scan failure can still retry in the same window without repeating an app launch.

### Phase 83 — Narrow a timed control watch

Type **Watch this window until the Preview button appears**. While it runs, type **Watch for the Options button in the bottom left instead**. Hover keeps the same window, document and deadline. It needs two new matching reads in the chosen area before pointing. Later corrections keep that area unless you specify another.

A short **Watch for** request that starts without an area can only change controls. Name an area at the start to change areas later.

### Phase 84 — Return a control watch to the whole window

During an area watch, type or say **Watch for the Preview button in the whole window instead**. Hover searches the same window and document without the area filter. Two matching controls stop the watch without pointing. Leaving out **in the whole window** keeps the current area. The original time limit still applies.

### Phase 85 — Stop navigation when a page changes under the same title

When macOS identifies a single visible web page, Hover compares its local address fingerprint while navigating and again before the agent sends input. If the fingerprint changes, disappears or becomes available partway through, start a fresh request. A matching title alone cannot carry approval to another identified page.

This check cannot distinguish pages that expose the same address or never expose an address. Existing control and window checks still apply.

A legitimate link to a new address also ends the current route. A disappearing web area or a second visible web area can stop an in-progress review, even during a refresh. Wait for the page to settle before asking again.

### Phase 86 — Check the result of one reviewed click

Type **Click Tools in this window and expect Preferences** in Safety mode on Mac. Use the exact name of a visible navigation button and the name of a button or link you expect to appear. Guide and Dry Run preview the request without reading the screen.

If the expected control is already visible, Hover points without clicking. Otherwise, review the single click. Hover then requires the same control on two consecutive checks of the same window and page. If only text matches before review, Hover stops without clicking. It stops on ambiguity, a different window or a changed page. Menu items and plain text do not count. Verification ends within eight seconds, so slow results may need a separate Find request. A missing result does not undo the click or trigger another one.

### Phase 87 — Correct a control before opening an app

Type **Find the Search button in Notes, then find the Downloads link in Safari** in Safety mode. On each app’s approval card you can choose **Change target**, enter just a new control name, then select **Review change**. For example, replace Downloads with History.

Hover keeps the same app, control type, area and remaining steps. The old approval expires immediately after a valid change. Check the new card and approve or cancel. One correction is available per app. Changing a name never opens an app by itself. Hover points without clicking.

### Phase 88 — Wait in one app, then find a control in another

In Safety mode on Mac, type **Open Notes and watch this window until the Search button appears, then find the Downloads link in Safari.** Use two different supported apps. The watch lasts one minute by default. You can add **in the top left for two minutes** before the comma.

Review each app separately. Hover waits for two matching checks in the first window before asking to open the second app. Keep the first window in front through the second approval. Because a second launch is planned, taking over with your mouse or keyboard can pause the watch. Resume before the timer expires. Changing the watch target drops the second step. Expiry, cancellation or a lost window stops the route. Hover points without clicking. Guide and Dry Run preview both steps.

### Phase 89 — Watch for visible text

With **Include window images** and Screen Recording enabled, type **Watch this window until the text Ready appears in the top right** in Safety mode on Mac. Keep the same window in front. Hover reads the whole window locally, even when you name an area. The default is one minute. Add **for two minutes** or choose up to five minutes. Use Stop to end early.

Hover points only after two consecutive matching text reads. This is a visual hint. It does not verify a clickable control or click it. Multiple matching OCR results in the selected area, a protected window or a change of focus stop the watch. Hover skips text covered by accessible controls, including editable fields. A match elsewhere can still be reported. No app launch, remote model or image sharing is involved. On X pages where local text recognition is disabled, Hover stops and suggests a named control. Choose either “the text Ready” or “the Ready button”. For a button whose name begins with Text, use the short watch “Watch for the Text Size button”. For accessible controls, use **Watch this window until the Ready button appears**.

### Phase 90 — Change what a text watch looks for

During a text watch, type **Watch for the text Finished instead**. Add an area before “instead” to move the search, for example **Watch for the text Finished in the middle right instead**. Use **in the whole window** to remove the area restriction.

Hover keeps the window, deadline and image permissions. It discards any earlier match and requires two new reads. To switch between a text hint and an accessible control, stop and start a new watch.

### Phase 91 — Watch for either of two controls

In Safety mode on Mac, type **Watch this window until the Ready button or the Retry link appears**. Use two different named controls with their roles. Add **in the middle right for two minutes** to limit both to the same area. The usual one to five minute limit applies.

Hover reports which control appeared first or second in your request and points after two consistent reads of that control alone. If both appear together, Hover stops. This watch uses local accessibility data and stays in the active window. It cannot open another app or click. See Phase 98 to replace both targets.

### Phase 92 — Ask about a watch timer

During a control or text watch that accepts corrections, type **How long is left?** or **How much time is left?** for an estimate based on the last local update. When a voice watch accepts corrections, use the same question in that call. The voice shortcut is available between checks and can be unavailable during a recheck. Hover checks the original timer without extending it or changing the target. This shortcut does not apply to approval cards or two-outcome watches.

### Phase 93 — Find another control after a reviewed click

In Safety mode on Mac, type **Click Tools in this window and expect Preferences, then find General**. If Preferences is already visible, Hover skips the click. Otherwise review the single Tools click. After checking that Preferences is stable, Hover looks for General twice in the same window while Preferences stays visible. Use a button or link for Preferences. The final control can also be a tab. Hover points to General without opening it. If the checks fail after the click, inspect the window before repeating the request.

### Phase 94 — Name the app first when finding controls

Try **In Notes, show me the Search button**, **Where’s Safari’s Downloads link?** or **In this window find the Preferences button in the top left**. These questions use the same button and link checks as Find. In Safety mode, Hover asks before opening a named app, then points without clicking. Use “this window” to stay in the current app.

### Phase 95 — Find a hidden control

In Safety mode on Mac, type **Help me find Advanced Settings in this window**. Hover points if the destination is visible. Otherwise it looks for **Show Advanced** or **Expand Advanced** before trying a generic button such as **More**. For multiword names, Hover checks for Show or Expand followed by the first word if that word has at least four characters.

Review each proposed button separately. Hover stops after two steps or sooner if the choice is unclear, the view repeats or the window changes. It never clicks the destination. Guide and Dry Run preview this behavior.

### Phase 96 — Use selected text from TextEdit

Select one short line in a standard TextEdit document. In Safety mode on Mac, type **Copy the selected text from TextEdit to a new Apple note** or **Copy selected text from TextEdit to a new reminder**. The selection must be accessible and pass the same checks as a Preview selection.

Review the text before approving. Notes and Reminders may sync with other devices. Hover checks the window and selection again before writing once. It leaves the document and clipboard alone. Decline to cancel. Guide and Dry Run show the route without reading the selection.

### Phase 97 — Start a timed control watch during a call

During a Hover call on Mac, say **Watch this window until the Preview button appears in the bottom left for one minute**. Use Safety mode with **Read the active window** enabled. Keep the window in front. Hover uses local accessibility data and points after two matching reads. It never clicks. Say **Watch for the Details button instead** to change targets between reads. The original timer keeps running.

The default is one minute. Fish Live 3 allows one minute and the other call modes allow up to four. Type a request for up to five minutes. Only one named control in the current window is supported during a call. Type requests for text, image changes, pairs of controls or opening another app.

### Phase 98 — Change both targets during a watch

While watching for either of two controls, type **Watch for the Ready button or the Retry link in the middle right instead**. Leave out the area to keep the current one or type **in the whole window** to clear it. Type **How long is left?** to check the timer.

Hover keeps the original window and deadline. It starts checking both new controls from scratch and needs two matching reads. If both appear, Hover stops. To switch to one control or text, stop and start a new watch.

### Phase 99 — Verify two reviewed steps in one window

In Safety mode on Mac, type **Click Tools in this window and expect Preferences, then click Preferences and expect General**. Hover checks for Preferences before proposing Tools. After verifying Preferences twice, it checks for General before proposing Preferences. Each click gets its own review. If the result is already visible, Hover skips that click.

The second button must match the first expected control. Hover checks the same window and page throughout and points to the final control after two matching reads. It never clicks the final control or retries an uncertain click. Declining a later step leaves earlier actions in place. Guide and Dry Run preview both steps without reading the window.

### Phase 100 — Verify a single click during a call

In Safety mode on Mac, say **Click Tools in this window and expect Preferences**. Hover skips Tools if Preferences is already visible. Otherwise, review Tools on screen and choose **Approve once** or cancel. Spoken approval cannot authorize the click.

Hover verifies Preferences twice in the same window and points to it. If verification fails, check the window before asking again. Hover never repeats the click. Ask for this action by itself. Longer click sequences still require typed input.

### Phase 101 — Listen for either outcome during a call

Say **Watch this window until the Ready button or the Retry link appears**. Hover reports which control stayed visible for two checks and where it appeared. If both appear together, the watch stops without choosing. Nothing is clicked.

Name both controls when changing a pair. To replace both choices, say **Watch for the Done button or the Help link instead**. The original time limit still applies. Use Safety mode with the same window in front. This works with accessible controls only. No app launch or image reading is included.

### Phase 102 — Watch locally for either of two phrases

In Safety mode on Mac with **Include window images** and Screen Recording enabled, type **Watch this window until the text Ready or the text Failed appears in the middle right**. Hover reads the whole window locally. It points only after the same phrase appears alone in the same place twice. Use distinct phrases. If both appear together, including when one phrase also matches inside the other, Hover stops. A text match does not establish that a control works. Nothing is clicked or shared with a model.

Change both choices with **Watch for the text Completed or the text Cancelled instead**. The original deadline remains in effect. Keep the same window in front. Use a separate control watch for buttons and links.

### Phase 103 — Continue to another app only on the first outcome

In Safety mode on Mac, type **Open Notes and watch this window until the Search button or the Retry button appears, if the first appears then find the Downloads link in Safari**. Review Notes first. Only Search appearing alone for two checks offers a separate Safari review. Retry appearing alone ends the task in Notes. If both appear together, Hover stops.

Changing either target requires replacing the pair and cancels the Safari step. The same deadline covers both apps. Keep the first window in front until you approve the second app. Hover points without clicking. Guide and Dry Run show the condition without opening apps.

### Phase 104 — Ask about one part of the window

In Safety mode on Mac, type **What am I looking at in the top right?**. Hover checks the foreground window twice using local Accessibility data. It reports control counts and status in that area without including labels or taking screenshots. A dialog anywhere in the window stops the check. It sends no input and ends after the overview. Use **What am I looking at?** for the whole window.

### Phase 105 — Check the remaining watch time

During a timed visual, layout or follow watch, type **How long is left?**. Hover answers locally from the latest countdown without interrupting the watch or extending its deadline. If the watch changes or stops while you type, Hover keeps your question for review.

### Phase 106 — Ask about a region during a call

In Safety mode on Mac, ask **What am I looking at in the top right?** during a call. Hover checks that region twice using Accessibility. The voice provider receives a short summary of control counts, types, positions and status. This check sends no control labels, screenshots or input. Use the typed overview for a local answer or the whole window.

### Phase 107 — Move a watch without repeating its targets

During a timed or region-specific control or text watch, type **Watch the middle right instead**. Type **Watch the whole window instead** to widen the search. Hover keeps the original target or pair and deadline. It requires two fresh matching checks after the change. Changing the area cancels any planned follow-up in another app.

### Phase 108 — Redirect a control watch by voice

During a timed or region-specific control watch in a call, say **Actually, watch the top right instead** or **Watch the whole window instead**. This changes only the area. Hover keeps the same control or pair and the original deadline. The first reply confirms the request. Wait for a verified match before acting.

### Phase 109 — Find a control after a reviewed voice action

In Safety mode on Mac during a call, say **Click Tools in this window and expect Preferences, then find General**. If Preferences is already visible, Hover skips Tools. Otherwise it waits for your on-screen approval before clicking Tools once. It checks Preferences twice, then locates General in the same window without clicking it. A second click still requires a typed request.

### Phase 110 — Continue on the second outcome

In Safety mode on Mac, type **Open Notes and watch this window until the Search button or the Retry button appears, if the second appears then find the Downloads link in Safari**. Hover offers a separate Safari review only when Retry appears alone twice. Search skips the second app. Both appearing together stops the watch. Changing the targets or area cancels the follow-up. Neither control is clicked.

### Phase 111 — Reveal a control during a call

In Safety mode on Mac, say **Help me find Advanced Settings in this window**. Hover points if the control is visible. Otherwise it can offer up to two steps to reveal it, each requiring your approval on screen. It never clicks the destination. For pointing alone, say **Find Advanced Settings in this window**.

### Phase 112 — Check the current watch

Type **What are you watching?** or **Where are you watching?** during a timed watch. Hover reports the kind of watch, its area or window number and the time left locally. When following a window, Hover reports its number. It leaves out target names and window titles and keeps the original deadline. With no watch running, Hover says so locally.

### Phase 113 — Ask about a control watch by voice

Voice status covers only control watches started in the same call. Ask **What are you watching?** Hover reports the number of targets, the area and the remaining time without repeating labels or starting another inspection. If a correction is pending, wait for the update and ask again.

Type **Guide me to the More button then the Preview button for two minutes** to follow two to five controls in the current Mac window. Steps must stay in the same window and page without opening a dialog. The full sequence shares one deadline of one to five minutes. Hover points without clicking. Each next control must appear after the previous step. Changing the target or area cancels the remaining steps unless you name the current step when changing areas.

During a Safety call, say **Guide me to the Tools button then the General button for one minute**. You operate the controls. The whole sequence must fit the call’s watch limit. Hover only points and stops when the window or page changes.

Visual watches can detect a stable change beside a small animation in the same area. Hover checks four parts of each area independently and reports only the area name. Heavy motion in the same part as the update can still hide it.

During a timed guide, ask **What are you watching?** in the same call or type it during a local guide. The answer includes the current step and count. A target or area correction replaces the rest of the guide under the original deadline.

Ask **Where is Preferences in this window?** or **Where can I find Preferences in this window?** to locate a visible control without naming its type. Hover does not open hidden controls or click the destination. If there is more than one match, specify a button or link, or ask **Where’s Preferences in this window in the top right?** You can also put the area before “in this window”.

A first visual change watch waits for eight consistent samples of a pixel change before stopping. Hover varies the time between samples to reduce false alerts from blinking indicators. Confirmation takes at least 2.8 seconds plus processing time. Some animations can still look stable. A change near the deadline may arrive too late to verify. Continuous monitoring and control layout checks keep their original timing.

For a timed guide, type or say **Guide me to the More button in the top left then the Preview button in the top right for one minute**. Each step checks its own area. Without an area that step checks the whole window. A later control must first appear in its requested area after the previous step. The timer covers the whole guide. Hover points and you operate the controls.

To change just the current guide step, type or say **Watch the top right for step two instead**. To change the current control, type or say **Watch for the Help button in the top right for step two instead**. Omit the area to keep the current one. Hover rejects a control already named in a later step and keeps the current guide running. Hover accepts the step number only while that step is active. It checks the control again and keeps the later steps and the original deadline.

If you handled a step yourself, type or say **Skip step one** while that numbered control step is active. Hover checks the next control twice in its own area under the same deadline. It does not count the skipped step as verified. Text checks and the final step cannot be skipped. A skip applies only to that step. If it has already advanced, the next step stays active. Use Stop to end the guide.

To check both sides of a transition, type **Watch this window until the Loading button disappears and the Preview button appears for one minute**. Hover checks twice that Loading is visible without Preview and then twice that Preview is visible without Loading, then reports where Preview appeared. A stable neighboring control is required throughout. Hover indexes visible controls once per comparison to avoid repeated scans in crowded windows. No input is sent.

For a reviewed handoff, type **Open Notes and watch this window until the Loading button disappears and the Preview button appears, then find the Downloads link in Safari**. Choose controls that exist in your apps. Review each launch separately. Keep the first window active through the second review. The one-minute watch starts after the first launch and includes the second review. To extend it, put **for two minutes** before the comma. Hover points only in the second app and never clicks.

The area can also come before the event, as in **Tell me when the Text Size button in the top left shows up**. Name the area once. A name ending with a control type such as “button” refers to a native control. Disappearance alerts always cover the whole window.

Try **Tell me when the Preview button shows up in the top left** by voice or keyboard. For disappearance alerts, type **Let me know when the Loading button goes away**. These requests watch one named control in the active Mac window for one minute by default. They never click.

On Mac, type **Let me know when the Loading button changes to the Preview button** or **Tell me when the Loading button is replaced by the Preview button for two minutes**. Hover checks that Loading disappears and Preview newly appears in the same window. This describes what is visible and does not prove the controls are the same object. Hover never clicks or switches apps.

On Mac, type **Watch this window until the Loading button disappears for one minute**. Hover needs two matching views of the control, then two without it, with another labeled control steady throughout. It reports visibility only. This does not prove that a task succeeded. No clicks, text recognition, or app switches.

During a timed control guide, type or say **Pause the guide**. An in-flight check may finish. Once paused, Hover starts no new screen reads for the guide. The original timer continues. **Resume the guide** rechecks the same window and requires two fresh matches. A changed window, title or page can end the guide on resume. You cannot pause the text recognition step. Saying **pause** alone stops the task.

On Mac, type **Watch this window until the text Ready appears in the top right for one minute, then point to the Help button**. With Include window images enabled, Hover checks the phrase twice locally, stops reading images, then verifies the control twice anywhere in the same window. To narrow the second check independently, end with **then point to the Help button in the bottom right**. Both steps share the timer. Hover never clicks. An ordinary watch correction cancels the follow-up.

To branch on a visible status, type **Watch this window until the text Ready or the text Failed appears for one minute, if the first appears then point to the More button**. Use **if the second appears** to follow the other status. Hover checks for the control only when the selected phrase appears alone twice. If the other phrase appears alone twice, Hover points to that text and ends the watch without checking the control. If both appear together, Hover stops.

### Picking a window for follow-up questions

On Mac, type **Pick window via Accessibility**, select a window, then choose **Scan locally**. Review the coverage and field counts before deciding whether to share the text. After approval, bring that window forward for **What am I looking at?** or a watch in the same chat. Hover stops if another window of the same app is in front. Explicit app targets and following app switches have their own rules.

For an unsent draft, Hover may ask you to **Review draft again** once if a button shifts or a time label changes. Check the destination and text again. A changed page or destination stops the draft.

### Phase 140 — Save and sync indicators

On Mac, type **Watch this window for visual changes**. Ask **What changed?** or **What changed recently?** during the watch. Hover can now report when a saving, saved, syncing, synced, save failure or sync failure indicator appears or disappears, even if the controls stay in place. **What am I looking at?** lists the indicators currently visible.

Hover checks for matching English text exposed through Accessibility on two consecutive reads. A regional watch only reports indicators in its area. The summary uses fixed categories and omits filenames and surrounding text. An indicator describes what the app shows. It cannot verify that a file reached disk or the cloud. Hover skips static text centered inside a detected control to avoid counting captions. Standalone text can still resemble a notice. Custom graphics, other wording and brief notices can be missed.

### Phase 141 — Progress bar ranges

On Mac, try **Watch this window for visual changes**, then **What changed recently?** Hover reports a single progress bar in the watched area in 25% bands after two matching readings. **What am I looking at?** gives the current snapshot. A reading of 100% means the bar shows its maximum. It does not confirm the operation succeeded.

Hover checks numeric Accessibility values for up to four visible bars per window scan. If multiple bars are detected in the watched area or the range is unavailable, Hover reports generic progress. A bar at its minimum also stays generic unless the app explicitly marks it as determinate. Only the band reaches the summary, without the bar label or raw values.

### Phase 142 — Watch for a screen state

On Mac, enable screen access, choose Safety mode and type one request in Hover. Device only works with these watches. Hover checks Accessibility in the active window without taking images, sending input or calling a provider.

- **Tell me when the progress bar reaches 100%**
- **Let me know when it says saved** (also **saving**, **syncing** or **synced**)
- **Watch this window until loading stops**
- **Tell me when a sync failure appears** (also **a save failure appears** or **an error appears**)

Use any of the three openings above. The default is one minute. Add an area before an optional duration of one to five whole minutes, for example **Watch this window until it says saved in the top right for two minutes**. Changing the area starts a fresh comparison and keeps the original deadline. Use Stop to cancel.

Hover requires two matching readings. Hover reports whether the state was visible on the first verified reading or a later one. After a brief Accessibility interruption, it checks the same window and area twice again. It can compare those observations with an earlier verified reading, but cannot tell when or why the screen changed.

Loading must first be visible twice and then absent twice. A visible progress bar counts as loading even at 100%. If a finished bar stays on screen, use the 100% watch instead. A maximum requires one readable bar in the area. Conflicting save or sync notices prevent a match for that category. A timeout means Hover could not verify the requested state. These observations describe the screen only. A full bar or a Saved notice cannot prove an operation succeeded.

### Phase 143 — Change a screen state watch

During a verified Mac screen state watch, type **Watch for sync failure instead** or **Actually, tell me when it says saved**. Ask **What are you waiting for?** to see the current goal, area and remaining time in Hover. The question stays local.

The short form accepts **100%**, **loading to stop**, **an error**, **saving**, **saved**, **save failure**, **syncing**, **synced** or **sync failure**. You can also prefix a Phase 142 request with **Actually,** without adding an area or duration. To change the area separately, type **Watch the top right instead**. Wait for verification before another correction.

The window and deadline stay fixed. A correction resets the comparison and history. Hover needs two fresh matching readings and identifies a state already visible on the first verified reading. For loading to stop, Hover must see loading again first. Stop still cancels the watch. Corrections cannot request clicks, custom text or another app.

### Phase 144 — Review a Local Voice correction

On Mac, use **Device only** and **Safety** with screen access. Start a watch by typing **Tell me when it says saved** in the console. Once Hover verifies the window, open **Session → Local Voice** and check for **This watch only**. Record or type one command, review the transcript and choose **Run reviewed command**.

Try **What are you waiting for?**, **How long is left?**, **Watch for sync failure instead** or **Stop**. Reopen Local Voice for each turn. While a change is pending, voice commands including **Stop** are unavailable. Use the console **Stop** button to cancel immediately. Auto-send and follow-ups are off. Only the current verified goal and area accept the command. If either changes, reopen Local Voice. The original window and timer stay fixed.

Local Voice works outside calls. Live calls require a network connection and are unavailable in Device only. Voice cannot start a screen state watch. The linked commands use no planner, provider, window images or desktop input.

### Phase 145 — Check a finish condition

In the Mac console, use **Device only**, a configured Local planner and **Safety** with screen access. In a native app with one visible button named Refresh Metrics, try **Click Refresh Metrics, done when it says synced**.

Use **Click [name]** or **Click the [name] button**, optionally followed by **and report the result**, then a comma and **done when [state]**. A single named click with a missing comma or unsupported state stops without input. Other desktop actions with a comma and a supported finish state also stop. Ordinary text such as **Open Notes and write groceries, done when ready** keeps its usual route.

Supported endings are **it says saved**, **it says saving**, **it says synced**, **it says syncing**, **a save failure appears**, **a sync failure appears**, **an error appears** and **the progress bar reaches 100%**. Browser pages, launches, multi-step requests, arbitrary text, images and disappearance checks are outside this scope.

Hover checks the active window twice before asking the planner. If the state is already visible twice, it sends no input. Otherwise the planner can propose only the named button once or finish without clicking. After a click, Hover waits up to five seconds for two matching reads of the same window. Stop cancels the wait. If the planner finishes without clicking, Hover checks twice and rechecks once if needed. These checks add no planner turns or clicks. Check the window yourself before retrying an unverified result. A visible notice verifies only what the window showed.

### Phase 146 — Check a reviewed screenshot click

In Mac Safety mode, a local planner task can check the area around a single approved OCR word or grid click when window images and Screen Recording are available. Hover uses a local 96 × 96 window sample, cropped to the target plus a 16-point margin. Two fresh observations must agree on a change from the pre-click sample. The samples must show at least 16 consistently changed pixels. A flash or movement elsewhere cannot confirm the area changed.

Hover still checks for stable window changes through Accessibility when images are off, sampling fails, the crop contains fewer than 16 pixels, or the window title, size or position changes. A partial scan, a capped list of controls or a filled field also ends visual sampling for that click. Hover waits for fresh reads after a transient partial scan. Two matching reads of a dense or capped window can indicate a change without verifying the outcome. A newly opened window must belong to the same app and pass the existing window checks. These observations do not count as visual evidence.

**Area changed** means the pixels changed. **Recognized text changed** means Hover also saw a label disappear or a new phrase appear. Activity records both as changes. A tooltip or a text recognition error can produce either observation, so check the window to confirm the result. When a Calculator key can leave the display unchanged, Hover reports **Clicked once**. For these reviewed Mac clicks, Hover blocks another click during the run in the same window if either target contains the other’s center. This check uses the actual targets without the sampling margin. A follow-up click requires a separate review even when sampling is unavailable. Protected windows, sensitive fields and security alerts stop the check. The samples stay in memory on the Mac and are discarded after the check.

### Phase 147 — Change the next step

During a typed Safety task with Device only and the Local model, use **Change** in the floating bar while the model is thinking, or select **Change step** on an eligible review card and submit with **Apply change**. Enter one short constraint such as “Sort by lowest price”. The limit is 128 UTF-8 bytes. An accepted change skips the pending action. Hover reads the same app and window again and stays in that window for the rest of the run. Each further action requires a fresh review.

Typing in the floating bar pauses the task. Press Enter or select **Change**. While Hover checks the change, **Resume** is disabled and **Stop** remains available. Once you see **Queued**, select **Resume** to continue. If the change is declined, edit it and try again. Resume without submitting to discard the draft and continue the original task. Stop cancels the task.

The general planner accepts one change per run, before the first input or after a verified step. It keeps the original goal, prior actions and repeat limits. A change cannot launch an app or URL, approve input, perform general undo, or replace a finish condition. Voice, connected clients and unconfirmed steps cannot use this control. If the field closes before you submit, the draft is discarded.

### Phase 148 — Return to the previous Finder view

When **Change or Go back** appears, type “Go back” or “Undo that step” using the correction controls above. This replaces the pending action. Review **Back** separately. Hover clicks it once and ends the run.

This option lasts up to 45 seconds after the first action in a typed local Safety run. It requires one reviewed Finder toolbar Forward click between two distinct folder titles in the same window. The English Back and Forward buttons must form a pair with only Forward enabled before the click and only Back enabled afterward. Missing native evidence, ambiguous controls, editable fields (including a visible editable Search field) or a changed window prevent the return. Use one request by itself. “Go back, please.” is accepted. “Go back and click Share” is refused.

Hover keeps only in-memory fingerprints for this comparison. Two fresh Accessibility reads must match the original visible state. A match cannot establish file contents, hidden state or changes on disk. Hover never retries Back, sends Command-Z, presses Escape or dismisses a sheet for this request.

### Phase 149 — Point to an unnamed icon

On Mac in Safety mode, try “Where’s the icon right of Downloads?”, “Point to the button left of Total” or “Show me the icon under Status in the top right”. You can also say “above” or “below”. Use the exact visible text. Start with “Point to”, “Where is”, “Where’s”, “Highlight” or “Show me”. An area narrows the icon search, but Hover won’t skip over another visible item to reach it.

Hover checks the active window twice through Accessibility. The text and the enabled, unnamed button or pressable image must share a parent and align within 80 points. Separate groups, duplicate labels, moving controls and ambiguous matches can prevent a highlight. Hover points without clicking or guessing what the icon does. This lookup uses no window images. The icon stays out of the click index and planner.

### Phase 150 — Check a second app after Refresh Metrics

In the Mac console, choose Device only, the local planner and Safety. Keep the source window in front and one standard window of the second app visible. Type “Click Refresh Metrics, done when Hover Peer says synced”. Replace Hover Peer with the exact app name. The button can be Refresh, Refresh Status or Refresh Metrics. Use its exact label. Other endings include “shows saved”, “shows an error” and “shows the progress bar reaching 100%”.

Review both app names before Hover reads their Accessibility content. If the state already appears twice, Hover skips the click. Otherwise, review the single click separately. Hover restores focus to the approved source window and checks both windows again. Hover leaves the second app in the background and checks its state locally for up to five seconds. A verified state means Hover observed it twice. It cannot prove what caused the change. If verification fails, check both windows before trying again.

For the synthetic fixture, compile the same fixture as “Hover Source” and “Hover Peer”. Start the peer with `--peer UUID` and the source with `--source UUID`, using the same fresh UUID. The click creates an empty temporary file named `hover-fixture-UUID`. The peer displays Synced about a second later. Remove that test file after the run.

### Phase 151 — Follow up in the same window

In Safety mode with Device only and the local planner, type “Click Refresh, done when it says synced”. Review the click. Within two minutes, ask “Did that work?” or “What changed?” to repeat the observation without another screen read or model request. Two matching observations cannot establish what caused the change.

For a different button, try “Now click Export, done when it says saved”. Hover checks the original source window again and requires a new review. Export can write or share data, so check the destination before approving. After a two-app check, the receipt identifies the second app as the source of the observation. The next click and its new condition both apply to the original foreground window.

Local Voice shows “This window only · last: Synced” for a current receipt. Review and submit the transcript manually. Start the first command by typing. Plain “Now click Export” without a finish condition is an independent request. It clears the receipt and uses the ordinary review rules. A changed window, expired receipt or repeated click location ends the chain. If stopped during a click, check the dispatch message. An uncertain or unverified receipt can answer questions but cannot authorize another click.

The synthetic Mac fixture supports `--chain`. Its Refresh and Export buttons change an in-memory label to Synced and Saved respectively.

### Phase 163 — Correct a missing target across apps

In Safety mode on Mac, type **Navigate across apps: find Search in Notes then find Downloads in Safari then find Today in Calendar**. If Hover finds Search and the Safari window settles without Downloads or a clear next step, it can offer one correction. Check the locations in the reply. Leave Safari in front and type one of these commands in the console within 45 seconds.

- **Look for History instead** checks the same Safari window twice and points to one visible match. Substitute the control name you want.
- **Skip Safari** leaves Safari untouched and records the skip in the result.

Hover requests fresh approval before opening each remaining app. The original five-click limit still applies. A correction cannot repeat a click or reopen an earlier app. Stop, another request, a changed window or settings, or an unsuccessful correction ends the offer. The offer requires a stable Accessibility view and is unavailable in Device only mode, by voice, or after a click in the stalled app.

### Phase 164 — Locate a visual change

On Mac, **Watch this window for visual changes** and **Watch this window for the first visual change** can report “Visual change in top left near a button.” An overlay can cover the same spot. The location alone cannot confirm what caused the change or whether a control responded.

Hover compares the existing local sample with Accessibility rectangles. A hint requires a nonempty map that stayed stable from the baseline through verification. After a layout shift, the next visual change in each area still counts and establishes a fresh baseline. The smallest mapped element covering at least 75% of the stable changed points can supply a fixed role description. “Outside the mapped controls” means the mapped elements together cover less than 25% of those points. The map may be incomplete. A single sample line, ambiguous coverage, changed geometry or overlap with a known editable or protected field keeps the area-only wording. A control centered outside the selected area or window can suppress a hint where it overlaps the change. Hover never names that neighboring control. Existing safety checks can still stop the watch.

The watch uses no extra capture, OCR or provider request. Labels, window titles and sample coordinates stay out of the description. Quiet, layout and screen-state watches keep their existing behavior.

### Phase 165 — Ask to go somewhere in the current window

Type **Go to Preferences in this window**. You can also start with **Get me to**, **Bring me to**, **Head to** or **Jump to**. These use the same local route as **Take me to**. Include **in this window** to select it. Website and tab requests without that phrase keep their usual routing.

- **Go to Preferences in this window via Tools then Options** requests approval for each navigation click. The five-click limit still applies. Hover points to the destination without activating it.
- **Head to Downloads in the top right in this window** uses one of the nine grid areas. Name the area each time. A previous watch does not select it, and “sidebar” is not a grid area.
- **Jump to Settings in this window as a link** checks for that role without starting a path. Use **as a button** for a button.

These starts are for typed requests. During a pending spoken target change, use **Find History instead**. The new starts do not change voice or approval rules.

For the Phase 163 cross-app correction, **Skip Safari please**, **Skip, Safari**, **Skip Safari now** and **Look for History, instead** follow the same one-use, 45-second rule. A cross-app search that specifies a button or link keeps its own review and reports a missing match without offering this correction.

### Phase 166 — Skip Safari when it keeps loading

During a typed **Navigate across apps** search in Mac Safety mode, Hover can offer **Skip Safari** after locating an earlier destination. Safari must show the same loading message and unchanged Accessibility content throughout the usual wait. If the destination becomes visible and stable during that wait, navigation continues normally.

Leave Safari in front and type **Skip Safari** within 45 seconds. Hover leaves the page alone, records the skip separately from completed destinations and asks before opening each remaining app. The original five-click limit still applies.

This offer only accepts a skip. Looking for a different target requires a fresh request. Stop, a focus change or a failed correction ends the offer. Hover cannot offer this skip after a click in Safari, during a role-specific search, in Device only mode or when the window keeps changing.

### Phase 167 — Recheck earlier destinations

In Mac Safety mode with Device only and the local planner enabled, type **Navigate across apps and recheck: find Search in Notes then find Today in Calendar**. Use two to four different native apps. Ordinary routes keep their original behavior.

After finding the last destination, Hover asks separately before reading each eligible earlier window once through Accessibility. Rechecks never switch apps, click, capture images or use a provider. Cancel to stop. Each earlier app needs one visible window that still matches the original window. The last destination is checked on arrival only.

The receipt lists earlier apps in route order. **Held** means the indexed view stayed identical and the control was unique. **Changed** includes a missing, moved or duplicated control and other content changes. **Unavailable** means Hover lacked safe evidence, including a restricted or incomplete view or a read taking longer than 300 ms. Only a full set of held results verifies the route. Checks happen in sequence, so an app can still change after its check. Voice, browsers, skip and recovery are outside this mode.

### Phase 168 — Your turn

When you choose **I’ll do this step** during typed Mac Safety navigation, the card can show where Hover last saw the control. Check its position in the original window before acting because the layout may have changed. After **Resume navigation**, Hover compares its usual observations and reports whether a new control stayed visible, the view stayed the same or it couldn’t verify a change. Neither the location nor the progress note confirms your click or the app’s response.

## Offscreen Vision check on macOS

Run `node scripts/vision-smoke.mjs "/Applications/Hover Local.app/Contents/MacOS/reflexdesk"` with a build that includes the probe. The executable draws “River Road” and a blue patch into a private AppKit bitmap. It checks Apple Vision text recognition, the indexed text box in the upper-left quadrant and the patch colour. The runner deletes its temporary offline profile and receipt on exit.

A ready result covers synthetic recognition only. The probe opens no window, reads no desktop pixels and neither checks nor requests permissions. Screen capture, occlusion, Accessibility and input remain untested by this check.

## Pausing a desktop task

Type **pause the desktop task** in the composer or say that exact phrase in a call with finalized realtime transcription. Speech targets only the desktop task active when the utterance began. A provider tool call cannot pause a replacement task. The existing Resume button continues an eligible paused task. There is no spoken resume command.

Bare **pause**, **stop** and **cancel** still stop the task. Double Escape still stops it too. MCP uses stop semantics. “Pause the guide” keeps its separate meaning. The pause itself leaves idle, already paused and pending approval states alone. It also skips hands-off work such as text answers and direct browser launches. Approval deadlines keep running. It cannot undo input already sent, and an interrupted gesture can end the task.

In realtime calls, Hover holds a provider Stop for up to 500 ms while waiting for the matching transcript. A successful pause within that window handles the held Stop as part of the same request. If the deadline wins, Hover stops the task and ignores a late pause transcript. A failed pause shows a notice and leaves any provider Stop in force. A Stop arriving after the transcript also counts as part of that pause only while the original task is still paused and the event identifies the first active response to that utterance. An unidentified or different response, a new utterance, or a resumed or replacement task retains normal Stop behavior. Other actions proposed alongside the pause are discarded.

## Phase 173 — Ask where a control is in this window

In the typed console, try “Show me where Preferences is in this window”, “Where do I find the Downloads link in this window?” or “I can’t find Preferences in this window”. You can specify a button or link and a region, such as “in the top left”, before or after “in this window”.

Hover checks the current window for one visible match. If the target is missing or ambiguous, it stops without offering to open a menu. These questions never launch an app, click a control or add a voice command.

## Checking a skipped app on macOS

When a multi-app route finishes after **Skip Safari**, bring the original Safari window forward yourself. Within two minutes, type **Recheck skipped Safari** in the Hover console in Safety mode. Use the app named in the offer. The check is available once for a skipped plain destination. Another request, Stop or a failed check consumes the offer.

Hover checks the same window twice through Accessibility. It requires unchanged window details, permissions and settings, a stable view and one visible match. It never switches apps, repeats earlier steps, clicks, captures pixels or asks a model. A match describes only the current view. A browser tab or document can change without changing the window title, so the earlier page and route remain unverified.

## Phase 175 — Recognizing a return to an earlier appearance

Type **Watch this window for visual changes**. If a highlight disappears or a canvas changes back, **What changed recently?** may say “matching its appearance before change 1”. Hover compares each area's changed points with their colours just before the last visual change in that area. Both samples must match at least 90% of the newly changed points and cover at least 75% of the previous ones. The referenced change may have left the three-entry history.

This describes sampled appearance only. A blinking indicator can match too. It cannot establish that an action succeeded, failed or was undone, and never authorizes input or ends the watch. Accessibility layout changes, moving control outlines, retries and area switches clear the comparison. The watch uses the existing screen and pixel permissions and samples. Changed points and colours stay in memory only during the watch. No extra capture, text recognition or model call is needed.

## Phase 179 — When a watch verified a change

**What changed recently?** keeps up to three entries. “Verified 1:20 into the watch” means Hover confirmed the change one minute and twenty seconds after the watch started. The time rounds down to whole seconds and stays fixed as the countdown advances. The screen may have changed earlier.

When an area returns to an earlier appearance, compare the times if both entries are still listed. The referenced change may have left the list. Switching areas or following another window restarts numbering while the original watch timer continues. Following shows only the latest change.

Quiet mode and first-change answers keep their existing wording. Elapsed time stays in the in-memory summary and adds no clock time, date, capture, permission or stored history.

## Phase 181 — Console controls during a task

In the main console, submit **Please stop**, **Stop.** or **Cancel that** to stop the current task. Bare **Pause** also stops it. Use **Pause the desktop task** for a resumable pause. The Stop button and double Escape still work independently.

When the command field shows **Change next step**, type **Actually, use the Downloads folder** and press Enter. This sends one constraint to the existing local planner checkpoint. It cannot approve an action. If typing paused the task, select **Resume** after Hover acknowledges the change.

A draft started before the checkpoint, a rejected change or an expired checkpoint stays in the field. Clear it and type again at the next checkpoint. Hover never automatically runs the draft when the task finishes.
