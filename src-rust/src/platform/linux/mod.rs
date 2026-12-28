//! Desktop control on Linux. Hyprland is the supported compositor: its IPC
//! names the focused window and where everything is, Wayland's virtual
//! pointer and keyboard protocols carry input, AT-SPI2 reads controls and
//! `grim` copies pixels. Other desktops get capability flags that say what is
//! missing instead of a platform-specific failure.
mod atspi;
mod capture;
mod hyprland;
mod wayland;
#[cfg(any(test, feature = "desktop"))]
pub(crate) mod widget;

use super::*;
use crate::guard::{private_frame, private_window};
use anyhow::{bail, Context};
use hyprland::{Client, Hyprland, Signal};
use std::{
    io::{BufRead, BufReader},
    net::Shutdown,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        LazyLock, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) use wayland::Protocols;

/// What this session offers, read once.
pub(crate) struct Host {
    pub compositor: &'static str,
    pub protocols: Protocols,
    pub grim: bool,
    hyprland: Option<Hyprland>,
}

static HOST: LazyLock<Host> = LazyLock::new(|| {
    let hyprland = Hyprland::detect();
    let compositor = super::linux_session();
    let protocols = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        wayland::probe().unwrap_or_default()
    } else {
        Protocols::default()
    };
    Host {
        compositor,
        protocols,
        grim: capture::available(),
        hyprland,
    }
});

pub(crate) fn host() -> &'static Host {
    &HOST
}

// Native integration is a preview. Never start a global listener just
// because a pre-existing Hover installation is launched on Hyprland.
fn opted_in() -> bool {
    std::env::var("HOVER_HYPRLAND_CONTROL").as_deref() == Ok("1")
}

impl Host {
    pub fn stop_monitor(&self) -> bool {
        self.hyprland.as_ref().is_some_and(Hyprland::lua)
    }
    pub fn desktop_control(&self) -> bool {
        opted_in()
            && self.hyprland.is_some()
            && self.protocols.virtual_pointer
            && self.protocols.virtual_keyboard
            && self.stop_monitor()
    }
    pub fn screen_capture(&self) -> bool {
        self.desktop_control() && self.protocols.screencopy && self.grim
    }
    /// The first thing to fix, for setup and `doctor`.
    pub fn issue(&self) -> Option<&'static str> {
        if self.hyprland.is_none() {
            return Some(match self.compositor {
                "x11" => {
                    "Desktop control on Linux needs a Hyprland session. X11 is not supported yet."
                }
                "none" => "No desktop session found.",
                "hyprland" => "Hyprland's IPC socket is not reachable from this session.",
                _ => {
                    "Desktop control on Linux needs Hyprland. This compositor is not supported yet."
                }
            });
        }
        if !opted_in() {
            return Some(
                "To try the Hyprland preview, launch Hover with HOVER_HYPRLAND_CONTROL=1.",
            );
        }
        if !self.protocols.virtual_pointer || !self.protocols.virtual_keyboard {
            return Some("This Hyprland build does not accept virtual input. Update Hyprland.");
        }
        if !self.stop_monitor() {
            return Some(
                "Stop-key monitoring requires Hyprland 0.55 or later with Lua support. Desktop control stays disabled.",
            );
        }
        if !self.grim {
            return Some("Install grim to let Hover see window pixels.");
        }
        None
    }
    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({
            "compositor": self.compositor,
            "protocols": self.protocols,
            "grim": self.grim,
            "accessibility_enabled": atspi::enabled().ok(),
            "escape_stop": self.desktop_control(),
            "preview_enabled": opted_in(),
            "issue": self.issue(),
        })
    }
}

fn hypr() -> Result<&'static Hyprland> {
    HOST.hyprland.as_ref().context(UNSUPPORTED)
}

const UNSUPPORTED: &str =
    "Desktop control on Linux needs Hyprland. Chat, research, Studio, memory and voice still work.";

static LOCK: OnceLock<Arc<Interlock>> = OnceLock::new();
static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

/// How long Hover waits for the compositor to report one of its own key
/// presses. A press that never arrives means the stop listener may be
/// missing keys, so the task pauses.
const SYNTHETIC_WINDOW: Duration = Duration::from_millis(1500);

/// Hover's own key presses that the compositor has not reported yet, each
/// identified by the timestamp Hover stamped on it. A key event matches only
/// its exact stamp, with the same Escape state. Anything unmatched is a takeover.
struct TakeoverTracker {
    pending: Mutex<Vec<(u32, bool, Instant)>>,
    in_flight_idle: AtomicUsize,
}

impl TakeoverTracker {
    const fn new() -> Self {
        Self {
            pending: Mutex::new(Vec::new()),
            in_flight_idle: AtomicUsize::new(0),
        }
    }
    fn pending(&self) -> std::sync::MutexGuard<'_, Vec<(u32, bool, Instant)>> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn reset(&self) {
        self.pending().clear();
        self.in_flight_idle.store(0, Ordering::SeqCst);
    }
    fn expect_synthetic_key(&self, stamp: u32, escape: bool, now: Instant) {
        self.pending().push((stamp, escape, now));
    }
    fn cancel_synthetic_key(&self, stamp: u32) {
        self.pending().retain(|(s, _, _)| *s != stamp);
    }
    fn idle_guard(&self) -> IdleGuard<'_> {
        self.in_flight_idle.fetch_add(1, Ordering::SeqCst);
        IdleGuard(self)
    }
    /// Returns `true` if the key was not one of Hover's, which is a takeover.
    fn on_key_signal(&self, is_escape: bool, stamp: Option<u32>, lock: &Interlock) -> bool {
        if let Some(stamp) = stamp {
            let mut pending = self.pending();
            if let Some(i) = pending.iter().position(|(s, esc, sent)| {
                *s == stamp && *esc == is_escape && sent.elapsed() < SYNTHETIC_WINDOW
            }) {
                pending.swap_remove(i);
                return false;
            }
        }
        lock.event(is_escape);
        true
    }
    /// Drops expectations the compositor never confirmed. Returns `true` and
    /// pauses the task if any were dropped.
    fn expire(&self, now: Instant, lock: &Interlock) -> bool {
        let mut pending = self.pending();
        let before = pending.len();
        pending.retain(|(_, _, sent)| now.saturating_duration_since(*sent) < SYNTHETIC_WINDOW);
        let lost = pending.len() < before;
        drop(pending);
        if lost {
            lock.pause();
        }
        lost
    }
    /// `ext-idle-notify` is a coarse burst signal that cannot count individual
    /// keys; ignore it only while Hover is actively injecting input, and rely
    /// on the exact per-key and cursor-position monitors during injection.
    fn on_idle_activity(&self, lock: &Interlock) -> bool {
        if self.in_flight_idle.load(Ordering::SeqCst) > 0 {
            return false;
        }
        lock.event(false);
        true
    }
}

struct IdleGuard<'a>(&'a TakeoverTracker);
impl Drop for IdleGuard<'_> {
    fn drop(&mut self) {
        self.0.in_flight_idle.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How long a confirmed key subscription counts as live. Hyprland removes
/// the subscription at least five seconds after its last refresh.
const ARMED_FOR_MS: u64 = 3_000;

/// The stop listener's state. Input is allowed only while the listener runs
/// and a key subscription was confirmed within `ARMED_FOR_MS`. Idle time may
/// remove the subscription, but only after disarming, and only under the
/// same lock that input takes to arm it again.
struct StopListener {
    running: AtomicBool,
    armed_until: AtomicU64,
    subscribed: Mutex<bool>,
}

impl StopListener {
    const fn new() -> Self {
        Self {
            running: AtomicBool::new(false),
            armed_until: AtomicU64::new(0),
            subscribed: Mutex::new(false),
        }
    }
    fn running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
    fn live(&self, now: u64) -> bool {
        self.running() && now < self.armed_until.load(Ordering::Acquire)
    }
    fn subscribed(&self) -> std::sync::MutexGuard<'_, bool> {
        self.subscribed.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn mark_armed(&self, subscribed: &mut bool, now: u64) {
        *subscribed = true;
        self.armed_until
            .store(now + ARMED_FOR_MS, Ordering::Release);
    }
    /// Stops control: no input until the listener starts again, and any task
    /// ends now.
    fn fail(&self, lock: Option<&Interlock>) {
        self.armed_until.store(0, Ordering::Release);
        self.running.store(false, Ordering::Release);
        if let Some(lock) = lock {
            lock.stop();
        }
    }
    /// Subscribes and confirms the subscription before the listener counts
    /// as running.
    fn start(&self, now: impl Fn() -> u64, watch: impl FnOnce() -> Result<bool>) -> Result<()> {
        let mut subscribed = self.subscribed();
        ensure!(
            matches!(watch(), Ok(true)),
            "Stop-key listener is unavailable"
        );
        self.mark_armed(&mut subscribed, now());
        self.running.store(true, Ordering::Release);
        Ok(())
    }
    /// Called before any input. Proves the subscription is live, subscribing
    /// again first if idle time removed it. Any failure stops control.
    fn ensure_live(
        &self,
        now: impl Fn() -> u64,
        watch: impl FnOnce() -> Result<bool>,
        lock: Option<&Interlock>,
    ) -> Result<()> {
        ensure!(self.running(), "Stop-key listener is not running");
        if self.live(now()) {
            return Ok(());
        }
        let mut subscribed = self.subscribed();
        if self.live(now()) {
            return Ok(());
        }
        match watch() {
            Ok(true) if self.running() => {
                self.mark_armed(&mut subscribed, now());
                Ok(())
            }
            _ => {
                *subscribed = false;
                self.fail(lock);
                bail!("Stop-key listener is unavailable")
            }
        }
    }
    /// One refresher tick. While a task is busy or just finished, keeps the
    /// subscription live; otherwise disarms and then removes it. Returns
    /// `false` if the listener failed, which stops control.
    #[allow(clippy::too_many_arguments)]
    fn maintain(
        &self,
        recent: bool,
        busy: impl Fn() -> bool,
        refresh_due: bool,
        now: impl Fn() -> u64,
        lock: Option<&Interlock>,
        watch: impl Fn() -> Result<bool>,
        refresh: impl Fn() -> Result<()>,
        unwatch: impl Fn(),
    ) -> bool {
        let mut subscribed = self.subscribed();
        if !self.running() {
            return false;
        }
        if recent || busy() {
            let renewed = if !*subscribed {
                matches!(watch(), Ok(true))
            } else if refresh_due || !self.live(now()) {
                refresh().is_ok() || matches!(watch(), Ok(true))
            } else {
                return true;
            };
            if renewed {
                self.mark_armed(&mut subscribed, now());
                return true;
            }
            *subscribed = false;
            self.fail(lock);
            return false;
        }
        if *subscribed {
            self.armed_until.store(0, Ordering::Release);
            unwatch();
            *subscribed = false;
        }
        true
    }
}

static TRACKER: TakeoverTracker = TakeoverTracker::new();
static LISTENER: StopListener = StopListener::new();
/// The most recent subscription nonce the event stream has delivered.
static ACKED: AtomicU64 = AtomicU64::new(0);

/// A listener thread exists, starting, running or shutting down.
static LISTENING: AtomicBool = AtomicBool::new(false);
/// Where Hover last put the pointer, so a poll can tell it from the user's.
static EXPECTED: Mutex<Option<(f64, f64)>> = Mutex::new(None);
static INPUT: Mutex<Option<wayland::Input>> = Mutex::new(None);
static ATSPI: Mutex<Option<Arc<atspi::Atspi>>> = Mutex::new(None);
/// Text fields from the last scan, to confirm where typing lands.
static FIELDS: Mutex<Vec<atspi::Field>> = Mutex::new(Vec::new());

fn now_ms() -> u64 {
    EPOCH.elapsed().as_millis() as u64
}
fn takeover(esc: bool) {
    if let Some(lock) = LOCK.get() {
        lock.event(esc);
    }
}
/// Waits until the event stream has delivered `nonce`.
fn acknowledged(acked: &AtomicU64, nonce: u64, timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    loop {
        if acked.load(Ordering::Acquire) == nonce {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(2));
    }
}
/// Installs the key subscription and waits for it to announce itself on the
/// event socket, proving both ends are live.
fn arm_keys(h: &Hyprland) -> Result<bool> {
    let nonce = (uuid::Uuid::new_v4().as_u128() as u64).max(1);
    if !h.watch_keys(nonce)? {
        return Ok(false);
    }
    Ok(acknowledged(&ACKED, nonce, Duration::from_millis(750)))
}
/// Every input step starts here: the task is live and the stop listener is
/// proven live, armed again if idle time removed it.
fn ready_for_input(
    listener: &StopListener,
    lock: &Interlock,
    ticket: u64,
    now: impl Fn() -> u64,
    watch: impl FnOnce() -> Result<bool>,
) -> Result<()> {
    ensure!(lock.live(ticket), "Input stopped");
    listener.ensure_live(now, watch, Some(lock))?;
    ensure!(lock.live(ticket), "Input stopped");
    Ok(())
}
fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() <= 1.5 && (a.1 - b.1).abs() <= 1.5
}

fn accessibility() -> Option<Arc<atspi::Atspi>> {
    static LAST_TRY: AtomicU64 = AtomicU64::new(0);
    let mut slot = ATSPI.lock().ok()?;
    if slot.is_none() {
        let now = now_ms() + 1;
        let last = LAST_TRY.load(Ordering::SeqCst);
        if last != 0 && now - last < 5_000 {
            return None;
        }
        LAST_TRY.store(now, Ordering::SeqCst);
        *slot = atspi::Atspi::connect().ok().map(Arc::new);
    }
    slot.clone()
}

fn snapshot(h: &Hyprland) -> Result<(Vec<Client>, Vec<hyprland::Monitor>)> {
    Ok((h.clients()?, h.monitors()?))
}

fn foreground() -> Result<(Client, Vec<Client>, Vec<hyprland::Monitor>)> {
    let h = hypr()?;
    let (clients, monitors) = snapshot(h)?;
    let front = hyprland::foreground(&clients, &monitors, std::process::id())
        .context("Choose an application window")?;
    Ok((front, clients, monitors))
}

/// Whether the window is the one keyboard input goes to right now.
fn active_is(w: &WindowInfo) -> bool {
    hypr()
        .ok()
        .and_then(|h| h.active().ok().flatten())
        .is_some_and(|c| c.info() == *w && w.pid != 0 && w.id != 0)
}

fn clear(target: &Client, area: Rect, h: &Hyprland) -> Result<()> {
    let (clients, monitors) = snapshot(h)?;
    let target = clients
        .iter()
        .find(|c| c.info() == target.info() && c.rect() == area)
        .context("Target unavailable")?;
    ensure!(target.shown(&monitors), "Target unavailable");
    ensure!(
        !hyprland::covered(target, area, &clients, &monitors, &h.layers()?),
        "Move covering windows away before screen capture"
    );
    Ok(())
}

fn spawn_detached(mut command: Command) -> Result<()> {
    use std::os::unix::process::CommandExt;
    super::desktop_environment(&mut command);
    let mut child = command
        .env_remove("NO_AT_BRIDGE")
        .env("ACCESSIBILITY_ENABLED", "1")
        .env("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

fn valid_http_url(url: &str) -> Result<()> {
    let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
    ensure!(
        matches!(parsed.scheme(), "http" | "https")
            && !url.starts_with('-')
            && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
        "Use an http or https URL"
    );
    Ok(())
}

/// Executables to try for a browser the user named.
pub(super) fn browser_commands(name: &str) -> Result<&'static [&'static str]> {
    Ok(match name.trim().to_ascii_lowercase().as_str() {
        "google chrome" | "chrome" | "google-chrome" => &["google-chrome-stable", "google-chrome"],
        "chromium" => &["chromium", "chromium-browser"],
        "firefox" => &["firefox"],
        "brave browser" | "brave" => &["brave", "brave-browser"],
        "microsoft edge" | "edge" | "msedge" => &["microsoft-edge-stable", "microsoft-edge"],
        "vivaldi" => &["vivaldi-stable", "vivaldi"],
        "zen" => &["zen-browser", "zen"],
        "opera" => &["opera"],
        "safari" | "arc" | "orion" => {
            bail!("That browser is unavailable on Linux. Choose an installed browser.")
        }
        _ => bail!("Choose an installed browser by name"),
    })
}

/// Only plain application names reach a launcher, never a path or flags.
pub(super) fn app_query(app: &str) -> Result<String> {
    let name = app.trim();
    ensure!(
        !name.is_empty()
            && name.len() <= 80
            && !name.starts_with('-')
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.')),
        "Choose an installed application by name"
    );
    Ok(name.to_owned())
}

/// An application Hover opened: the name the user gave, and what its window
/// may call itself.
#[derive(Debug, PartialEq, Eq)]
struct Opened {
    name: String,
    id: String,
    class: Option<String>,
}
static OPENED: Mutex<Option<Opened>> = Mutex::new(None);

impl Opened {
    fn new(name: &str, id: &str, text: &str) -> Self {
        Self {
            name: name.to_owned(),
            id: id.to_owned(),
            class: entry_field(text, "StartupWMClass=").map(str::to_owned),
        }
    }
    /// Desktop entries tie a window to an application by its id or by
    /// `StartupWMClass`. Names such as `Files` never appear on the window.
    fn owns(&self, class: &str) -> bool {
        !class.is_empty()
            && (class.eq_ignore_ascii_case(&self.id)
                || self
                    .class
                    .as_deref()
                    .is_some_and(|c| class.eq_ignore_ascii_case(c)))
    }
}

/// The desktop entry whose name or id matches, from the XDG data dirs.
fn desktop_entry(app: &str) -> Option<Opened> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")));
    let shared =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let dirs = home.into_iter().chain(
        shared
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    let wanted = app.to_lowercase();
    let mut by_id = None;
    for dir in dirs.map(|d| d.join("applications")) {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".desktop"))
            else {
                continue;
            };
            if id.starts_with('-')
                || !path
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024)
            {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if !matches_entry(&text, id, &wanted) {
                continue;
            }
            if entry_name(&text).is_some_and(|n| n.to_lowercase() == wanted) {
                return Some(Opened::new(app, id, &text));
            }
            by_id.get_or_insert_with(|| Opened::new(app, id, &text));
        }
    }
    by_id
}

fn entry_name(text: &str) -> Option<&str> {
    entry_field(text, "Name=")
}

fn entry_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .skip_while(|l| l.trim() != "[Desktop Entry]")
        .take_while(|l| !l.starts_with('[') || l.trim() == "[Desktop Entry]")
        .find_map(|l| l.strip_prefix(key))
        .map(str::trim)
}

pub(super) fn matches_entry(text: &str, id: &str, wanted: &str) -> bool {
    let section: Vec<&str> = text
        .lines()
        .skip_while(|l| l.trim() != "[Desktop Entry]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .collect();
    let field = |key: &str| {
        section
            .iter()
            .find_map(|l| l.strip_prefix(key))
            .map(str::trim)
    };
    if field("Type=") != Some("Application")
        || field("NoDisplay=") == Some("true")
        || field("Hidden=") == Some("true")
    {
        return false;
    }
    let id = id.to_lowercase();
    field("Name=").is_some_and(|n| n.to_lowercase() == wanted)
        || id == wanted
        || id.rsplit('.').next() == Some(wanted)
}

/// The keysym and modifiers for each named shortcut.
pub(super) fn shortcut(name: &str) -> Option<(&'static str, u32)> {
    use wayland::{ALT, CTRL};
    Some(match name {
        "copy" => ("c", CTRL),
        "paste" => ("v", CTRL),
        "select_all" => ("a", CTRL),
        "save" => ("s", CTRL),
        "undo" => ("z", CTRL),
        "find" => ("f", CTRL),
        "address_bar" => ("l", CTRL),
        "new_tab" => ("t", CTRL),
        "close_tab" => ("w", CTRL),
        "reload" => ("r", CTRL),
        "back" => ("Left", ALT),
        "forward" => ("Right", ALT),
        "tab" => ("Tab", 0),
        "escape" => ("Escape", 0),
        "enter" => ("Return", 0),
        "backspace" => ("BackSpace", 0),
        "space" => ("space", 0),
        "up" => ("Up", 0),
        "down" => ("Down", 0),
        "left" => ("Left", 0),
        "right" => ("Right", 0),
        _ => return None,
    })
}

pub(crate) fn open_browser(url: &str) -> Result<()> {
    super::unsupported::open_browser(url)
}

/// Runs `body` with the shared virtual input devices, reconnecting once.
fn with_input<T>(body: impl FnOnce(&mut wayland::Input) -> Result<T>) -> Result<T> {
    let mut slot = INPUT
        .lock()
        .map_err(|_| anyhow::anyhow!("Input unavailable"))?;
    if slot.is_none() {
        let keyboard = hypr()?.keyboard();
        *slot = Some(wayland::Input::connect((
            &keyboard.layout,
            &keyboard.variant,
        ))?);
    }
    let input = slot.as_mut().context("Input unavailable")?;
    let result = body(input);
    let restored = input.restore();
    if restored.is_err() || (result.is_err() && input.sync().is_err()) {
        *slot = None;
    }
    restored?;
    result
}

fn listen(h: &'static Hyprland) -> Result<()> {
    let events = h.events()?;
    let events_shutdown = events.try_clone()?;
    TRACKER.reset();
    // The reader runs first so the subscription's announcement is seen.
    let reader = thread::spawn(move || {
        for line in BufReader::new(events).lines() {
            let Ok(line) = line else { break };
            match hyprland::signal(&line) {
                Signal::Armed(nonce) => {
                    ACKED.store(nonce, Ordering::Release);
                }
                Signal::Escape(stamp) => {
                    if let Some(lock) = LOCK.get() {
                        TRACKER.on_key_signal(true, stamp, lock);
                    }
                }
                Signal::Key(stamp) => {
                    if let Some(lock) = LOCK.get() {
                        TRACKER.on_key_signal(false, stamp, lock);
                    }
                }
                Signal::Other => {}
            }
        }
        // The event stream ended: nothing can see a takeover any more.
        LISTENER.fail(LOCK.get().map(Arc::as_ref));
    });
    if let Err(e) = LISTENER.start(now_ms, || arm_keys(h)) {
        let _ = events_shutdown.shutdown(Shutdown::Both);
        let _ = reader.join();
        h.unwatch_keys();
        return Err(e);
    }
    let refresher = thread::spawn(move || {
        let mut last = h.cursor().ok();
        let mut tick = 0u32;
        let mut last_busy = Instant::now();
        let busy = || LOCK.get().is_some_and(|l| l.state() != "idle");
        while LISTENER.running() {
            if busy() {
                last_busy = Instant::now();
            }
            // A first Escape can end the task; keep listening long enough for
            // the second one to count as an emergency stop.
            let recent = last_busy.elapsed() < Duration::from_secs(3);
            if !LISTENER.maintain(
                recent,
                busy,
                tick.is_multiple_of(20),
                now_ms,
                LOCK.get().map(Arc::as_ref),
                || arm_keys(h),
                || h.refresh_keys(),
                || h.unwatch_keys(),
            ) {
                break;
            }
            if let Some(lock) = LOCK.get() {
                TRACKER.expire(Instant::now(), lock);
            }
            // Poll fast during a task; when idle, still notice a new task
            // within one fast tick.
            for _ in 0..if recent { 1 } else { 8 } {
                thread::sleep(Duration::from_millis(25));
                if !recent && busy() {
                    break;
                }
            }
            tick = tick.wrapping_add(1);
            let Ok(now) = h.cursor() else {
                if busy() {
                    takeover(false);
                }
                continue;
            };
            // Hover records every pointer move before making it, so this needs
            // no quiet period and still sees the mouse while Hover types.
            if last.is_some_and(|l| !near(l, now)) {
                let ours = EXPECTED
                    .lock()
                    .ok()
                    .and_then(|e| *e)
                    .is_some_and(|e| near(e, now));
                if !ours {
                    takeover(false);
                }
            }
            last = Some(now);
        }
        let _ = events_shutdown.shutdown(Shutdown::Both);
    });
    static IDLE_WATCH: AtomicBool = AtomicBool::new(false);
    if HOST.protocols.input_idle && !IDLE_WATCH.swap(true, Ordering::SeqCst) {
        thread::spawn(|| {
            let _ = wayland::watch_idle(
                || {
                    if let Some(lock) = LOCK.get() {
                        TRACKER.on_idle_activity(lock);
                    }
                },
                || {},
            );
            IDLE_WATCH.store(false, Ordering::SeqCst);
        });
    }
    let _ = reader.join();
    LISTENER.fail(LOCK.get().map(Arc::as_ref));
    let _ = refresher.join();
    h.unwatch_keys();
    *LISTENER.subscribed() = false;
    TRACKER.reset();
    Ok(())
}

/// Fills the frame from an AT-SPI scan and returns its text fields. Without
/// a complete scan nothing proves the window holds no password field, so the
/// frame is protected: no targets, no typing destinations, no input and no
/// pixels.
fn apply_scan(f: &mut Frame, scan: Option<Result<atspi::Scan>>) -> Vec<atspi::Field> {
    match scan {
        Some(Ok(scan)) if !scan.partial => {
            f.source = "AT-SPI".into();
            f.targets = scan.targets;
            f.spans = scan.spans;
            f.field_values = scan.field_values;
            f.document = scan.document;
            f.restricted = scan.restricted;
            scan.fields
        }
        Some(Ok(_)) => {
            f.source = "AT-SPI (partial, restricted)".into();
            f.restricted = true;
            Vec::new()
        }
        Some(Err(_)) | None => {
            f.source = "Screen (AT-SPI unavailable, restricted)".into();
            f.restricted = true;
            Vec::new()
        }
    }
}

/// Pixels are read only from a frame that is not protected.
fn may_capture(f: &Frame) -> bool {
    !f.restricted
}

/// Why Hover stops at a window it could not read. A window that was read and
/// holds a password field is reported as protected instead. This can follow
/// an action, so it makes no claim about what was sent.
fn unreadable(f: &Frame) -> Option<&'static str> {
    if !f.restricted {
        None
    } else if f.source.contains("partial, restricted") {
        Some("Hover could not finish reading this window, so it stopped. Try again once the window settles.")
    } else if f.source.contains("unavailable, restricted") {
        Some("This app is not sharing its controls with Hover, so Hover stopped. Check desktop accessibility, then restart the app.")
    } else {
        None
    }
}

/// Keeps the picture and a fingerprint of it. A click on a spot chosen from
/// the picture alone needs the fingerprint to prove nothing moved.
fn keep_picture(f: &mut Frame, encoded: String) {
    f.observe_visual(&encoded);
    f.jpeg = encoded;
}

pub struct Native;

impl Native {
    fn frame_of(&self, front: &Client, pixels: bool) -> Result<Frame> {
        let win = front.info();
        ensure!(
            win.pid > 0 && win.id > 0 && win.bounds.valid(),
            "Invalid window"
        );
        ensure!(
            !private_window(&win),
            "Incognito or private window excluded"
        );
        let started = Instant::now();
        let mut f = Frame {
            window: win.clone(),
            source: "Screen".into(),
            ..Default::default()
        };
        let mut scan = accessibility().map(|a| a.scan(&win));
        // One control that disappears mid-scan makes the whole scan partial.
        // Look once more, but not when the window was simply too large.
        if matches!(&scan, Some(Ok(s)) if s.partial && !s.restricted)
            && started.elapsed() < Duration::from_millis(600)
        {
            scan = accessibility().map(|a| a.scan(&win));
        }
        let fields = apply_scan(&mut f, scan);
        f.clocks.ax_scan = elapsed(started);
        ensure!(!private_frame(&f), "Incognito or private window excluded");
        if let Some(reason) = unreadable(&f) {
            bail!(reason);
        }
        if may_capture(&f) && pixels && HOST.screen_capture() {
            let start = Instant::now();
            let h = hypr()?;
            match clear(front, win.bounds, h)
                .and_then(|_| capture::grab(win.bounds))
                .and_then(|picture| {
                    clear(front, win.bounds, h)?;
                    Ok(picture)
                }) {
                Ok(picture) => {
                    keep_picture(&mut f, capture::jpeg(&picture)?);
                }
                Err(e) if f.targets.is_empty() => return Err(e),
                Err(_) => f.source.push_str(" (pixels withheld)"),
            }
            f.clocks.capture = elapsed(start);
        }
        if let Ok(mut slot) = FIELDS.lock() {
            *slot = fields;
        }
        Ok(f)
    }
    /// The pointer is still where Hover put it, right before a press, so a
    /// mouse the user just moved does not take the click elsewhere.
    fn still(&self, x: f64, y: f64) -> Result<()> {
        ensure!(
            near(hypr()?.cursor()?, (x, y)),
            "Stopped, paused or focus changed"
        );
        Ok(())
    }
    /// Points at a spot and confirms the compositor put the cursor there.
    fn point(&self, input: &mut wayland::Input, x: f64, y: f64) -> Result<()> {
        let h = hypr()?;
        let layout = hyprland::layout(&h.monitors()?).context("No display")?;
        if let Ok(mut e) = EXPECTED.lock() {
            *e = Some((x, y));
        }
        let _idle = TRACKER.idle_guard();
        input.move_to(x, y, layout)?;
        input.sync()?;
        if !near(h.cursor()?, (x, y)) {
            h.move_cursor(x, y)?;
        }
        ensure!(
            near(h.cursor()?, (x, y)),
            "The pointer could not reach the target"
        );
        Ok(())
    }
}

impl DesktopDriver for Native {
    fn permissions(&self) -> Permissions {
        let usable = HOST.desktop_control();
        Permissions {
            capture: HOST.screen_capture(),
            accessibility: usable && accessibility().is_some(),
            monitor: usable && LISTENER.running(),
            monitor_allowed: usable,
            microphone: false,
        }
    }
    fn require_control(&self) -> Result<()> {
        ensure!(
            HOST.desktop_control(),
            "{}",
            HOST.issue().unwrap_or(UNSUPPORTED)
        );
        ensure!(
            self.drive_ready(),
            "{}",
            self.permissions().control_issue_on(&self.supports())
        );
        Ok(())
    }
    fn permissions_page(&self, kind: &str) -> Result<()> {
        match kind {
            "accessibility" => {
                atspi::enable()
                    .context("The accessibility bus is unavailable. Install at-spi2-core.")?;
                if let Ok(mut slot) = ATSPI.lock() {
                    *slot = None;
                }
                Ok(())
            }
            "capture" if !HOST.grim => bail!("Install grim to let Hover see window pixels."),
            "capture" | "monitor" => Ok(()),
            "microphone" => bail!("Choose a microphone in your desktop's sound settings."),
            _ => bail!("Unknown permission"),
        }
    }
    fn monitor(&self, lock: Arc<Interlock>) -> Result<()> {
        static STARTING: Mutex<()> = Mutex::new(());
        let _guard = STARTING
            .lock()
            .map_err(|_| anyhow::anyhow!("Monitor unavailable"))?;
        if let Some(existing) = LOCK.get() {
            ensure!(Arc::ptr_eq(&lock, existing), "Monitor already attached");
            if LISTENER.running() {
                return Ok(());
            }
        } else {
            let _ = LOCK.set(lock);
        }
        let h = hypr()?;
        ensure!(
            HOST.desktop_control(),
            "{}",
            HOST.issue().unwrap_or(UNSUPPORTED)
        );
        with_input(|_| Ok(()))?;
        let _ = h.float_hover_windows();
        // A listener that is still shutting down would remove the new
        // subscription on its way out.
        for _ in 0..500 {
            if !LISTENING.load(Ordering::Acquire) {
                break;
            }
            thread::sleep(Duration::from_millis(4));
        }
        ensure!(
            !LISTENING.swap(true, Ordering::AcqRel),
            "The stop-key listener is restarting. Try again."
        );
        thread::spawn(move || {
            let _ = listen(h);
            LISTENING.store(false, Ordering::Release);
        });
        for _ in 0..500 {
            if LISTENER.running() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(4))
        }
        bail!("Hyprland's stop-key listener did not start")
    }
    fn observe(&self, pixels: bool) -> Result<Frame> {
        ensure!(HOST.desktop_control(), "Hyprland control preview is off");
        let (front, _, _) = foreground()?;
        let mut f = self.frame_of(&front, pixels)?;
        let (again, _, _) = foreground()?;
        ensure!(again.info() == f.window, "Window changed during scan");
        grid(&mut f);
        annotate(&mut f);
        f.index()?;
        Ok(f)
    }
    fn focus(&self, w: &WindowInfo) -> Result<()> {
        let (front, _, _) = foreground()?;
        ensure!(front.info() == *w, "Window changed");
        if !active_is(w) {
            hypr()?.focus(w.id)?;
            thread::sleep(Duration::from_millis(30));
            ensure!(active_is(w), "Return to the selected window");
        }
        Ok(())
    }
    fn open_url(&self, url: &str) -> Result<()> {
        valid_http_url(url)?;
        let opener = on_path("xdg-open").context(
            "Could not open your default browser. Install xdg-utils or open the address yourself.",
        )?;
        let mut command = Command::new(opener);
        command.arg(url);
        spawn_detached(command)
    }
    fn open_url_in(&self, url: &str, browser: Option<&str>) -> Result<()> {
        valid_http_url(url)?;
        let Some(browser) = browser else {
            return self.open_url(url);
        };
        let exe = browser_commands(browser)?
            .iter()
            .find_map(|name| on_path(name))
            .context("That browser is not installed")?;
        let mut command = Command::new(exe);
        command.arg(url);
        spawn_detached(command)
    }
    fn launch_info_auto(&self) -> Result<LaunchInfo> {
        self.launch_info_for(None)
    }
    fn launch_info(&self, expected_browser: Option<u32>) -> Result<LaunchInfo> {
        self.launch_info_for(Some(expected_browser))
    }
    fn open_app(&self, app: &str) -> Result<()> {
        let name = app_query(app)?;
        // Only applications with a desktop entry. A bare program on PATH
        // could be `poweroff`, which acts the moment it starts.
        let entry = desktop_entry(&name).context("That application is not installed")?;
        let launcher = on_path("gtk-launch")
            .context("Opening applications on Linux needs gtk-launch from GTK 3")?;
        let mut command = Command::new(launcher);
        command.arg(&entry.id);
        spawn_detached(command)?;
        if let Ok(mut opened) = OPENED.lock() {
            *opened = Some(entry);
        }
        Ok(())
    }
    fn dispatch(&self, w: &WindowInfo, a: &Action, l: &Interlock, t: u64) -> Result<()> {
        let h = hypr()?;
        ready_for_input(&LISTENER, l, t, now_ms, || arm_keys(h))?;
        match &a.gesture {
            Gesture::OpenUrl { url } => {
                ensure!(l.live(t), "Input stopped");
                return self.open_url(url);
            }
            Gesture::OpenApp { app } => {
                ensure!(l.live(t), "Input stopped");
                return self.open_app(app);
            }
            _ => {}
        }
        let check = || -> Result<()> {
            ensure!(
                active_is(w) && l.live(t) && LISTENER.live(now_ms()),
                "Stopped, paused or focus changed"
            );
            Ok(())
        };
        let hit = |r: Rect| -> Result<()> {
            let (x, y) = r.center();
            ensure!(
                w.bounds.contains((x, y)),
                "Control outside the active window"
            );
            let (clients, monitors) = snapshot(h)?;
            let target = clients
                .iter()
                .find(|c| c.info() == *w && w.pid != 0 && w.id != 0)
                .context("Target unavailable")?;
            let spot = Rect {
                x: x - 1.,
                y: y - 1.,
                w: 2.,
                h: 2.,
            };
            ensure!(
                target.shown(&monitors)
                    && !hyprland::covered(target, spot, &clients, &monitors, &h.layers()?),
                "Target covered"
            );
            Ok(())
        };
        check().map_err(crate::platform::BeforeInput)?;
        hit(a.target.rect).map_err(crate::platform::BeforeInput)?;
        let (x, y) = a.target.rect.center();
        with_input(|input| {
            // Right before a press: the task and listener are live, the window
            // still has focus, the target is still shown and uncovered, and the
            // pointer is still where Hover put it.
            let verify = |r: Rect| -> Result<()> {
                check()?;
                hit(r)?;
                self.still(x, y)?;
                check()
            };
            let click = |input: &mut wayland::Input| -> Result<()> {
                check()?;
                self.point(input, x, y)?;
                verify(a.target.rect)?;
                let _idle = TRACKER.idle_guard();
                input.button(true)?;
                input.button(false)
            };
            let key = |input: &mut wayland::Input, sym: &str, mods: u32| -> Result<()> {
                if !input.has(sym) {
                    input.prepare(&[sym.to_owned()])?;
                }
                check()?;
                let _idle = TRACKER.idle_guard();
                let stamp = input.next_stamp();
                TRACKER.expect_synthetic_key(stamp, sym == "Escape", Instant::now());
                let result = input.stroke(sym, mods, stamp);
                if result.is_err() {
                    TRACKER.cancel_synthetic_key(stamp);
                }
                result
            };
            match &a.gesture {
                Gesture::Click => click(input)?,
                Gesture::Double => {
                    click(input)?;
                    thread::sleep(Duration::from_millis(36));
                    click(input)?;
                }
                Gesture::Enter => key(input, "Return", 0)?,
                Gesture::Scroll { lines } => {
                    self.point(input, x, y)?;
                    verify(a.target.rect)?;
                    let _idle = TRACKER.idle_guard();
                    input.scroll(*lines)?;
                }
                Gesture::Type { text, submit } => {
                    let field = FIELDS
                        .lock()
                        .ok()
                        .and_then(|f| f.iter().find(|f| f.rect.contains((x, y))).cloned())
                        .context("Typing destination unavailable")?;
                    let reader = accessibility().context("Typing destination unavailable")?;
                    let validate = || -> Result<()> {
                        ensure!(
                            reader.typing_into(&field.node),
                            "Typing destination changed"
                        );
                        Ok(())
                    };
                    ensure!(
                        !text.chars().any(char::is_control),
                        "Type plain text without control keys"
                    );
                    click(input)?;
                    thread::sleep(Duration::from_millis(45));
                    check()?;
                    validate()?;
                    let syms = text
                        .chars()
                        .map(wayland::char_sym)
                        .collect::<Result<Vec<_>>>()?;
                    for (i, sym) in syms.iter().enumerate() {
                        check()?;
                        validate()?;
                        if !input.has(sym) {
                            input.prepare(&syms[i..])?;
                        }
                        key(input, sym, 0)?;
                    }
                    if *submit {
                        thread::sleep(Duration::from_millis(35));
                        check()?;
                        validate()?;
                        key(input, "Return", 0)?;
                    }
                }
                Gesture::Drag { to } => {
                    hit(*to)?;
                    let (tx, ty) = to.center();
                    self.point(input, x, y)?;
                    verify(a.target.rect)?;
                    let _idle = TRACKER.idle_guard();
                    input.button(true)?;
                    let mut error = None;
                    for i in 1..=12 {
                        let u = i as f64 / 12.;
                        if let Err(e) = check()
                            .and_then(|_| self.point(input, x + (tx - x) * u, y + (ty - y) * u))
                        {
                            error = Some(e);
                            break;
                        }
                        thread::sleep(Duration::from_millis(6));
                    }
                    input.button(false)?;
                    if let Some(e) = error {
                        return Err(e);
                    }
                }
                Gesture::Shortcut { key: name } => {
                    let (sym, mods) = shortcut(name).context("Unknown shortcut")?;
                    check()?;
                    key(input, sym, mods)?;
                }
                Gesture::OpenUrl { .. } | Gesture::OpenApp { .. } => {}
            }
            Ok(())
        })
    }
}

impl Native {
    /// `None` reads the front browser's page; `Some(pid)` only that browser's.
    fn launch_info_for(&self, expected: Option<Option<u32>>) -> Result<LaunchInfo> {
        let Some(front) = hypr()?.active()? else {
            return Ok(LaunchInfo::default());
        };
        let win = front.info();
        if win.pid == std::process::id() {
            return Ok(LaunchInfo::default());
        }
        let browser = crate::navigation::is_browser(&win.app);
        let read = browser && expected.is_none_or(|pid| pid == Some(win.pid));
        let document = if read && !private_window(&win) {
            accessibility()
                .and_then(|a| a.document_url(&win))
                .unwrap_or_default()
        } else {
            String::new()
        };
        // Password managers keep the name that privacy checks look for.
        let opened = OPENED
            .lock()
            .ok()
            .and_then(|o| {
                o.as_ref()
                    .filter(|o| o.owns(&front.class))
                    .map(|o| o.name.clone())
            })
            .filter(|_| !browser && !crate::guard::vault_window(&win));
        Ok(LaunchInfo {
            title: if read {
                win.title.clone()
            } else {
                String::new()
            },
            app: opened.unwrap_or(win.app),
            pid: win.pid,
            document,
            window: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_shortcuts_match_the_other_platforms() {
        assert_eq!(shortcut("copy"), Some(("c", wayland::CTRL)));
        assert_eq!(shortcut("back"), Some(("Left", wayland::ALT)));
        assert_eq!(shortcut("enter"), Some(("Return", 0)));
        assert_eq!(shortcut("rm -rf"), None);
        for name in [
            "copy",
            "paste",
            "select_all",
            "save",
            "undo",
            "find",
            "address_bar",
            "new_tab",
            "close_tab",
            "reload",
            "back",
            "forward",
            "tab",
            "escape",
            "enter",
            "backspace",
            "space",
            "up",
            "down",
            "left",
            "right",
        ] {
            assert!(shortcut(name).is_some(), "{name}");
        }
    }

    #[test]
    fn only_plain_names_and_web_addresses_are_launched() {
        assert_eq!(app_query(" Files ").unwrap(), "Files");
        assert!(app_query("org.gnome.Nautilus").is_ok());
        for bad in ["", "-rf", "../bin/sh", "a;b", "$(id)", "x\ny"] {
            assert!(app_query(bad).is_err(), "{bad:?}");
        }
        assert!(valid_http_url("https://example.com/a?b=c").is_ok());
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "-https://x",
            "https://a b",
        ] {
            assert!(valid_http_url(bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            browser_commands("Google Chrome").unwrap()[0],
            "google-chrome-stable"
        );
        assert!(browser_commands("Safari").is_err());
        assert!(browser_commands("bash").is_err());
    }

    #[test]
    fn desktop_entries_match_by_name_or_id_and_skip_hidden_ones() {
        let files = "[Desktop Entry]\nType=Application\nName=Files\nExec=nautilus --new-window %U\n[Desktop Action new]\nName=New\n";
        assert!(matches_entry(files, "org.gnome.Nautilus", "files"));
        assert!(matches_entry(files, "org.gnome.Nautilus", "nautilus"));
        assert!(!matches_entry(files, "org.gnome.Nautilus", "new"));
        assert_eq!(entry_name(files), Some("Files"));
        let hidden = "[Desktop Entry]\nType=Application\nName=Files\nNoDisplay=true\n";
        assert!(!matches_entry(hidden, "files", "files"));
        let link = "[Desktop Entry]\nType=Link\nName=Files\n";
        assert!(!matches_entry(link, "files", "files"));
    }

    #[test]
    fn a_window_is_known_by_the_name_its_application_was_opened_with() {
        let files = "[Desktop Entry]\nType=Application\nName=Files\n";
        let opened = Opened::new("Files", "org.gnome.Nautilus", files);
        assert!(opened.owns("org.gnome.Nautilus"));
        assert!(opened.owns("org.gnome.nautilus"));
        assert!(!opened.owns("Files") && !opened.owns(""));
        let code = "[Desktop Entry]\nType=Application\nName=Visual Studio Code\nStartupWMClass=Code\n[Desktop Action new]\nStartupWMClass=other\n";
        let opened = Opened::new("Visual Studio Code", "code-stable", code);
        assert!(opened.owns("code") && opened.owns("code-stable"));
        assert!(!opened.owns("other") && !opened.owns("codium"));
    }

    #[test]
    fn a_picture_only_target_can_be_matched_again() {
        let picture = capture::Picture {
            rgb: vec![9; 12],
            width: 2,
            height: 2,
        };
        let look = |picture: &capture::Picture| {
            let mut f = Frame::default();
            keep_picture(&mut f, capture::jpeg(picture).unwrap());
            f
        };
        let (first, again) = (look(&picture), look(&picture));
        assert!(!first.jpeg.is_empty() && first.matches_visual(&again));
        let changed = look(&capture::Picture {
            rgb: vec![200; 12],
            ..picture
        });
        assert!(!first.matches_visual(&changed));
    }

    #[test]
    fn an_unreadable_window_is_not_called_protected() {
        let partial = atspi::Scan {
            partial: true,
            ..Default::default()
        };
        let password = atspi::Scan {
            restricted: true,
            ..Default::default()
        };
        let after = |scan| {
            let mut f = Frame::default();
            apply_scan(&mut f, scan);
            assert!(f.restricted, "still blocked");
            unreadable(&f)
        };
        assert!(after(Some(Ok(partial))).unwrap().contains("finish reading"));
        assert!(after(None).unwrap().contains("not sharing its controls"));
        assert!(after(Some(Err(anyhow::anyhow!("no window")))).is_some());
        // A real password field keeps the engine's own message.
        assert_eq!(after(Some(Ok(password))), None);
        assert_eq!(unreadable(&Frame::default()), None);
    }

    #[test]
    fn physical_takeover_during_typing_is_not_swallowed() {
        let lock = Interlock::default();
        let tracker = TakeoverTracker::new();
        let now = Instant::now();
        let ticket = lock.begin().unwrap();

        // Hover's own keystroke comes back with the stamp Hover gave it.
        tracker.expect_synthetic_key(100, false, now);
        assert!(
            !tracker.on_key_signal(false, Some(100), &lock),
            "Hover's own synthetic keystroke paused the task"
        );
        assert!(lock.live(ticket));

        // A physical key pressed while Hover types carries its own timestamp
        // and pauses the task, before or after Hover's key arrives.
        tracker.expect_synthetic_key(101, false, now);
        assert!(
            tracker.on_key_signal(false, Some(5_000), &lock),
            "physical key during typing was swallowed"
        );
        assert!(!lock.live(ticket), "physical key during typing must pause");
        assert!(!tracker.on_key_signal(false, Some(101), &lock));
        lock.stop();

        // A physical double Escape during synthetic typing stops.
        let ticket = lock.begin().unwrap();
        let before = lock.emergencies();
        tracker.expect_synthetic_key(102, false, now);
        assert!(tracker.on_key_signal(true, Some(7_000), &lock));
        assert!(tracker.on_key_signal(true, Some(7_120), &lock));
        assert_eq!(lock.emergencies(), before + 1);
        assert!(!lock.live(ticket));

        // Hover's own Escape does not stop the task.
        let ticket = lock.begin().unwrap();
        tracker.cancel_synthetic_key(102);
        tracker.expect_synthetic_key(103, true, now);
        assert!(!tracker.on_key_signal(true, Some(103), &lock));
        assert!(lock.live(ticket), "Hover's own Escape stopped the task");
        // A key whose stamp could not be read is never Hover's.
        assert!(tracker.on_key_signal(false, None, &lock));
        assert!(!lock.live(ticket));
        lock.stop();
    }

    #[test]
    fn matching_a_timestamp_cannot_hide_a_different_escape_state() {
        let lock = Interlock::default();
        let tracker = TakeoverTracker::new();
        let t = lock.begin().unwrap();
        tracker.expect_synthetic_key(77, false, Instant::now());
        assert!(tracker.on_key_signal(true, Some(77), &lock));
        assert!(!lock.live(t));
    }
    #[test]
    fn dropped_synthetic_key_never_absorbs_a_physical_takeover() {
        let lock = Interlock::default();
        let tracker = TakeoverTracker::new();
        let start = Instant::now();
        let ticket = lock.begin().unwrap();

        // Hover sends a key and the compositor drops it. The next key event
        // is the user's, and it must pause the task, not pay off the lost key.
        tracker.expect_synthetic_key(200, false, start);
        assert!(
            tracker.on_key_signal(false, Some(9_999), &lock),
            "a lost synthetic key absorbed a physical key"
        );
        assert_eq!(lock.state(), "paused");
        assert!(!lock.live(ticket));
        lock.stop();

        // The same with Escape: a lost synthetic Escape cannot absorb either
        // physical Escape of a double Escape.
        let ticket = lock.begin().unwrap();
        let before = lock.emergencies();
        tracker.expect_synthetic_key(201, true, start);
        assert!(tracker.on_key_signal(true, Some(20_000), &lock));
        assert!(tracker.on_key_signal(true, Some(20_100), &lock));
        assert_eq!(lock.emergencies(), before + 1);
        assert!(!lock.live(ticket));

        // A delayed synthetic key that arrives after the takeover changes
        // nothing.
        let ticket = lock.begin().unwrap();
        assert!(!tracker.on_key_signal(false, Some(200), &lock));
        assert!(!tracker.on_key_signal(true, Some(201), &lock));
        assert!(lock.live(ticket));

        // A key that never arrives at all expires and pauses the task,
        // because the listener may be missing keys.
        tracker.expect_synthetic_key(202, false, start);
        assert!(!tracker.expire(start + Duration::from_millis(100), &lock));
        assert!(lock.live(ticket));
        assert!(tracker.expire(start + SYNTHETIC_WINDOW, &lock));
        assert_eq!(lock.state(), "paused");
        // And it no longer matches anything.
        let ticket = lock.begin();
        assert!(ticket.is_none(), "paused task still holds the interlock");
        lock.stop();
        let ticket = lock.begin().unwrap();
        assert!(tracker.on_key_signal(false, Some(202), &lock));
        assert!(!lock.live(ticket));
        lock.stop();
    }

    #[test]
    fn listener_failure_mid_task_aborts_and_disables_control() {
        let lock = Interlock::default();
        let listener = StopListener::new();
        let now = || 1_000;
        listener.start(now, || Ok(true)).unwrap();
        let ticket = lock.begin().unwrap();
        assert!(listener.live(now()));

        // A healthy refresh keeps the task live and control enabled.
        assert!(listener.maintain(
            true,
            || true,
            true,
            now,
            Some(&lock),
            || Ok(true),
            || Ok(()),
            || {}
        ));
        assert!(listener.running() && lock.live(ticket));

        // The subscription is gone mid-task and cannot be replaced.
        let ok = listener.maintain(
            true,
            || true,
            true,
            now,
            Some(&lock),
            || Ok(false),
            || bail!("compositor key watch dropped"),
            || {},
        );
        assert!(!ok, "mid-task listener failure must return false");
        assert!(!listener.running(), "control must be marked unavailable");
        assert!(!listener.live(now()));
        assert!(!lock.live(ticket), "active task must be aborted");
        assert_eq!(lock.state(), "idle");
        // Nothing can arm it again until the listener restarts.
        assert!(listener.ensure_live(now, || Ok(true), Some(&lock)).is_err());
    }

    #[test]
    fn first_input_after_idle_waits_for_a_live_stop_listener() {
        let lock = Interlock::default();
        let listener = StopListener::new();
        let clock = AtomicU64::new(1_000);
        let now = || clock.load(Ordering::SeqCst);
        listener.start(now, || Ok(true)).unwrap();

        // Idle: the subscription is removed, and it is disarmed first.
        let unwatched = AtomicBool::new(false);
        assert!(listener.maintain(
            false,
            || false,
            false,
            now,
            Some(&lock),
            || panic!("idle must not subscribe"),
            || panic!("idle must not refresh"),
            || {
                assert!(
                    !listener.live(now()),
                    "still armed while the subscription is removed"
                );
                unwatched.store(true, Ordering::SeqCst);
            },
        ));
        assert!(unwatched.load(Ordering::SeqCst));
        assert!(listener.running() && !listener.live(now()));

        // The first input after idle arms the listener before anything is
        // sent, and input runs only after the subscription is confirmed.
        let ticket = lock.begin().unwrap();
        let sent = AtomicUsize::new(0);
        let armed = AtomicUsize::new(0);
        let dispatch = |watch: &dyn Fn() -> Result<bool>| -> Result<()> {
            let before = sent.load(Ordering::SeqCst);
            ready_for_input(&listener, &lock, ticket, now, || {
                assert_eq!(sent.load(Ordering::SeqCst), before, "input before arming");
                armed.fetch_add(1, Ordering::SeqCst);
                watch()
            })?;
            sent.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        dispatch(&|| Ok(true)).unwrap();
        assert_eq!(armed.load(Ordering::SeqCst), 1);
        assert_eq!(sent.load(Ordering::SeqCst), 1);
        assert!(listener.live(now()));
        // A live listener is not armed again.
        dispatch(&|| panic!("armed twice")).unwrap();
        assert_eq!(sent.load(Ordering::SeqCst), 2);

        // The arming lapses when nothing refreshes it.
        clock.fetch_add(ARMED_FOR_MS, Ordering::SeqCst);
        assert!(!listener.live(now()));

        // Arming fails after idle: nothing is sent, the task ends and
        // control is off.
        let err = dispatch(&|| Ok(false)).unwrap_err();
        assert!(err.to_string().contains("Stop-key listener"), "{err}");
        assert_eq!(
            sent.load(Ordering::SeqCst),
            2,
            "input sent without a listener"
        );
        assert!(!lock.live(ticket));
        assert!(!listener.running());

        // A subscription the event stream never confirms does not count.
        let acked = AtomicU64::new(4);
        assert!(acknowledged(&acked, 4, Duration::ZERO));
        assert!(!acknowledged(&acked, 3, Duration::ZERO));
        assert!(!acknowledged(&acked, 5, Duration::from_millis(10)));
    }

    #[test]
    fn incomplete_accessibility_scans_block_input_and_pixels() {
        use atspi::fake::{self, Read};
        let window = fake::win();
        let mut complete = Frame {
            window: window.clone(),
            ..Default::default()
        };
        let tree = fake::window();
        let scan = atspi::walk(&tree, &fake::node("/frame"), &window, (0., 0.));
        assert!(!apply_scan(&mut complete, Some(Ok(scan))).is_empty());
        assert!(!complete.restricted && may_capture(&complete));
        let send = complete
            .targets
            .iter()
            .find(|t| t.label == "Send")
            .cloned()
            .unwrap();

        let mut failing = fake::window();
        failing.0.get_mut("/send").unwrap().fails.push(Read::States);
        let mut inaccessible = fake::window();
        inaccessible
            .0
            .get_mut("/panel")
            .unwrap()
            .children
            .push(None);
        let mut truncated = fake::window();
        truncated.0.get_mut("/panel").unwrap().count = Some(40);
        let lock = Interlock::default();
        for (case, tree) in [
            ("read failure", failing),
            ("inaccessible node", inaccessible),
            ("truncated child list", truncated),
        ] {
            let scan = atspi::walk(&tree, &fake::node("/frame"), &window, (0., 0.));
            assert!(scan.partial, "{case} looked complete");
            let mut f = Frame {
                window: window.clone(),
                ..Default::default()
            };
            let fields = apply_scan(&mut f, Some(Ok(scan)));
            assert!(f.restricted, "{case} did not protect the frame");
            assert!(fields.is_empty(), "{case} kept a typing destination");
            assert!(f.targets.is_empty(), "{case} kept targets");
            assert!(!may_capture(&f), "{case} allowed pixels");
            assert!(!needs_ocr(&f), "{case} asked for pixels to read text");
            let ticket = lock.begin().unwrap();
            let click = Action {
                target: send.clone(),
                gesture: Gesture::Click,
            };
            assert!(
                validate(&f, &click, &lock, ticket).is_err(),
                "{case} allowed a click"
            );
            lock.stop();
        }
        // No scan at all, or one that failed outright, is protected too.
        for scan in [None, Some(Err(anyhow::anyhow!("bus gone")))] {
            let mut f = Frame::default();
            assert!(apply_scan(&mut f, scan).is_empty());
            assert!(f.restricted && !may_capture(&f));
        }
    }

    #[test]
    fn overlapping_floating_windows_withhold_input_and_pixels() {
        let monitor = hyprland::Monitor {
            id: 0,
            name: "DP-1".into(),
            x: 0.,
            y: 0.,
            width: 1920.,
            height: 1080.,
            scale: 1.,
            transform: 0,
            disabled: false,
            active_workspace: hyprland::Workspace {
                id: 1,
                name: "1".into(),
            },
            special_workspace: hyprland::Workspace::default(),
            ..Default::default()
        };
        let target_float = Client {
            address: "0x1001".into(),
            mapped: true,
            hidden: false,
            visible: Some(true),
            at: [100., 100.],
            size: [600., 400.],
            workspace: hyprland::Workspace {
                id: 1,
                name: "1".into(),
            },
            floating: true,
            pinned: false,
            fullscreen: 0,
            monitor: 0,
            class: "fixture".into(),
            title: "Float A".into(),
            pid: 100,
            focus_history_id: 0,
            ..Default::default()
        };
        let other_float = Client {
            address: "0x1002".into(),
            at: [350., 200.],
            size: [400., 300.],
            title: "Float B".into(),
            pid: 101,
            focus_history_id: 1,
            ..target_float.clone()
        };
        let clients = [target_float.clone(), other_float];
        let monitors = [monitor];

        // Pixel capture checks target_float.rect(): uncertain stacking order
        // between two overlapping floating windows must withhold pixels.
        assert!(
            hyprland::covered(&target_float, target_float.rect(), &clients, &monitors, &[]),
            "overlapping floating window must withhold pixel capture"
        );

        // Input dispatch checks the click spot inside the overlap: must refuse
        // input when stacking order is uncertain.
        let overlap_spot = Rect {
            x: 450.,
            y: 250.,
            w: 2.,
            h: 2.,
        };
        assert!(
            hyprland::covered(&target_float, overlap_spot, &clients, &monitors, &[]),
            "overlapping floating window must withhold input"
        );
    }
}
