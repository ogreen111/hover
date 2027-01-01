<a href="../README.md">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../docs/img/hover-dark.svg">
    <img src="../docs/img/hover-light.svg" width="126" alt="Hover home">
  </picture>
</a>

# What has been verified, and how

Every claim in the README points at a row here. A row says what ran, on what, and what kind of evidence it is. The kinds are never merged: a build that compiles is not a desktop that works.

| Class | Meaning |
| --- | --- |
| **U** | Unit or fixture test with a mock desktop or mock model |
| **H** | Harness: the real code against local mock services, or the real interface in a scripted browser engine |
| **P** | A real provider called from a script, with a real key. No desktop involved |
| **C** | A CI runner or container on a real operating system image |
| **N** | The built app or adapter on a real desktop session with a clean profile |
| **L** | A person at the machine: microphone, speakers, physical input |
| **X** | Not tested |

Dates are 19 December 2026 unless stated. "Held-out" means the cases were written by an independent pass from a written brief after the code was frozen, and scored once.

## Records

| ID | Class | What ran | Result |
| --- | --- | --- | --- |
| V1 | U | `npm test` (66 tests), `cargo test` (264 tests), `cargo clippy` with warnings denied, `cargo check --no-default-features` on macOS | Pass |
| V2 | H | `npm run audit:ui`: every view of the real interface in Chromium and WebKit, accessible names, contrast, layout at several widths | 198 view renders, 0 faults |
| V3 | C | CI on macOS 15 (Apple silicon): build, tests, UI audit, MCP client checks, launch check, universal app and disk image | Pass |
| V4 | C | CI on Windows Server 2025 x64 and Windows 11 arm64: build, lint, tests, MCP client checks, launch check, installers | Pass on both x64 and arm64 |
| V5 | C | CI launch check on Windows x64: the built app started on a throwaway profile and the interface reported ready | Pass (first observed 19 December) |
| V6 | C | Ubuntu 24.04, container (arm64) and CI runner (x64): build, lint, tests, launch check under a virtual display | Build, lint and launch check pass. Desktop control reported unavailable, as designed |
| V7 | N | macOS: the app started on an empty isolated profile with no keys, reported ready in 0.6 s, made no network connection in 5 s, and a second copy on the same profile exited with a clear message | Pass |
| V8 | N | macOS: `examples/native_check`, real Accessibility read and real input against a fixture window, five runs per mode | Decision 2 on: right button 5 of 5, median 387 ms, 1 Decision 2 call, 0 main-model calls. Off: 5 of 5, median 4.7 s, 1 main-model call |
| V9 | P | `decision_bench`, 40 calls per shape against the live Decisions API | 144 ms median for the five checks on 40 controls, 182 ms on 160 controls, $0.00014 and $0.00045 per call |
| V10 | P, held-out | `decision_eval` on 40 labeled screens | Right target 24 of 24, absent 5 of 5, ambiguous 5 of 5, risky 7 of 7, benign 4 of 4, injection 6 of 6, ordinary text 3 of 4 |
| V11 | H | `tests/decision_trace.rs`: the real router against mock Decision and model services | Decision 2 answers before every click; a literal click asks the main model zero times; injection blocks; a risky action raises a review card; a Decision 2 failure never weakens review; off means never contacted |
| V12 | U and P, historical | `routing_eval` on 60 requests, including six repeats from prior sets | Local rules alone 26 of 60. With the Decision 2 intent check 57 of 60. [Overlap and limitations](DECISION-2.md#routing-test-overlap). No forbidden route in either mode |
| V13 | P | `provider_check` against OpenRouter with four models | Plain reply, structured JSON and wrong-key handling pass on all four. Image input passes on three |
| V14 | P | `provider_check` against local Ollama with `qwen3:0.6b` | Plain and structured replies pass. A screenshot is rejected by this text-only model and Hover retries without it |
| V15 | U | Windows capture rules as pure functions: a maximized window is captured, hidden, cloaked and click-through windows are not occluders, a title change keeps window identity | Pass on every host |
| V16 | U | Voice meter and spectrum: analysers drain into a silent sink, silence and mute rest, the renderer idles; microphone errors map to plain messages | Pass |
| V17 | U | Requests that say not to do something never take that action (13 cases); connected clients cannot reach memory however the request is capitalized | Pass |
| V18 | N | macOS: `examples/native_check` overlay hit test against separate-process windows at layer 26 (`NSStatusWindowLevel + 1`) | Click-through overlay (`ignoresMouseEvents = YES`) passed through and clicked `Archive` in 257 ms; opaque overlay (`ignoresMouseEvents = NO`) refused `Preview` with 0 clicks in 231 ms |
| V19 | U, N | Incognito shield (`guard.rs` unit tests) and first-run single-credential `doctor` matrix across 7 isolated profiles | Incognito/Private titles and browser chrome badges blocked by default; normal "private equity" page not falsely flagged; password managers stay blocked even with Incognito shield off; all 7 single-credential isolated profiles (`google`, `openai`, `anthropic`, `openrouter`, `claude`, `fish`, `none`) select the expected provider or voice |
| V21 | U | 20 December 2026. [Contributor report for PR #14](https://github.com/promptadvisers/hover/pull/14), Arch Linux with Hyprland 0.57.2. JavaScript, Rust tests, Clippy and a build check without default features | Reported pass on the submitted revision |
| V22 | N | 20 December 2026. [Contributor report for PR #14](https://github.com/promptadvisers/hover/pull/14), nested Hyprland 0.57.2 on Arch, GTK 3 fixture with AT-SPI2, virtual pointer and keyboard and `grim` | Contributor reported 42 targets, capture, clicks, Unicode submission, shortcuts, scroll, listener rearming, password and occlusion checks, pause on outside input and stop on synthetic double Escape. This predates the integration changes |
| V23 | C | 20 December 2026. Integration check in an isolated Debian sid ARM64 container. Temporary component harness using headless Sway, GTK 3, AT-SPI2, virtual input and `grim` | Read 37 controls, clicked Export, submitted `héllo ✓`, captured the window and blocked capture with a visible password field. Hyprland could not start in the container. This did not exercise its listener or placement. Sway was only a test environment |
| V24 | H | 21 December 2026. Playwright mobile Chromium and WebKit against Hover’s loopback phone service with a simulated desktop | Paired, checked light and dark themes, reached desktop review, stopped the request and disconnected. Simulated a proxy outage, recovery and timeout. No physical phone or live Tailscale network involved. |
| V25 | H | 21 December 2026. Desktop Chromium and WebKit with simulated mic and provider events | The input meter responded, the test released the device, and hold to talk muted on release and loss of focus. Stop prevented a delayed Fish voice switch from reopening the call. No live microphone or provider call. |
| V28 | H | 22 December 2026. Check Hover in Chromium and WebKit with simulated input, plus a local HTTP model fixture | The fixture decoded the generated JPEG. A rejected image stayed failed even when text worked. The interface distinguished a stopped listener, released the test mic, and kept practice actions inside the dialog. No live provider or microphone. |
| V29 | N | 22 December 2026. Standalone macOS capture adapter in a desktop session with existing Screen Recording access | The adapter selected its own temporary panel by process and window ID, verified the blue center pixel and closed the panel. This does not test another app, a fresh permission grant or a voice session. |
| V30 | U, H | 22 December 2026. Simulated VS Code controls, voice tool requests and the Activity view in Chromium and WebKit | Four permission labels blocked screen reads and typing. Open Activity requested the local log without another window read or desktop input. The native voice tool waited for the console and returned no log contents. The exact control in the reported workspace and a live Gemini call remain unverified. |
| V31 | U | 23 December 2026. Simulated three-display Mac with Terminal and Chrome side by side, plus scripted voice and keyboard requests | The inventory listed both apps. With Terminal in front, the browser close request sent no input. A planner claiming success without input, a cancelled approval, changed identities, an unrelated gesture, a single tab, unchanged counts and transient removals did not pass. A stable one-tab removal passed. No live voice call, physical multi-display test or user browser session. |
| V32 | U, H | 23 December 2026. Simulated Mac Chrome windows and permission changes, plus Chromium and WebKit | A full control list and a recovered scan allowed one local scroll per request. A persistently incomplete scan or sensitive title required approval in Safety. Cancel, blocked content, missing access and a changed window sent no input. Check Hover distinguished Accessibility from the input listener. No live Chrome session or macOS permission changes. |
| V33 | U, H | 23 December 2026. Simulated Mac Chrome, scripted model, isolated Chromium page with 120 sample articles, Chromium and WebKit approval card | Exact page phrases sent one wheel event. A question alone sent none. The paired read passed both views to the scripted model. Changed documents, blocked content and cancellation withheld them. Constructed Mac wheel events without posting them and checked their pixel deltas. Applied the deltas separately in Chromium. A 525 px turn exposed article 15 with overlap and a 30,000 px scroll reached 120. No live OS input into Chrome, live model count or test of the reporter’s site. |
| V34 | U, H | 23 December 2026. Simulated Mac app launch, temporary AppKit window | The visible, unfocused bar could not toggle off. A delayed window and one missing observation led to a single verified insertion in Safety and YOLO. An existing process, saved title, unknown field value, protected field, changed window or process and cancellation sent no text. No physical Finder or TextEdit session on macOS 27.4. |
| V35 | U | 23 December 2026. Mock VS Code controls, screen text and model | Typing Read screen went straight to a read. A known permission label produced fixed local guidance without model calls or input. Other injected text, protected fields, ordinary inspections and a click on the blocked view stayed blocked. Live extensions and voice transcription untested. |
| V36 | H | 24 December 2026. Local HTTP fixture and scripted Connections panel in Chromium and WebKit | The fixture received Ollama listing and chat requests without credentials. An invalid remote draft could not be saved. The panel restored only Compatible API fields and kept the local model. No live model used. |
| V37 | U | 24 December 2026. Simulated launches and scripted planner | With no confirmed foreground window, Hover stopped after requesting Notepad. With a confirmed launch and an immediate completion claim, writing and calculation prompts stayed unfinished. No live Windows desktop tested. |
| V38 | U | 24 December 2026. Windows adapter rules and simulated Notepad field | Checked the process, class, writability, blank document and typed prefix. Tested approval, field redaction and OCR suppression inside an editable target. Live Notepad input untested. |
| V39 | U, H | 27 December 2026. Simulated Preview and ChatGPT windows, scripted model and browser approval UI | Cancelled the wrong target with zero model calls, accepted one frozen capture without recapturing, checked settings changes, and exercised private and blocked windows. The card displays the window and recipient with Cancel focused. No personal desktop content was used. |
| V40 | U, H | 27 December 2026. Isolated CLI stand-ins on macOS and browser approval UI | Tested Claude alone, concurrent identical questions, a missing reply, approval in YOLO, rejection in Device only and MCP, no screen access and no desktop input. Checked tool flags and Cancel focus. No live subscriber accounts were used in these tests. |
| V41 | U, H | 27 December 2026. Appearance tests and scripted browser settings | Tested default omission, custom preference round trips, invalid fields, readable accents in both modes and Omarchy precedence. The browser scenario discards a preset, saves an accent and marker choices, then restores the defaults. |
| V42 | U | 27 December 2026. Windows application names, guard and doctor fixtures | Tests compare recognized names with launcher executables, reject an unlisted utility, classify seven sensitive executable names and distinguish untested microphone access. No live Office account, registry edits or microphone access required. |
| V43 | U, H | 27 December 2026. CLI launcher and job fixtures | A launcher spawns a test tool with a delayed marker. Stop, timeout and a stuck account server must prevent that marker. Windows tests simulate closing the job handle and check the completed-job path separately. No billing or external model requests are involved. |
| V44 | U, C | 27 December 2026. Windows tiling | Geometry fixtures cover off-origin work areas, asymmetric frame insets, odd widths and size constraints. Simulated command runs cover review, changed targets, privacy and modes. The x64 and ARM64 Windows jobs open disposable forms, run typed commands through the runtime and native adapter, compare both halves to the monitor work area, and check preview, cancellation, restore from maximized and refusal of a fixed dialog. On service desktops without fixture focus, only the test binary supplies the foreground handle from the visible child form. Native window movement and measurement are real. Physical mixed-DPI monitors and live voice recognition are outside this test. |
| V45 | U, H | 27 December 2026. TrustedRouter preset | Browser tests switch between routers with simulated keys and list models from a fixture. Rust tests check authorization, look-alike hosts, ports, paths and first-run preferences. No authenticated generation, images or provider privacy guarantees verified. |
| V46 | U | 28 December 2026. Confirmed window for typed actions | Runtime fixtures exercise a confirmed text read, reviewed draft, separate Send review, another display, another window in the same app, changed owner, missing handle, rejected and approved target changes, chat reset and focus change during review. Safety and YOLO tests check for zero wrong-window routing, planning and input on mismatch. No live Orca, model account or real message delivery tested. |
| V47 | U, H | 29 December 2026. Typing stopped after review | Runtime fixtures change the window title or size, field position, control order, field values, surrounding controls, page state or text during approval. Each stop records a fixed category with no frame, values or target details in the stop entry. No typing or automatic retry occurs. Browser checks cover the error and Activity entry. The original Orca change remains unknown. |
| V48 | U, H | 29 December 2026. Read screen via Accessibility on Mac | A native fixture exposes static text without controls or capture permission. Mac scan tests check that this command skips both image capture and OCR. Runtime fixtures cover approval, cancellation, a focus change, image preferences, empty and partial scans, private content and injection. Browser checks cover capture help and the confirmation card. No live Orca or external model tested. |
| V49 | U, H | 30 December 2026. Pick window via Accessibility on Mac | Native fixtures select a nonfocused window and refuse missing, overlapping or ambiguous matches. Rust fixtures check separate local scan and sharing approvals, cancellation, wrong or reused nonces, settings changes, replacement windows, injection, Safety and YOLO, and a subsequent click with the wrong app in front. Chromium and WebKit exercise selection and the separate sharing card. No live Orca or external model tested. |
| V50 | U | 30 December 2026. Draft after a confirmed read | Mac tests check the process and window ID before scanning. A simulated picker and draft stop on a different app and a second window of the same app, then allow one separately reviewed draft without submitting after refocus. Failed reads and unavailable capture stop before planning or input. No live Orca draft or external model tested. |
| V51 | U, H | 30 December 2026. Review draft again on Mac | Simulated Accessibility windows exercise a button shift and an elapsed label, a stale approval, cancellation, a second change, changed fields, partial scans, injection, settings, chat and focus changes. Submit, overlap, added controls and other label or context changes stay blocked. Chromium and WebKit exercise the new card, button delay and Escape. No live Orca draft or external model tested. |
| V52 | U, H | 31 December 2026. Mac Accessibility read coverage | Native fixtures check a previously enabled app whose selected window exposes a checkpoint and composer late. Rust tests cover a title and Zoom button, repeated labels, off-window text, a text-only view, the text limit, cancellation and sharing only the approved snapshot. Chromium and WebKit show the local counts before sharing. No live Orca or external model tested. |
| V64 | U | 1 January 2027. Typed local Chrome total | Simulated Mac Chrome and native scan fixtures cover one scroll, document membership, stable text, duplicate totals, clipped rows, nearby button context, split subtotal labels, injection, cancellation, changed settings and unsupported origins. Reopening the fixture database finds no conversation or activity entries. Chrome Accessibility reports text and bounds. These checks cannot establish pixel visibility, full-page coverage, the amount owed or scroll distance. No live Chrome trial. |
| V65 | H | 1 January 2027. Standalone `installed-vision` probe on a signed staged Mac build with a disposable offline profile | `node scripts/vision-smoke.mjs` returned ready for the exact circled-plus mark, two fractional alignment cases and six rejections on synthetic pixels. No desktop capture or input. |
| V20 | H | Signed-in Antigravity CLI 1.6.1 on macOS, with a temporary MCP registration pointing through a tracing wrapper to `reflexdesk mcp` and an isolated `guard_check --no-desktop` bridge | One `status` call returned `state: idle`, `desktop: false` and `research: false`. The temporary registration was removed and the original server list verified. [Try the status prompt](../INTEGRATIONS.md#connect-the-antigravity-cli) |

## Contributor report

On 20 December 2026, [MatthewSnow2 reported](https://github.com/promptadvisers/hover/pull/7) a manual run of the [earlier revision](https://github.com/promptadvisers/hover/commit/b32d31a79d25972eff1987686e5b766503bf8dd2) of the [Windows fixture](../TESTING.md#4b-windows-desktop-fixture) on a physical x64 PC. The original form registered one refresh, the second form received zero clicks and two synthetic Escape taps stopped input. The revised fixture binds observation to the sample window and also checks clicks while paused. That revision still needs an interactive run. CI compiles the example without driving the desktop.

## Not verified

These areas still need independent hands-on testing.

| Area | Status |
| --- | --- |
| Windows desktop control (reading windows, clicking, typing, capture, takeover pause, double Escape) on a real Windows desktop | **X** for general use. The contributor report covers two disposable forms and synthetic key events only |
| Windows first-run experience: transparent bar, global shortcut, microphone prompt, credential storage | **X** beyond the launch check |
| Linux desktop control through the app itself (planner, review cards, Decision 2) on Hyprland; Chromium, Firefox and Qt applications; a physical keyboard's double Escape; other compositors and X11; voice on WebKitGTK | **X.** See the contributor fixture report (`V22`) and separate component check (`V23`) |
| Voice with a real microphone and speakers: meters moving with your voice, barge-in, echo on speakers | **L, not run.** The meter fix is verified at harness level only |
| Fish Audio Live 3 turn-taking on a new Fish account with default agent settings | **X** |
| Tab batches on sites other than the fixtures; Safari, Arc, Brave, Edge, Firefox | **X.** Development used Chrome |
| The overlay hit test under a commercial screen recorder | **X** for third-party recorders specifically; separate-process click-through and opaque layer-26 overlays are verified natively (`V18`) |
| Desktop actions requested through Antigravity | **X.** The signed-in test covered the status tool only (`V20`). |
| Signed Windows installers | Not produced. Build from source, or expect SmartScreen prompts. (macOS app and disk image releases from 0.8.12 onward are Developer ID signed and notarized in the protected release workflow.) |
| Speed of saved workflows | Not measured. A saved workflow guides the planner. It does not skip model calls |

## Reproduce

```sh
npm ci --ignore-scripts --no-audit --no-fund
npm run build && npm test && npm run audit:ui -- /tmp/hover-audit --contrast
cd src-rust
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --example routing_eval
cd ..
node scripts/launch-smoke.mjs src-rust/target/debug/reflexdesk      # after cargo build
scripts/linux-container-check.sh                                     # needs Docker
```

With a Google key, see [DECISION-2.md](DECISION-2.md) for the measurement commands.

## Capability cases

On 31 December 2026, the Mac run used the [case manifest](../scripts/capability-cases.json) and [capability runner](../scripts/phase170-capability.py). Each mock capability covers at least one result and one safe stop. The runner checks the named test and every expected desktop dispatch count. A safe stop here means the expected refusal with zero dispatch calls. These counts do not measure all operating system events, app launches or physical input. Cases are independent of the number of phase tests.

| ID | Tier | Capability | Result | Evidence |
| --- | --- | --- | --- | --- |
| V53 | mock | visual-context | 4/4 | Stable change, matching return, partial return reported without a link, and one safe stop for a dialog |
| V54 | mock | steer-while-talking | 2/2 | Simulated voice watch correction and stale request |
| V55 | mock | takeover | 2/2 | Manual resume and loss of focus |
| V56 | mock | pointing | 2/2 | Icon geometry and ambiguous or unstable evidence |
| V57 | mock | multi-app | 2/2 | Two ordered destinations and a failed handoff |
| V58 | mock | error-recovery | 2/2 | One matching skip and a missing route |
| V59 | unsupported | steer-while-talking | declined | Unlinked voice watch declined with zero dispatches |
| V60 | native | pointing | blocked | No authorized native icon harness |
| V61 | native | multi-app | blocked | No authorized native peer harness |
| V62 | installed-startup | startup | 1/1 | Installed Mac widget ready on first launch and restart in a disposable offline profile |
| V63 | live-e2e | all | untested | No manual trials submitted |

Run `python3 scripts/phase170-capability.py` from the project root. Add `--installed` to test the installed Hover Local widget when idle. Blocked cases stay visible and earn no passes. A missing test, ignored test, failed assertion or missing input receipt fails the run.

Native pointing and peer cases remain blocked. The runner cannot authenticate imported fixture records and accepts no native imports. Requesting an unavailable installed check, missing Cargo or supplying an unreadable or invalid trial file returns a nonzero exit status.

Optional `--trials FILE` reads a local, headerless TSV of manual observations. Each row gives the capability name, typed or spoken, positive or negative, success or safe-stop or failure or wrong-action, and the number of input events. A negative case requires a safe stop with zero input. The runner labels these reports unverified and never counts them as passes or starts a live trial. Unexpected reported outcomes return a nonzero exit status. The README check conservatively requires a matching passing live-e2e citation for each named capability in a sentence containing the word live, even in mixed or negative sentences.
