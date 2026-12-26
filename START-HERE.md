# Start Here: Hover Setup and Kit Map

Welcome to **Hover**, the open-source floating desktop assistant from Mark Kashef's video.

Hover runs on your computer, floats above your apps, lets you bring your own AI subscription, API key, or local model, uses Google's Decision 2 model for fast click verification when configured, and supports full-duplex two-way voice with Fish Audio Live 3 or Gemini Live.

## What is inside this kit

| File or folder | What it does |
| --- | --- |
| `START-HERE.md` | This quickstart. Read this first for setup, voice configuration, safety defaults, and reset steps. |
| `README.md` | Full project overview, architecture diagrams, platform support table, and developer build commands. |
| `docs/REVERSE-ENGINEERING-GUIDE.md` | Mark's complete 6-step guide for reverse-engineering AI products, including copy-ready prompts for Claude Code, Codex, and Gemini. |
| `docs/VOICE-TESTING-PLAYBOOK.md` | The speaker-to-mic autonomous testing loop shown in the video so your coding agent can test and fix any voice project while you are away from your desk. |
| `INTEGRATIONS.md` | Detailed wiring for ChatGPT/Codex, Claude Code, Antigravity (`agy`), OpenRouter, Ollama, LM Studio, Google Workspace, Fish Audio, Gemini Live, Firecrawl, and MCP clients. |
| `docs/DECISION-2.md` | Exact breakdown of the 5-question Gemini Decision 2 safety and targeting pass, thresholds, fallbacks, and local measurements. |
| `docs/VERIFICATION.md` | Full record separating what was tested on macOS from what is experimental on Windows and a preview on Linux. |
| `.env.example` | Clean template of all supported optional API keys and environment switches (no secrets included). |
| `src-rust/` and `public/` | Complete MIT-licensed Rust, Tauri, and frontend source code. |
| `browser-guard/` | Optional Chromium extension that scans hidden page text for prompt injection and can signal Hover to stop. |

## Platform and cost honesty

- **macOS 14 or later** is the primary tested platform for desktop control, clicking, typing, and voice.
- **Windows 10 and 11** remain **experimental**. CI checks builds and launch. A [contributor reported](https://github.com/promptadvisers/hover/pull/7) a successful click in a dedicated test window.
- **Linux** is a **preview**. On Hyprland, start with `HOVER_HYPRLAND_CONTROL=1 npm run dev` to opt into desktop control. Only fixture tests are available so far. See [docs/LINUX.md](docs/LINUX.md).
- **Hover itself is 100% free and MIT licensed.** Third-party APIs and voice services (Google AI Studio, Fish Audio, Firecrawl, OpenAI, Anthropic) have their own pricing and terms. You can run Hover offline for text tasks using **Local (Ollama or LM Studio)** with **Device only** enabled.

## Path A: Downloaded app (recommended for most users)

1. **[Download Hover](README.md#1-install-hover):** Mac users grab `Hover-macOS.dmg` (Apple silicon and Intel, signed and notarized) and drag Hover to **Applications**. Windows users grab the experimental x64 or ARM64 installer (unsigned; check [signing status](https://github.com/promptadvisers/hover/releases/latest)).
2. **Launch Hover** from Applications (Mac) or Start (Windows). If Hover shows **Waiting for keychain**, check behind other windows for a macOS Keychain prompt.
3. Skip straight to **[Connect one execution model](#step-1-connect-one-execution-model)** below.

## Path B: Build from source (developers only, 5 to 10 minutes)

Prerequisites: **Node.js 24+**, **Rust 1.95+** (`rustup`), Xcode Command Line Tools on Mac (`xcode-select --install`) or MSVC Build Tools + Windows SDK + WebView2 on Windows, and ~4 GB free disk space.

```sh
npm ci --ignore-scripts --no-audit --no-fund
npm run dev
```

Optional developer diagnostics and sandbox profile:

```sh
cargo run --manifest-path src-rust/Cargo.toml --bin reflexdesk -- doctor
HOVER_DATA_DIR=/tmp/hover-try npm run dev
```

When running via `npm run dev` on macOS, grant Accessibility, Input Monitoring, and Screen Recording to the **terminal app** that launched Hover, then quit and reopen the terminal. Building a signed local bundle (`python3 scripts/macos-signing.py init` then `scripts/build-macos-app.sh`) gives `Hover.app` its own identity across rebuilds.

## Step 1: Connect one execution model

Open **Console > Connections > Execution** and pick one route:

1. **Existing subscription (easiest if already installed):** Select **Codex CLI** (ChatGPT sign-in) or **Claude Code** (Claude sign-in). Hover runs each vendor's official CLI with tools and file access turned off and never reads their credential files.
2. **API key:** Add `GOOGLE_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, or `OPENROUTER_API_KEY` in **Console > Connections > API keys** (stored in macOS Keychain or Windows Credential Manager) or `~/.env`. Note that API keys are billed separately from ChatGPT/Claude subscriptions.
3. **Local model (Ollama or LM Studio):** Start Ollama (`http://127.0.0.1:11434`) or LM Studio (`http://127.0.0.1:1234/v1`), pick **Local model**, click the **Ollama** or **LM Studio** preset, click **List models**, select an installed 7B+ instruction model (the default `qwen3:0.6b` is only a tiny smoke-test model), click **Test**, and click **Save settings**. Toggle **Device only** on to keep all requests offline.
4. **Google Antigravity (`agy`) via MCP:** Run `agy login`, start Hover's **Local bridge** under **Connections > Integrations**, copy the **Antigravity CLI command**, and restart `agy`. See [INTEGRATIONS.md](INTEGRATIONS.md#connect-the-antigravity-cli).

## Step 2: Grant macOS permissions and run Check Hover

1. Open **Console > Connections > Desktop access** (or **Desktop setup** from the floating bar).
2. On macOS, enable **Accessibility** and **Input Monitoring** for desktop control. Enable **Screen Recording** for screenshots (you must quit and reopen Hover after toggling Screen Recording on) and **Microphone** for voice.
3. **Upgraded from an older Hover version?** If Accessibility or Input Monitoring is already checked yet Hover stays on **Reconnecting input**, click **Show Hover in Finder**, remove the stale Hover entry from System Settings, add the current copy, and quit and reopen Hover (or run `tccutil reset Accessibility app.reflexdesk.desktop` and `tccutil reset ListenEvent app.reflexdesk.desktop` in Terminal).
4. Click **Check Hover** in **Connections** and run **Test text** (plus **Test mic** and **Test image** if you plan to use voice or screenshots).

## Step 3: Run your first 3 test commands

Press **Option + Space** on Mac (or **Ctrl + Alt + Space** on Windows/X11) to open the floating bar. If another launcher owns Option + Space, Hover falls back to **Option + Shift + Space** or click Hover's menu bar icon and choose **Show controls** (or **Reset bar position** if it opened on another display).

1. **Test 1 (Launch):** Type `Open Notes` (or `Open Calculator`) and press Return.
2. **Test 2 (Screen read):** Enable **Read the active window** (`Share text`), bring a regular window forward, and type `Read screen`.
3. **Test 3 (Desktop action):** Bring a scrollable page forward in Chrome and type `Scroll down`. Keep Hover in **Safety** mode until you trust your setup.

## Let Hover read a window

On first launch, choose **Use Safety** and then **Share text**, or choose **Done** to leave reading off. To include a picture, open **Connections > Desktop access**, enable **Read the active window** and **Include window images**, then click **Save settings**. On macOS, check Screen Recording. End any active call before saving.

Bring a sample window forward and ask **“What’s on my screen?”** The execution model answers using the active window. You can keep approvals on. [See the screen setup choices](README.md#ask-gemini-about-your-screen).

## Voice setup checklist

Voice is configured separately from your main text model, so you can pair any brain (Claude, Codex, Gemini, OpenRouter, or local) with any voice option:

- **Fish Audio Live 3 (full-duplex, listens while speaking):**
  1. Add `FISH_API_KEY` in **Console > Connections** (or `~/.env`).
  2. Click **Set up private agent** inside Connections so Hover creates a private Fish Agent with recording off. Live 3 runs strictly through Fish Agent.
  3. Optional: clone or pick a custom voice in Fish Audio and paste its voice ID.
  4. Use headphones for the cleanest interruption and turn-taking behavior.
- **Gemini Live Duplex 1 or Gemini Live 1:**
  1. Add `GOOGLE_API_KEY` from Google AI Studio.
  2. Select **Gemini Live Duplex 1** (full-duplex) or **Gemini Live 1** (half-duplex; press Space to interrupt) in the voice selector on **Session**.
- **Text only:** Leave voice off. You can still type requests. In the floating bar, pressing the mic shows the voice selector. Choose a service, then press the mic again to start a call. Saving an API key alone keeps your existing **Text only** setting.

Choose **Connections > Voice > Test mic** to check the input level locally before starting a call. Turn on **Start calls muted**, save, then use **Hold to talk** in the floating bar. A muted call can still use provider credits. [See the controls](README.md#test-your-mic-and-hold-to-talk).

## Optional phone companion

[Pair a phone](README.md#phone-companion-preview) over a private connection to request one button click at a time. The computer must be in Safety mode. Review each request there. When finished, end the session and stop Tailscale Serve in the terminal.

## Optional power-ups from the video

- **Fast click verification (Gemini Decision 2):** Add `GOOGLE_API_KEY` and enable Decision 2 in **Connections**. Runs five safety, targeting, injection, and verification checks in one zero-output-token pass (documented by Google at 120 to 170 ms and $0.10 per 1M input tokens).
- **Deep web research (Firecrawl):** Add `FIRECRAWL_API_KEY` so research requests scrape clean public pages instead of clicking through browser cookie banners.
- **Studio image generation:** Uses `GOOGLE_API_KEY` to generate images and apply local adjustments (like warmth) inside the Studio tab.
- **Saved workflows:** After a task succeeds twice, Hover offers to save a reusable workflow blueprint under **Memory > Saved workflows**.

## Built-in safety and emergency stop

- **Move your mouse or type** on macOS to pause Hover immediately. A twitch under 6 pixels is ignored.
- **Press Escape twice quickly** to stop the active task and end any live voice call.
- **Safety mode (default)** pauses for 45 seconds with an approval card before sending, paying, deleting, or changing access.
- **Incognito shield (on by default)** skips detected private browser windows before reading content or taking screenshots. Password managers and password fields remain blocked even if Incognito shield is turned off.

## Reset or uninstall completely

- **Delete isolated test data:** `rm -rf /tmp/hover-try`
- **Reset macOS data, workflows, and memory:** remove `~/Library/Application Support/ReflexDesk`
- **Remove saved macOS Keychain keys:** delete items for service `app.reflexdesk.desktop` in Keychain Access
- **Reset macOS privacy permissions:** `tccutil reset All app.reflexdesk.desktop`
- **Reset Windows data:** remove `%LOCALAPPDATA%\ReflexDesk` and Credential Manager entries starting with `app.reflexdesk.desktop/`
- **Note on internal naming:** The binary and data folder still use the project's original working name (`reflexdesk` / `ReflexDesk`) so existing installs preserve their permissions, saved keys, and workflows.

## Next steps

- Ready to build your own version or reverse-engineer another AI tool? Open [docs/REVERSE-ENGINEERING-GUIDE.md](docs/REVERSE-ENGINEERING-GUIDE.md).
- Building any voice AI project? Steal Mark's unattended testing loop in [docs/VOICE-TESTING-PLAYBOOK.md](docs/VOICE-TESTING-PLAYBOOK.md).
