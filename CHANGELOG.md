# Changelog

All notable changes to Hover are documented here.

## Unreleased

- Mac visual watches can describe a change near a mapped control using its type alone, or flag a change mostly outside mapped controls.

## [0.9.25] - 2026-12-31

- On Mac, both Accessibility read commands now show whether Hover found text beyond the title and controls, plus counts of controls and editable fields. Check these before approving a share.
- When you pick a window in a browser or an app that loads its Accessibility content on request, Hover now waits briefly for that window even if the app was already enabled. Thanks to @bulucommits for the follow-up on #43.

## [0.9.24] - 2026-12-30

- Mac Safety mode can offer **Review draft again** once when a separate button moves, resizes or updates its elapsed time in a confirmed window. Check the recipient, field and draft again. Hover discards the first approval without typing and checks the updated window after the new approval. Thanks to @bulucommits for #43.
- This applies only to local typed drafts without submission and complete Accessibility scans. A changed field, new control, ordinary label change or further movement still stops the step.

## [0.9.23] - 2026-12-30

- On Mac, Hover checks the confirmed window before scanning controls for a follow-up. If focus changed, bring the original window forward and return directly to Hover in the same chat. A draft still needs its own Safety review.
- Hover now distinguishes an unavailable screen capture or failed read from a change of focus when starting a follow-up. Thanks to @bulucommits for the report on #42.

## [0.9.22] - 2026-12-30

- On Mac, type **Pick window via Accessibility** to choose a window before Hover reads its text. **Scan locally** leaves focus alone and uses no images or OCR. A separate card asks before sharing with the model. Thanks to @bulucommits for the follow-up on #42.
- Hover stops if the selected window changes or matches multiple windows. The existing **Read screen via Accessibility** command still uses the active window.

## [0.9.21] - 2026-12-29

- On Mac, type **Read screen via Accessibility** to review and share window text without taking a screenshot or running OCR. Hover stops if the scan is incomplete or has no visible text or controls. Thanks to @bulucommits for reporting the capture failure in #42.
- The screen capture permission message now explains why a standard read can need local OCR even when model images are off.

## [0.9.20] - 2026-12-29

- When a fresh window check stops reviewed typing, Hover now tells you what changed in the message and Activity. The new detail is a category such as “Window title changed” or “Other controls changed”. The same safety checks still apply. Thanks to @bulucommits for the follow-up on #42.

## [0.9.19] - 2026-12-28

- Fixed #42. After you approve **Read screen**, typed follow-up actions such as **Click Send** stop if a different window is in front. To switch targets, approve **Read screen** again. Thanks to @bulucommits for the reproduction.
- Direct typed gestures now use the foreground window even when the Hover widget sits on a different display. Existing input checks still apply.

## [0.9.18] - 2026-12-27

- Added an opt-in TrustedRouter preset under Compatible API. The dedicated environment key works only at its own API address. Thanks to @jperla for #41.
- Fixed the key indicator when switching between compatible endpoints. A key for one router no longer makes a different router appear ready.

## [0.9.17] - 2026-12-27

- Tile a resizable Windows app to the left or right half of its current monitor with a typed or spoken command. Hover uses the monitor work area, accounts for invisible window borders, and checks placement before reporting success (#40).
- Keep the selected window pinned through approval. Stop on focus changes, protected views or fixed-size dialogs. Dry Run and Guide preview without moving the window.
- Added Windows x64 and ARM64 CI checks using disposable application windows, plus cross-platform tests for taskbar offsets, scaling, odd widths and displays with negative coordinates.

## [0.9.16] - 2026-12-27

Thanks to [@louisdibiasi](https://github.com/louisdibiasi) for all six contributions.

- Stop and timeout now clean up Codex launcher processes and their child tools. Stuck account checks use the same cleanup. Quitting Hover on Windows closes supervised CLI requests (#34, #38).
- Hover recognizes more Windows app names locally, including File Explorer, Paint, Office, Teams, Opera and Vivaldi. The existing launch restrictions still apply (#35).
- Appearance adds color presets, a custom picker, target highlight styles and sizes, and cursor sizes. Approval colors stay fixed. Restore defaults before downgrading to avoid recovery mode in an older build (#36).
- Safety mode recognizes additional Windows shells and system tools by executable name and requests review (#37).
- The Windows doctor command now distinguishes an unchecked microphone from a denied one. Its JSON format is unchanged (#39).

## [0.9.15] - 2026-12-27

- Type **Read screen** to check the captured app, title when available, content type and recipient before sharing. Escape cancels. Approval uses only the reviewed snapshot. Existing safety stops still apply. This addresses the unexpected window reported in #13.
- Ask Claude a text question or compare Claude and Codex replies with one local approval. A failed provider no longer hides the other reply. Inspired by [TerpPilot](https://github.com/OnlyTerp/TerpPilot).
- Added voice feedback for pointing at a control without clicking. Rechecked dense-page scrolling and permission handling (#31), plus TextEdit launch, focus changes and the floating bar (#32).

## [0.9.14] - 2026-12-25

### Browser tabs, side-by-side apps and multi-display targeting
- Replaced unordered Chrome tab-count checks with ordered tab-strip identity verification (`tab_closed_exact`, `tab_selected_exact`, `tab_moved_exact`, `tab_added_exact`). Closing or switching a tab now verifies the exact intended tab ID and strip order twice before reporting success.
- Added local tab commands to switch tabs (`next tab`, `previous tab`, `first/last tab`, `tab N`, named tab), move or reorder tabs (`move this tab left/right/start/end`, detach to a new window or display), and close tabs with Safety review. Upgraded keyboard shortcut modifiers on macOS and Windows (`Cmd`/`Ctrl`/`Alt`/`Shift`) and Windows UIA tab recognition.
- Added explicit named-browser activation for side-by-side apps (such as Chrome beside Terminal): naming the browser activates that single visible non-private window and re-verifies it before acting, while generic tab commands with Terminal in front fail closed and name the front app locally.
- Added `Display.bounds` geometry and 3-display spatial and numbered targeting (`left`, `right`, `middle`, `top`, `bottom`, `display 1/2/3`) with fail-closed ambiguity handling.

### Safety diagnostics, false-positive reduction and scroll review
- Fixed `read_window` window selection on macOS to honor the last active external app instead of picking an unrelated topmost window, and prevented cross-boundary `all_text()` concatenation from falsely combining unrelated UI controls while keeping proximate split-span injection detection intact.
- Local safety stops now log a local-only `blocked` Activity entry naming the inspected app, source, and fixed safety category without storing or sending raw screen text, sensitive titles, or pixels. Tightened over-broad injection patterns (`no reviews`, bare `before continuing`) and split `SENSITIVE` app-only vs browser-title checks without weakening credential, private-window, or genuine prompt-injection protections.
- Extended local read-only VS Code guidance to general screen-read questions while keeping desktop actions blocked when permission controls are visible.
- Generalized safe local window-scroll handling on non-sensitive, non-private, non-injected windows where accessibility answered cleanly (even on dense pages over 240 controls) to avoid repeated `Approve once` cards. Added PR #16's unresolved committing-action guard to prevent double-sending after an unconfirmed commit.

### Desktop focus handoff, multi-step tasks, Windows typing and local pointing
- Fixed post-approval card-dismiss vs focus races on macOS (`rd_focus` bounded retry and `AXRaise`) and Windows (`focus()` retry and foreground restoration), aborting with zero input if another app takes focus.
- Fixed Windows post-launch window tracking (`launch_info` HWND identity and `launched_view` settle-wait), multi-step continuation verbs (`solve`, `calculate`, `write`, `enter`, `put`, `fill`, `search`), and non-disappearing stateful control tolerance (such as Calculator operator keys) while keeping verification honest.
- Expanded Windows typing beyond blank Notepad to support non-blank writable `RichEditD2DPT` append and writable UIA Document controls behind Safety review with 150 ms typed-prefix checkpoint polling, keeping editable-field OCR suppression strictly intact.
- Improved macOS TextEdit typing to allow common words/punctuation and handle TextEdit's Open Panel (`New Document`), normalized leading unread counts in window titles, calibrated cross-app 3-tier scroll units (`small`, `normal`, `large`, `page`) targeting the document pane, and ported exact local control pointing (`engine/explicit.rs`).

### Setup, Keychain startup, floating bar, voice receipts and docs
- Added non-blocking macOS Keychain startup (`Waiting for keychain`) that gates all provider, voice, research, Studio, and Decision 2 calls until keys resolve and guards against clobbering user edits via `keys_rev`.
- Auto-expanded the compact widget pill on error, blocked, or unverified outcomes with direct `Open Activity` and `Check Hover` buttons; improved floating bar reveal (`[NSApp activate]`, `makeKeyAndOrderFront`, cursor-display anchoring, `visibleFrame` clamping, `Reset bar position` tray item, and shortcut-conflict notice).
- Improved stale macOS TCC recovery in Check Hover (showing repair steps, `Quit Hover`, and copyable `tccutil` reset commands), clarified provider 401/Ollama/OpenAI errors, added a 1-click explicit voice enable suggestion when a voice key exists in `Text only` (never auto-switching), added redacted local-only heard-vs-routed voice receipts, raised Gemini VAD silence duration to 650 ms, and refreshed `README.md`, `START-HERE.md`, and `docs/VERIFICATION.md`.

## [0.9.13] - 2026-12-24

### Local models and app launches
- [Windows Notepad](https://github.com/promptadvisers/hover/pull/33) can expose its text area as a document. Thanks to @jackngai for identifying the control. Hover now recognizes this editor when it is blank and writable. It checks the focused control again before typing. Windows support remains experimental.
- [Ollama setup](https://github.com/promptadvisers/hover/issues/13#issuecomment-8052876285) lets you list installed models before entering an ID. Unsaved Compatible API edits no longer block local tests. You can undo just those edits before saving. Both addresses still have to pass validation.
- When Hover cannot confirm the requested app is in front, it explains how to resume safely. If the planner stops after opening an app for a request like “open Calculator and solve 1+1”, Hover now reports that the follow-up is unfinished.

## [0.9.12] - 2026-12-23

### Mac controls and screen reads
- [Mac window handling](https://github.com/promptadvisers/hover/issues/32) brings an unfocused bar forward and gives a launched app time to show its window. The TextEdit example in the README checks for a blank untitled document before typing once.
- [Read screen in VS Code](https://github.com/promptadvisers/hover/issues/13) now takes a read-only path. For certain permission labels, typing this request gives local guidance while the full read and desktop input stay blocked.

## [0.9.11] - 2026-12-23

### Page scrolling and reading in Chrome on Mac
- [Page scroll requests](https://github.com/promptadvisers/hover/issues/31#issuecomment-8004467620) like “Please scroll this page” and “Scroll this screen” now send one page-sized wheel event. “Scroll to the bottom” sends a single long scroll and leaves the endpoint unconfirmed. The existing safety checks still apply.
- Type `Scroll and read: Which headlines are visible?` to compare text from two views in the same Chrome window. Ordinary screen questions stay read-only. Hover labels the scope of count and position answers so a partial view is easier to spot.

## [0.9.10] - 2026-12-23

### Chrome scrolling on Mac
- [Repeated scroll approvals](https://github.com/promptadvisers/hover/issues/31) can occur even with Accessibility granted. For a direct request like “Scroll down”, Hover now handles a full list of controls locally and rechecks an incomplete scan once when safe. If it still can't read the whole window, Safety asks for one approval. Sensitive windows and connected clients keep their existing review rules.
- Check Hover shows when Accessibility is available even if Input Monitoring needs attention. The approval card now explains when Hover could only read part of the window.

## [0.9.9] - 2026-12-23

### Check the window before closing a tab
- On Mac, “Close the current tab in Chrome” stops if another app is in front. “Close this tab” asks for a browser window when a non-browser app is in front.
- Hover discards a planner’s claim that it closed the current tab if it sent no input. For a current-tab shortcut in Chrome on Mac, Hover checks the tab identities again after approval and requires one stable removal before reporting a change. It leaves the last tab alone.

## [0.9.8] - 2026-12-22

### Open Activity after a safety stop
- [Open Activity](https://github.com/promptadvisers/hover/issues/13#issuecomment-7975831087) goes straight to Hover’s log from typing or voice. A blocked window no longer has to be read again to show the log. Hover sends no log entries to the voice service.
- When a control appears to suggest skipping a safety check, Activity and the voice screen reader now point you to permission controls. Hover still blocks the affected read or action.

## [0.9.7] - 2026-12-22

### Check Hover
- Open Check Hover from Quick setup or Connections to check desktop permissions, the input listener and microphone. On macOS, test local capture with a temporary Hover window.
- Test the saved model with text and a generated color image separately. Neither test shares your screen.
- Practice approving or cancelling a sample action and preview a short diagnostic summary before copying it.

## [0.9.6] - 2026-12-22

### Desktop troubleshooting
- [Activity](https://github.com/promptadvisers/hover/issues/13) explains which check stopped a step without quoting the page. If Hover sent input before verification stopped, it asks you to check the result before repeating the action.
- The Read screen entry in voice calls distinguishes window capture problems, local safety stops and execution model failures. On a model failure it tells you whether Hover obtained an image locally.
- [Voice feedback](https://github.com/promptadvisers/hover/issues/31) distinguishes a missing permission, an offline input monitor and a missing desktop result. The input monitor still has to be running before Hover can control the desktop.

## [0.9.5] - 2026-12-22

### Typing and approvals
- In Safety mode, Hover shows you the single line it will type when the screen planner suggests multiple lines. You can cancel before anything is typed. Hover rejects hidden Unicode line breaks in direct input and explains the 1500-byte limit.
- When two actions need approval in a row, a late response to the first card can no longer hide the second card or replace its reason.

Thanks to [@nbost130](https://github.com/nbost130) for [#29](https://github.com/promptadvisers/hover/pull/29) and [#30](https://github.com/promptadvisers/hover/pull/30).

## [0.9.4] - 2026-12-22

### Hover acts instead of only answering
- “Can you close this tab?”, “refresh the page”, “search for cats” and similar requests now go to the desktop, with or without Decision 2. Questions and small talk still get an answer.
- When one click is not enough, Hover plans the steps instead of stopping with “Target is still ambiguous”.
- “Try again” repeats your last request. A short reply to a question from Hover continues the task.
- If the model decides not to act, you now see its reason. An unverified result keeps the model’s report and says what to check.
- “Run my Daily Digest workflow” runs a saved workflow by name.

### Fewer runs that stop early
- A page that changes while Hover reads it is read again. A harmless, unreviewed click is chosen again when the page moves. An approved action still stops if the screen changed.
- On Mac and Windows, a mouse twitch under 6 pixels no longer pauses a task. Longer moves, clicks, keys, scrolling and double Escape work as before.
- Moving the mouse while Hover picks a target pauses the task and waits for Resume, instead of ending it.
- A click that opens a new window of the same app counts as a result. Copy, save and scrolling to the end no longer fail because nothing visibly changed.
- Several controls with one label: Hover looks for the row, or asks which one you mean.
- Slow apps and pages get up to 11 seconds to open before follow-up steps are cancelled. Sites that move to their www or https address are recognized.
- With several displays, a desktop request uses the window in front, not the one on Hover’s display.

### Mac
- Two browser windows of the same size, or many open tabs, no longer look like a private window. If Hover cannot check, it says so and reads nothing.
- Clicking text that Hover can only see as pixels works with window images turned off.
- Typing in an address or search bar no longer stops when suggestions open. Shortcuts and Enter work when a panel floats over the middle of the window.
- The first command in Slack, Notion, VS Code and similar apps waits for their controls to load.
- Hover mentions Screen Recording only when that permission is missing.

### Setup and models
- Hover finds Claude Code and Codex installed through nvm, fnm, asdf, mise, nodenv, n, Yarn or MacPorts, even when opened from Finder.
- The bar says what is missing when the chosen model cannot run. Connecting a service switches to it only if your current model cannot run, and Hover tells you.
- Errors say whether to fix a key, a model ID, a usage limit or an outdated CLI. An unfinished browser sign-in no longer blocks other requests.
- Tasks no longer stop because a model added a sentence around its answer. Local models and command line tools get more time per step.

- When no model is ready, both the bar and the console say so and take you to the right page. Choosing ChatGPT or Claude after signing in takes effect right away.
- Mac setup steps come in the right order and say when Hover needs to restart for Screen Recording.
- Changing the mode elsewhere no longer blocks saving your Connections edits. A pasted key stays in place if it could not be saved, and the microphone list updates when you allow access or plug in a device.
- You can edit and retry a request after it fails or you stop it. More stop messages say what to do next.

### Voice
- Spoken tasks can run past 85 seconds, except on Fish Audio Live 3, which has its own limit.
- When a spoken task stops or a provider ends the call, Hover says why on every voice service.
- Calls started from the console show “Starting voice” and say why they failed. A second click on the mic no longer hangs up a call that is still connecting, and Space no longer starts a call while you scroll other pages.
- Muting right after you speak no longer leaves your request unanswered. Space stops the rest of a Gemini or Duplex reply.
- Fish Realtime speaks the result of every step and survives a failed reply. Duplex tries another connection when a network blocks WebRTC.

### Windows and Linux
- Windows: Hover no longer mistakes the taskbar or an invisible window for your app, and waits for Windows to finish switching. Long pages are read faster, including the part you scrolled to.
- Windows: menu items can be clicked, left-handed mouse settings work, and apps such as Slack and Discord can open from their Start menu shortcut.
- Linux: sign-in no longer hangs while the browser is open. A window Hover cannot finish reading is no longer called protected.

### Web and search
- “Open YouTube in a new tab” and “YouTube is not loading” no longer start a YouTube search. Google Maps, Sheets, Slides and Meet open directly, and “Pull up Twitter” opens X.
- “Find the latest email from Sarah” looks on your computer instead of the web.
- You can look at another window while Grok writes. One post that fails to load no longer hides the rest.

### Screen access
- Safety setup now offers text sharing, optional image settings and a way to continue with screen reading off. Quick setup checks the saved choice before marking desktop access ready.
- Hover recognizes requests like “Can you view my screen?” as read-only questions. A blocked voice request now explains how to end the call and change access. No call or request restarts automatically.

## [0.9.3] - 2026-12-22

### Voice connections
- Gemini Live, the Duplex WebSocket connection and Fish Realtime can now try another network address while the first is still waiting. This helps when a network advertises IPv6 but only IPv4 responds. Thanks to [@christophercallejongarcia](https://github.com/promptadvisers/hover/pull/28) for the fix and tests.

## [0.9.2] - 2026-12-22

### Voice setup
- Pressing the floating mic in **Text only** now explains how to start a call and focuses the voice selector. Hover waits for you to choose a service and press the mic again, even with a key saved. Thanks to [@christophercallejongarcia](https://github.com/promptadvisers/hover/pull/24) for the report and prompt.

### Floating panel and startup
- Drag empty space in the expanded panel to move it. Text selection, buttons and fields keep their usual behavior. Thanks to [@christophercallejongarcia](https://github.com/promptadvisers/hover/pull/26) for the fix and browser tests.
- Added [Mac startup guidance](README.md#trouble) for a [Keychain prompt hidden behind other windows](https://github.com/promptadvisers/hover/pull/27). Credential loading is unchanged.

## [0.9.1] - 2026-12-22

### Typing on Mac
- A transparent Notification Center window on macOS 27 could block approved typing in TextEdit. Hover now checks the target app and exact window under that surface on Quartz layer 23, as it already did on layer 21. Input still stops if either check fails.
- Thanks to [@ogreen111](https://github.com/ogreen111) for the [report](https://github.com/promptadvisers/hover/issues/21), [fix and regression tests](https://github.com/promptadvisers/hover/pull/22).

## [0.9.0] - 2026-12-21

### Voice and setup
- Check the selected microphone locally for eight seconds before starting a call.
- Start calls muted and hold the floating bar’s **Hold to talk** button to speak. Release, switch windows or wait 30 seconds to mute again.
- Keep the default microphone muted when the saved device is missing. Pressing Space to interrupt a reply can no longer unmute a call.
- Get specific next steps when a covered control, focus change or expired approval stops a request.

### Phone companion preview
- Pair a browser through a private Tailscale Serve link to request one visible button by name. Each click requires approval on the computer in Safety mode.
- See request status and stop a pending phone request without stopping other desktop work. End the session from either device. A detected double Escape also revokes pairing.
- Mobile Chromium and WebKit were checked over loopback with a simulated desktop. Physical phone connectivity remains unverified.

### Desktop safeguards
- Stop and double Escape cancel requests even while Hover is deciding how to handle them. Common filenames no longer open as web addresses, and sending a shortcut alone never counts as a verified change.
- Skip navigation links for result batches. Recognize browser Back and Forward and count a submitted typing action only once.
- Fish Realtime honors pending stop requests even if transcription stalls or another utterance begins. Saved workflow descriptions omit unquoted typing instructions.
- Stop cancels a pending Fish voice switch. A failed switch cannot restart a stopped call.
- Mac window controls check the chosen window again before moving or minimizing it. The incognito shield stops when it cannot match or finish checking the browser window.
- Unreadable settings start Hover in Device only mode. Saving keeps a backup of the original file.
- Windows launches only recognized apps. It withholds screenshots and OCR when its accessibility scan fails or is incomplete.
- Browser Guard verifies the pairing code before watching a page, checks open shadow roots and retries failed stop signals.

## [0.8.17] - 2026-12-21

### Typing in TextEdit
- In Safety mode, a short request like “Type hello from Hover” in an empty TextEdit document can go straight to a typing approval. A separate click to focus the document could stop the run before any text was sent.
- Hover checks that the requested words appear in two stable readings of the same text area. It never retries an unconfirmed insertion.

## [0.8.16] - 2026-12-21

### Desktop control
- When input interrupts the final click check after approval, Hover waits for Resume and rechecks the original target. The 45-second approval window still applies.
- On Mac, Hover can verify a control beneath a display-sized Dock surface. Both Accessibility and AppKit must confirm the intended recipient. A window that intercepts the click still blocks input.

## [0.8.15] - 2026-12-21

### Chrome tabs and desktop control
- On macOS, “Close the Example Domain tab in Chrome” uses the tab’s own Close button. Hover requires a unique full title and another tab in the window. It checks the remaining tab identities after one press.
- A floating panel on Mac can let input through. Hover now checks the receiving app and window before acting under that kind of panel.
- Voice tools can explain covered controls, changed targets and untrusted instructions without sending window titles or raw error details to the voice service.

## [0.8.14] - 2026-12-20

### Desktop requests
- Hover treats “Can you select the Refresh button?” as a request to click a uniquely named button. The usual checks still run before input. Questions about how to do something stay conversational.
- When you name an app and a follow-up action, Hover can start with the requested app even if the previous window is updating. It checks the destination before sending the next input.
- On Mac, a row or cell surrounding a button can share its label. Hover now distinguishes that layout from two separate buttons. A title change during an early accessibility scan can trigger one fresh capture.

## [0.8.13] - 2026-12-20

### Desktop control
- “Open a new tab” checks for a single added tab in the original browser window. If Hover cannot confirm it, it says so and never repeats the shortcut. On Mac, an inconclusive hit test now has its own message.
- Hover can ignore a standalone “Updated 2s ago” timer while checking an ordinary button. A timer alone cannot confirm a click. A moved button can be selected again before any input. Mac capture can restart once when only the window title changed.
- More spoken commands work locally, including “turn the sound back on”, “visit example dot com” and “open the top four search results in new tabs”. If several controls have the same label, Hover suggests naming a row.

## [0.8.12] - 2026-12-20

### Mac distribution
- The universal Mac app and disk image now require a Developer ID signature, Apple notarization, stapled tickets and Gatekeeper approval before publication. Windows signing is still pending.
- If you installed the earlier Mac build, quit Hover and replace it in Applications. macOS may ask you to confirm permissions again after the change in signing identity.

## [0.8.11] - 2026-12-20

### Downloads
- [GitHub Releases](https://github.com/promptadvisers/hover/releases/latest) now carries a universal Mac disk image, Windows x64 and ARM64 installers, SHA-256 checksums and GitHub build attestations. Each release lists its publisher signing status.

### Appearance
- In Connections > Integrations, choose Light, Dark or Match system. Match system follows the OS by default.
- Linux users can opt into the Omarchy theme in Appearance. Hover bounds palette and name reads, checks contrast and uses built-in colours for approval windows and low-contrast palettes.
- The Wayland widget model and voice menus and console model picker support keyboard navigation and open below their controls.
- The UI audit supports AUDIT_THEME=light, dark, omarchy-dark, omarchy-light or omarchy-low and measures Oklab text colours in sRGB.

### Local models and proxy setup
- Added the CLI proxy preset, credential-free server discovery and first-launch selection for a configured local server. Local keys still require a successful test each session. Codex and Claude CLIs can inherit proxy addresses without embedded credentials. See [model server setup](INTEGRATIONS.md#connect-a-model-server).

### Linux desktop control on Hyprland
- Start with `HOVER_HYPRLAND_CONTROL=1 npm run dev` to try the preview. Floating widgets keep their top centre on resize when Hover can confirm the window and size.
- The adapter reads controls through AT-SPI2, uses Wayland virtual input and supports optional window images with `grim`. It checks for a live stop listener, rechecks the target before each press and blocks input and images for incomplete scans or visible password fields.
- The contributor tested synthetic takeover in a nested session. Physical takeover and the complete app workflow still need testing. See [setup and limitations](docs/LINUX.md).
- Other compositors and X11 report desktop control as unavailable with the next step in `reflexdesk doctor`, which now also prints the compositor, its protocols and the accessibility switch.
- `examples/linux_check.rs` and `scripts/linux-fixture-window.py` check the adapter against a GTK fixture. See `docs/LINUX.md`.

### Honest platform status
- On Linux, `reflexdesk doctor` reports the display session. On Wayland, use compositor bindings for `--toggle` and `--console`. Widget sizing no longer requires global coordinates.
- Linux now builds and starts. Desktop control is available on Hyprland (when stop monitoring is available) and reported as unavailable elsewhere. See `docs/LINUX.md`.
- `platform::capabilities()` states what each operating system supports. The interface, error text, `reflexdesk doctor` and the README matrix all read it.
- Windows: capture no longer refuses every maximized or snapped window, hidden, cloaked and click-through windows are no longer treated as occluders, and a title change mid-scan is no longer a "different window". The shortcut defaults to Ctrl+Alt+Space on Windows and X11. An [opt-in Windows fixture](TESTING.md#4b-windows-desktop-fixture) checks focus changes and synthetic double Escape.
- CI gained an Ubuntu job, a pinned toolchain and a launch check on every system that passes only when the interface reports ready. Steps run under bash so a failing test can no longer pass on Windows.

### Approvals
- Approving a launch no longer stops with "The source window changed" when the window you started from updates by itself while the card waits (a mail list, a feed, a dashboard). After an approval Hover requires the same source window, not identical text. A different window, a private window or an untrusted instruction still stops the launch, and an unreviewed launch still requires identical content.

### Decision 2
- Every reply carries a trace of the models that answered, why, how long they took and what they cost, plus every time a model was not asked. The interface shows it next to the reply.
- Decision 2 now classifies requests that no local rule recognizes, from a fixed list of intents that each map to an existing procedure. On 60 fresh requests, local rules alone recognized 26 and the classifier 57.
- A literal click no longer starts the main model. A Decision 2 outage lets the main model stand in under review in Safety mode and is refused in YOLO mode. A safety refusal is final. A spent budget degrades instead of failing the task.
- The clarity rubric's "several plausible matches" level now escalates. Only Decision 2's scores can waive review of a link or search entry.
- `decision_bench`, `decision_eval`, `routing_eval`, `provider_check` and `native_check` examples reproduce the measurements in `docs/DECISION-2.md`.

### Connected clients
- Added an opt-in **Skip routine approvals in YOLO** switch (off by default, **Connections > Integrations**). With it on, a routine step from a connected client runs in YOLO mode without an approval card. Clients never receive the local YOLO bypass: sensitive apps, money, access, data and external changes are still reviewed, and private windows, protected targets and untrusted instructions are still blocked. `status` reports `localReview: false` while it applies and `reflexdesk doctor` shows the setting.

### First run and providers
- `HOVER_DATA_DIR` runs an isolated profile with its own data, instance lock and no access to saved keys. `reflexdesk doctor` reports what Hover can see (including OS `Input monitoring` permission grant status, `openrouter`/`claude` keys, and `Incognito shield`).
- First-run defaults come from what is installed and configured: explicit `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `OPENROUTER_API_KEY`, `GOOGLE_API_KEY` or `CLAUDE_CODE_OAUTH_TOKEN` keys are selected automatically before falling back to CLIs or local models. The bar says "Set up a model" until one is ready.
- Added **Incognito shield** mode (on by default in **Connections > Desktop access**): avoids reading text, controls, URLs, OCR or screenshots from Incognito, InPrivate or Private Browsing windows, including browser toolbar chrome detection for browsers like Safari and Chrome that omit "Incognito" or "Private" from titles. Password managers and password fields remain unconditionally blocked.
- A text-only model that rejects a screenshot is asked again without it.
- Switch models from chat for Codex, Claude, OpenAI, Anthropic, local servers and compatible APIs. Device only allows local model changes.
- **Test key** sends an optional key to the saved loopback model server with redirects disabled. A successful test enables that key for the session. Restarting, reloading keys or changing the address or protocol requires a fresh test.
- Connect an MCP client offers an Antigravity CLI command.

### Voice and interface
- Voice meters keep moving while the Voice workspace hides the widget, analysers drain into a silent sink, and the renderer idles at rest.
- Closing the Console during a Voice session brings the widget back instead of leaving a live call with no window.
- Microphone failures are explained in plain words, and an unplugged saved microphone falls back to the default.
- Three icons the Voice workspace used were missing from the sprite. The asset build now fails when an icon is referenced but not included.

### Understanding requests
- One normalizer strips conversational lead-ins and trailing politeness for every local rule.
- Workflow save and list, stop, memory, volume, appearance, window tiling, tab batches and Grok hand-off accept ordinary phrasing. "Pause the music" no longer stops Hover, "remember when ..." is no longer stored as a memory, and "make the image warmer" no longer starts a paid generation.
- Tab batches accept results, videos, repositories and other list items and any of six named feeds.

## [0.8.10] - 2026-12-18

### Initial Open-Source Release
- Floating desktop command bar and multi-window Tauri v2 console (`widget`, `console`, `overlay`, `confirm`) for macOS and Windows.
- Native Rust policy gate (`guard.rs`), double-Escape hardware kill switch, physical takeover pause, and single-action 45-second approval cards.
- Independent Execution Model, Voice, and Decision 2 target-selection routing across Codex CLI, Claude Code, OpenAI, Anthropic, Google Gemini, OpenRouter, Ollama/LM Studio loopback servers, and custom HTTPS endpoints.
- Live voice support for Fish Audio Realtime (with in-place voice switching and single spoken receipts), Fish Audio Live 3, Gemini Live 1, Gemini Live Duplex 1, and Gemini 4 Live.
- Built-in Firecrawl Research tables and safe CSV/TSV/JSON/NDJSON exports, Studio image generation/editing, SQLite + FTS5 local Memory and saved Workflows, Code diff proposals, and optional Google Workspace mail/calendar tools.
- Loopback-only MCP server (stdio relay + Streamable HTTP) and Manifest V3 Browser Guard extension.

### Hardening and Polish in Open-Source Export
- Fixed all 7 `cargo clippy --all-targets -- -D warnings` errors and `--no-default-features` warnings.
- Added strict RFC 5322 `Message-ID` / thread validation for Workspace reply drafts, SSRF host blocking for remote compatible endpoints, defense-in-depth URL validation in platform drivers, and agent-loop guard scoring when Decision 2 is disabled.
- Enabled OS capture protection on Hover windows by default (opt-out via `HOVER_ALLOW_CAPTURE=1`).
- Added voice session write timeouts, WebSocket ping keepalives, 5-minute idle and 30-minute hard duration safeguards on native WebSocket voice calls, and separated audio/control channels.
- Fixed Windows drag-and-drop release coordinates, COM STA handling, hook cleanup, and `launch_info_auto`.
- Fixed frontend muted Duplex startup, startup IPC race, `protect()` button state handling, TTS receipt timeout fallback, and `#code-job` keyboard focus ring.
- Optimized Browser Guard (`requestIdleCallback`, 400 ms debounce, open Shadow DOM traversal, removed 2 MB false-positive DoS), pruned 32 unused Phosphor icons, trimmed unused Cargo features, and set `autobins = false`.
