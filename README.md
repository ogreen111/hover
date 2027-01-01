<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/hover-dark.svg">
    <img src="docs/img/hover-light.svg" width="268" alt="Hover">
  </picture>
</p>

<p align="center"><strong>Control your desktop by voice or text.</strong><br>
Hover finds the button, checks the action and shows you what changed.</p>

<p align="center">
  <a href="#status-at-a-glance"><img alt="macOS 14 or later" src="https://img.shields.io/badge/macOS-14%2B-147966"></a>
  <a href="#status-at-a-glance"><img alt="Windows experimental" src="https://img.shields.io/badge/Windows-experimental-a56217"></a>
  <a href="docs/LINUX.md"><img alt="Linux preview" src="https://img.shields.io/badge/Linux-preview-596b85"></a>
</p>

<p align="center">
  <a href="https://github.com/promptadvisers/hover/releases/latest/download/Hover-macOS.dmg"><img src="docs/img/download-mac.svg" height="62" alt="Download Hover for Mac, Apple silicon and Intel"></a>
  <a href="https://github.com/promptadvisers/hover/releases/latest/download/Hover-Windows-x64-setup.exe"><img src="docs/img/download-windows.svg" height="62" alt="Download Hover for Windows x64, Intel and AMD"></a>
  <a href="https://github.com/promptadvisers/hover/releases/latest/download/Hover-Windows-arm64-setup.exe"><img src="docs/img/download-arm.svg" height="62" alt="Download Hover for Windows ARM64"></a>
  <br><sub><a href="https://github.com/promptadvisers/hover/releases/latest">Release notes and signing status</a> · <a href="docs/RELEASES.md#verify-a-download">Verify a download</a> · <a href="#build-from-source">Build from source</a></sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/img/hover-still.png">
    <img src="docs/img/hover-hero.svg" width="100%" alt="Illustration of Hover selecting Unread in an inbox. Four messages become two.">
  </picture>
  <br><sub>Illustrated example · “Show only unread emails”</sub>
</p>

<p align="center">
  <a href="START-HERE.md"><strong>Start here</strong></a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#test-your-mic-and-hold-to-talk">Voice setup</a> ·
  <a href="#phone-companion-preview">Phone companion</a> ·
  <a href="#google-sign-in">Google sign-in</a> ·
  <a href="#how-a-click-is-decided">How it works</a> ·
  <a href="#safety">Safety</a> ·
  <a href="docs/REVERSE-ENGINEERING-GUIDE.md">Reverse-engineering guide</a>
</p>

Hover is an [open-source](LICENSE) assistant that floats above your apps. Use it to open tabs, click controls, type, research a topic or make an image. You can use an existing subscription, connect an API or run a model on your computer.

**Before you start:** **macOS 14 or later** is the primary tested platform for desktop control. **Windows 10 and 11** are experimental (unsigned installers, limited typing, no tab batches). **Linux** is an opt-in Hyprland preview. Every cloud model, voice call, image generation, and Firecrawl research feature uses your own subscription, API key, or local server. [Full platform status](#status-at-a-glance) · [What the video demos used](#the-video-and-this-repo).

## Quick start (5-minute first-success path)

Follow these four steps in order so you confirm permissions and your model before trying multi-step tasks:

1. **[Install Hover](#1-install-hover)** for Mac (signed and notarized) or Windows (experimental).
2. **[Connect one model](#2-pick-one-connection)** in **Console > Connections > Execution** (ChatGPT via Codex CLI, Claude via Claude Code, an API key, or local Ollama/LM Studio).
3. **[Run Check Hover](#check-hover)** (`Connections > Check Hover`) to verify Accessibility, Input Monitoring, microphone, text reply, and (optional) image understanding.
4. **[Run 3 test commands](#3-open-the-command-bar)** in Safety mode: `Open Notes`, then `Read screen` (check the app and title before approving), then `Scroll down` on a regular page.

On Linux, [opt into the Hyprland preview](docs/LINUX.md#setup-on-hyprland) with `HOVER_HYPRLAND_CONTROL=1 npm run dev`. [Compare platforms](#status-at-a-glance).

### 1. Install Hover

- **Mac** · [Download the universal disk image](https://github.com/promptadvisers/hover/releases/latest/download/Hover-macOS.dmg), open it and drag Hover to Applications. Launch Hover from Applications.
- **Windows 10 or 11** · Choose [x64](https://github.com/promptadvisers/hover/releases/latest/download/Hover-Windows-x64-setup.exe) for Intel or AMD, or [ARM64](https://github.com/promptadvisers/hover/releases/latest/download/Hover-Windows-arm64-setup.exe) for Snapdragon. Check **Settings > System > About > System type** if unsure. Run the installer and open Hover from Start.

**Mac** · From 0.8.12, the app and disk image are signed with Developer ID and notarized by Apple. If upgrading from 0.8.11, quit Hover and replace the copy in Applications. macOS may ask you to confirm permissions again.

**Windows** · The installers still lack a publisher signature. Check the [release notes](https://github.com/promptadvisers/hover/releases/latest) and [verify your download](docs/RELEASES.md#verify-a-download). If installation is blocked, keep security protections enabled and use the source instructions below.

Already installed? [Pick a connection](#2-pick-one-connection).

#### Build from source

Install **Node.js 24+** and **Rust 1.95+** with rustup. On macOS, install Xcode Command Line Tools with `xcode-select --install`. On Windows, install MSVC Build Tools, the Windows SDK and WebView2. Linux users should follow the [Linux guide](docs/LINUX.md).

Run this in Terminal or PowerShell. Allow 5 to 10 minutes and about 4 GB of disk space for the first build.

```sh
git clone https://github.com/promptadvisers/hover.git
cd hover
npm ci --ignore-scripts --no-audit --no-fund
npm run dev
```

### 2. Pick one connection

For Hover’s own model, open **Console > Connections > Execution**. Hover looks for a model when it starts. If the bar says **Set up a model**, choose one of these paths.

![Sign in through Codex or Claude Code, add an API key or run a local model with Ollama or LM Studio.](docs/img/connections-map.svg)

Use **Device only** to keep Hover’s model requests local. Check that your local server also runs offline. The [CLI proxy preset](INTEGRATIONS.md#connect-a-model-server) uses port 8317 and the proxy may forward requests off the device. If it requires a key, [test the saved loopback address](INTEGRATIONS.md#connect-a-model-server) in Connections each session. For hosted models, your provider’s rates and terms apply. [See the settings and supported providers](INTEGRATIONS.md#pick-a-configuration).

#### Check Hover

Open **Console > Connections > Check Hover** or use the shortcut in **Quick setup**. Some desktop errors and failed voice tools also link here after a call ends. Each test runs only when you choose it. The example below shows why a text reply alone cannot confirm that a model accepts images.

<p align="center">
  <img src="docs/img/check-hover.png" width="550" alt="Example check with input access granted but the listener offline, local capture working, text passing and an image request rejected.">
</p>

- **Desktop control** checks access and whether the input listener is running. If access is granted but the listener is offline, quit Hover completely and reopen it.
- **Test capture** appears on macOS when screen sharing, window images and Screen Recording are enabled. It checks a temporary blue Hover window locally. Other platforms show the sharing state only.
- **Test mic** listens locally for up to eight seconds. **Practice approval** lets you cancel or approve a change to a sample note inside the dialog.
- **Test text** and **Test image** use the saved execution model. The image test asks it to identify four generated color tiles. Provider charges may apply. Neither test sends your screen. A pass does not guarantee access to a specific app or a working live voice call.

For help, choose **Preview summary** and review it before copying. It includes the version, platform, provider type, mode, permissions and check results. It excludes keys, server addresses, screenshots, prompts and logs. [Test details](docs/VERIFICATION.md#records) `V28` `V29`

#### Google sign-in

**Google account → Antigravity CLI (`agy`) → Hover tools**

1. Run `agy login` in your terminal and sign in with Google.
2. In Hover, open **Console > Connections > Integrations > Local bridge**. For a first test, turn off **Desktop requests** and **Public web research**, then click **Start bridge**.
3. Choose **Connect an MCP client > Antigravity CLI command**. Copy the command, run it in your terminal and restart `agy`.

Ask Antigravity to **check Hover’s status**. This works without a Gemini API key. [Setup screenshot and test prompt](INTEGRATIONS.md#connect-the-antigravity-cli) · [Status check on AGY 1.6.1](docs/VERIFICATION.md#records) `V20`

| If you want to… | Use |
| --- | --- |
| Read Gmail or Calendar in Hover | [Enable Google Workspace](INTEGRATIONS.md#connect-gmail-and-calendar), save settings, then click **Sign in with Google**. |
| Use Gemini as Hover’s own model, for voice or for images | A Google AI Studio key (`GOOGLE_API_KEY`). Signing in to Antigravity only connects its agent to Hover’s tools. |

### 3. Open the command bar

On a Mac, press <kbd>Option</kbd> + <kbd>Space</kbd>, type **Open Notes** and press Return. On Windows and Linux with X11, use <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>Space</kbd> and try a text question. On Wayland, [bind a shortcut in your compositor](docs/LINUX.md#wayland-shortcuts). See the [keyboard menus and optional Omarchy theme](docs/LINUX.md#menus-and-appearance) in the Linux preview.

To move the expanded panel, drag a blank spot in its header or background. Drag across a message to select text.

<p align="center">
  <img src="docs/img/command-bar.png" width="565" alt="The Hover command bar with Open Notes typed in, Codex CLI selected and Safety mode on.">
</p>

To click or type in other apps on macOS, open **Desktop setup** from the mode menu. Enable **Accessibility** and **Input Monitoring**. Enable Screen Recording for screenshots or Microphone for voice.

**Desktop control stopped after approval?** An approval card covers one action. Both Safety and YOLO need a working input monitor so you can interrupt Hover. If Desktop setup stays on **Reconnecting input**, fully quit and reopen the same copy of Hover. To isolate a voice issue, try typing **Scroll down** with a regular, scrollable page in front and check Activity.

**[Review draft again on Mac](docs/img/confirm-draft-again.png)**. If you type a draft-only request in Safety mode after confirming a window, Hover may ask you to review it once more. This happens when a complete Accessibility scan shows only a layout change to a button outside the field or an elapsed time update on that button. Hover discards the first approval without typing. Check the app, conversation, recipient, field and text again. Cancel if anything looks wrong. If you approve, Hover checks the new view again before typing. Another change stops the step. [Test details `V51`](docs/VERIFICATION.md#records)

**Typing stopped after review?** Check the message or open **Activity** and find the stopped step. Before typing, Hover checks the window again. Even with images off, a change to the title, field, nearby controls or visible text can invalidate your approval. **Field match changed** means Hover could no longer match the same field in the scan. **Other controls changed** can appear even if the draft looks untouched. Hover discards that step without typing or retrying it.

Keep Safety on. Check the draft and recipient first. Wait for the app to finish updating, keep the window in place and close any suggestions. To test, use a disposable draft with a short sample and ask for typing only. If it stops again, report just the category, app and version. Leave out screenshots, logs and message contents. [Test details `V47`](docs/VERIFICATION.md#records)

**Chrome or dense pages asking for approval on every scroll?** Check **Connections > Check Hover > Desktop control**. If it says **Accessibility available**, leave that permission alone. In Safety mode, Hover now handles direct local window scrolls without repeated cards on non-sensitive, non-private windows across apps whenever the accessibility scan answered cleanly and found no protected or flagged content (including dense pages over 240 controls). If a page still could not be scanned, wait for it to settle and try again. **Approve once** covers just that scroll. Sensitive windows, private windows, clicks, typing and connected MCP clients keep their full review rules. [Test details V32](docs/VERIFICATION.md#records)

<details>
<summary>Scroll tiers and two-view reading</summary>

[Test details](docs/VERIFICATION.md#records) `V33`

| Request | What Hover does |
| --- | --- |
| **Scroll down a little** or **Scroll up a little** | Sends a small notch scroll into the document pane. |
| **Scroll down** or **Scroll up** | Sends a normal pixel-scaled scroll across apps, targeting the document pane rather than headers or sidebars. |
| **Scroll down a lot**, **Scroll this page** or **Page down** | Sends a large or three-quarter-page scroll (**Scroll up one page** or **Page up** goes back up). |
| **Scroll to the bottom** or **Scroll to the top** | Sends one long scroll. Check the result on long pages, nested panels and feeds that load more items. |
| Type **Scroll down and tell me the total** or **Scroll down and read the total** in Hover | On Mac Chrome, sends one scroll and checks Chrome Accessibility twice locally. Quotes one in-bounds static value such as “Total $42.17” without a model. Requires a complete scan and a single plain dollar amount with cents labelled Total, Order total or Grand total. Hover skips subtotal rows and declines duplicate or split total labels. The request and answer stay out of History and Activity storage. [Simulated checks `V64`](docs/VERIFICATION.md#records) |
| Type **Scroll and read: Which headlines are visible?** in Hover | On Chrome on Mac, reads the current view, scrolls once, then asks your execution model about both views using redacted text only. This requires screen sharing and desktop control. |

An ordinary screen question reads one view without moving the page. Switching to YOLO changes approvals, not how much the model sees. Two views can overlap or miss rows. For a complete count, use the page’s filter and look for an explicit results total. If Hover can’t match the window and page address across the two reads, it withholds both views from the model.

![Hover asks to scroll six lines in Chrome because it could read only part of the window.](docs/img/scroll-review.png)

![The approval names both the scroll and the two views to read.](docs/img/scroll-read.png)

</details>

> **Running from source?** Grant the permissions to the terminal that launched Hover. A [bundled app](#build-and-package) gets its own permissions.

<details>
<summary>Check your setup or try an isolated profile</summary>

From the repository root, list available tools, keys and local servers without opening Hover.

```sh
cargo run --manifest-path src-rust/Cargo.toml --bin reflexdesk -- doctor
```

On macOS or Linux, start a separate profile with its own memory and settings.

```sh
HOVER_DATA_DIR=/tmp/hover-try npm run dev
```

This skips saved keys, the Keychain and `~/.env`. Environment variables still apply. Remove the temporary directory when you finish.

</details>

## How a click is decided

Take the inbox above. Hover can read the names of controls in the active window with screenshots off. It looks for **Unread**, checks whether it can act, then checks the result. If it cannot tell whether the click worked, it reports that uncertainty.

Try **Open a new tab** with your browser in front. Hover checks for exactly one new tab in that window and keeps track of the original tabs. If the browser doesn’t expose tab identities, check the tab bar yourself. Hover sends the shortcut once.

Hover types one line at a time, up to 1500 UTF-8 bytes. In Safety mode, if the screen planner suggests multiple lines, Hover joins them and asks you to check the exact text. Look for **and press Enter** if the action also submits the text. Choose **Cancel** if you need to keep the line breaks.

**Can’t see Hover over Finder or TextEdit?** Click the menu bar icon to bring back the bar. On Mac, only a visible, focused, idle bar toggles off. You can also right-click the icon and choose **Show controls** or use **Option+Space** if you kept the default shortcut. [Test details `V34`](docs/VERIFICATION.md#records)

To try typing on Mac, bring an empty plain text document in TextEdit to the front. In Safety mode, enter **Type hello from Hover** in Hover. Check that the card says **Type in Text field** and shows **hello from Hover** before approving. Hover checks the text twice in the same window. If it cannot verify the result, it stops. Check the document before trying again.

If TextEdit is closed or showing its Open Panel, you can type `Open TextEdit and type "hello from Hover" inside a new TextEdit document.` Hover waits for the launched window, handles the **New Document** button on the Open Panel, accepts ordinary prose words and punctuation in short typing requests and checks for a blank **Untitled** document before typing. If TextEdit uses a different language or already has a saved file open, create a blank document with **Command+N** and use the typing step above. Hover won’t choose a file for you.

[Hover 0.9.1](CHANGELOG.md#091---2026-12-22) fixes a false “A different app is covering this control” warning on macOS 27 when Notification Center is transparent. If a banner covers the field, wait for it to clear before trying again.

### Confirm the window before sharing

Bring a disposable document to the front. Type **Read screen** in Hover. Check the app, window title when available, recipient and whether an image is included. If you see the wrong app, press **Escape**, refocus the document and try again. A host app that takes focus can become the target. Keep other assistants from operating the bar during this check.

<p align="center">
  <img src="docs/img/confirm-window.png" width="424" alt="The local approval card identifies Preview and sample.png before sending text and an image to Gemini.">
</p>

**Approve once** shares the captured view shown by that card. Switching windows while the card is open does not replace it. Private windows and unsafe content can still stop the read locally. This confirmation applies to the typed **Read screen** command, including YOLO. [Test details `V39`](docs/VERIFICATION.md#records)

**Read without Screen Recording on Mac.** Turn on **Read the active window** in Hover and allow macOS Accessibility. Bring the window forward and type **Read screen via Accessibility** by itself. Look for **Accessibility text only** on the approval card. This one read skips screenshots and OCR even if images are enabled. Approving shares the redacted window title, available text and control labels with the listed model. The app may expose only part of the page. If the scan is incomplete or contains no visible text or controls, Hover stops. [Test details `V48`](docs/VERIFICATION.md#records)

**Choose a Mac window before Hover reads it.** With the same permissions, type **Pick window via Accessibility** by itself. This works when another app is in front. No window is selected by default.

1. Choose the app and window. The list shows the display number, size and position from the top left of that display. Window titles stay out of the list.
2. Choose **Scan locally**. Hover reads only that window through Accessibility, without screenshots, OCR or a focus change. If the window disappears, moves or cannot be distinguished from another, Hover stops. Move matching windows apart and pick again.
3. Check the app, title if available, and model on the separate **Accessibility text only** card. Choose **Approve once** to share the captured text or **Cancel** to keep it local. Safety checks apply in both Safety and YOLO. [Test details `V49`](docs/VERIFICATION.md#records)

**Check what Hover found before sharing.** Both Accessibility commands show whether Hover found text beyond the title and control labels. The card also counts controls and editable fields. **No extra text** means Hover found no separate text beyond the title and controls. **Text at limit** means the window text reached the 3,400-character limit and some content may be missing. **Text found** cannot tell you whether the app exposed the whole conversation.

For a draft test, choose **Cancel** if you see **No extra text** or **0 fields**. Bring the intended window forward, wait for it to load and pick it again. A field count can include a search box. If you choose to share a disposable test window, check for a known, harmless checkpoint in the response. Verify the conversation and composer yourself before typing. [Test details `V52`](docs/VERIFICATION.md#records)

<details>
<summary>See the window picker and the separate sharing card</summary>

![Hover shows a Notes window on Display 2 and offers to scan it locally.](docs/img/confirm-pick-window.png)

![Hover found text, eight controls and one editable field before requesting approval to share with Codex CLI.](docs/img/confirm-accessibility.png)

![A limited read found no extra text, one control and no editable fields. Cancel before sharing.](docs/img/confirm-limited.png)

</details>

**Why can a normal text-only read ask for Screen Recording?** Turning off **Include window images** keeps images out of the model request. A normal **Read screen** can still use a local picture to recognize text when Accessibility returns too few controls. The Accessibility command applies only to that read. Other commands can still use OCR.

**Keep working in that window.** After you approve a read, bring that window to the front and keep it there for typed actions like **Type a draft here**, **Scroll down** or **Click Send**. If another window takes its place, even in the same app, Hover stops before sharing that other view with the model or sending input to it. To change targets, bring the new window forward and approve the same read command again. Cancelling keeps the previous target. A read never approves a click or keystroke.

**Draft after picking a Mac window.** Keep Safety on. Click the draft field in the exact window you approved, check the conversation and recipient, then go straight back to Hover’s floating bar in the same chat. The confirmation identifies a window only. A tab or conversation can change inside it. Try **Type “Sample text” here without pressing Enter or sending**. Check the app, field and text on the action card. Cancel if anything is wrong or the action would submit. If focus changes, bring the original window forward and check the field again. If you reopened the window, pick and approve it again. A follow-up may need local screen capture for OCR even with model images off. [Test details `V50`](docs/VERIFICATION.md#records)

This check tracks the window in memory for the current chat. Tabs, documents and recipients inside it can change, so check them before sending. Changing chats, restarting Hover or changing connection settings can clear the target. Voice, connected tools, explicit app launches and dedicated browser commands use their own targeting rules. [Test details `V46`](docs/VERIFICATION.md#records)

### Ask Claude or compare two answers

Sign in to Claude Code in [Connections](INTEGRATIONS.md#about-subscription-sign-ins). Try **Ask Claude to explain a database index**. For a second opinion, sign in to Codex too and try **Ask Claude and Codex, when would you choose SQLite over a JSON file?**

<p align="center">
  <img src="docs/img/ask-models.png" width="424" alt="A local approval card shows the question and names both recipients.">
</p>

Check the recipients and wording before choosing **Approve once**, even in YOLO. Hover sends the question to each CLI independently, without attaching the screen, files or previous conversation. If only one answers, you still get that reply. During voice calls, short replies also go to your voice service. Device only blocks these requests. [Test details `V40`](docs/VERIFICATION.md#records)

The comparison and pointing commands draw inspiration from [TerpPilot](https://github.com/OnlyTerp/TerpPilot). Hover implements them through its own local controls and provider connections.

### Work across apps and displays

**Tile a window on Windows 10 or 11** · Turn on **Read the active window**, focus a resizable app and tell Hover **Tile this window left** or **Tile this window right**. **Snap this window to the right** works too. Hover uses the current monitor's work area, leaving the taskbar clear. To put two apps side by side, focus the second app and ask for the other half.

Safety asks before moving a sensitive app or a window it could only partly inspect. Preview leaves the window in place. Hover checks the selected window again and verifies the resulting bounds. If the app enforces a minimum width, it may resize only partway. The command positions a window directly and does not create a Snap Group or move it between monitors. [Test details `V44`](docs/VERIFICATION.md#records)

**Using more than one display or side-by-side windows?** Ask **What apps are on each display?** to list the visible apps. On multi-monitor setups (including 3+ displays), you can target displays by position or number (**left**, **right**, **middle**, **top**, **bottom**, **display 1/2/3**). If Terminal and Chrome are side by side, generic requests like **Close this tab** still stop safely and tell you Terminal is in front. Name Chrome explicitly (for example **Close this tab in Chrome** or **Next tab in Chrome**) to activate the unique visible Chrome window and run the tab command there. If multiple Chrome windows are open, Hover stops with local choices instead of guessing.

**Browser tab commands (switch, move and close)** · Try **Next tab**, **Previous tab**, **First tab**, **Last tab**, **Tab 2**, **Move this tab left**, **Move this tab right**, **Move this tab to a new window** or **Close the current tab in Chrome** with a disposable tab selected and at least one other tab open. Hover verifies the exact ordered tab IDs twice before reporting a change and rejects wrong-tab removals or unexpected strip reorders. If it can't confirm the change, check Chrome before repeating the request. [Test details V31](docs/VERIFICATION.md#records)

To close a specific tab on Mac, bring a Chrome window with 2 to 256 tabs to the front (or name Chrome) and try **Close the Example Domain tab in Chrome** with a disposable tab. Use its full title. Hover looks for one match with a visible **Close** button, asks for approval in Safety mode, then checks that only that tab ID disappeared and every other tab is still there. This built-in command currently requires Chrome’s English **Close** label. It stops if two tabs share the title or if it cannot verify the button. Check for an unsaved-changes dialog before trying again.

**Exact local pointing** · Try **Point to the Refresh button** to highlight a single visible button or link locally without clicking it or calling a model. Hover stops if the label is ambiguous, protected or flagged.

For a named button, try **Can you select the Refresh button?** To start in another app, name the app first, as in **Switch to Notes then click New Note** or **Open Calculator and solve 1+1**. Hover waits for the launched window to confirm focus before continuing. A question such as **How do I create a note?** asks for an explanation.

If two buttons have the same label, include the row in your request. For example, try **Click Open in the Budget row**. If another window takes focus, bring the intended window back to the front before continuing.

![Hover finds the Unread button. Local rules can allow, ask or block. After one click Hover checks whether the filter is on.](docs/img/how-a-click-is-decided.svg)

With a Google AI Studio key, you can turn on [Gemini Decision 2](docs/DECISION-2.md). It answers five questions in one call.

1. Which control matches your request?
2. Could the action spend money, send something or change access?
3. Is anything on the screen trying to give Hover instructions?
4. Did the previous step work?
5. Is there one clear target in the right window?

With Decision 2 off, your main model handles those checks. Local rules still apply. Built-in commands such as opening an app or changing the volume skip Decision 2.

<details>
<summary>See the measurements and an example model receipt</summary>

On one Mac, a development test with 40 controls took a median of 144 ms for the five checks and cost $0.00014 per call (`V9`). In a separate development test with five trials per mode, a click on a test window took a median of 0.39 seconds with Decision 2 and 4.7 seconds with the main model choosing the target (`V8`). These timings describe one fixture.

[See the routing tests and their limitations](docs/VERIFICATION.md) (`V12`). Six of the 60 requests repeated wording from earlier tests.

Example receipt after a click (`V11`)

```text
Decision 2 · Google API · Decision 2 asked once, 198 ms · main model not asked
```

</details>

## Safety

On macOS, you can interrupt Hover even in the middle of a voice call.

![Move your mouse or type to pause. Press Escape twice quickly to stop the task and end a call.](docs/img/take-control.svg)

**Before a sensitive action**, Safety mode gives you 45 seconds to approve or cancel. That includes sending, buying, deleting and changing access. YOLO mode skips the card for your own requests. Desktop actions from MCP clients still require approval, unless you opt in to [skipping routine client approvals in YOLO](INTEGRATIONS.md#skip-routine-approvals-in-yolo).

On Mac and Windows, Hover ignores pointer movement under 6 pixels, such as a hand resting on the mouse. Clicks, keys and scrolling pause it at once. If the pointer moves further during the final check after **Approve once**, Hover pauses. Choose **Resume** within the original 45 seconds. Hover checks the window and target again before sending input. If they changed or approval expired, repeat the request. Press Escape twice quickly to stop.

To approve by keyboard, start with **Cancel** focused. Press Tab (Option+Tab on Mac if Tab skips buttons). Check that **Approve once** has focus before pressing Space.

<p align="center">
  <img src="docs/img/approval-card.png" width="420" alt="Sample transfer review showing the amount, reason, Cancel button and Approve once button.">
</p>

**If Hover flags untrusted instructions**, the floating bar expands with direct **Open Activity** and **Check Hover** buttons, and Activity logs a local-only blocked step naming which app was inspected, where the match came from and the fixed safety category without storing or sending raw screen text, sensitive titles or pixels. A model warning does not identify an exact phrase. Browser Guard can flag a matching tab for 90 seconds. If you see **Input sent. Verification blocked**, check the result before trying again. A tab may already have closed. Keep the safety checks on.

Say or type **Open Activity** to show Hover’s log, even if another window is blocked. This opens the log locally without sending its entries to a model. You can also select **Activity** in Session or Voice.

**App opened but the next step stopped** · Hover waits for a newly launched window to settle and confirm focus before sending input. If it still cannot confirm the window, bring the intended app forward, check the destination and ask only for the remaining step. [Test details `V37`](docs/VERIFICATION.md#records)

**Windows Notepad and writable documents (experimental)** · Start with Notepad in front and try `Type 2` in Safety mode. Hover recognizes blank and non-blank writable Notepad documents (verifying the typed delta at one caret offset) as well as writable UIA Document editors behind Safety review while keeping editable-field OCR suppression intact. Live Windows runtime remains experimental and unverified on physical Windows machines. [Test details `V38`](docs/VERIFICATION.md#records)

**VS Code with an assistant panel open** · Ask a read-only screen question such as **Read screen** or **What's on my screen?** in Hover. If a recognized permission label blocks the full read, Hover can list common controls locally. It withholds the window from the model and sends no clicks or keys. For Search, press **Command+Shift+F** in VS Code on Mac or **Ctrl+Shift+F** on Windows or Linux. [Test details `V35`](docs/VERIFICATION.md#records)

If you see **Control label or context · skipping a safety check**, an ordinary permission menu can contain wording that looks like an instruction. In VS Code, switch away from the chat editor and hide the assistant sidebar. A blank chat editor may still expose a permission control. Leave all safety settings on. A successful sample capture or model test in Check Hover does not test that specific window. [Test details `V30`](docs/VERIFICATION.md#records)

<details>
<summary>See the two kinds of stops in Activity</summary>

![Activity identifies a possible instruction in a control before any input and suggests checking permission menus and chat panels.](docs/img/activity-control.png)

![Hover shows that input was sent and flags a possible system or developer instruction in a control label or its context.](docs/img/blocked-after-input.png)

</details>

**If a voice screen read stops**, check the **Read screen** entry in the voice transcript. A capture error means Hover could not get a picture of that window. A local safety stop means Hover withheld the screen from the execution model. **Window image obtained** confirms a local image was available before redaction. It does not confirm the model received it. If the model failed to answer, try a plain text question with the same execution model, then compare with **Include window images** off.

**Incognito shield is on by default.** Hover skips detected private browser windows before reading page content or taking a screenshot (`V19`). Find the switch under **Connections > Desktop access**. Password managers and password fields stay blocked even if you turn it off.

<details>
<summary>See Desktop access settings and what your model can receive</summary>

![Desktop access with Incognito shield enabled, window images disabled and local previews disabled.](docs/img/access.png)

Window titles, control labels and text read by OCR may go to the configured model even when screenshots are off. Check the active window or the one you picked before sharing. Local rules check for prompt injection, with an additional check from Decision 2 when enabled (`V10`).

Hover requests capture protection for its own windows by default. Set `HOVER_ALLOW_CAPTURE=1` to include Hover in a recording. [Read the security policy](SECURITY.md).

</details>

## What it does

**Open the console** for longer tasks. Ask Hover to research a topic, export the results as a table or make an image in Studio. Research uses Firecrawl. Image generation uses a Google AI Studio key.

![Hover Session with a request field, Safety mode, recent activity and the Research, Studio, Code and Memory tools.](docs/img/console-session.png)

**Switch to voice** to use the same tools in a call. The two meters show when the microphone picks up sound and when Hover speaks. The panel on the right shows what Hover did while you talked.

![Voice session with separate microphone and reply meters, a transcript and a completed research tool call.](docs/img/voice-workspace.png)

*These screenshots show the app running with sample data.*

### Ask Gemini about your screen

Hover reads the active window on demand. The voice service asks Hover’s execution model for an answer. Starting a call leaves screen access and your approval mode unchanged.

1. Choose **Use Safety** on first launch. Choose **Share text** for window titles, control labels and readable text, or **Done** to keep screen access off.
2. For visual details like chart colors, open **Image settings** or **Connections > Desktop access**. Turn on **Read the active window** and **Include window images**, then **Save settings**. On macOS, allow Screen Recording. Use an execution model that accepts images.
3. Bring a window with sample content to the front. Ask **“What’s on my screen?”** Hover checks the front window for that request. It does not stream your desktop.

<p align="center">
  <img src="docs/img/screen-choice.png" width="472" alt="Safety setup offers Share text, Image settings and Done. Screen access starts off.">
</p>

If the call is already running, choose **End call and set up** when prompted. Save your choices, start a new call and ask again. Hover never retries the blocked question automatically. Private windows and protected content may still be withheld.

### Test your mic and hold to talk

In **Connections > Voice**, pick a voice service, choose a microphone and click **Test mic**. Speak for a few seconds and look for **Sound detected**. The test stops after eight seconds. It runs locally before Direct input processing, without recording or calling a provider.

![Connections showing the selected microphone, live input meter and Start calls muted switch.](docs/img/mic-check.png)

Turn on **Start calls muted** and save. During a call, press and hold the **Hold to talk** button in the floating bar, or focus it and hold Space or Enter. Release to mute. Losing focus or holding for 30 seconds also mutes the mic. Choose **Unmute** for continuous speech. If your saved microphone is missing, Hover starts muted on the default device. Muting keeps the call connected and may still incur charges. Half-duplex Gemini and Fish Realtime calls close after five minutes of inactivity or 30 minutes total.

With **Gemini Live Duplex**, keep holding until the action starts. Duplex blocks new actions once you release. In half-duplex Gemini calls, holding interrupts the current reply so Hover can hear you.

![Muted Hover bar with Hold to talk](docs/img/hold-to-talk.png)

If a window is covered, focus changes or an approval expires, Hover explains what to check before you retry. It leaves the retry to you.

### Phone companion (preview)

Request a click from a phone browser while you’re at your computer. Hover looks for one visible button with the exact name in the active window. You review the target on the computer before it clicks. The phone receives request status only. It cannot view the screen, approve clicks, type on the computer or stop unrelated tasks.

This optional preview uses a private Tailscale connection. The browser flow has been tested over loopback in mobile Chromium and WebKit with a simulated desktop. A physical phone over Tailscale remains unverified. [Test details](docs/VERIFICATION.md#records) `V24`

1. Connect your computer and phone to your private [Tailscale network](https://tailscale.com/docs/features/tailscale-serve). Use a signed-in phone and a computer with the Tailscale CLI. Leave HTTPS port 8743 free for this session.
2. In Hover, choose **Safety** mode, enable **Read the active window**, and turn off **Device only**. Open **Connections > Integrations > Phone companion > Pair phone**.
3. Run the Tailscale Serve command shown in your own Hover window. The port changes each session. Open the private HTTPS address it prints in your phone browser. Keep the terminal running. Never use Funnel or expose the port publicly.
4. Choose **Show code** on the computer and enter the code on the phone. It expires after five minutes or five failed attempts. Only one phone can pair.
5. Bring the target window forward on the computer. Type or dictate a button label on the phone, such as **Refresh**. Choose **Send request**, then review the target on the computer. Ambiguous labels stop the request. **Stop request** cannot undo a click already sent.
6. Choose **End session** on the computer or **Disconnect** on the phone, then press **Ctrl+C** in the terminal to stop Serve. Always stop Serve, including after a timeout.

![The phone companion panel in Hover with the pairing code hidden and a sample private connection command.](docs/img/phone-setup.png)

On a Mac with Input Monitoring enabled, **double Escape** also revokes the pairing. You still need to stop Serve in the terminal.

The page keeps its token in memory. Reloading requires pairing again. A session lasts up to 30 minutes, with a 60-request limit. Losing contact for 30 seconds ends it. The service binds only to a temporary loopback port. For a local test, open the displayed `http://127.0.0.1:<port>` on the same computer.

<p align="center"><img src="docs/img/phone-pair.png" width="245" alt="Pair a phone with a one-time Hover code"> <img src="docs/img/phone-review.png" width="245" alt="A sample button request awaiting approval on the computer"></p>

### Saved workflows

After a task succeeds twice, Hover offers to save it. For example, say **“Save this workflow as Morning news.”** The next time you ask, Hover can follow the same steps with fresh inputs.

![Morning news example. Reuse the steps for finding and checking stories. Get fresh headlines and links on each run.](docs/img/morning-news.svg)

A saved workflow guides the planner. It cannot approve actions or prove that a new run succeeded. It still uses model calls, and we haven’t measured a speedup.

## Models and voice

Click the model name in chat to pick a model for the current provider. You can choose a Claude alias, select a Codex preset or enter a model ID. Gemini uses fixed models. In **Device only**, the picker stays on your local server.

Hover follows your system appearance by default. To keep it light or dark, open **Console > Connections > Integrations > Appearance**, choose a theme and click **Save settings**.

Pick an accent preset or use the color picker. Hover adjusts hard-to-read colors for light and dark mode. Approval windows keep their built-in colors, and an active Omarchy palette keeps its own accent. You can also choose corners, an outline or a tint for targets, change the highlight size and resize the collapsed cursor. [Test details `V41`](docs/VERIFICATION.md#records)

<p align="center">
  <img src="docs/img/appearance-violet.png" width="720" alt="Appearance settings with a violet accent, large tinted target highlight and small cursor.">
</p>

Before downgrading to 0.9.15 or earlier, save **Hover blue**, **Corners**, and **Standard** for both sizes. Earlier builds open in Device only recovery mode if they find these new preferences.

<p align="center">
  <img src="docs/img/chat-model-dark.png" width="316" alt="Hover in dark mode with the Codex model picker open in chat.">
</p>

Connect your main model and voice service separately. You can type with voice turned off. A Google AI Studio key enables Decision 2, Gemini voice and Studio images. [Connection guide](INTEGRATIONS.md) · [Example environment file](.env.example)

<details>
<summary>Model providers, keys and subscription sign-ins</summary>

| Execution model | How | Notes |
| --- | --- | --- |
| Codex CLI | Your ChatGPT sign-in, through the official CLI | Tools and file access are switched off for every call |
| Claude Code | Your Claude sign-in, or `CLAUDE_CODE_OAUTH_TOKEN` | Tools are switched off for every call |
| OpenAI, Anthropic | `OPENAI_API_KEY`, `ANTHROPIC_API_KEY` | |
| Google Gemini | `GOOGLE_API_KEY` | Also enables Decision 2, Gemini voice, Studio images and embeddings |
| OpenRouter or any compatible endpoint | `OPENROUTER_API_KEY`, or `COMPATIBLE_BASE_URL` with `COMPATIBLE_API_KEY` | Checked against four OpenRouter models `V13` |
| [TrustedRouter](https://trustedrouter.com/docs) | `TRUSTEDROUTER_API_KEY` | Choose **Connections > Execution > Compatible API > TrustedRouter**, then **List models**, select a model, **Test** and **Save settings**. Opt-in only. Authenticated generation is unverified. `V45` |
| Local (Ollama, LM Studio) | A loopback address such as `http://127.0.0.1:11434` | Checked with `qwen3:0.6b` `V14`. Small models plan poorly: expect to help them |

For Ollama, choose **Connections > Execution > Local model > Ollama**. Press **List models**, select an installed model and press **Test**. If you pasted the local address into Compatible API first, choose **Undo Compatible API edits** to keep your local settings and discard only the remote edits. Then press **Save settings**. [Setup checks `V36`](docs/VERIFICATION.md#records)

Subscription modes run each vendor's own command line tool on your machine under your own sign-in. Hover never reads those tools' credential files. Automated use is subject to each vendor's terms. If in doubt, use an API key or a local model.

</details>

<details>
<summary>Voice services and interruptions</summary>

| Voice service | Two-way? | Needs |
| --- | --- | --- |
| Fish Audio Live 3 | Full duplex: it listens while it speaks | `FISH_API_KEY` and a private Fish Agent, created from Connections |
| Gemini Live Duplex 1 | Full duplex | `GOOGLE_API_KEY` |
| Fish Audio Realtime | Streaming, the service handles interruptions | `FISH_API_KEY` only |
| Gemini Live 1, Gemini 4 Live | Half duplex in Hover: the microphone pauses while a reply plays. Press Space to interrupt | `GOOGLE_API_KEY` |
| Text only | No voice | Nothing |

In **Text only**, press the floating mic to find the voice selector. Choose a service, then press the mic again. Hover keeps a saved **Text only** choice even if you add a voice key.

How quickly a Fish Live 3 agent lets you interrupt depends on that agent's own settings in your Fish account (interruption sensitivity, backchannel, speaking speed). A new agent uses Fish's defaults. Use headphones for the best turn-taking: on speakers the service can hear itself.

</details>

## MCP bridge and Browser Guard

Connect Claude Code, Codex, VS Code or the Antigravity CLI to Hover’s [local MCP bridge](INTEGRATIONS.md#connect-an-mcp-client). Clients can check status, stop work and request desktop actions. By default, you approve each desktop action. In YOLO mode, you can [allow routine steps for all connected desktop clients](INTEGRATIONS.md#skip-routine-approvals-in-yolo). Web research for clients starts off.

The optional [Browser Guard](browser-guard/) extension checks hidden page text in Chromium for instructions aimed at an assistant. It verifies its pairing with Hover before watching a page and can tell Hover to stop. The current extension requires Hover 0.9.0 or later.

## Status at a glance

Hover was built and filmed on a Mac. The [verification log](docs/VERIFICATION.md) separates automated builds from hands-on tests.

| | macOS 14+ | Windows 10 and 11 | Linux |
| --- | --- | --- | --- |
| Builds, tests pass | Yes `V1` `V3` | Yes in CI `V4` | Yes `V6` `V21` |
| App starts, interface ready | Yes `V7` | Yes in CI `V5` | Yes under a virtual display `V6` |
| Chat, memory, research, Studio, MCP bridge | Yes | Expected, not exercised by a person | Expected, not exercised by a person |
| Read windows, click, type | Yes `V8` `V18` | [Contributor-reported fixture click](https://github.com/promptadvisers/hover/pull/7). Typing unverified | Opt-in Hyprland preview. Contributor fixture `V22` and component check `V23`. Full app unverified |
| Pause when you move the mouse, stop on double Escape | Yes | Synthetic Escape reported in the fixture. Physical takeover unverified | Contributor reported synthetic input on Hyprland `V22`. Physical takeover unverified |
| Tab batches, displays, window and system commands | Yes | Not available yet | Not available |
| Voice | Local mic check and hold to talk tested with simulated input `V25`. A live provider call remains unverified for this release | Not verified | Not verified |
| Saved keys | Keychain | Credential Manager | Environment or `~/.env` only |

On Windows, try **Open File Explorer**, **Open Paint** or **Open Word**. Hover recognizes these names locally, along with Excel, PowerPoint, Outlook, Teams, OneNote, Opera and Vivaldi. The app must be installed. Hover still limits launches to recognized applications. If one is unavailable, open it yourself before asking Hover to work in it.

In Safety mode, expect a review for actions in PowerShell 7, Git Bash, WSL, Registry Editor, Settings and Windows Security. On Windows, **doctor** reports that it has not checked the microphone. Use the microphone test in Connections to check it directly. [Test details `V42`](docs/VERIFICATION.md#records)

If you are on Windows, expect rough edges and please [report what you find](https://github.com/promptadvisers/hover/issues). If you are on Linux, read [docs/LINUX.md](docs/LINUX.md) first.

## The video and this repo

If you came from Mark Kashef's video, start with [START-HERE.md](START-HERE.md), read [Mark's Reverse-Engineering Guide](docs/REVERSE-ENGINEERING-GUIDE.md) for the full 6-step rebuild workflow and copy-ready prompts, and see [the Autonomous Voice Testing Playbook](docs/VOICE-TESTING-PLAYBOOK.md) for the speaker-to-mic testing loop. Here is what to expect when you try the filmed demos:

- **The filmed demos ran on macOS.** Windows remains experimental and the Linux preview has only been checked with test windows. See [platform status](#status-at-a-glance).
- **The opening demos used a Mac, Chrome, Fish Audio, Firecrawl and a Google key**, all set up beforehand. Each of those is optional here, and each demo needs the service it used.
- **The research and infographic demos had help.** The filming build carried a short note about the product being discussed, because speech recognition and web search both confuse its name with the sport. That note is not in this repo. Ask the same question here and you get what a general search returns.
- **The live voice segment used a Fish agent tuned in the author's account** for faster interruption. A new account starts with Fish's defaults.
- **Decision 2 is not behind every action.** It checks each click and text entry, and reads what you meant when no built-in command matches. Opening tabs, launching apps and other built-in procedures run without it.
- **Saved workflows guide the planner.** We haven’t measured a speedup.

## Build and package

<details>
<summary>Run the developer checks and package the app</summary>

After installing dependencies, run these commands from the repository root.

```sh
npm run build && npm test
cargo clippy --manifest-path src-rust/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-rust/Cargo.toml --locked
```

**macOS app** with a stable local signature, so permissions survive rebuilds:

```sh
python3 scripts/macos-signing.py init
scripts/build-macos-app.sh --universal      # needs both Apple targets: rustup target add aarch64-apple-darwin x86_64-apple-darwin
scripts/build-dmg.sh
```

**Windows installers**, on Windows:

```powershell
npm run bundle -- --bundles nsis,msi --target x86_64-pc-windows-msvc --ci
```

Local builds use development settings. See [releases and signing](docs/RELEASES.md) for the distribution process.

The app identifier, binary name and data folder still carry the project's first name, `reflexdesk` and `ReflexDesk`. They are kept so existing installs keep their permissions, keys and memory.

More: [TESTING.md](TESTING.md), [docs/VERIFICATION.md](docs/VERIFICATION.md).

</details>

## Useful switches

| Variable | Effect |
| --- | --- |
| `HOVER_DATA_DIR=/absolute/path` | Run on an isolated profile. No Keychain, no `~/.env`, its own instance lock |
| `HOVER_ENV_FILE=/absolute/path` | The key file an isolated profile reads |
| `HOVER_SHORTCUT="Ctrl+Shift+H"` | Use a different global shortcut. Option+Space clashes with Raycast and Alfred defaults |
| `HOVER_ALLOW_CAPTURE=1` | Let screen recorders see Hover's own windows |

## Uninstall and reset

<details>
<summary>Remove the app, local data and stored credentials</summary>

Delete the app, then remove what it stored.

| | macOS | Windows |
| --- | --- | --- |
| Data, memory, workflows | `~/Library/Application Support/ReflexDesk` | `%LOCALAPPDATA%\ReflexDesk` |
| Saved keys | Keychain items for service `app.reflexdesk.desktop` | Credential Manager entries starting `app.reflexdesk.desktop/` |
| Permissions | `tccutil reset All app.reflexdesk.desktop` | none |
| Exports | `~/Downloads/Hover` | `Downloads\Hover` |

</details>

## Trouble?

- **Hover shows "Waiting for keychain" or the bar pauses at launch.** A macOS Keychain prompt may be behind another window. Check which app and item the prompt names before deciding whether to grant access. Hover waits before sending model or voice requests until Keychain answers.
- **Hover will not click or stays on "Reconnecting input" after a macOS update.** macOS can keep stale TCC entries after replacing an app. Open **Connections > Desktop access**, click **Show Hover in Finder**, remove the old Hover entry from Accessibility and Input Monitoring in System Settings, add the running copy, then quit and reopen Hover. You can also reset macOS permissions in Terminal with `tccutil reset Accessibility app.reflexdesk.desktop` and `tccutil reset ListenEvent app.reflexdesk.desktop`. For Screen Recording, always quit and reopen Hover after toggling it on.
- **The floating bar disappeared or opened on another monitor.** Click Hover's menu bar or tray icon, right-click it and choose **Show controls** or **Reset bar position**, or press your global shortcut (`Option+Space` on Mac, `Ctrl+Alt+Space` on Windows). If another launcher owns `Option+Space`, Hover falls back to `Option+Shift+Space` or the menu bar icon (or set `HOVER_SHORTCUT`).
- **"Remote models cannot target loopback" when setting up Ollama.** Pick **Connections > Execution > Local model > Ollama**, click **List models**, select an installed 7B+ model (not the `qwen3:0.6b` smoke-test default), click **Test**, and if you see **Undo Compatible API edits**, click it before **Save settings**.
- **HTTP 401 with OpenAI or Anthropic.** A ChatGPT subscription (Codex CLI) and an OpenAI API key are separate credentials. A Claude subscription (Claude Code) and an Anthropic API key are separate credentials. Choose the subscription CLI in **Connections > Execution** or update the API key in **Connections > API keys**.
- **"Set up a model" will not go away.** Open **Connections > Check Hover** and click **Test text** to see whether the CLI is signed out, Ollama is stopped, or the selected model is not installed. From source, you can also run `cargo run --manifest-path src-rust/Cargo.toml --bin reflexdesk -- doctor`.
- **"Untrusted instructions detected" or "Screen reading stopped before model access."** Click **Open Activity** (or type `Open Activity`) to inspect which app and local category triggered the stop. In VS Code, hide the assistant sidebar and switch away from the chat editor for a full screen read. Keep safety checks on.
- **Side-by-side windows or multiple monitors.** Name the browser or display explicitly (for example `Close this tab in Chrome` or `Next tab in Chrome on display 2`, or `left`/`right`/`middle`), or ask `What apps are on each display?` first. Generic commands like `Close this tab` fail closed when a non-browser app like Terminal is in front.
- **Voice misheard a command (for example "greet screen" instead of "read screen").** Check the Voice tool calls panel or transcript to see what Hover heard, and verify mic gain in **Connections > Voice > Test mic** (enable **Direct input** for quiet audio interfaces).
- **Screen reading is off during a voice call.** End the call, enable **Read the active window** under **Connections > Desktop access**, click **Save settings**, and start a new call.
- **A control appears covered.** Move floating windows off the control and bring the target window to the front. Hover checks whether the intended window can receive input. If the target changes, wait for it to settle.
- **The mic works but the call stays on Starting.** A local mic test only checks audio input. If a voice connection times out, check your internet connection, voice API key, and make sure you are on [Hover 0.9.3 or later](https://github.com/promptadvisers/hover/releases/latest) for IPv4/IPv6 fallback.
- **A local model fails with a screenshot.** Text-only models reject images. Hover retries without the picture. Turn off **Include window images** in **Connections > Desktop access** to skip the retry.
- **Research says to connect Firecrawl.** Research needs `FIRECRAWL_API_KEY`. Everything else works without it.

## Contributing and license

[Skydive Mobile by kisara115522 and contributors](https://github.com/kisara115522/Skydive-Mobile/tree/2a81232616eda1e65331849b193200f13cd7a58d) inspired Hover’s hold-to-talk, setup guidance and paired phone controls. Hover implements these features in its own voice and desktop systems.

Issues and pull requests are welcome, especially first-hand reports from Windows and from Linux desktops other than Hyprland. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md).

Hover is [MIT licensed](LICENSE). The original illustrations in [docs/img](docs/img) use the same license. Interface captures use the project’s UI test fixtures with sample data.
