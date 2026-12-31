<a href="README.md">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/hover-dark.svg">
    <img src="docs/img/hover-light.svg" width="126" alt="Hover home">
  </picture>
</a>

# Security Policy

Hover controls desktop UI, captures screenshots when enabled, connects to cloud or local models, and exposes an optional loopback MCP bridge. Security and explicit user consent are core architectural boundaries rather than prompt instructions.

![On macOS, move the mouse or type to pause. Press Escape twice quickly to stop.](docs/img/take-control.svg)

[Report a vulnerability](#reporting-a-vulnerability) · [Desktop access](#desktop-access) · [Test evidence](docs/VERIFICATION.md)

## Security Model and Boundaries

1. **Native Rust Policy Gate (`src-rust/src/guard.rs`)**
   - Every proposed desktop action passes through local Rust policy evaluation before OS input is dispatched.
   - Protected targets, password managers, password fields, and suspected prompt-injection regions are always blocked locally regardless of model output.
   - **Incognito shield (on by default in Connections > Desktop access)** avoids reading text, controls, URLs, OCR, or screenshots from Incognito, InPrivate, and Private Browsing windows (detecting both window titles and browser toolbar chrome when titles omit "Incognito" or "Private").
   - With the shield enabled, Hover stops a Mac browser capture if it cannot identify a unique window or finish scanning browser controls. Windows skips OCR and screenshots on incomplete UI Automation scans.
   - **Safety mode** requires explicit, single-action, time-bounded (45-second) local approval for sensitive applications, external effects, purchases, sends, deletions, and external client requests (and for link clicks/typing when Decision 2 is disabled).
   - A locally requested Mac draft in a confirmed window may prompt once for a new approval if only a separate button moved, resized or updated its elapsed time. Hover discards the old approval, checks the proposal again and requires an exact match to the new view before typing. This cannot authorize Enter or Send. A window match alone cannot identify a conversation or recipient.
   - **YOLO mode** skips approval cards only for your own local typed and spoken requests. External MCP clients still require local approval in both Safety and YOLO modes, and protected targets, injection detection, and stale-window checks always remain active. The one exception is opt-in and off by default: with **Skip routine approvals in YOLO** on (**Connections > Integrations**), a routine client step in YOLO mode runs without a card. A client never receives the local YOLO bypass, so every other review and block still applies to it.

2. **Hardware Takeover and Kill Switch**
   - Moving the pointer or typing physically during desktop control pauses execution immediately.
   - Pressing **Escape twice within 480 ms** triggers an emergency stop, cancels pending work, and closes active voice calls.

3. **Capture Protection**
   - On Mac, **Pick window via Accessibility** can read an on-screen window behind another app. The local picker lists app names and geometry without scanning window contents. Choosing **Scan locally** authorizes one Accessibility read. The model receives text only after separate approval, including in YOLO mode. Voice and connected clients cannot use this picker. Neither approval authorizes desktop input. Both Accessibility read commands report whether separate text was found and count controls and editable fields locally before sharing. These indicators contain no field values and cannot establish that the app exposed all its content.
   - If existing settings fail to load, Hover starts in Device only mode with text input and screen access off. When you save, Hover preserves the original as a private `settings-recovery-*.json` file in the settings folder. If the original cannot be read, saving stops.
   - Hover enables OS content protection on its own windows (`console`, `widget`, `overlay`, `confirm`) by default so approval cards and transcripts are excluded from screen capture. Set `HOVER_ALLOW_CAPTURE=1` in your shell or `~/.env` only when intentionally recording Hover's UI.

4. **Credential Handling**
   - API keys entered in the app are stored in **macOS Keychain** or **Windows Credential Manager**.
   - Environment variables and keys are automatically registered in the local secret redactor (`src-rust/src/settings.rs`) to prevent accidental leaks in logs, exports, or model prompts.
   - Remote OpenAI/Anthropic-compatible endpoints require HTTPS and reject loopback, link-local, CGNAT, and private IP/hostname literals at URL validation time (DNS resolution is handled by the TLS client).

5. **Local MCP Bridge and Browser Guard**
   - The MCP bridge binds strictly to `127.0.0.1:0` (ephemeral loopback port), verifies an exact `Host` header, rejects browser `Origin` headers on `/mcp`, caps request bodies to 32 KB, and uses constant-time bearer token verification (`subtle::ConstantTimeEq`).
   - Session descriptors (`bridge.json`) are written atomically with `0600` permissions on Unix.
   - Neither MCP nor Browser Guard can approve a desktop action or change safety modes. Browser Guard can verify its pairing, report an injection warning and request a stop.

6. **Voice sessions**
   - **Test mic** uses local input for up to eight seconds. It never opens a provider session. If a saved device is missing when a call starts, the default microphone stays muted until you choose to speak.
   - Paid WebSocket voice sessions (Fish Audio Realtime, Gemini Live) enforce write timeouts, periodic keepalives, a 5-minute inactivity timeout, a 30-minute hard session cap, and automatic teardown if the direct-mic webview heartbeat stops.

7. **Phone companion (optional preview)**
   - Hover opens a temporary loopback listener only after you choose **Pair phone**. Use a private Tailscale Serve link. Never forward the port publicly. Stop Serve with Ctrl+C when you finish, even if Hover times out or exits.
   - The one-use pairing code expires in five minutes or after five wrong attempts. Browser commands require a matching origin, a session token and, over Serve, the same Tailscale user identity. The page keeps its token in memory.
   - Safety mode and desktop access must be enabled. The phone cannot approve a click. Each request targets one named button and needs a fresh desktop review. The phone sees request status, which can indicate whether a matching button was found. It receives no screenshots, control lists or approval tokens.
   - **End session** revokes access. A detected double Escape also revokes active sessions and unused pairing codes. A stop cannot undo input already sent.

## Desktop access

Open **Connections > Desktop access** to see which parts of your window Hover can use. The example below shows window labels enabled, Incognito shield on, and both screenshot options off. Titles and labels can still contain sensitive information.

![Desktop access controls for reading labels, skipping private windows, sending images and saving local previews.](docs/img/access.png)

## Supported Versions

Security fixes are applied to the latest commit on `main`.

## Reporting a Vulnerability

Please do **not** open a public GitHub issue for security vulnerabilities. Report vulnerabilities privately via GitHub Security Advisories on this repository with:

- Affected component and file path
- Reproduction steps or proof of concept
- Expected vs actual behavior and impact

Maintainers will review reports and coordinate a fix before disclosure.
