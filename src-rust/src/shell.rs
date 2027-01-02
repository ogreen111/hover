#[cfg(target_os = "macos")]
pub mod ax_probe;
#[cfg(target_os = "macos")]
mod vision_probe;
mod widget_probe;
use crate::{
    bridge,
    connections::Connections,
    engine::{Network, Runtime},
    fish::Fish,
    model::{Mode, Origin, Rect},
    platform::{DesktopDriver, Native},
    providers, research,
    settings::{self, Speech},
    voice::Voice,
    workspace,
};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{
    webview::{PermissionKind, PermissionResponse},
    AppHandle, Emitter, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::oneshot;
use uuid::Uuid;

// Keep geometry separate from provider preferences and the settings revision.
// Use a top-center point so expanding near an edge never moves the saved mark.
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct WidgetPlace {
    pin: Option<(f64, f64)>,
    width: Option<u64>,
}
impl WidgetPlace {
    fn path() -> std::path::PathBuf {
        settings::data_dir().join("widget-position.json")
    }
    fn load() -> Self {
        std::fs::read(Self::path())
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }
    fn save(&self) -> Result<()> {
        let mut f = tempfile::NamedTempFile::new_in(settings::data_dir())?;
        serde_json::to_writer(&mut f, self)?;
        f.persist(Self::path())?;
        Ok(())
    }
}
fn place(app: &AppHandle) -> WidgetPlace {
    app.try_state::<Desktop>()
        .map(|d| *d.place.lock().unwrap())
        .unwrap_or_default()
}
fn wayland() -> bool {
    cfg!(target_os = "linux")
        && matches!(
            crate::platform::linux_session(),
            "wayland" | "hyprland" | "sway"
        )
}

fn move_widget(app: &AppHandle, x: f64, y: f64, done: bool) -> Result<()> {
    let w = app
        .get_webview_window("widget")
        .context("Controls unavailable")?;
    ensure!(
        (0.0..=800.).contains(&x) && (0.0..=600.).contains(&y),
        "Invalid drag point"
    );
    if wayland() {
        if !done {
            #[cfg(target_os = "linux")]
            crate::platform::cancel_anchor();
            w.start_dragging()?;
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    let pin = {
        extern "C" {
            fn rd_move_widget(w: *mut std::ffi::c_void, x: f64, y: f64, position: *mut f64);
        }
        let mut p = [0.; 2];
        unsafe { rd_move_widget(w.ns_window()?, x, y, p.as_mut_ptr()) };
        (p[0], p[1])
    };
    #[cfg(not(target_os = "macos"))]
    let pin = {
        let mouse = app.cursor_position()?;
        let screen = app
            .monitor_from_point(mouse.x, mouse.y)?
            .context("No display")?;
        let area = screen.work_area();
        let size = w.outer_size()?;
        let k = screen.scale_factor();
        let left = ((mouse.x - x * k) as i32).clamp(
            area.position.x,
            area.position.x + area.size.width.saturating_sub(size.width) as i32,
        );
        let top = ((mouse.y - y * k) as i32).clamp(
            area.position.y,
            area.position.y + area.size.height.saturating_sub(size.height) as i32,
        );
        w.set_position(tauri::PhysicalPosition::new(left, top))?;
        (left as f64 + size.width as f64 / 2., top as f64)
    };
    let d = app.state::<Desktop>();
    let to_save = {
        let mut p = d.place.lock().unwrap();
        p.pin = Some(pin);
        done.then_some(*p)
    };
    if let Some(place) = to_save {
        tauri::async_runtime::spawn_blocking(move || {
            let _ = place.save();
        });
    }
    Ok(())
}
fn dock_control(visible: bool) {
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::{AtomicU8, Ordering};
        static LAST_DOCK: AtomicU8 = AtomicU8::new(2);
        let next = u8::from(visible);
        if LAST_DOCK.swap(next, Ordering::Relaxed) == next {
            return;
        }
        extern "C" {
            fn rd_dock_control(data: *const u8, size: usize, visible: bool);
        }
        let data = include_bytes!("../icons/active.png");
        unsafe { rd_dock_control(data.as_ptr(), data.len(), visible) }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = visible;
}
fn widget_in_front(w: &WebviewWindow, require_focus: bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = require_focus;
        extern "C" {
            fn rd_widget_can_hide(window: *mut std::ffi::c_void) -> bool;
        }
        w.ns_window()
            .is_ok_and(|handle| unsafe { rd_widget_can_hide(handle) })
    }
    #[cfg(not(target_os = "macos"))]
    {
        w.is_visible().unwrap_or(false) && (!require_focus || w.is_focused().unwrap_or(false))
    }
}
fn toggle_tile(app: &AppHandle) {
    let Some(w) = app.get_webview_window("widget") else {
        return;
    };
    let active = app
        .try_state::<Desktop>()
        .is_some_and(|s| s.rt.lock.state() != "idle" || s.voice.busy());
    if active {
        reveal_widget(app, false);
        return;
    }
    let collapsed = w
        .inner_size()
        .ok()
        .zip(w.scale_factor().ok())
        .is_some_and(|(size, k)| {
            let s = size.to_logical::<f64>(k);
            s.width <= 48. || s.height == PILL_HEIGHT
        });
    if !collapsed && widget_in_front(&w, false) {
        let _ = w.hide();
        dock_control(false);
    } else {
        reveal_widget(app, true);
    }
}

/// What the view that ran a control reports back, with its reason on failure.
type Receipt = std::result::Result<(), String>;
fn receipt_outcome(answer: Option<Receipt>) -> Result<()> {
    match answer {
        Some(Ok(())) => Ok(()),
        Some(Err(reason)) if !reason.trim().is_empty() => bail!(reason),
        Some(Err(_)) => bail!("The controls could not finish that. Try again."),
        None => bail!(
            "The controls did not answer in time. Check for a system permission prompt, then try again."
        ),
    }
}

struct Desktop {
    shown_card: Mutex<Option<String>>,
    route_console: Mutex<Option<String>>,
    place: Mutex<WidgetPlace>,
    rt: Arc<Runtime>,
    voice: Voice,
    voice_workspace_widget: Mutex<Option<bool>>,
    connections: Connections,
    link: tokio::sync::Mutex<Option<bridge::Server>>,
    phone: tokio::sync::Mutex<Option<crate::phone::Server>>,
    receipts: Mutex<HashMap<String, (String, oneshot::Sender<Receipt>)>>,
    shortcut: Mutex<String>,
    shortcut_fallback: bool,
    setup: tokio::sync::Mutex<()>,
    fish_voice_change: tokio::sync::Mutex<()>,
}
fn show(app: &AppHandle, name: &str, focus: bool) {
    if name == "console" {
        if let Some(state) = app.try_state::<Desktop>() {
            // A separately requested console now belongs to the user.
            let previous = state.route_console.lock().unwrap().take();
            if let Some(revision) = previous {
                state.rt.route_console_hidden(&revision);
            }
        }
    }
    if name == "widget"
        && !focus
        && app.try_state::<Desktop>().is_some_and(|state| {
            let voice_workspace = state.voice_workspace_widget.lock().unwrap().is_some();
            voice_workspace
                && app
                    .get_webview_window("console")
                    .is_some_and(|win| win.is_visible().unwrap_or(false))
        })
    {
        return;
    }
    if let Some(w) = app.get_webview_window(name) {
        let _ = w.unminimize();
        let _ = w.show();
        if focus {
            let _ = w.set_focus();
        }
        #[cfg(target_os = "macos")]
        if matches!(name, "widget" | "widget-probe") {
            extern "C" {
                fn rd_reveal_widget(window: *mut std::ffi::c_void, focus: bool);
            }
            if let Ok(handle) = w.ns_window() {
                unsafe { rd_reveal_widget(handle, focus) };
            }
        }
    }
}
fn hide(app: &AppHandle, name: &str) {
    if name == "widget" {
        dock_control(false);
        if let Some(state) = app.try_state::<Desktop>() {
            // A media permission request can still be pending before
            // the native voice session is reserved.
            send(app, "widget", "voice", &json!({"type":"ended"}));
            state.voice.close();
            if state.rt.lock.state() != "idle" {
                state.rt.stop();
            }
            state.rt.event("voice_state", json!({"active":false}));
        }
    }
    if let Some(w) = app.get_webview_window(name) {
        let _ = w.hide();
    }
}
fn reveal_widget(app: &AppHandle, interactive: bool) {
    // A status-item click always returns to the bar on the current display.
    // Keep the stop target available during an in-flight action.
    let view = match app.try_state::<Desktop>() {
        Some(s) if s.rt.lock.state() != "idle" || s.voice.busy() => "compact",
        Some(s) if !s.rt.preferences().onboarded => "welcome",
        _ => "compose",
    };
    let _ = resize_widget(app, view, None, None, true);
    show(app, "widget", true);
    send(app, "widget", "focus", &json!({"view":view}));
    // Only hotkey and tray opens qualify. Startup and passive reveals also
    // show the compose view, so the view alone is not evidence of interaction.
    if interactive && view == "compose" {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Some(state) = app.try_state::<Desktop>() {
                if !state.voice.busy() && state.rt.preferences().onboarded {
                    state.rt.prime_button_vision();
                }
            }
        });
    }
}
fn toggle(app: &AppHandle) {
    let can_hide = app
        .try_state::<Desktop>()
        .is_some_and(|s| s.rt.lock.state() == "idle" && !s.voice.busy());
    if let Some(w) = app.get_webview_window("widget") {
        let compact = w
            .inner_size()
            .ok()
            .zip(w.scale_factor().ok())
            .is_some_and(|(size, scale)| size.to_logical::<f64>(scale).height == PILL_HEIGHT);
        if !compact && can_hide && widget_in_front(&w, true) {
            hide(app, "widget");
        } else {
            reveal_widget(app, true);
        }
    }
}

const BAR: (f64, f64) = (424., 52.);
const PILL_HEIGHT: f64 = 72.;
fn widget_size(view: &str, content_width: Option<u64>) -> Result<(f64, f64)> {
    Ok(match view {
        "compact" => (
            content_width.unwrap_or(184).clamp(100, 332) as f64,
            PILL_HEIGHT,
        ),
        "compose" => BAR,
        "rest" => (254., 42.),
        "pebble" => (44., 44.),
        "welcome" => (472., 130.),
        "controls" => (472., 232.),
        "setup" => (472., 204.),
        "expanded" => (472., 368.),
        _ => bail!("Unknown widget size"),
    })
}

fn widget_height(view: &str, base: f64, draft_height: Option<u64>, is_wayland: bool) -> f64 {
    if view == "compose" {
        draft_height.unwrap_or(52).clamp(52, 208) as f64
    } else if view == "controls" && is_wayland {
        draft_height.unwrap_or(232).clamp(232, 520) as f64
    } else {
        base
    }
}

// Change the window itself before taking a screenshot or driving the screen.
// The bar stays centered as the task title changes, even on a second display.
fn resize_widget(
    app: &AppHandle,
    view: &str,
    content_width: Option<u64>,
    draft_height: Option<u64>,
    anchor: bool,
) -> Result<()> {
    let w = app
        .get_webview_window("widget")
        .context("Controls unavailable")?;
    let (mut width, base_height) = widget_size(view, content_width)?;
    let height = widget_height(view, base_height, draft_height, wayland());
    let saved = place(app);
    if let Some(size) = saved.width {
        let size = size.clamp(316, 640) as f64;
        if view == "compose" {
            width = size;
        }
        if matches!(view, "expanded" | "controls" | "setup") {
            width = width.max(size)
        }
    }
    if let Some(requested) = content_width.filter(|_| view == "compose") {
        width = width.max(requested.clamp(316, 680) as f64);
    }
    dock_control(view != "pebble");
    // On Wayland the compositor owns placement. Do not require global
    // coordinates to transition from the small bar to a larger view.
    if wayland() {
        #[cfg(target_os = "linux")]
        let reposition = crate::platform::plan_anchor([width, height], anchor);
        let size = LogicalSize::new(width, height);
        w.set_min_size(None::<LogicalSize<f64>>)?;
        w.set_max_size(None::<LogicalSize<f64>>)?;
        w.set_min_size(Some(size))?;
        w.set_max_size(Some(size))?;
        w.set_size(size)?;
        #[cfg(target_os = "linux")]
        if let Some(reposition) = reposition {
            tauri::async_runtime::spawn_blocking(reposition);
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn rd_widget_layout(
                window: *mut std::ffi::c_void,
                width: f64,
                height: f64,
                anchor: bool,
                pill: bool,
                small: bool,
                resting: bool,
                pin: bool,
                center: f64,
                top: f64,
            );
        }
        // The webview owns this NSWindow throughout the synchronous call.
        let (center, top) = saved.pin.unwrap_or_default();
        unsafe {
            rd_widget_layout(
                w.ns_window()?,
                width,
                height,
                anchor,
                view == "compact",
                view == "pebble",
                view == "rest",
                saved.pin.is_some() && (anchor || view != "compact"),
                center,
                top,
            )
        };
    }
    #[cfg(not(target_os = "macos"))]
    {
        let prev = w.outer_size()?;
        let pos = w.outer_position()?;
        let cursor_screen = if anchor {
            let p = app.cursor_position()?;
            app.monitor_from_point(p.x, p.y)?.or(w.current_monitor()?)
        } else {
            None
        };
        let pinned = if let Some((cx, cy)) = saved.pin.filter(|_| anchor || view != "compact") {
            let pin_screen = app.monitor_from_point(cx, cy)?;
            // On explicit summon (hotkey/tray), prefer the cursor's display if the
            // saved pin belongs to a different monitor so the bar never opens out of sight.
            if anchor {
                pin_screen.filter(|ps| {
                    cursor_screen
                        .as_ref()
                        .is_none_or(|cs| cs.position() == ps.position() && cs.size() == ps.size())
                })
            } else {
                pin_screen
            }
        } else {
            None
        };
        let screen = if pinned.is_some() {
            pinned.clone()
        } else if anchor {
            cursor_screen
        } else {
            w.current_monitor()?
        };
        let scale = screen
            .as_ref()
            .map(|s| s.scale_factor())
            .unwrap_or(w.scale_factor()?);
        let size = LogicalSize::new(width, height).to_physical::<u32>(scale);
        if size != prev {
            w.set_size(size)?;
        }
        if let Some(screen) = screen {
            let area = screen.work_area();
            let clamp = |n: i32, low: i32, span: u32, length: u32| {
                n.clamp(low, low + span.saturating_sub(length) as i32)
            };
            let (x, y) = if let Some((cx, cy)) = saved.pin.filter(|_| pinned.is_some()) {
                (cx as i32 - size.width as i32 / 2, cy as i32)
            } else if anchor {
                (
                    area.position.x + (area.size.width as i32 - size.width as i32) / 2,
                    area.position.y + (5. * scale) as i32,
                )
            } else {
                (pos.x + (prev.width as i32 - size.width as i32) / 2, pos.y)
            };
            let next = tauri::PhysicalPosition::new(
                clamp(x, area.position.x, area.size.width, size.width),
                clamp(y, area.position.y, area.size.height, size.height),
            );
            if next != pos {
                w.set_position(next)?;
            }
        }
    }
    Ok(())
}
fn guard_window(app: &AppHandle) -> Result<WebviewWindow> {
    app.get_webview_window("confirm")
        .context("Missing review window")
}
// Keep the interactive widget clear of the target, even on mixed-DPI desktops.
// The driver still verifies visible ownership under the pointer before each click.
fn uncover(app: &AppHandle, target: Rect) -> Result<()> {
    let w = app
        .get_webview_window("widget")
        .context("Controls unavailable")?;
    if !w.is_visible()? {
        return Ok(());
    }
    let Some(screen) = w.current_monitor()? else {
        return Ok(());
    };
    let k = if cfg!(windows) {
        1.
    } else {
        screen.scale_factor()
    };
    let pos = w.outer_position()?;
    let size = w.outer_size()?;
    let (x, y) = (pos.x as f64, pos.y as f64);
    let (width, height) = (size.width as f64, size.height as f64);
    let pad = 12. * screen.scale_factor();
    if (target.x + target.w) * k < x - pad
        || target.x * k > x + width + pad
        || (target.y + target.h) * k < y - pad
        || target.y * k > y + height + pad
    {
        return Ok(());
    }
    let area = screen.work_area();
    let min = area.position.y as f64 + pad;
    let max = (area.position.y as f64 + area.size.height as f64 - height - pad).max(min);
    let destination = if target.center().1 * k < (min + height + max) / 2. {
        max
    } else {
        min
    };
    w.set_position(tauri::PhysicalPosition::new(
        pos.x,
        destination.round() as i32,
    ))?;
    Ok(())
}
fn position(app: &AppHandle, win: &WebviewWindow, r: Rect, confirm: bool) -> Result<()> {
    let (x, y) = r.center();
    let monitors = app.available_monitors()?;
    let logical = |m: &tauri::Monitor| {
        let a = m.work_area();
        let d = if cfg!(windows) { 1. } else { m.scale_factor() };
        Rect {
            x: a.position.x as f64 / d,
            y: a.position.y as f64 / d,
            w: a.size.width as f64 / d,
            h: a.size.height as f64 / d,
        }
    };
    let monitor = monitors
        .iter()
        .find(|m| logical(m).contains((x, y)))
        .or_else(|| if confirm { monitors.first() } else { None })
        .context("No display for this target")?;
    let mut area = logical(monitor);
    let d = if cfg!(windows) {
        monitor.scale_factor()
    } else {
        1.
    };
    if cfg!(windows) {
        area = Rect {
            x: area.x / d,
            y: area.y / d,
            w: area.w / d,
            h: area.h / d,
        };
    }
    let (cx, cy) = (x / d, y / d);
    let (width, height) = if confirm {
        (424., 226.)
    } else {
        (
            (r.w / d + 26.).clamp(70., 440.),
            (r.h / d + 26.).clamp(60., 190.),
        )
    };
    let left = if !confirm {
        cx - width / 2.
    } else if cx + r.w / d / 2. + width + 16. <= area.x + area.w {
        cx + r.w / d / 2. + 10.
    } else if cx - r.w / d / 2. > area.x + width + 12. {
        cx - r.w / d / 2. - width - 10.
    } else {
        cx - width / 2.
    };
    let top = if confirm && (left - cx).abs() < width / 2. + 1. {
        if cy + height + 40. < area.y + area.h {
            cy + r.h / d / 2. + 10.
        } else {
            cy - r.h / d / 2. - height - 10.
        }
    } else {
        cy - height / 2.
    };
    let clamp = |coord: f64, min: f64, dim: f64, span: f64| {
        coord.clamp(min + 4., (min + dim - span - 4.).max(min + 4.))
    };
    let px = clamp(left, area.x, area.w, width);
    let py = clamp(top, area.y, area.h, height);
    win.set_size(LogicalSize::new(width, height))?;
    #[cfg(windows)]
    win.set_position(tauri::PhysicalPosition::new(
        (px * d).round() as i32,
        (py * d).round() as i32,
    ))?;
    #[cfg(not(windows))]
    win.set_position(tauri::LogicalPosition::new(px, py))?;
    Ok(())
}
fn send(app: &AppHandle, to: &str, kind: &str, payload: &Value) {
    // Emitter::emit broadcasts even when called on a WebviewWindow.
    // Only the intended listener may receive a step, transcript or review.
    let _ = app.emit_to(to, "desk", json!({"kind":kind,"payload":payload}));
}
static OVERLAY_ID: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "macos")]
static DISPLAY_PICKER_APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
fn source_display_picker(app: &AppHandle, nonce: Option<&str>, reference: u32) {
    extern "C" {
        fn rd_source_display_picker(
            nonce: *const std::ffi::c_char,
            reference: u32,
            callback: extern "C" fn(*const std::ffi::c_char, u32),
        );
    }
    extern "C" fn picked(nonce: *const std::ffi::c_char, display: u32) {
        if nonce.is_null() {
            return;
        }
        let Some(nonce) = unsafe { std::ffi::CStr::from_ptr(nonce) }
            .to_str()
            .ok()
            .and_then(|text| Uuid::parse_str(text).ok())
        else {
            return;
        };
        let Some(app) = DISPLAY_PICKER_APP.get() else {
            return;
        };
        let Some(state) = app.try_state::<Desktop>() else {
            return;
        };
        let rt = state.rt.clone();
        let voice = state.voice.clone();
        tauri::async_runtime::spawn(async move {
            match voice.choose_source_display(&rt, nonce, display).await {
                Ok(value) => {
                    rt.event(
                        "voice_result",
                        json!({"req_id":Uuid::new_v4().to_string(),
                        "via":"Direct · Browser links","answer":value["answer"]}),
                    );
                }
                Err(error) => rt.event(
                    "notice",
                    json!({"message":rt.secrets().redactor.display(&error.to_string())}),
                ),
            }
        });
    }
    let _ = DISPLAY_PICKER_APP.set(app.clone());
    let nonce = nonce.and_then(|text| std::ffi::CString::new(text).ok());
    let _ = app.run_on_main_thread(move || {
        unsafe {
            rd_source_display_picker(
                nonce
                    .as_ref()
                    .map_or(std::ptr::null(), |text| text.as_ptr()),
                reference,
                picked,
            )
        };
    });
}

// Only Stop may dismiss a card without identifying it.
fn dismiss_card(shown: &mut Option<String>, nonce: Option<&str>) -> bool {
    if nonce.is_some() && shown.as_deref() != nonce {
        return false;
    }
    *shown = None;
    true
}

// Serialize native window changes on the UI thread. Never hold the card
// lock across a window call, including when Stop arrives from the UI.
fn hide_review(app: &AppHandle, nonce: Option<String>) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<Desktop>();
        if dismiss_card(&mut state.shown_card.lock().unwrap(), nonce.as_deref()) {
            send(&handle, "confirm", "dismiss", &json!({"nonce":nonce}));
            hide(&handle, "confirm");
            hide(&handle, "overlay");
        }
    });
}

fn display_event(app: &AppHandle, kind: &str, payload: Value) {
    match kind {
        #[cfg(target_os = "macos")]
        "source_display_picker" => {
            source_display_picker(
                app,
                payload["nonce"].as_str(),
                payload["reference"].as_u64().unwrap_or(0) as u32,
            );
            return;
        }
        #[cfg(target_os = "macos")]
        "voice_state" if payload["active"] == false => {
            source_display_picker(app, None, 0);
        }

        "settings" => {
            window_theme(app, &payload["appearance"]);
            for name in ["overlay", "confirm"] {
                send(app, name, "theme", &payload["appearance"]);
            }
        }
        "find_target" => {
            send(app, "console", kind, &payload);
            return;
        }
        "review" => {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                let state = handle.state::<Desktop>();
                // A queued event may have expired or been cancelled by Stop.
                let Some(card) = state.rt.card() else { return };
                if payload["nonce"].as_str() != Some(card.nonce.as_str()) {
                    return;
                }
                if let Ok(win) = guard_window(&handle) {
                    if position(&handle, &win, card.rect, true).is_ok() {
                        *state.shown_card.lock().unwrap() = Some(card.nonce.clone());
                        send(&handle, "confirm", "review", &payload);
                        if win.show().is_ok() {
                            let _ = win.set_focus();
                            return;
                        }
                    }
                }
                // Never strand a manual handoff without Resume or Cancel.
                if payload["manual"] == true {
                    let _ = state.rt.respond(&card.nonce, false);
                }
            });
            return;
        }
        "desktop" | "request" if kind == "desktop" || payload["desktop"] == true => {
            // Clear the working area before the first capture or input.
            hide(app, "console");
            if let Err(e) = resize_widget(app, "compact", None, None, false) {
                send(app, "widget", "notice", &json!({"message":e.to_string()}));
            }
            if kind == "desktop"
                && !app
                    .get_webview_window("widget")
                    .is_some_and(|w| w.is_visible().unwrap_or(false))
            {
                show(app, "widget", false);
            }
        }
        "request" if payload["widget"] == true => {
            if let Err(e) = resize_widget(app, "expanded", None, None, false) {
                send(app, "widget", "notice", &json!({"message":e.to_string()}));
            }
        }
        "navigate" | "studio_start" => {
            if kind == "studio_start" {
                let _ = resize_widget(app, "compact", None, None, false);
            }
            show(app, "console", true);
        }
        "ui_request" => {
            // A completed generation belongs on the canvas, even when it
            // started in the widget or a live call.
            show(app, "console", true);
            send(app, "console", kind, &payload);
            return;
        }
        "dismiss" => {
            if let Some(nonce) = payload["nonce"].as_str() {
                hide_review(app, Some(nonce.to_owned()));
            }
            // Never forward a review nonce to the console or widget.
            return;
        }
        "halt" => {
            #[cfg(target_os = "macos")]
            source_display_picker(app, None, 0);
            hide_review(app, None);
        }
        // The dispatch notification precedes verification. Only reveal the
        // console after the pinned window has settled and passed dialog checks.
        "route_steer" => return,
        "route_ready" | "route_hide" => {
            let reveal = kind == "route_ready";
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                let state = handle.state::<Desktop>();
                let Some(revision) = payload["revision"].as_str() else { return };
                let Some(win) = handle.get_webview_window("console") else { return };
                if reveal {
                    let owned = win.is_visible().is_ok_and(|visible| !visible);
                    if !state.rt.claim_route_console(revision, owned) {
                        return;
                    }
                    show(&handle, "console", true);
                    if owned {
                        *state.route_console.lock().unwrap() = Some(revision.to_owned());
                    }
                    send(&handle, "console", "route_steer", &payload);
                } else {
                    let owned = dismiss_card(&mut state.route_console.lock().unwrap(), Some(revision));
                    if owned && win.hide().is_ok() && matches!(win.is_visible(), Ok(false)) {
                        state.rt.route_console_hidden(revision);
                    }
                }
            });
            return;
        }
        "voice_asset" => {
            send(app, "widget", kind, &payload);
            return;
        }
        "voice"
            if payload["type"] == "text"
                && payload["role"] == "user"
                && payload["final"] == true =>
        {
            if let Some(shell) = app.try_state::<Desktop>() {
                if shell.rt.preferences().voice == Speech::FishRealtime
                    && payload["id"]
                        .as_str()
                        .is_some_and(|id| shell.voice.current(id))
                {
                    request_fish_voice(
                        app,
                        &payload["id"],
                        &payload["text"],
                        payload["segmentId"].as_str(),
                    );
                }
            }
        }
        "dataset" => {
            if matches!(payload["origin"].as_str(), Some("local" | "voice")) {
                show(app, "console", false);
            }
            send(app, "console", kind, &payload);
            send(app, "widget", kind, &json!({"origin":payload["origin"]}));
            return;
        }
        "voice"
            if matches!(
                payload["type"].as_str(),
                Some(
                    "audio" | "duplex_event" | "duplex_ended" | "task_receipt" | "workflow_receipt"
                )
            ) =>
        {
            send(app, "widget", kind, &payload);
            return;
        }
        #[cfg(target_os = "macos")]
        "clear_markers" => {
            hide(app, "overlay");
            return;
        }
        #[cfg(target_os = "macos")]
        "field_markers" => {
            hide(app, "overlay");
            if show_fields(app, &payload).is_err() {
                send(
                    app,
                    "widget",
                    "notice",
                    &json!({"message":"Keep the controls on one display to see their numbers."}),
                );
            }
            return;
        }
        "label" if OVERLAY => {
            if let Some(w) = app.get_webview_window("overlay") {
                let _ = w.set_size(LogicalSize::new(380., 74.));
                let _ = w.center();
                let _ = w.show();
                send(app, "overlay", kind, &payload);
                retire_overlay(app, 3500);
            }
        }
        "icon_point" => {
            if let Ok(rect) = serde_json::from_value::<Rect>(payload["rect"].clone()) {
                show_target(app, rect, &payload);
            }
            return;
        }
        "step" | "target" if OVERLAY => {
            if let Ok(rect) = serde_json::from_value::<Rect>(payload["rect"].clone()) {
                show_target(app, rect, &payload);
            }
        }
        _ => {}
    }
    for name in ["console", "widget"] {
        send(app, name, kind, &payload)
    }
}
/// Match the console's native frame and first paint to the chosen appearance.
fn window_theme(app: &AppHandle, appearance: &Value) {
    let Some(win) = app.get_webview_window("console") else {
        return;
    };
    let omarchy = &appearance["omarchy"];
    let forced = match appearance["theme"].as_str() {
        Some("light") => Some(false),
        Some("dark") => Some(true),
        Some("omarchy") if omarchy.is_object() => Some(omarchy["dark"] == true),
        _ => None,
    };
    let _ = win.set_theme(forced.map(|dark| {
        if dark {
            tauri::Theme::Dark
        } else {
            tauri::Theme::Light
        }
    }));
    let dark = forced.unwrap_or_else(|| win.theme().is_ok_and(|t| t == tauri::Theme::Dark));
    let paint = omarchy["colors"]["background"]
        .as_str()
        .filter(|_| appearance["theme"] == "omarchy")
        .and_then(crate::theme::rgb)
        .unwrap_or(if dark { [15, 22, 34] } else { [249, 251, 254] });
    let _ = win.set_background_color(Some(tauri::webview::Color(
        paint[0], paint[1], paint[2], 255,
    )));
}
/// Wayland does not let an application place its own windows, so on Linux
/// the target highlight would open as an ordinary window. Review cards and
/// the activity log still show every step.
const OVERLAY: bool = cfg!(not(target_os = "linux"));
pub fn show_target(app: &AppHandle, rect: Rect, payload: &Value) {
    let Some(w) = app.get_webview_window("overlay") else {
        return;
    };
    let phase = payload["phase"].as_str().unwrap_or("");
    if phase == "preview" && payload["mode"] != "guide" {
        return;
    }
    if matches!(phase, "target" | "review" | "preview" | "point") {
        let _ = uncover(app, rect);
    }
    if position(app, &w, rect, false).is_err() {
        hide(app, "overlay");
        return;
    }
    send(app, "overlay", "focus_target", payload);
    let _ = w.show();
    retire_overlay(
        app,
        match phase {
            "review" => 46000,
            "blocked" | "preview" | "point" => 4700,
            _ => 850,
        },
    );
}

// Accessibility and the Mac webview both use logical points. Never clamp a
// marker onto a different field or stretch an overlay across displays.
#[cfg(target_os = "macos")]
fn field_bounds(rects: &[Rect], area: Rect) -> Option<Rect> {
    if !(1..=8).contains(&rects.len()) || !area.valid() {
        return None;
    }
    let (mut x, mut y) = (area.x + area.w, area.y + area.h);
    let (mut right, mut bottom) = (area.x, area.y);
    for r in rects {
        if !r.valid()
            || r.x < area.x
            || r.y < area.y
            || r.x + r.w > area.x + area.w
            || r.y + r.h > area.y + area.h
        {
            return None;
        }
        x = x.min(r.x.floor());
        y = y.min(r.y.floor());
        right = right.max((r.x + r.w).ceil());
        bottom = bottom.max((r.y + r.h).ceil());
    }
    Some(Rect {
        x,
        y,
        w: right - x,
        h: bottom - y,
    })
}

#[cfg(target_os = "macos")]
pub fn show_fields(app: &AppHandle, payload: &Value) -> Result<()> {
    let mut rects: Vec<Rect> = serde_json::from_value(payload["rects"].clone())?;
    let bounds = app
        .available_monitors()?
        .iter()
        .find_map(|monitor| {
            let a = monitor.work_area();
            let d = monitor.scale_factor();
            field_bounds(
                &rects,
                Rect {
                    x: a.position.x as f64 / d,
                    y: a.position.y as f64 / d,
                    w: a.size.width as f64 / d,
                    h: a.size.height as f64 / d,
                },
            )
        })
        .context("Form is not within a single display")?;
    let win = app
        .get_webview_window("overlay")
        .context("Overlay unavailable")?;
    for rect in &mut rects {
        rect.x -= bounds.x;
        rect.y -= bounds.y;
    }
    win.set_size(LogicalSize::new(bounds.w, bounds.h))?;
    win.set_position(tauri::LogicalPosition::new(bounds.x, bounds.y))?;
    send(
        app,
        "overlay",
        "field_markers",
        &json!({"rects":rects,"active":payload["active"]}),
    );
    win.show()?;
    retire_overlay(
        app,
        payload["remaining_ms"].as_u64().unwrap_or(4700).min(4700),
    );
    Ok(())
}

fn retire_overlay(app: &AppHandle, ms: u64) {
    let id = OVERLAY_ID.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        if OVERLAY_ID.load(Ordering::SeqCst) == id {
            hide(&app, "overlay")
        }
    });
}
#[cfg(target_os = "macos")]
fn running_bundle() -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let bundle = executable.ancestors().nth(3)?;
    (bundle.extension()? == "app" && executable.ends_with("Contents/MacOS/reflexdesk"))
        .then(|| bundle.to_path_buf())
}

fn arg<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().context("Missing input")
}

pub(crate) fn typed_control_op(rt: &Runtime, label: &str, data: &Value) -> Result<Value> {
    ensure!(label == "console", "Open the console for this control");
    if data.get("findToken").is_some() {
        ensure!(data.get("nonce").is_none(), "Choose one correction.");
        return rt.redirect_find_launch(
            arg(data, "req_id")?, arg(data, "ticket")?, arg(data, "findToken")?, arg(data, "text")?,
        );
    }
    rt.typed_control(
        arg(data, "req_id")?,
        arg(data, "ticket")?,
        data["nonce"].as_str(),
        arg(data, "text")?,
    )
}

async fn fish_voice_target(shell: &Desktop, id: &str, query: &str) -> Result<String> {
    let rt = &shell.rt;
    let prefs = rt.preferences();
    ensure!(
        matches!(prefs.voice, Speech::Fish | Speech::FishRealtime) && shell.voice.current(id),
        "The Fish Audio call has ended"
    );
    ensure!(!query.is_empty(), "Say which Fish voice to switch to");
    let keys = rt.secrets();
    let catalog = if crate::fish::default_voice_request(query) || crate::fish::voice_model_id(query)
    {
        Value::Null
    } else {
        Fish {
            http: &rt.http,
            keys: &keys,
        }
        .voice_library(&prefs)
        .await?
    };
    crate::fish::select_voice(&catalog, query)
}
fn request_fish_voice(app: &AppHandle, id: &Value, text: &Value, item: Option<&str>) {
    let (Some(id), Some(query)) = (
        id.as_str(),
        text.as_str().and_then(crate::fish::voice_request),
    ) else {
        return;
    };
    let (id, query, item, app) = (
        id.to_owned(),
        query.to_owned(),
        item.map(str::to_owned),
        app.clone(),
    );
    tauri::async_runtime::spawn(async move {
        let shell = app.state::<Desktop>();
        let result = async {
            let next = fish_voice_target(&shell, &id, &query).await?;
            shell.change_fish_voice(&app, &id, &next).await
        }
        .await;
        let (message, error) = match result {
            Ok(result) if result["reconnected"] != true => (
                result["answer"]
                    .as_str()
                    .unwrap_or("Voice updated.")
                    .to_owned(),
                false,
            ),
            Ok(_) => return,
            Err(error) => (
                shell.rt.secrets().redactor.display(&error.to_string()),
                true,
            ),
        };
        send(
            &app,
            "widget",
            "notice",
            &json!({"message":message,"error":error}),
        );
        if let Some(item) = item {
            shell.voice.spoken_voice_result(&id, &item, &message).await;
        }
    });
}
impl Desktop {
    async fn change_fish_voice(&self, app: &AppHandle, id: &str, next: &str) -> Result<Value> {
        ensure!(
            next.is_empty() || crate::fish::voice_model_id(next),
            "Choose a valid Fish Audio voice ID"
        );
        let next = next.to_ascii_lowercase();
        let _change = self
            .fish_voice_change
            .try_lock()
            .context("A voice change is already in progress")?;
        let rt = &self.rt;
        let old = rt.preferences();
        ensure!(
            self.voice.current(id) && matches!(old.voice, Speech::Fish | Speech::FishRealtime),
            "The Fish Audio call has ended"
        );
        if old.fish_voice == next {
            return Ok(json!({"answer":"That is already your default Fish voice."}));
        }
        if old.voice == Speech::Fish {
            ensure!(
                rt.lock.state() == "idle",
                "Finish the desktop task before switching voices"
            );
            let receipt = self
                .deliver(
                    app,
                    "widget",
                    "fish_voice_restart",
                    json!({"id":id,"voice":next}),
                )
                .await?;
            return Ok(
                json!({"answer":"Fish Audio reconnected. Voice saved as default.","reconnected":true,"reqId":receipt["reqId"]}),
            );
        }

        let _connection = rt.session()?;
        let keys = rt.secrets();
        self.voice.update_fish_voice(id, &next, &keys).await?;
        let saved = (|| {
            let mut prefs = rt.prefs.write().unwrap();
            let mut updated = prefs.clone();
            updated.fish_voice = next;
            settings::save_prefs(&rt.dir, &updated, &keys)?;
            *prefs = updated;
            Ok::<_, anyhow::Error>(())
        })();
        if let Err(error) = saved {
            if self.voice.current(id) {
                self.voice
                    .update_fish_voice(id, &old.fish_voice, &keys)
                    .await
                    .context(
                        "The voice changed on this call, but could not be saved or restored",
                    )?;
            }
            return Err(error.context("Could not save the selected voice"));
        }
        rt.event("settings", rt.snapshot());
        Ok(json!({"answer":"Fish voice switched and saved as default."}))
    }

    async fn deliver(
        &self,
        app: &AppHandle,
        to: &str,
        kind: &str,
        mut data: Value,
    ) -> Result<Value> {
        let id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.receipts
            .lock()
            .unwrap()
            .insert(id.clone(), (to.to_string(), tx));
        data["reqId"] = json!(&id);
        send(app, to, kind, &data);
        let answer = tokio::time::timeout(Duration::from_secs(45), rx).await;
        self.receipts.lock().unwrap().remove(&id);
        receipt_outcome(answer.ok().and_then(|reply| reply.ok()))?;
        Ok(json!({"acked":true,"reqId":id}))
    }
    async fn handle(&self, app: &AppHandle, label: &str, op: &str, data: Value) -> Result<Value> {
        let rt = &self.rt;
        // Confirm and overlay may read only the theme, never the full snapshot.
        if op == "appearance" && matches!(label, "confirm" | "overlay") {
            return Ok(crate::theme::appearance(&rt.preferences()));
        }
        if label == "confirm" {
            return match op {
                "card" => Ok(json!(rt.card_payload())),
                "take_over_navigation" => {
                    rt.take_over_navigation(arg(&data, "nonce")?)?;
                    Ok(json!({"acked":true}))
                }
                "resume_and_find" => {
                    rt.resume_and_find(arg(&data, "nonce")?, arg(&data, "destination")?)?;
                    Ok(json!({"acked":true}))
                }
                "resume_navigation" => {
                    rt.resume_navigation(arg(&data, "nonce")?)?;
                    Ok(json!({"acked":true}))
                }
                "correct_agent" => {
                    rt.correct_agent(
                        arg(&data, "req_id")?,
                        arg(&data, "nonce")?,
                        arg(&data, "text")?,
                    )?;
                    Ok(json!({"acked":true}))
                }
                "redirect_navigation" => {
                    rt.redirect_navigation(arg(&data, "nonce")?, arg(&data, "destination")?)?;
                    Ok(json!({"acked":true}))
                }
                "review" => {
                    let nonce = arg(&data, "nonce")?;
                    if data["allow"] == true && data.get("windowIndex").is_some() {
                        let index = data["windowIndex"]
                            .as_u64()
                            .and_then(|n| usize::try_from(n).ok())
                            .context("Invalid window choice")?;
                        rt.choose_window(nonce, index)?;
                    } else if data["allow"] == true && data["pauseRoute"] == true {
                        rt.approve_and_pause(nonce)?;
                    } else {
                        rt.respond(nonce, data["allow"] == true)?;
                    }
                    Ok(json!({"acked":true}))
                }
                _ => bail!("Review window only"),
            };
        }
        ensure!(
            matches!(label, "console" | "widget"),
            "This surface has no controls"
        );
        match op {
            "typed_control" => return typed_control_op(rt, label, &data),
            "correct_agent" if label == "widget" => {
                rt.correct_agent(
                    arg(&data, "req_id")?,
                    arg(&data, "nonce")?,
                    arg(&data, "text")?,
                )?;
                return Ok(json!({"acked":true}));
            }
            "smoke_ready" => {
                let path = smoke_file().context("No readiness check was requested")?;
                // Written only after a webview ran its start-up code and
                // completed a round trip, so a blank or crashed view cannot pass.
                let receipt = json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "surface": label,
                    "ready": data["ready"] == true,
                    "missing_icons": data["missing_icons"].as_u64().unwrap_or(u64::MAX),
                    "error": crate::model::short(data["error"].as_str().unwrap_or_default(), 200),
                    "database": settings::data_dir().join("workspace.sqlite").is_file(),
                    "supports": crate::platform::capabilities(),
                    "permissions": rt.device.permissions(),
                    "executor": rt.preferences().executor(),
                    "elapsed_ms": STARTED.elapsed().as_millis() as u64,
                });
                let tmp = tempfile::NamedTempFile::new_in(settings::data_dir())?;
                std::fs::write(tmp.path(), receipt.to_string())?;
                tmp.persist(&path)?;
                if settings::env_flag("HOVER_SMOKE_EXIT") {
                    // Leave at once. An orderly shutdown while windows are still
                    // being created can abort inside the windowing library.
                    let _ = app;
                    std::process::exit(if receipt["ready"] == true { 0 } else { 3 });
                }
                return Ok(json!({"acked":true}));
            }
            "snapshot" => {
                if !rt.device.permissions().monitor {
                    let _ = rt.device.monitor(rt.lock.clone());
                }
                let mut v = rt.snapshot();
                v["app_version"] = json!(env!("CARGO_PKG_VERSION"));
                v["shortcut"] = json!(*self.shortcut.lock().unwrap());
                v["shortcut_fallback"] = json!(self.shortcut_fallback);
                v["widget_width"] = json!(place(app).width.unwrap_or(BAR.0 as u64).clamp(316, 640));
                v["native_glass"] = json!(cfg!(target_os = "macos"));
                v["wayland"] = json!(wayland());
                v["supports"] = json!(crate::platform::capabilities());
                v["isolated_profile"] = json!(settings::isolated_dir().is_some());
                v["smoke"] = json!(smoke_file().is_some());
                #[cfg(target_os = "macos")]
                {
                    v["can_reveal"] = json!(running_bundle().is_some());
                }
                v["voice_active"] = json!(self.voice.busy());
                return Ok(v);
            }
            "move_widget" if label == "widget" => {
                move_widget(
                    app,
                    data["x"].as_f64().context("Missing x")?,
                    data["y"].as_f64().context("Missing y")?,
                    data["done"] == true,
                )?;
            }
            "widget_size" if label == "widget" => {
                {
                    let mut place = self.place.lock().unwrap();
                    if data["reset"] == true {
                        *place = WidgetPlace::default();
                    } else {
                        place.width = Some(
                            data["width"]
                                .as_u64()
                                .context("Missing width")?
                                .clamp(316, 640),
                        );
                    }
                    place.save()?;
                }
                resize_widget(app, "controls", None, None, data["reset"] == true)?;
            }
            "focus_command" if label == "widget" => {
                show(app, "widget", true);
            }
            "resize_widget" if label == "widget" => {
                let height = data["height"].as_u64();
                if height.is_none() || rt.lock.state() == "idle" {
                    resize_widget(
                        app,
                        arg(&data, "view")?,
                        data["width"].as_u64(),
                        height,
                        false,
                    )?;
                }
            }
            "permission" => rt.device.permissions_page(arg(&data, "kind")?)?,
            #[cfg(target_os = "macos")]
            "reveal_app" => {
                // Never accept a filesystem path from a webview.
                let bundle =
                    running_bundle().context("Launch the installed copy of Hover first.")?;
                let status = std::process::Command::new("/usr/bin/open")
                    .arg("-R")
                    .arg(bundle)
                    .status()?;
                ensure!(status.success(), "Could not reveal Hover in Finder.");
            }
            // Both the widget and the session answer can reopen an existing result.
            // Reuse the local decoder without asking an image provider for a new one.
            "open_asset" => {
                let url = arg(&data, "image")?;
                ensure!(
                    [
                        "data:image/png;base64,",
                        "data:image/jpeg;base64,",
                        "data:image/webp;base64,"
                    ]
                    .iter()
                    .any(|prefix| url.starts_with(prefix)),
                    "Choose an image from the conversation"
                );
                ensure!(rt.lock.state() == "idle", "Finish the current task first");
                let control = crate::controls::Control::LoadImage {
                    url: url.into(),
                    prompt: String::new(),
                };
                rt.ui.deliver(&control, &rt.sink).await?;
                show(app, "console", true);
                send(app, "console", "navigate", &json!({"tab":"studio"}));
            }
            "conversation" if matches!(label, "console" | "widget") => {
                return Ok(json!(rt.store.conversation()?))
            }
            "chat_index" if matches!(label, "console" | "widget") => return rt.store.chat_index(),
            "new_chat" | "switch_chat" | "clear_chat" if matches!(label, "console" | "widget") => {
                ensure!(rt.lock.state() == "idle", "Finish the current task first");
                if op == "new_chat" && self.voice.busy() {
                    self.voice.close();
                    send(app, "widget", "voice", &json!({"type":"ended"}));
                    rt.event("voice_state", json!({"active":false}));
                }
                let _guard = rt.edit()?;
                ensure!(rt.lock.state() == "idle", "Finish the current task first");
                match op {
                    "new_chat" => rt.store.switch_chat(None)?,
                    "switch_chat" => rt
                        .store
                        .switch_chat(Some(data["id"].as_i64().context("Choose a saved chat")?))?,
                    _ => rt.store.clear_conversation()?,
                }
                rt.clear_chat();
                let mut index = rt.store.chat_index()?;
                index["action"] = json!(op);
                rt.event("chat_changed", index);
            }
            "open_chat_link" if matches!(label, "console" | "widget") => {
                let raw = arg(&data, "url")?;
                let redactor = rt.secrets().redactor;
                ensure!(
                    raw.len() <= 2048 && (!redactor.secret(raw) || redactor.public_status(raw)),
                    "Remove private values from the link"
                );
                let url = crate::research::public_url(raw)?;
                let device = rt.device.clone();
                tokio::task::spawn_blocking(move || device.open_url(url.as_str())).await??;
            }
            "select_model" if matches!(label, "widget" | "console") => {
                return self.connections.handle(rt, op, data).await;
            }
            "list_models" if label == "widget" && data.get("draft").is_none() => {
                return self.connections.handle(rt, op, data).await;
            }
            "dismiss_intro" if label == "widget" => {
                let _change = rt.edit()?;
                let mut p = rt.preferences();
                if !p.onboarded {
                    p.onboarded = true;
                    self.connections.write(rt, p)?;
                }
            }
            "enable_screen" => {
                let _change = rt.edit()?;
                let mut p = rt.preferences();
                p.screen = data["screen"].as_bool().unwrap_or(true);
                if let Some(px) = data["pixels"].as_bool() {
                    p.pixels = px && p.screen;
                } else if !p.screen {
                    p.pixels = false;
                    p.thumbnails = false;
                }
                self.connections.write(rt, p)?;
            }
            "ack" => {
                let id = arg(&data, "reqId")?;
                let mut waiting = self.receipts.lock().unwrap();
                ensure!(
                    waiting.get(id).is_some_and(|t| t.0 == label),
                    "No matching UI request"
                );
                let (_, tx) = waiting.remove(id).unwrap();
                let _ = tx.send(if data["acked"] == true {
                    Ok(())
                } else {
                    Err(crate::model::short(
                        data["error"].as_str().unwrap_or_default(),
                        300,
                    ))
                });
            }
            "show" => {
                let surface = arg(&data, "surface")?;
                ensure!(matches!(surface, "widget" | "console"), "Invalid surface");
                if surface == "widget" {
                    reveal_widget(app, false);
                } else {
                    show(app, surface, true);
                }
                if surface == "console" && data["tab"].is_string() {
                    send(
                        app,
                        "console",
                        "navigate",
                        &json!({"tab":data["tab"],"panel":data["panel"]}),
                    );
                }
            }
            "hide" => {
                hide(app, label);
            }
            "steer_visual_area" => rt.steer_visual_area(
                arg(&data, "id")?,
                arg(&data, "revision")?,
                arg(&data, "area")?,
            )?,
            "steer_watch" if data.get("revision").is_some() => rt.steer_state(
                arg(&data, "id")?,
                arg(&data, "revision")?,
                arg(&data, "goal")?,
            )?,
            "steer_watch" => {
                let drops_steps = rt.steer_watch(arg(&data, "id")?, arg(&data, "goal")?)?;
                return Ok(json!({"ok":true,"dropsSteps":drops_steps}));
            }
            "pause_desktop" => {
                return Ok(json!({"paused":rt.lock.pause_desktop(rt.lock.desktop_ticket())}));
            }
            "stop" => rt.stop_task(),
            "resume" => {
                ensure!(rt.resume(), "There is no paused run")
            }
            "mode" => {
                let m: Mode = serde_json::from_value(data["mode"].clone())?;
                rt.select_mode(m, data["setup"] == true)?;
                if m.drives_desktop() && !rt.device.permissions().monitor {
                    let _ = rt.device.monitor(rt.lock.clone());
                }
            }
            "steer_route" | "local_voice_route" if label == "console" => {
                ensure!(!self.voice.busy(), "End the voice call first");
                return rt.steer_route(
                    arg(&data, "id")?,
                    arg(&data, "revision")?,
                    arg(&data, "settings")?,
                    arg(&data, "goal")?,
                    op == "local_voice_route",
                );
            }
            "watch_restore_window" if label == "console" => {
                ensure!(!self.voice.busy(), "End the voice call first");
                rt.watch_restore_window(arg(&data, "id")?, arg(&data, "revision")?, arg(&data, "settings")?)?;
            }
            "watch_focus_latest" if label == "console" => {
                ensure!(!self.voice.busy(), "End the voice call first");
                return rt.watch_focus_latest(
                    arg(&data, "id")?, arg(&data, "revision")?, arg(&data, "settings")?,
                    data["change"].as_u64().context("Choose a verified change.")?.try_into()?,
                ).await;
            }
            "watch_location" if label == "console" => {
                ensure!(!self.voice.busy(), "End the voice call first");
                return rt.watch_location(
                    arg(&data, "id")?, arg(&data, "revision")?, arg(&data, "settings")?,
                    data["change"].as_u64().context("Choose a verified change.")?.try_into()?,
                ).await;
            }
            "local_voice_watch" if label == "console" => {
                ensure!(!self.voice.busy(), "End the voice call first");
                return rt.local_voice_watch(
                    arg(&data, "id")?,
                    arg(&data, "revision")?,
                    arg(&data, "settings")?,
                    arg(&data, "goal")?,
                );
            }
            "local_transcribe_cancel" if label == "console" => {
                crate::local_voice::cancel(Uuid::parse_str(arg(&data, "id")?)?);
                return Ok(json!({}));
            }
            "local_transcribe" if label == "console" => {
                ensure!(!self.voice.busy(), "End the voice call first");
                let text = crate::local_voice::record_request(
                    Uuid::parse_str(arg(&data, "id")?)?,
                    arg(&data, "pcm")?,
                    data["follow_up"] == true,
                )
                .await?;
                return Ok(json!(text));
            }
            #[cfg(target_os = "macos")]
            "compare_totals" if label == "console" => {
                ensure!(!self.voice.busy(), "Compare outside a call.");
                return Ok(json!({"message":rt.compare_totals(arg(&data, "goal")?).await}));
            }
            "run" | "local_voice_run" | "local_question" => {
                let req_id = arg(&data, "id")?.to_string();
                let goal = arg(&data, "goal")?;
                ensure!(!crate::engine::total_comparison(goal), "In the local console, type “Compare window totals in <App> and <App>”.");
                let other = if label == "widget" {
                    "console"
                } else {
                    "widget"
                };
                let result = if op != "run" {
                    ensure!(
                        label == "console" && !self.voice.busy(),
                        "Use Local Voice in the console outside a call"
                    );
                    if op == "local_question" {
                        rt.local_question(
                            req_id.clone(),
                            goal,
                            arg(&data, "previous")?,
                            arg(&data, "settings")?,
                        )
                        .await
                    } else if data.get("finish").is_some() {
                        rt.reviewed_finish(req_id.clone(), goal.into(), arg(&data, "finish")?)
                            .await
                    } else {
                        rt.run_local_voice(req_id.clone(), goal.into()).await
                    }
                } else if let Some(query) = crate::fish::voice_request(goal).filter(|_| {
                    matches!(rt.preferences().voice, Speech::Fish | Speech::FishRealtime)
                }) {
                    async {
                        let id = self
                            .voice
                            .ready_id()
                            .context("Start a Fish Audio call to change its voice")?;
                        let next = fish_voice_target(self, &id, query).await?;
                        self.change_fish_voice(app, &id, &next).await
                    }
                    .await
                } else if label == "widget" {
                    rt.run_widget(req_id.clone(), goal.into()).await
                } else {
                    rt.run(req_id.clone(), goal.into(), Origin::Local).await
                };
                let mut v = match result {
                    Ok(value) => value,
                    Err(error) => {
                        let message = rt.secrets().redactor.display(&error.to_string());
                        send(
                            app,
                            other,
                            "run_error",
                            &json!({"req_id":req_id,"message":message}),
                        );
                        return Err(error);
                    }
                };
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("req_id".into(), json!(req_id));
                }
                send(app, other, "result", &v);
                return Ok(v);
            }
            "voice_mute" if label == "console" => {
                send(app, "widget", "voice_mute", &json!({}));
            }
            "voice_interrupt" if label == "console" => {
                send(app, "widget", "voice", &json!({"type":"requested_stop"}));
            }
            "voice_workspace" if label == "console" => {
                let active = data["active"] == true;
                if active {
                    if let Some(widget) = app.get_webview_window("widget") {
                        let was_visible = widget.is_visible().unwrap_or(false);
                        self.voice_workspace_widget
                            .lock()
                            .unwrap()
                            .get_or_insert(was_visible);
                        // The hidden webview still owns the audio transport.
                        // The normal hide helper would end its call.
                        widget.hide()?;
                        dock_control(false);
                    }
                } else {
                    let was_visible = self.voice_workspace_widget.lock().unwrap().take();
                    if was_visible == Some(true) {
                        show(app, "widget", false);
                    }
                }
            }
            "voice_minimize" if label == "console" => {
                let console = app
                    .get_webview_window("console")
                    .context("The Hover console is unavailable")?;
                console.minimize()?;
            }
            "voice_meter" if label == "widget" => {
                if self.voice.current(arg(&data, "id")?)
                    && app
                        .get_webview_window("console")
                        .is_some_and(|w| w.is_visible().unwrap_or(false))
                {
                    let bands = |field: &str| {
                        data[field]
                            .as_array()
                            .filter(|values| values.len() == 20)
                            .map(|values| {
                                values
                                    .iter()
                                    .map(|value| value.as_u64().unwrap_or(0).min(255) as u8)
                                    .collect::<Vec<_>>()
                            })
                    };
                    send(
                        app,
                        "console",
                        "voice_meter",
                        &json!({
                            "id": data["id"],
                            "input": data["input"].as_f64().unwrap_or(0.0).clamp(0., 1.),
                            "output": data["output"].as_f64().unwrap_or(0.0).clamp(0., 1.),
                            "status": crate::model::short(data["status"].as_str().unwrap_or(""), 48),
                            "muted": data["muted"] == true,
                            "mic_bands": bands("mic_bands"),
                            "reply_bands": bands("reply_bands"),
                        }),
                    );
                }
            }
            "voice_transcript" if label == "widget" => {
                if self.voice.current(arg(&data, "id")?)
                    && matches!(rt.preferences().voice, Speech::Fish | Speech::Duplex)
                {
                    let text = rt
                        .secrets()
                        .redactor
                        .display(&crate::model::short(arg(&data, "text")?, 4000));
                    if data["role"] == "user"
                        && data["final"] == true
                        && rt.preferences().voice == Speech::Fish
                    {
                        request_fish_voice(app, &data["id"], &json!(&text), None);
                    }
                    send(
                        app,
                        "console",
                        "voice",
                        &json!({"type":"text","id":data["id"],"role":if data["role"]=="user"{"user"}else{"agent"},"text":text,
                        "segmentId":data["segmentId"].as_str().filter(|s| s.len()<=180),
                        "final":data["final"]!=false}),
                    );
                }
            }
            "voice_toggle" if label == "console" => {
                show(app, "widget", false);
                return self
                    .deliver(
                        app,
                        "widget",
                        "voice_toggle",
                        json!({"want": data["want"].as_str()}),
                    )
                    .await;
            }
            "change_fish_voice" if label == "console" => {
                return self
                    .change_fish_voice(app, arg(&data, "id")?, arg(&data, "voice")?)
                    .await;
            }
            "set_fish_voice" if label == "widget" => {
                let _edit = rt.edit()?;
                let mut prefs = rt.preferences();
                let service: Speech = serde_json::from_value(data["service"].clone())?;
                ensure!(
                    matches!(service, Speech::Fish | Speech::FishRealtime)
                        && prefs.voice == service
                        && data["previous"].as_str() == Some(prefs.fish_voice.as_str()),
                    "Voice settings changed. Try again."
                );
                ensure!(
                    rt.lock.state() == "idle",
                    "Finish the desktop task before switching voices"
                );
                let next = arg(&data, "voice")?;
                ensure!(
                    next.is_empty() || crate::fish::voice_model_id(next),
                    "Choose a valid Fish Audio voice ID"
                );
                prefs.fish_voice = next.to_ascii_lowercase();
                self.connections.write(rt, prefs)?;
            }
            "voice_open" if label == "widget" => {
                let which: Speech = serde_json::from_value(data["service"].clone())?;
                let id = uuid::Uuid::parse_str(arg(&data, "id")?)?;
                let v = self.voice.open_for(rt.clone(), which, id).await?;
                let session_id = v["id"].as_str().unwrap_or_default().to_string();
                rt.event("voice_state", json!({"active":true,"id":v["id"]}));
                // The widget view owns the audio session and produces the meter
                // readings, but it is hidden while the Voice workspace is open,
                // and a hidden view's own timers are throttled to about one a
                // second. Drive its sampling from here for the life of the call.
                // The view ignores ticks that arrive faster than it samples, and
                // the task ends by itself when this session is no longer current.
                let ticker_app = app.clone();
                let ticker_voice = self.voice.clone();
                tauri::async_runtime::spawn(async move {
                    let mut tick = tokio::time::interval(Duration::from_millis(28));
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    let payload = json!({"id": session_id});
                    loop {
                        tick.tick().await;
                        if !ticker_voice.current(&session_id) {
                            break;
                        }
                        send(&ticker_app, "widget", "voice_meter_tick", &payload);
                    }
                });
                return Ok(v);
            }
            #[cfg(target_os = "macos")]
            "direct_permission" if label == "widget" => {
                return self.voice.direct_permission(rt).await;
            }
            #[cfg(target_os = "macos")]
            "direct_start" if label == "widget" => {
                return self.voice.start_direct(rt, arg(&data, "id")?).await;
            }
            #[cfg(target_os = "macos")]
            "direct_pull" if label == "widget" => {
                return self
                    .voice
                    .pull_direct(arg(&data, "id")?, data["muted"] != false);
            }
            "voice_close" if label == "widget" => {
                let id = arg(&data, "id")?;
                if self.voice.close_id(id) {
                    rt.event("voice_state", json!({"active":false,"id":id}));
                }
            }
            "voice_stream" if label == "widget" => {
                return self
                    .voice
                    .duplex_stream(rt.clone(), arg(&data, "id")?)
                    .await;
            }
            "voice_offer" if label == "widget" => {
                return self
                    .voice
                    .answer(rt, arg(&data, "id")?, arg(&data, "sdp")?)
                    .await;
            }
            "voice_input" if label == "widget" => {
                let k = arg(&data, "kind")?;
                let value = arg(&data, "value")?;
                if k == "text" {
                    ensure!(
                        !rt.secrets().redactor.secret(value),
                        "Remove private values"
                    );
                }
                let accepted = self.voice.input(arg(&data, "id")?, k, value)?;
                if k == "audio" {
                    return Ok(json!(accepted));
                }
            }
            "voice_tool" if label == "widget" => {
                ensure!(
                    matches!(rt.preferences().voice, Speech::Fish | Speech::Duplex),
                    "This session owns no browser tools"
                );
                return Ok(self
                    .voice
                    .tool_reply(
                        rt,
                        arg(&data, "id")?,
                        arg(&data, "callId")?,
                        arg(&data, "name")?,
                        data["args"].clone(),
                    )
                    .await);
            }
            _ if label != "console" => bail!("Open the console for this control"),
            "background" | "background_start" | "background_cancel" => {
                let id = if op == "background_cancel" {
                    Some(arg(&data, "id")?)
                } else {
                    None
                };
                return crate::background::handle(rt, op, id);
            }
            "briefing" => return crate::briefing::status(&rt.dir),
            "briefing_enabled" => {
                let enabled = data["enabled"].as_bool().context("Expected enabled flag")?;
                if enabled {
                    rt.preferences().require_network()?;
                }
                return crate::briefing::set_enabled(&rt.dir, enabled);
            }
            "ui_ack" => rt.ui.ack(arg(&data, "reqId")?, data["acked"] == true)?,
            "history" => return Ok(json!(rt.store.history()?)),
            "clear" => rt.store.clear_journal()?,
            "prefs" | "key" | "local_key" | "reload_keys" | "auth_status" | "login"
            | "login_state" | "login_control" | "setup_guide" | "list_models" | "test_provider"
            | "check_hover" => return self.connections.handle(rt, op, data).await,
            "list_voices" => return self.voice.voices(rt).await,
            "list_fish_voices" => {
                let _session = rt.session()?;
                let keys = rt.secrets();
                return Fish {
                    http: &rt.http,
                    keys: &keys,
                }
                .voice_library(&rt.preferences())
                .await;
            }
            "preview_voice" => {
                return self
                    .voice
                    .audition(
                        rt,
                        Uuid::parse_str(arg(&data, "id")?)?,
                        serde_json::from_value(data["service"].clone())?,
                        arg(&data, "preset")?,
                        arg(&data, "locale")?,
                    )
                    .await
            }
            "cancel_preview" => self
                .voice
                .cancel_audition(Uuid::parse_str(arg(&data, "id")?)?),
            "agent_setup" => {
                let _change = rt.edit()?;
                rt.require_keys_ready()?;
                rt.preferences().require_network()?;
                let _g = self
                    .setup
                    .try_lock()
                    .context("Voice setup already running")?;
                let mut p = rt.preferences();
                let k = rt.secrets();
                let agent = Fish {
                    http: &rt.http,
                    keys: &k,
                };
                let id = agent.setup(&p).await?;
                p.agent_id = id;
                self.connections.write(rt, p)?;
            }
            "agent_verify" => {
                let k = rt.secrets();
                let agent = Fish {
                    http: &rt.http,
                    keys: &k,
                };
                let current = rt.preferences();
                let id = data["agent_id"].as_str().unwrap_or(&current.agent_id);
                ensure!(
                    crate::fish::valid_id(id),
                    "Choose a private agent to verify"
                );
                return agent.verify(id).await;
            }
            "research" => {
                return rt
                    .collect(
                        arg(&data, "query")?,
                        arg(&data, "mode")?,
                        data["limit"].as_u64().unwrap_or(5) as usize,
                        data["columns"].as_str().unwrap_or(""),
                        crate::model::Origin::Local,
                    )
                    .await
            }
            "memory" => return rt.memory(data["save"] == true, arg(&data, "query")?).await,
            "workflows" if label == "console" => return Ok(json!(rt.store.workflows()?)),
            "forget" => {
                ensure!(
                    rt.store
                        .remove(data["id"].as_i64().context("Missing memory")?)?,
                    "Memory not found"
                );
            }
            "propose_code" => {
                let p = rt.preferences();
                ensure!(
                    data["provider"] == json!(p.vessel),
                    "The execution model changed. Review again."
                );
                return providers::propose_code(
                    &rt.http,
                    &rt.secrets(),
                    &p,
                    arg(&data, "request")?,
                    arg(&data, "source")?,
                )
                .await;
            }
            "studio" => {
                return providers::studio(
                    &rt.http,
                    &rt.secrets(),
                    arg(&data, "prompt")?,
                    arg(&data, "ratio")?,
                    arg(&data, "size")?,
                    data["reference"].as_str(),
                )
                .await
            }
            "datasets" => return Ok(json!(rt.results.lock().unwrap().recent())),
            "forget_datasets" => return Ok(json!({"through":rt.results.lock().unwrap().clear()})),
            "export" => {
                let dir = dirs::download_dir().context("Downloads unavailable")?;
                let path = match arg(&data, "format")? {
                    "jsonl" => {
                        let bytes = rt.store.read_action_log()?;
                        ensure!(!bytes.is_empty(), "No actions to export yet");
                        research::save_export(&dir, "actions", "jsonl", &bytes)?
                    }
                    "png" => {
                        use base64::{engine::general_purpose::STANDARD, Engine};
                        let src = arg(&data, "data")?
                            .strip_prefix("data:image/png;base64,")
                            .context("Invalid image")?;
                        ensure!(src.len() < 50_000_000, "Image too large");
                        let bytes = STANDARD.decode(src)?;
                        ensure!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "Invalid PNG");
                        research::save_export(&dir, "studio", "png", &bytes)?
                    }
                    kind @ ("patch" | "txt") => {
                        let body = arg(&data, "data")?;
                        ensure!(
                            !body.trim().is_empty()
                                && body.len() <= 150_000
                                && !rt.secrets().redactor.secret(body),
                            "Check your proposed change for secrets"
                        );
                        research::save_export(&dir, "proposal", kind, body.as_bytes())?
                    }
                    other => {
                        let result = rt.results.lock().unwrap().get(arg(&data, "id")?)?;
                        research::export(
                            &dir,
                            result["rows"].as_array().context("Missing data")?,
                            other,
                        )?
                    }
                };
                return Ok(json!({"file":path}));
            }
            "workspace" => {
                ensure!(
                    rt.preferences().workspace,
                    "Enable Workspace in Connections"
                );
                let v = match arg(&data, "kind")? {
                    "mail" => workspace::mail(arg(&data, "query")?).await?,
                    "calendar" => workspace::calendar().await?,
                    "draft" if data["confirmed"] == true => {
                        workspace::draft(arg(&data, "id")?, arg(&data, "body")?).await?
                    }
                    _ => bail!("Choose a read or a reviewed reply draft"),
                };
                return Ok(v);
            }
            "client_command" => {
                let exe = std::env::current_exe()?
                    .to_str()
                    .context("Invalid application location")?
                    .to_string();
                return Ok(json!({"command":exe,"args":["mcp"]}));
            }
            "phone" if label == "console" => {
                let mut phone = self.phone.lock().await;
                if phone.as_ref().is_some_and(|s| !s.active()) {
                    phone.take();
                }
                match data["action"].as_str() {
                    Some("start") if phone.is_none() => {
                        *phone = Some(crate::phone::start(rt.clone()).await?)
                    }
                    Some("stop") => {
                        phone.take();
                    }
                    Some("status" | "show") => (),
                    _ => bail!("Refresh phone status and try again"),
                }
                return Ok(phone
                    .as_ref()
                    .map(|s| s.status(data["action"] == "show"))
                    .unwrap_or(json!({"active":false})));
            }
            "bridge" => {
                let mut link = self.link.lock().await;
                if data["enabled"] == true {
                    let access = if let Some(v) = data.get("access") {
                        serde_json::from_value::<crate::mcp::Access>(v.clone())?
                    } else {
                        Default::default()
                    };
                    if link.as_ref().is_none_or(|s| s.access != access) {
                        if access.research {
                            rt.preferences().require_network()?;
                            rt.secrets().need("firecrawl")?;
                        }
                        link.take();
                        *link = Some(bridge::start_with(rt.clone(), access).await?);
                    }
                }
                if data["enabled"] == false {
                    link.take();
                }
                return Ok(if let Some(s) = link.as_ref() {
                    json!({"active":true,"access":s.access,"port":s.port,"pair":format!("{}:{}",s.port,s.guard)})
                } else {
                    json!({"active":false})
                });
            }
            "quit" => {
                rt.stop();
                self.voice.close();
                self.phone.lock().await.take();
                self.link.lock().await.take();
                app.exit(0);
            }
            _ => bail!("Unknown control"),
        }
        Ok(json!({"ok":true}))
    }
}
#[tauri::command]
async fn control(
    window: WebviewWindow,
    state: tauri::State<'_, Desktop>,
    op: String,
    data: Value,
) -> std::result::Result<Value, String> {
    // External store pages have no command API, even if a compromised
    // document manages to issue an IPC request.
    if !matches!(window.label(), "widget" | "confirm" | "console" | "overlay") {
        return Err("This window has no local controls".into());
    }
    let _session = match op.as_str() {
        "research" | "studio" | "propose_code" | "memory" | "workspace" | "agent_verify" => {
            let session = state.rt.session().map_err(|e| e.to_string())?;
            if matches!(op.as_str(), "studio" | "workspace" | "agent_verify") {
                state
                    .rt
                    .preferences()
                    .require_network()
                    .map_err(|e| e.to_string())?;
            }
            Some(session)
        }
        _ => None,
    };
    let task = state.handle(window.app_handle(), window.label(), &op, data);
    let result = if matches!(
        op.as_str(),
        "research"
            | "studio"
            | "propose_code"
            | "test_provider"
            | "check_hover"
            | "memory"
            | "list_models"
            | "list_voices"
            | "list_fish_voices"
            | "login"
            | "auth_status"
            | "agent_verify"
    ) {
        state.rt.interruptible(task).await
    } else {
        task.await
    };
    result.map_err(|e| state.rt.secrets().redactor.display(&e.to_string()))
}

fn internal(u: &tauri::Url) -> bool {
    matches!(
        (u.scheme(), u.host_str()),
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
    ) && u.port().is_none()
}
fn windows(app: &AppHandle) -> Result<()> {
    let protect_capture = !settings::env_flag("HOVER_ALLOW_CAPTURE");
    let main = WebviewWindowBuilder::new(app, "console", WebviewUrl::App("index.html".into()))
        .title("Hover")
        .inner_size(1220., 806.)
        .min_inner_size(940., 660.)
        .center()
        .on_navigation(internal)
        .visible(false)
        .background_color(tauri::webview::Color(249, 251, 254, 255))
        .build()?;
    if protect_capture {
        let _ = main.set_content_protected(true);
    }
    floating_window(app, "widget", BAR.0, BAR.1, protect_capture)?;
    create_overlay_window(app, protect_capture)?;
    create_review_window(app, protect_capture)?;
    Ok(())
}

pub fn create_overlay_window(app: &AppHandle, protect_capture: bool) -> Result<WebviewWindow> {
    let win = floating_window(app, "overlay", 100., 82., protect_capture)?;
    // GTK aborts when a window that has never been shown is made click-through.
    if OVERLAY && crate::platform::capabilities().desktop_control {
        win.set_ignore_cursor_events(true)?;
    }
    Ok(win)
}

pub fn create_review_window(app: &AppHandle, protect_capture: bool) -> Result<WebviewWindow> {
    floating_window(app, "confirm", 424., 226., protect_capture)
}

fn floating_window(
    app: &AppHandle,
    id: &'static str,
    w: f64,
    h: f64,
    protect_capture: bool,
) -> Result<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(
        app,
        id,
        WebviewUrl::App(format!("index.html?surface={id}").into()),
    )
    .title(format!("Hover {id}"))
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .resizable(id == "widget" && wayland())
    .skip_taskbar(true)
    .always_on_top(true)
    .visible_on_all_workspaces(true)
    .focusable(id != "overlay")
    .focused(false)
    .visible(false)
    .inner_size(w, h)
    .content_protected(protect_capture)
    .on_navigation(internal)
    .on_permission_request(move |view, kind| {
        if id == "widget-probe" {
            return PermissionResponse::Deny;
        }
        let local = view.url().ok().as_ref().is_some_and(internal);
        if view.label() == "widget"
            && local
            && matches!(kind, PermissionKind::Microphone | PermissionKind::Autoplay)
        {
            PermissionResponse::Allow
        } else {
            PermissionResponse::Default
        }
    });
    if id == "widget-probe" {
        return Ok(builder
            .incognito(true)
            .disable_drag_drop_handler()
            .initialization_script(include_str!("shell/widget_probe.js"))
            .build()?);
    }
    #[cfg(target_os = "macos")]
    let builder = {
        let builder = builder.accept_first_mouse(true);
        // The widget owns the live call. WebKit may suspend its input
        // clock when another window covers it. Only keep this webview
        // awake. Explicit hide, stop and close still end the call.
        if id == "widget" {
            builder
                .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
        } else {
            builder
        }
    };
    Ok(builder.build()?)
}

fn report_startup_error(error: &anyhow::Error, mut log: impl std::io::Write) -> &'static str {
    let hint = if error.is::<rusqlite::Error>() {
        "The workspace database is unavailable. Check profile access and free disk space, then retry."
    } else {
        "Check profile settings and folder access, then restart Hover."
    };
    let _ = writeln!(log, "Hover could not start. {hint}");
    hint
}

fn startup(app: &AppHandle) -> Result<()> {
    let dir = settings::data_dir();
    let vault = settings::use_vault();
    let (mut prefs, keys, pending_keys) =
        settings::load_prefs_and_keys_within(dir.clone(), vault, Duration::from_millis(1500));
    if prefs.agent_id.is_empty() {
        prefs.agent_id = keys.agent.clone();
    }
    let device = Arc::new(Native);
    let h = app.clone();
    let initial_prefs = prefs.clone();
    let rt = Arc::new(Runtime::new(
        dir,
        device.clone(),
        keys,
        prefs,
        Arc::new(Network),
        Arc::new(move |kind, payload| display_event(&h, kind, payload)),
    )?);
    if let Some(rx) = pending_keys {
        rt.set_keychain_wait(true);
        let initial_rev = rt.keys_rev();
        let wait_rt = rt.clone();
        tauri::async_runtime::spawn(async move {
            let loaded = tokio::task::spawn_blocking(move || rx.recv()).await;
            match loaded {
                Ok(Ok((loaded_prefs, loaded_keys))) => {
                    wait_rt
                        .complete_keychain_load(
                            loaded_prefs,
                            loaded_keys,
                            initial_rev,
                            &initial_prefs,
                        )
                        .await;
                }
                _ => {
                    wait_rt.set_keychain_wait(false);
                    wait_rt.event("settings", wait_rt.snapshot());
                }
            }
        });
    }
    rt.attach_catalog(app.clone());
    let voice = Voice::default();
    let mut hotkey = String::new();
    // Option+Space is free on a stock Mac. On Windows Alt+Space is the system
    // window menu and registering it would take that away from every app.
    let defaults: &[&str] = if cfg!(target_os = "macos") {
        &["Alt+Space", "Alt+Shift+Space"]
    } else {
        &["Ctrl+Alt+Space", "Alt+Shift+Space"]
    };
    let chosen = std::env::var("HOVER_SHORTCUT")
        .ok()
        .filter(|v| !v.trim().is_empty() && v.len() <= 40);
    if !wayland() {
        for key in chosen
            .iter()
            .map(String::as_str)
            .chain(defaults.iter().copied())
        {
            if app
                .global_shortcut()
                .on_shortcut(key, |h, _, event| {
                    if event.state == ShortcutState::Pressed {
                        toggle(h);
                    }
                })
                .is_ok()
            {
                hotkey = key.into();
                break;
            }
        }
    }
    let shortcut_fallback = !wayland() && chosen.is_none() && hotkey != defaults[0];
    app.manage(Desktop {
        shown_card: Default::default(),
        route_console: Default::default(),
        place: Mutex::new(WidgetPlace::load()),
        rt: rt.clone(),
        connections: Connections::new(vault),
        voice: voice.clone(),
        link: Default::default(),
        phone: Default::default(),
        receipts: Default::default(),
        shortcut: Mutex::new(hotkey),
        shortcut_fallback,
        setup: Default::default(),
        fish_voice_change: Default::default(),
        voice_workspace_widget: Default::default(),
    });
    // Apply the interactive default before any webview reads its first snapshot.
    if std::env::var_os("REFLEXDESK_START_DRY_RUN").is_none() {
        *rt.mode.lock().unwrap() = rt.preferences().control_mode;
    }
    windows(app)?;
    window_theme(app, &crate::theme::appearance(&rt.preferences()));
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn rd_track_widget(window: *mut std::ffi::c_void);
            fn rd_track_overlay(window: *mut std::ffi::c_void);
        }
        let widget = app
            .get_webview_window("widget")
            .context("Controls unavailable")?;
        unsafe { rd_track_widget(widget.ns_window()?) };
        if let Some(overlay) = app.get_webview_window("overlay") {
            if let Ok(ns) = overlay.ns_window() {
                unsafe { rd_track_overlay(ns) };
            }
        }
    }
    if !rt.keychain_waiting()
        && rt.preferences().voice == Speech::Fish
        && !rt.preferences().local_only
        && rt.secrets().present("fish")
        && rt.preferences().agent_id.is_empty()
    {
        let other = rt.clone();
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let state = app.state::<Desktop>();
            let _g = state.setup.lock().await;
            let before = other.preferences();
            if before.local_only || before.voice != Speech::Fish {
                return;
            }
            let keys = other.secrets();
            let agent = Fish {
                http: &other.http,
                keys: &keys,
            };
            let voice = other.preferences().fish_voice;
            let voice = if voice.is_empty() {
                keys.voice.as_str()
            } else {
                &voice
            };
            if let Ok(Some(id)) = agent.existing(voice).await {
                let Ok(_change) = other.edit() else { return };
                let mut p = other.prefs.write().unwrap();
                if *p != before || other.secrets().need("fish").ok() != keys.need("fish").ok() {
                    return;
                }
                if p.agent_id.is_empty() && !state.voice.busy() {
                    p.agent_id = id;
                    drop(p);
                    other.event("settings", other.snapshot());
                }
            }
        });
    }
    let handle = app.clone();
    let watch_rt = rt.clone();
    std::thread::spawn(move || {
        let rt = watch_rt;
        let _ = device.monitor(rt.lock.clone());
        display_event(&handle, "settings", rt.snapshot());
        let mut previous = "";
        let mut stopped = 0;
        let mut seq = rt.lock.sequence();
        let mut last_reconcile = std::time::Instant::now();
        #[cfg(target_os = "macos")]
        let mut was_widget_active = true;
        let mut permissions = device.permissions();
        let mut palette = crate::theme::omarchy_stamp(rt.preferences().theme);
        loop {
            let epoch = rt.lock.emergencies();
            if epoch != stopped {
                stopped = epoch;
                voice.close();
                rt.stop();
            }
            let state = rt.lock.state();
            if state != previous {
                display_event(&handle, "state", json!({"state":state}));
                previous = state;
            }
            if last_reconcile.elapsed() >= Duration::from_millis(1600) {
                last_reconcile = std::time::Instant::now();
                // A background LaunchServices start may never deliver a blur.
                // Reconcile only the empty command bar. The view keeps drafts,
                // active tasks and hovered controls in place.
                #[cfg(target_os = "macos")]
                if let Some(w) = handle.get_webview_window("widget") {
                    if w.is_visible().unwrap_or(false)
                        && w.inner_size()
                            .ok()
                            .zip(w.scale_factor().ok())
                            .is_some_and(|(size, k)| size.to_logical::<f64>(k).height == BAR.1)
                    {
                        extern "C" {
                            fn rd_widget_active(window: *mut std::ffi::c_void) -> bool;
                        }
                        let active = w
                            .ns_window()
                            .is_ok_and(|win| unsafe { rd_widget_active(win) });
                        if !active && was_widget_active {
                            send(&handle, "widget", "widget_blur", &json!({}));
                        }
                        was_widget_active = active;
                    } else {
                        was_widget_active = true;
                    }
                }
                let mut next = device.permissions();
                if !next.monitor {
                    let _ = device.monitor(rt.lock.clone());
                    next = device.permissions();
                }
                let stamp = crate::theme::omarchy_stamp(rt.preferences().theme);
                if next != permissions || stamp != palette {
                    permissions = next;
                    palette = stamp;
                    display_event(&handle, "settings", rt.snapshot());
                }
            }
            let wait = Duration::from_millis(1600)
                .saturating_sub(last_reconcile.elapsed())
                .max(Duration::from_millis(50));
            seq = rt.lock.wait_change(seq, wait);
        }
    });
    if !rt.keychain_waiting() && !rt.preferences().local_only {
        let warm_rt = rt.clone();
        tauri::async_runtime::spawn(async move {
            let prefs = warm_rt.preferences();
            let keys = warm_rt.secrets();
            if prefs.local_only {
                return;
            }
            // Pre-warm DNS + TLS/HTTP2 pools to Google Decision/Gemini and Firecrawl
            // so the first user command avoids a cold 150-400ms handshake.
            let mut targets: Vec<&str> = Vec::new();
            if keys.present("google") {
                targets.push("https://generativelanguage.googleapis.com/");
            }
            if keys.present("firecrawl") {
                targets.push("https://api.firecrawl.dev/");
            }
            if keys.present("fish") {
                targets.push("https://api.fish.audio/");
            }
            let _ = futures_util::future::join_all(targets.into_iter().map(|url| {
                let http = warm_rt.http.clone();
                async move {
                    let _ = http.head(url).timeout(Duration::from_secs(4)).send().await;
                }
            }))
            .await;
        });
    }
    use tauri::{
        menu::{Menu, MenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    };
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let console = item("console", "Open console")?;
    let widget = item("widget", "Show controls")?;
    let reset_place = item("reset_place", "Reset bar position")?;
    let halt = item("stop", "Stop current task")?;
    let quit = item("quit", "Quit Hover")?;
    let menu = Menu::with_items(app, &[&console, &widget, &reset_place, &halt, &quit])?;
    if let Some(icon) = app.default_window_icon() {
        TrayIconBuilder::new()
            .icon(icon.clone())
            .tooltip("Hover")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|tray, event| {
                if matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                ) {
                    // A second click on the active bar returns its cursor to
                    // the tile. From history or a result it always restores typing.
                    let app = tray.app_handle();
                    let bar = app.get_webview_window("widget").is_some_and(|w| {
                        w.inner_size()
                            .ok()
                            .zip(w.scale_factor().ok())
                            .is_some_and(|(size, k)| size.to_logical::<f64>(k).height == BAR.1)
                    });
                    if bar {
                        toggle_tile(app)
                    } else {
                        reveal_widget(app, true)
                    }
                }
            })
            .on_menu_event(|app, e| match e.id.as_ref() {
                "console" => show(app, "console", true),
                "widget" => reveal_widget(app, true),
                "reset_place" => {
                    if let Some(state) = app.try_state::<Desktop>() {
                        let mut p = state.place.lock().unwrap();
                        *p = WidgetPlace::default();
                        let saved = *p;
                        drop(p);
                        tauri::async_runtime::spawn_blocking(move || {
                            let _ = saved.save();
                        });
                        state.rt.event("settings", state.rt.snapshot());
                    }
                    reveal_widget(app, false);
                }
                "stop" => {
                    let state = app.state::<Desktop>();
                    state.rt.stop();
                    state.voice.close();
                }
                "quit" => app.exit(0),
                _ => {}
            })
            .build(app)?;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--console")
    {
        show(app, "console", true);
    } else {
        reveal_widget(app, false);
    }
    Ok(())
}
static STARTED: std::sync::LazyLock<std::time::Instant> =
    std::sync::LazyLock::new(std::time::Instant::now);
/// A readiness receipt for automated launch checks. Honored only for an
/// isolated profile, so it can never write into the default one.
fn smoke_file() -> Option<std::path::PathBuf> {
    settings::isolated_dir()?;
    std::env::var_os("HOVER_SMOKE_FILE")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
}
/// One running copy per isolated data folder. The handle lives for the process.
fn profile_lock(dir: &std::path::Path) -> Result<()> {
    static LOCKS: Mutex<Vec<std::fs::File>> = Mutex::new(Vec::new());
    settings::private_dir(dir)?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("instance.lock"))?;
    file.try_lock()
        .map_err(|_| anyhow::anyhow!("Another copy of Hover is already using this data folder"))?;
    LOCKS.lock().unwrap().push(file);
    Ok(())
}
fn app_context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}

pub fn run() {
    let _ = *STARTED;
    if std::env::var_os("HOVER_SMOKE_VISION").is_some() {
        #[cfg(target_os = "macos")]
        if vision_probe::run().is_ok() {
            return;
        }
        std::process::exit(3);
    }
    if std::env::var_os("HOVER_SMOKE_WIDGET").is_some() {
        if widget_probe::run().is_err() {
            std::process::exit(3);
        }
        return;
    }
    // The single-instance plugin is keyed by application identifier, so it
    // would hand an isolated profile's launch to the running default copy.
    // An isolated profile takes a lock inside its own folder instead.
    let mut builder = tauri::Builder::default();
    if let Some(dir) = settings::isolated_dir() {
        if let Err(error) = profile_lock(&dir) {
            eprintln!("{error}");
            std::process::exit(2);
        }
    } else {
        builder = builder.plugin(tauri_plugin_single_instance::init(
            |app, args, _| match args.get(1).map(String::as_str) {
                Some("--toggle") => toggle(app),
                Some("--console") => show(app, "console", true),
                _ => reveal_widget(app, false),
            },
        ));
    }
    if !wayland() {
        builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }
    let app = builder
        .invoke_handler(tauri::generate_handler![control])
        .setup(|app| {
            // Tauri panics on a returned setup error. Never run a partially initialized desktop
            // or print the error chain, which can include private profile paths.
            if let Err(error) = startup(app.handle()) {
                let _hint = report_startup_error(&error, std::io::stderr());
                #[cfg(target_os = "macos")]
                if settings::isolated_dir().is_none() {
                    extern "C" {
                        fn rd_startup_alert(message: *const u8, length: usize);
                    }
                    // The alert consumes this static UTF-8 hint synchronously on the main thread.
                    unsafe { rd_startup_alert(_hint.as_ptr(), _hint.len()) };
                }
                std::process::exit(1);
            }
            Ok(())
        })
        .on_window_event(|win, e| {
            if let WindowEvent::Focused(active) = e {
                if win.label() == "widget" {
                    send(
                        win.app_handle(),
                        "widget",
                        if *active { "widget_key" } else { "widget_blur" },
                        &json!({}),
                    );
                }
            }
            if win.label().starts_with("catalog-") {
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let state = win.state::<Desktop>();
                // The Voice workspace hides the widget, which owns the call.
                // Closing the Console must not leave a live call with every
                // window hidden: bring the widget and its controls back.
                if win.label() == "console"
                    && state
                        .voice_workspace_widget
                        .lock()
                        .unwrap()
                        .take()
                        .is_some()
                {
                    show(win.app_handle(), "widget", false);
                    send(
                        win.app_handle(),
                        "console",
                        "voice_workspace_closed",
                        &json!({}),
                    );
                }
                if win.label() == "confirm" || win.label() == "widget" {
                    state.rt.stop();
                    state.voice.close();
                }
                let _ = win.hide();
            }
        })
        .build(app_context())
        .expect("Failed to start desktop");
    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            if app
                .try_state::<Desktop>()
                .is_some_and(|state| state.voice_workspace_widget.lock().unwrap().is_some())
            {
                show(app, "console", true);
            } else {
                // Opening Hover again always brings the bar back, as a second
                // launch does on Windows. It never hides a bar already open.
                reveal_widget(app, false);
            }
        }
        tauri::RunEvent::Exit => {
            if let Some(s) = app.try_state::<Desktop>() {
                s.rt.lock.stop();
                s.voice.close();
                if let Ok(mut link) = s.link.try_lock() {
                    link.take();
                }
            }
        }
        _ => {}
    });
}
#[cfg(test)]
mod profile_tests {
    #[test]
    fn startup_errors_keep_profile_details_private() {
        let path = "/tmp/hover-private-7f92/workspace.sqlite";
        let database = anyhow::Error::new(rusqlite::Error::InvalidPath(path.into()))
            .context(format!("opening profile at {path}"));
        let other = anyhow::anyhow!("invalid settings at {path}");
        for error in [database, other] {
            let mut log = Vec::new();
            let hint = super::report_startup_error(&error, &mut log);
            assert_eq!(
                hint.contains("workspace database"),
                error.is::<rusqlite::Error>()
            );
            assert!(!hint.contains("hover-private-7f92"));
            assert_eq!(log, format!("Hover could not start. {hint}\n").as_bytes());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn field_markers_stay_inside_one_display() {
        use super::{field_bounds, Rect};
        let area = Rect {
            x: -1440.,
            y: 30.,
            w: 1440.,
            h: 870.,
        };
        let first = Rect {
            x: -900.5,
            y: 80.,
            w: 200.,
            h: 20.,
        };
        let last = Rect {
            x: -300.,
            y: 200.25,
            w: 250.,
            h: 22.,
        };
        assert_eq!(
            field_bounds(&[first, last], area),
            Some(Rect {
                x: -901.,
                y: 80.,
                w: 851.,
                h: 143.
            })
        );
        for x in [-1500., -100., f64::NAN] {
            assert!(field_bounds(&[first, Rect { x, ..last }], area).is_none());
        }
        assert!(field_bounds(&[first; 9], area).is_none());
        assert!(field_bounds(&[], area).is_none());
    }

    #[test]
    fn a_late_dismiss_leaves_a_newer_card_up() {
        use super::dismiss_card;
        let mut shown = Some("second".to_owned());
        assert!(!dismiss_card(&mut shown, Some("first")));
        assert_eq!(shown.as_deref(), Some("second"));
        assert!(dismiss_card(&mut shown, Some("second")));
        assert!(!dismiss_card(&mut shown, Some("second")));
        shown = Some("third".to_owned());
        assert!(dismiss_card(&mut shown, None), "Stop hides any card");
        assert!(!dismiss_card(&mut shown, Some("third")));
    }

    #[test]
    fn a_failed_control_reports_its_own_reason() {
        let outcome = |answer| super::receipt_outcome(answer).map_err(|e| e.to_string());
        assert_eq!(outcome(Some(Ok(()))), Ok(()));
        let reason = "No microphone was found. Connect one, then start voice again.";
        assert_eq!(outcome(Some(Err(reason.into()))), Err(reason.to_owned()));
        assert!(outcome(Some(Err(String::new())))
            .unwrap_err()
            .contains("Try again"));
        assert!(outcome(None).unwrap_err().contains("permission prompt"));
    }

    #[test]
    fn one_copy_per_isolated_data_folder() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        assert!(super::profile_lock(first.path()).is_ok());
        assert!(super::profile_lock(first.path()).is_err());
        assert!(super::profile_lock(second.path()).is_ok());
    }

    #[test]
    fn controls_height_expands_only_on_wayland() {
        assert_eq!(
            super::widget_height("controls", 232., Some(480), true),
            480.
        );
        assert_eq!(
            super::widget_height("controls", 232., Some(900), true),
            520.
        );
        assert_eq!(
            super::widget_height("controls", 232., Some(100), true),
            232.
        );
        assert_eq!(super::widget_height("controls", 232., None, true), 232.);
        assert_eq!(
            super::widget_height("controls", 232., Some(480), false),
            232.
        );
        assert_eq!(super::widget_height("compose", 52., Some(120), false), 120.);
        assert_eq!(
            super::widget_height("expanded", 368., Some(480), true),
            368.
        );
    }
}
