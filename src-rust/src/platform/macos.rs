use super::*;
use crate::guard::{incognito_shield_enabled, private_frame, private_window};
use anyhow::{bail, Context};
use serde::de::DeserializeOwned;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::{Condvar, LazyLock, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

extern "C" {
    fn rd_prepare_field(
        pid: i32,
        wid: u32,
        owner: *const c_char,
        address: *const c_char,
        label: *const c_char,
        anchor: *const c_char,
    ) -> *mut c_void;
    fn rd_release_field(handle: *mut c_void);
    fn rd_verify_field(handle: *mut c_void, expected: *const c_char) -> bool;
    fn rd_fill_field(
        handle: *mut c_void,
        value: *const c_char,
        live: extern "C" fn(*const c_void) -> bool,
        context: *const c_void,
        attempted: *mut bool,
    ) -> bool;
    fn rd_release_capture();
    fn rd_launch_info(expected_browser: u32) -> *mut c_char;
    fn rd_browser_page(read_links: bool, display: u32) -> *mut c_char;
    fn rd_chrome_close_target(
        pid: i32,
        wid: u32,
        name: *const c_char,
        button: *mut *mut std::ffi::c_void,
    ) -> *mut c_char;
    fn rd_finish_chrome_close(button: *mut std::ffi::c_void, pid: i32, press: bool) -> bool;
    fn rd_browser_tab_strip(pid: i32, wid: u32) -> *mut c_char;
    fn rd_browser_tab_strip_info(pid: i32, wid: u32) -> *mut c_char;
    fn rd_activate_window(pid: i32, wid: u32) -> bool;
    fn rd_select_browser_tab(pid: i32, wid: u32, tab: u64) -> bool;
    fn rd_close_browser_tab_button(pid: i32, wid: u32, tab: u64) -> i32;
    fn rd_move_browser_tab(pid: i32, wid: u32, tab: u64, to_index: u32) -> bool;
    fn rd_detach_browser_tab(pid: i32, wid: u32, tab: u64) -> bool;
    fn rd_restore_browser_source(pid: i32, wid: u32, document: *const c_char) -> bool;
    fn rd_open_browser_tab(pid: i32, wid: u32, url: *const c_char) -> bool;
    fn rd_select_browser_tab_for_close(pid: i32, wid: u32, tab: u64) -> bool;
    fn rd_verify_selected_browser_tab(pid: i32, wid: u32, tab: u64) -> bool;
    fn rd_textedit_stopped() -> bool;
    fn rd_prepare_button_vision();
    fn rd_point_visible(pid: i32, wid: u32, x: f64, y: f64, w: f64, h: f64) -> bool;
    fn rd_visual_sample(
        pid: i32,
        wid: u32,
        app: *const c_char,
        title: *const c_char,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        rgb: *mut u8,
        len: usize,
        words: *mut *mut c_char,
        mode: u8,
    ) -> bool;
    fn rd_gesture_target(
        pid: i32,
        role: *const c_char,
        label: *const c_char,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        finder_history: bool,
    ) -> bool;
    fn rd_check_dialog(pid: i32, wid: u32, app: *const c_char, modal: *mut bool) -> bool;
    fn rd_selected_text(pid: i32, wid: u32, app: *const c_char) -> *mut c_char;
    fn rd_top() -> *mut c_char;
    fn rd_top_on(display: u32) -> *mut c_char;
    fn rd_displays(list_windows: bool) -> *mut c_char;
    fn rd_place_launch(pid: i32, wid: u32, display: u32, document: *const c_char) -> bool;
    fn rd_browser_executable(bundle: *const c_char) -> *mut c_char;
    fn rd_region() -> *mut c_char;
    fn rd_free(ptr: *mut c_char);
    fn rd_permissions() -> i32;
    fn rd_drive_ready() -> bool;
    fn rd_listening() -> bool;
    fn rd_request(kind: i32);
    fn rd_listen(handler: extern "C" fn(bool));
    fn rd_on_move(handler: extern "C" fn(f64, f64));
    fn rd_focus(pid: i32, wid: u32) -> bool;
    fn rd_grok_prompt(pid: i32, chars: *const u16, count: i32, insert: bool) -> i32;
    fn rd_mark_focus(pid: i32);
    fn rd_text_focus(pid: i32, x: f64, y: f64) -> bool;
    fn rd_key_ready(pid: i32, wid: u32) -> i32;
    fn rd_hit(pid: i32, wid: u32, x: f64, y: f64) -> i32;
    fn rd_post_info(pid: i32) -> *mut c_char;
    fn rd_window_private(pid: i32, x: f64, y: f64, w: f64, h: f64) -> i32;
    fn rd_click_ax(pid: i32, x: f64, y: f64, w: f64, h: f64, recovering: bool) -> *mut c_char;
    fn rd_total_ax(pid: i32, x: f64, y: f64, w: f64, h: f64) -> *mut c_char;
    fn rd_icon_ax(pid: i32, x: f64, y: f64, w: f64, h: f64) -> *mut c_char;
    fn rd_ax(
        pid: i32,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        expected: *const c_char,
        monitor: bool,
        picked: bool,
    ) -> *mut c_char;
    fn rd_capture(
        pid: i32,
        wid: u32,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        ocr: bool,
        need_jpeg: bool,
    ) -> *mut c_char;
    fn rd_mouse(kind: i32, x: f64, y: f64, count: i32) -> bool;
    fn rd_key(code: i32, command: bool, value: *const u16, length: i32) -> bool;
    fn rd_key_mods(code: i32, mods: u32, value: *const u16, length: i32) -> bool;
    fn rd_open_url(url: *const c_char, app: *const c_char, background: bool) -> i32;
    fn rd_open_app(app: *const c_char) -> bool;
    fn rd_hide_app(app: *const c_char) -> bool;
    fn rd_set_volume(mode: i32, value: i32) -> i32;
    fn rd_window_action(
        pid: i32,
        wid: u32,
        action: i32,
        target_display: u32,
        live: extern "C" fn(*const c_void) -> bool,
        context: *const c_void,
    ) -> bool;
}
fn decode<T: DeserializeOwned>(raw: *mut c_char) -> Option<T> {
    if raw.is_null() {
        return None;
    }
    unsafe {
        let result = serde_json::from_slice(CStr::from_ptr(raw).to_bytes()).ok();
        rd_free(raw);
        result
    }
}
#[cfg(feature = "desktop")]
pub(crate) fn synthetic_vision() -> Option<(
    Vec<Target>, bool, Vec<Vec<(Target, Option<Rect>)>>, Vec<(Target, Option<Rect>)>, [bool; 8],
)> {
    extern "C" {
        fn rd_self_vision_probe() -> *mut c_char;
    }
    decode(unsafe { rd_self_vision_probe() })
}

static MONITOR: OnceLock<Arc<Interlock>> = OnceLock::new();
static LISTENER_STATE: LazyLock<(Mutex<bool>, Condvar)> =
    LazyLock::new(|| (Mutex::new(false), Condvar::new()));
static PERMS_CACHE: Mutex<Option<(Instant, Permissions)>> = Mutex::new(None);
static SCAN: Mutex<()> = Mutex::new(());
static CACHED_REGION: LazyLock<String> = LazyLock::new(|| {
    let [code] = decode::<[String; 1]>(unsafe { rd_region() }).unwrap_or_default();
    code
});
fn invalidate_perms_cache() {
    if let Ok(mut g) = PERMS_CACHE.lock() {
        *g = None;
    }
}
extern "C" fn moved(dx: f64, dy: f64) {
    if let Some(lock) = MONITOR.get() {
        lock.pointer(dx, dy)
    }
}
extern "C" fn physical(escape: bool) {
    if let Some(lock) = MONITOR.get() {
        lock.event(escape)
    }
}
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Tree {
    bounds: Rect,
    title: String,
    document: Option<Rect>,
    x_page: XPage,
    page_digest: String,
    document_text: Vec<usize>,
    values: Vec<String>,
    blank_textedit: bool,
    inexact_text_area: bool,
    targets: Vec<Target>,
    spans: Vec<Span>,
    secure: bool,
    changed: bool,
    partial: bool,
    /// Everything was read, but only the first controls can be chosen.
    many_controls: bool,
    /// The application did not answer, so nothing is known about its fields.
    unread: bool,
    root_busy: bool,
    application_as_window: bool,
    scene_signals: Vec<Target>,
    icon_evidence: Vec<Target>,
}
impl Tree {
    /// A failed read is never a complete, empty window without a password field.
    fn read(reply: Option<&[u8]>) -> Self {
        let Some(json) = reply else {
            return Self::default();
        };
        serde_json::from_slice(json).unwrap_or_else(|_| Self {
            unread: true,
            partial: true,
            ..Default::default()
        })
    }
    const CAPPED: &'static str = " (partial) (many controls)";
    /// "(partial)" keeps target selection conservative. The second mark tells a page
    /// with many controls apart from one that was not read to the end.
    fn mark(&self) -> &'static str {
        if self.partial || self.changed || self.unread {
            " (partial)"
        } else if self.many_controls {
            Self::CAPPED
        } else {
            ""
        }
    }
}
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Pixels {
    jpeg: String,
    digest: String,
    words: Vec<Target>,
    error: String,
}
impl Pixels {
    fn check(self) -> Result<Self> {
        match self.error.as_str() {
            "" => Ok(self),
            "ocr" => bail!("Local text recognition failed. Try scanning the window again."),
            "permission" => {
                bail!("{CAPTURE_UNAVAILABLE}")
            }
            "window" => bail!(
                "Couldn’t find that window to take its picture. It may have closed. Try again."
            ),
            _ => bail!("Couldn’t take a picture of that window. Try again."),
        }
    }
}
#[derive(Clone, Copy)]
enum Scan<'a> {
    Standard {
        pixels: bool,
        confirmed: Option<(u32, u64)>,
    },
    Preview {
        confirmed: (u32, u64),
    },
    ClickFeedback(&'a WindowInfo, FeedbackRead),
    AccessibilityOnly,
    Monitor,
    VisualMonitor,
    Icons,
    Picked(&'a WindowInfo),
    Peer(&'a WindowInfo),
    Total(&'a WindowInfo),
}

impl Scan<'_> {
    fn check_feedback(
        self,
        tree: &Tree,
        win: &WindowInfo,
        selected: impl FnOnce() -> Result<WindowInfo>,
    ) -> Result<()> {
        if let Self::ClickFeedback(pin, read) = self {
            ensure!(!tree.unread && tree.bounds.valid(), super::AX_UNAVAILABLE);
            if tree.root_busy {
                // An AX-derived fallback title cannot stand in for a missing WindowServer title.
                ensure!(
                    !pin.title.trim().is_empty() && win == pin && tree.title == pin.title
                        && selected()? == *pin,
                    "{WINDOW_CHANGED}"
                );
                return Err(FeedbackError::AxRootBusy.into());
            }
            if matches!(read, FeedbackRead::Recovery | FeedbackRead::NewWindow) {
                ensure!(!tree.changed && tree.title == pin.title, super::AX_UNAVAILABLE);
            }
        }
        Ok(())
    }
    fn check_rescan(self, before: &WindowInfo, after: &WindowInfo, left: u8) -> Result<()> {
        if let Self::ClickFeedback(pin, FeedbackRead::Initial) = self {
            if pin == before && after.pid == pin.pid && after.app == pin.app
                && after.id != 0 && after.id != pin.id && after.bounds.valid()
            {
                // Discard this frame. Only the caller has the pre-click window list.
                return Err(FeedbackError::WindowTransition(after.clone()).into());
            }
        }
        ensure!(title_change_only(before, after), "Front window changed during capture");
        if left == 0 {
            if let Self::ClickFeedback(pin, FeedbackRead::Initial | FeedbackRead::TitleRetry) = self {
                if pin == before || title_change_only(pin, before) {
                    return Err(FeedbackError::TitleChanged.into());
                }
            }
            bail!("Front window changed during capture");
        }
        Ok(())
    }
    fn check_front(self, window: &WindowInfo) -> Result<()> {
        if let Self::Standard {
            confirmed: Some(expected),
            ..
        } | Self::Preview { confirmed: expected } = self
        {
            ensure!((window.pid, window.id) == expected, "{WINDOW_CHANGED}");
        }
        Ok(())
    }
    fn text_only(self) -> bool {
        !matches!(self, Self::Standard { .. } | Self::ClickFeedback(..))
    }
    fn images(self) -> bool {
        matches!(self, Self::Standard { pixels: true, .. })
    }
    fn ocr(self, frame: &Frame, point: bool) -> bool {
        matches!(self, Self::Standard { .. } | Self::ClickFeedback(_, FeedbackRead::Initial | FeedbackRead::TitleRetry))
            && !frame.restricted
            && (point || needs_ocr(frame))
            && (self.images() || frame.x_page.text.is_empty())
    }
}

fn capture(win: &WindowInfo, ocr: bool, need_jpeg: bool) -> Result<(Pixels, f64)> {
    let b = win.bounds;
    let now = Instant::now();
    let data: Pixels = decode(unsafe {
        rd_capture(
            win.pid as i32,
            win.id as u32,
            b.x,
            b.y,
            b.w,
            b.h,
            ocr,
            need_jpeg,
        )
    })
    .context("Couldn’t take a picture of that window. Try again.")?;
    Ok((data.check()?, elapsed(now)))
}
fn document_words_match(mut words: Vec<Target>, area: Rect, text: &str) -> bool {
    words.retain(|word| word.rect.valid() && area.contains(word.rect.center()));
    words.sort_by(|a, b| {
        a.rect
            .y
            .total_cmp(&b.rect.y)
            .then(a.rect.x.total_cmp(&b.rect.x))
    });
    words
        .iter()
        .flat_map(|word| word.label.split_whitespace())
        .eq(text.split_whitespace())
}

#[test]
fn vision_failure_is_distinct_from_an_empty_scan() {
    assert!(Pixels::default().check().unwrap().words.is_empty());
    let failed = Pixels {
        error: "ocr".into(),
        ..Default::default()
    };
    assert!(failed
        .check()
        .err()
        .unwrap()
        .to_string()
        .contains("recognition"));
}

#[test]
fn document_ocr_requires_complete_text_inside_the_field() {
    let area = Rect {
        x: 0.,
        y: 30.,
        w: 200.,
        h: 100.,
    };
    let words: Vec<_> = [("Title", 5.), ("second line", 60.), ("first line", 40.)]
        .into_iter()
        .map(|(label, y)| Target {
            label: label.into(),
            rect: Rect {
                x: 5.,
                y,
                w: 60.,
                h: 10.,
            },
            ..Default::default()
        })
        .collect();
    assert!(document_words_match(
        words.clone(),
        area,
        "first line second line"
    ));
    assert!(!document_words_match(words.clone(), area, "first line"));
    assert!(!document_words_match(
        words,
        area,
        "Title first line second line"
    ));
}

fn tree(win: &WindowInfo, scan: Scan<'_>) -> Result<(Tree, f64)> {
    let picked = matches!(scan, Scan::Picked(_) | Scan::Peer(_) | Scan::Total(_));
    let b = win.bounds;
    let now = Instant::now();
    let raw = unsafe {
        if matches!(scan, Scan::Icons) {
            rd_icon_ax(win.pid as i32, b.x, b.y, b.w, b.h)
        } else if let Scan::ClickFeedback(_, read) = scan {
            rd_click_ax(win.pid as i32, b.x, b.y, b.w, b.h, read == FeedbackRead::Recovery)
        } else if matches!(scan, Scan::Total(_)) {
            rd_total_ax(win.pid as i32, b.x, b.y, b.w, b.h)
        } else {
            rd_ax(
                win.pid as i32,
                b.x,
                b.y,
                b.w,
                b.h,
                std::ptr::null(),
                matches!(scan, Scan::Monitor | Scan::VisualMonitor | Scan::Peer(_)),
                picked,
            )
        }
    };
    let result = if raw.is_null() {
        ensure!(
            !picked,
            "Could not match a single window. Move overlapping windows apart and pick again."
        );
        Tree::read(None)
    } else {
        let tree = Tree::read(Some(unsafe { CStr::from_ptr(raw) }.to_bytes()));
        unsafe { rd_free(raw) };
        tree
    };
    Ok((result, elapsed(now)))
}
pub(crate) fn region() -> String {
    CACHED_REGION.clone()
}
fn top() -> Result<WindowInfo> {
    decode(unsafe { rd_top() }).context("Focus a desktop window first")
}
fn check_hit(win: &WindowInfo, x: f64, y: f64) -> Result<()> {
    match unsafe { rd_hit(win.pid as i32, win.id as u32, x, y) } {
        0 => Ok(()),
        1 => bail!("Input monitor unavailable"),
        2 => bail!("Another app took focus"),
        3 => bail!("Move the floating controls away from the target"),
        4 => bail!("Another window of this app is in front"),
        5 => bail!("A different app is covering this control"),
        7 => {
            bail!("Couldn’t verify that the target window would receive input. No input sent.")
        }
        _ => bail!("No visible window at the target"),
    }
}
/// Keys follow keyboard focus. A panel above the middle of the window or a
/// new unread count in its title does not change where they go.
fn check_keys(win: &WindowInfo) -> Result<()> {
    match unsafe { rd_key_ready(win.pid as i32, win.id as u32) } {
        0 => Ok(()),
        1 => bail!("Input monitor unavailable"),
        2 => bail!("Another app took focus"),
        _ => bail!("Another window of this app is in front"),
    }
}
/// A list of suggestions can open over the window while Hover types in it. If
/// the window itself is on top, it must still show the same page.
fn check_destination(win: &WindowInfo) -> Result<()> {
    check_keys(win)?;
    ensure!(same_destination(win, &top()?), "The window changed");
    Ok(())
}
fn same_destination(win: &WindowInfo, current: &WindowInfo) -> bool {
    current.pid == win.pid
        && (current.id != win.id
            || (current.bounds == win.bounds
                && (current.title.is_empty()
                    || steady_title(&current.title) == steady_title(&win.title))))
}
fn check_control_hit(window: &WindowInfo, target: &Target, finder_history: bool) -> Result<()> {
    let r = target.rect;
    let role = CString::new(target.role.as_str())?;
    let label = CString::new(target.label.as_str())?;
    ensure!(
        unsafe {
            rd_gesture_target(
                i32::try_from(window.pid)?,
                role.as_ptr(),
                label.as_ptr(),
                r.x,
                r.y,
                r.w,
                r.h,
                finder_history,
            )
        },
        "The control is covered, clipped or changed. No gesture sent."
    );
    Ok(())
}

fn needs_pointer(gesture: &Gesture) -> bool {
    !matches!(gesture, Gesture::Enter | Gesture::Shortcut { .. })
}

// Check the path before mouse-down. During a drag the app may draw a drag
// image under the pointer. Stop if it obscures the final drop site.
fn drag_once(
    start: (f64, f64),
    end: (f64, f64),
    hit: impl Fn(f64, f64) -> Result<()>,
    before_drop: impl FnOnce() -> Result<()>,
    mut mouse: impl FnMut(i32, f64, f64) -> Result<()>,
) -> Result<()> {
    let (x, y) = start;
    let (dx, dy) = (end.0 - x, end.1 - y);
    let steps = (dx.hypot(dy).round() as usize / 80).clamp(5, 10);
    let point = |i: usize| {
        let fraction = i as f64 / steps as f64;
        (x + dx * fraction, y + dy * fraction)
    };
    for i in 1..=steps {
        let (a, b) = point(i);
        hit(a, b)?;
    }
    hit(x, y)?;
    mouse(0, x, y)?;
    let movement = (1..=steps)
        .try_for_each(|i| -> Result<()> {
            if i == steps {
                hit(end.0, end.1)?;
            }
            let (a, b) = point(i);
            mouse(2, a, b)?;
            thread::sleep(Duration::from_millis(4));
            Ok(())
        })
        .and_then(|_| before_drop());
    if let Err(error) = movement {
        // Never release over an intermediate item. Even if a stopped
        // interlock rejects further movement, mouse-up must still be sent.
        let _ = mouse(2, x, y);
        mouse(1, x, y).context("Could not release the interrupted drag.")?;
        return Err(error.context("Drag interrupted. Check the app before trying again."));
    }
    mouse(1, end.0, end.1)
}

#[test]
fn phase172_pause_before_drop_releases_only_at_the_start() {
    let lock = Interlock::default();
    let t = lock.begin().unwrap();
    let mut releases = Vec::new();
    let result = drag_once(
        (10., 10.),
        (110., 10.),
        |_, _| Ok(()),
        || {
            assert!(lock.pause_desktop(Some(t)));
            ensure!(lock.live(t), "Input stopped");
            Ok(())
        },
        |kind, x, y| {
            if kind == 1 {
                releases.push((x, y));
            } else {
                ensure!(lock.live(t), "Input stopped");
            }
            Ok(())
        },
    );
    assert!(result.is_err());
    assert_eq!(releases, [(10., 10.)]);
}

#[test]
fn phase48_drag_preflights_and_releases_only_at_an_endpoint() {
    for failure in ["blocked", "move", "drop", "before_drop", "none"] {
        let mut events = Vec::new();
        let visits = std::cell::Cell::new(0);
        let result = drag_once(
            (10., 10.),
            (110., 10.),
            |x, _| {
                ensure!(failure != "blocked" || x != 50.);
                if x == 110. {
                    visits.set(visits.get() + 1);
                    ensure!(failure != "drop" || visits.get() == 1);
                }
                Ok(())
            },
            || {
                ensure!(failure != "before_drop");
                Ok(())
            },
            |kind, x, _| {
                ensure!(failure != "move" || x != 70.);
                events.push((kind, x));
                Ok(())
            },
        );
        assert_eq!(result.is_ok(), failure == "none");
        if failure == "blocked" {
            assert!(events.is_empty());
        } else {
            assert_eq!(events[0], (0, 10.));
            assert_eq!(events.iter().filter(|(kind, _)| *kind == 1).count(), 1);
            assert_eq!(
                events.last(),
                Some(&(1, if failure == "none" { 110. } else { 10. }))
            );
        }
    }
}

/// Convert Hover's 3-tier logical scroll units (small=2, normal=6, large=12)
/// into viewport-scaled pixel travel so macOS Retina displays move meaningfully
/// instead of a ~60px raw line wheel tick.
fn calibrated_scroll_pixels(lines: i32, viewport_h: f64) -> i32 {
    if lines == 0 {
        return 0;
    }
    let sign = lines.signum();
    let h = if viewport_h.is_finite() && viewport_h >= 120. {
        viewport_h
    } else {
        800.
    };
    let mag = lines.unsigned_abs();
    let px = if mag <= 2 {
        (h * 0.14).round().clamp(80., 160.) as i32
    } else if mag <= 6 {
        (h * 0.45).round().clamp(280., 480.) as i32
    } else if mag <= 12 {
        (h * 0.80).round().clamp(520., 960.) as i32
    } else {
        ((mag as f64) * 70.).round().clamp(520., 30_000.) as i32
    };
    sign * px
}

#[derive(Default)]
pub struct Native;
impl Native {
    fn window_sample(window: &WindowInfo, rgb: &mut [u8], words: *mut *mut c_char, mode: u8) -> Result<()> {
        const BLOCKED: &str = "Visual watch stopped. Keep one standard window in front, close dialogs and move focus away from protected fields.";
        let pid = i32::try_from(window.pid).context(BLOCKED)?;
        let wid = u32::try_from(window.id).context(BLOCKED)?;
        let b = window.bounds;
        ensure!(
            pid > 0
                && wid != 0
                && b.valid()
                && !window.app.trim().is_empty()
                && !crate::guard::vault_window(window)
                && !crate::guard::browser_private_window(window),
            BLOCKED
        );
        let app = CString::new(window.app.as_str()).context(BLOCKED)?;
        let title = CString::new(window.title.as_str()).context(BLOCKED)?;
        ensure!(
            unsafe {
                rd_visual_sample(
                    pid,
                    wid,
                    app.as_ptr(),
                    title.as_ptr(),
                    b.x,
                    b.y,
                    b.w,
                    b.h,
                    rgb.as_mut_ptr(),
                    rgb.len(),
                    words,
                    mode,
                )
            },
            BLOCKED
        );
        Ok(())
    }

    fn browser_destination(
        &self,
        expected: &BrowserPage,
        pin_document: bool,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<BrowserPage> {
        let page = self.browser_page(false)?;
        if let Some(page) = page.filter(|page| {
            expected.same_window(page) && (!pin_document || expected.document == page.document)
        }) {
            return Ok(page);
        }
        if pin_document {
            let source = CString::new(expected.document.as_str())?;
            ensure!(
                lock.live(ticket),
                "Stopped before restoring the source browser window"
            );
            if unsafe {
                rd_restore_browser_source(
                    expected.window.pid as i32,
                    expected.window.id as u32,
                    source.as_ptr(),
                )
            } {
                if let Some(page) = self
                    .browser_page(false)?
                    .filter(|page| expected.same_window(page) && expected.document == page.document)
                {
                    return Ok(page);
                }
            }
        }
        bail!("The original browser window or selected page changed")
    }

    fn read_window(&self, scan: Scan<'_>, display: Option<u32>) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        self.scan_window(scan, display, None, RESCANS, false)
    }

    fn read_monitor(&self, scan: Scan<'_>, front: (u32, u64)) -> Result<Frame> {
        // Another scan may have held the lock while the user switched apps.
        let _guard = SCAN.lock().unwrap();
        let expected = top()?;
        ensure!(
            (expected.pid, expected.id) == front,
            "Focus changed. Watch stopped."
        );
        self.scan_window(scan, None, Some(&expected), 0, false)
    }

    fn check_window_response(&self, tree: &Tree) -> Result<()> {
        if tree.application_as_window {
            self.release_capture();
            bail!("macOS returned the app instead of its window. Lock and unlock this Mac, then try again.");
        }
        Ok(())
    }

    fn scan_window(
        &self,
        scan: Scan<'_>,
        display: Option<u32>,
        retry: Option<&WindowInfo>,
        rescans: u8,
        point: bool,
    ) -> Result<Frame> {
        let perms = self.permissions();
        let pixels = scan.images();
        ensure!(
            !scan.text_only() || perms.accessibility,
            "Allow Accessibility for Hover to read window text on this Mac."
        );
        ensure!(
            perms.accessibility || perms.capture,
            "Allow Accessibility for Hover to read controls. You can still open apps and search the web."
        );
        let selected = || match (scan, display) {
            (Scan::Picked(chosen) | Scan::Peer(chosen) | Scan::Total(chosen), _) => {
                verify_picked(chosen, &self.displays(true)?)
            }
            (_, Some(id)) => {
                decode(unsafe { rd_top_on(id) }).context("No visible app window on that display")
            }
            (_, None) => top(),
        };
        let win = selected()?;
        // Check the same WindowServer record used below, including on every
        // rescan, before walking its controls or requesting window pixels.
        scan.check_front(&win)?;
        if let Scan::ClickFeedback(pin, read) = scan {
            ensure!(perms.accessibility && match read {
                FeedbackRead::Initial => true,
                FeedbackRead::TitleRetry => win == *pin || title_change_only(pin, &win),
                FeedbackRead::Recovery | FeedbackRead::NewWindow => win == *pin,
            }, "{WINDOW_CHANGED}");
        }
        ensure!(
            retry.is_none_or(|expected| *expected == win || title_change_only(expected, &win)),
            "Front window changed during capture"
        );
        let shield = if private_window(&win) {
            PRIVATE
        } else if incognito_shield_enabled() && crate::navigation::is_browser(&win.app) {
            let b = win.bounds;
            unsafe { rd_window_private(win.pid as i32, b.x, b.y, b.w, b.h) }
        } else {
            0
        };
        if let Err(blocked) = shield_verdict(shield) {
            self.release_capture();
            return Err(blocked);
        }
        let mut frame = Frame {
            source: "Accessibility".into(),
            window: win.clone(),
            ..Default::default()
        };
        let (scan_result, capture_result) = thread::scope(|scope| {
            let task = pixels.then(|| scope.spawn(|| capture(&win, false, true)));
            (tree(&win, scan), task.and_then(|h| h.join().ok()))
        });
        let (ax, ax_ms) = scan_result?;
        self.check_window_response(&ax)?;
        scan.check_feedback(&ax, &win, selected)?;
        if matches!(scan, Scan::Preview { .. }) {
            ensure!(!ax.changed && !ax.unread && ax.bounds.valid(), super::AX_UNAVAILABLE);
        }
        if let Scan::Peer(pin) | Scan::Total(pin) = scan {
            ensure!(
                !ax.changed && win == *pin && ax.title == pin.title && ax.bounds.valid(),
                "Peer changed."
            );
        }
        if frame.window.title.is_empty() && !ax.title.is_empty() {
            frame.window.title.clone_from(&ax.title);
            ensure!(
                !private_window(&frame.window),
                "Incognito or private window excluded"
            );
        }
        frame.clocks.ax_scan = ax_ms;
        if let Some(Ok((image, ms))) = capture_result {
            frame.clocks.capture = ms;
            frame.jpeg = image.jpeg;
        }
        if ax.secure {
            self.release_capture();
            frame.jpeg.clear();
            frame.restricted = true;
        }
        // Without an answer, a password field cannot be ruled out. Read words
        // locally if needed, but keep the picture out of the frame.
        let share = pixels && !ax.unread;
        if ax.unread {
            frame.jpeg.clear();
        }
        let mut mark = ax.mark();
        frame.document = ax.document;
        frame.page_digest = ax.page_digest;
        frame.document_text = ax.document_text;
        frame.x_page = ax.x_page;
        frame.targets = ax.targets;
        frame.scene_signals = ax.scene_signals;
        frame.icon_evidence = ax.icon_evidence;
        frame.spans = ax.spans;
        frame.field_values = ax.values;
        frame.blank_textedit = ax.blank_textedit;
        frame.inexact_text_area = ax.inexact_text_area;
        if private_frame(&frame) {
            self.release_capture();
            bail!("Incognito or private window excluded");
        }
        // A destroyed child may leave a transient empty layout. Allow one
        // short local re-read before OCR. Never replace a sensitive, truncated
        // or injected observation, or pair new controls with old pixels.
        if ax.changed
            && !ax.partial
            && !pixels
            && !frame.restricted
            && frame.field_values.is_empty()
            && crate::guard::injection_region(&frame).is_none()
            && ax_ms < 32.
        {
            thread::sleep(Duration::from_millis(5));
            let current = selected()?;
            if !same_view(&win, &current) {
                self.release_capture();
                scan.check_rescan(&win, &current, rescans)?;
                return self.scan_window(scan, display, Some(&current), rescans - 1, point);
            }
            let (retry, ms) = tree(&win, scan)?;
            self.check_window_response(&retry)?;
            scan.check_feedback(&retry, &win, selected)?;
            frame.clocks.ax_scan += ms;
            if retry.secure {
                self.release_capture();
                frame.restricted = true;
            }
            if retry.secure
                || !retry.spans.is_empty()
                || !retry.targets.is_empty()
                || !retry.scene_signals.is_empty()
                || !retry.values.is_empty()
            {
                mark = retry.mark();
                frame.document = retry.document;
                frame.page_digest = retry.page_digest;
                frame.document_text = retry.document_text;
                frame.x_page = retry.x_page;
                frame.targets = retry.targets;
                frame.scene_signals = retry.scene_signals;
                frame.icon_evidence = retry.icon_evidence;
                frame.spans = retry.spans;
                frame.field_values = retry.values;
                frame.blank_textedit = retry.blank_textedit;
                frame.inexact_text_area = retry.inexact_text_area;
            }
        }
        frame.controls_capped = mark == Tree::CAPPED;
        frame.source.push_str(mark);
        if point {
            ensure!(
                retry == Some(&frame.window),
                "The target window changed before text recognition. No input sent."
            );
            ensure!(
                !frame.controls_capped && !frame.source.contains("(partial)"),
                "The control scan was incomplete. No input sent."
            );
            ensure!(
                !frame.restricted
                    && !frame.targets.iter().any(|t| t.protected)
                    && crate::guard::injection_region(&frame).is_none(),
                "The window changed or couldn't be checked safely. No input sent."
            );
        }
        if scan.ocr(&frame, point) {
            match capture(&win, true, share) {
                Ok((pic, ms)) => {
                    frame.clocks.capture += ms;
                    frame.observe_visual_digest(pic.digest);
                    if share {
                        frame.jpeg = pic.jpeg;
                    }
                    for word in pic.words {
                        add_word(&mut frame, word)
                    }
                    frame.source.push_str(" + Vision");
                }
                Err(e) if frame.targets.is_empty() => return Err(e),
                Err(_) => frame.source.push_str(" (OCR unavailable)"),
            }
        }
        if scan.text_only() {
            // Do not copy nearby (possibly off-window) labels into controls.
            // The read path checks the full scan before selecting visible text.
            ensure!(
                !ax.unread && (!matches!(scan, Scan::Monitor | Scan::VisualMonitor | Scan::Icons) || ax.bounds.valid()),
                super::AX_UNAVAILABLE
            );
        }
        // Preview uses the same labels and context as the reviewed Standard
        // frame. It still requires Accessibility and cannot enter either capture path.
        if !scan.text_only() || matches!(scan, Scan::Preview { .. }) {
            grid(&mut frame);
            annotate(&mut frame);
        }
        // The visual watch needs clipped rectangles before its own index pass.
        if !matches!(scan, Scan::VisualMonitor) {
            frame.index()?;
        }
        let end = selected()?;
        if let Scan::ClickFeedback(pin, FeedbackRead::Recovery | FeedbackRead::NewWindow) = scan {
            ensure!(end == *pin, "{WINDOW_CHANGED}");
        }
        if !same_view(&win, &end) {
            self.release_capture();
            // Discard the entire scan. Never combine pixels or controls from two
            // reads. A page often changes its title several times as it loads.
            ensure!(
                !frame.restricted
                    && !private_frame(&frame)
                    && crate::guard::injection_region(&frame).is_none(),
                "Front window changed during capture"
            );
            scan.check_rescan(&win, &end, rescans)?;
            return self.scan_window(scan, display, Some(&end), rescans - 1, point);
        }
        Ok(frame)
    }
}
// AX knows the process and frame but may not expose a window number.
// Require a unique match on both sides. Never substitute a front window.
fn verify_picked(chosen: &WindowInfo, displays: &[Display]) -> Result<WindowInfo> {
    let a = chosen.bounds;
    let mut matches = displays
        .iter()
        .flat_map(|screen| &screen.windows)
        .filter(|w| {
            let b = w.bounds;
            w.pid == chosen.pid
                && (a.x - b.x).abs() <= 4.
                && (a.y - b.y).abs() <= 4.
                && (a.w - b.w).abs() <= 4.
                && (a.h - b.h).abs() <= 4.
        });
    let first = matches.next();
    ensure!(
        matches.next().is_none(),
        "Overlapping windows of the same app. Move them apart and pick again."
    );
    ensure!(
        first == Some(chosen),
        "Selected window changed. Pick it again."
    );
    Ok(chosen.clone())
}

const RESCANS: u8 = 3;
const PRIVATE: i32 = 1;
/// Zero is the only answer that lets a scan continue.
fn shield_verdict(answer: i32) -> Result<()> {
    match answer {
        0 => Ok(()),
        PRIVATE => bail!("Incognito or private window excluded"),
        _ => bail!(
            "Couldn’t check whether this browser window is private, so nothing was read. Try again."
        ),
    }
}
/// A title without a leading activity symbol or unread count. Terminals animate
/// the first and mail or chat pages update the second during a scan. A number
/// anywhere else can name a different document, such as "report (2)".
fn steady_title(title: &str) -> String {
    crate::model::steady_title(title)
}
/// The same window showing the same page. Only a counter or an activity symbol
/// in its title may differ.
fn same_view(before: &WindowInfo, after: &WindowInfo) -> bool {
    before == after
        || (title_change_only(before, after) && {
            let title = steady_title(&before.title);
            !title.is_empty() && title == steady_title(&after.title)
        })
}
fn title_change_only(before: &WindowInfo, after: &WindowInfo) -> bool {
    before.id != 0
        && before.pid != 0
        && same_window(before, after)
        && before.app == after.app
        && before.bounds == after.bounds
        && before.title != after.title
}

#[cfg(test)]
fn titled(title: &str) -> WindowInfo {
    WindowInfo {
        id: 3,
        pid: 1,
        app: "Browser".into(),
        title: title.into(),
        ..Default::default()
    }
}
// A late NSWorkspace completion may still open the page. Only a definite
// rejection can fall through to /usr/bin/open.
fn url_accepted(status: i32) -> Result<bool> {
    match status {
        1 => Ok(true),
        0 => Ok(false),
        _ => bail!("The browser hasn't confirmed the request. I didn't send it again."),
    }
}

// Resolve Safari by bundle identity if the native name/path lookup failed.
// Never fall back to the user's default browser for a named destination.
fn browser_selector(browser: &str) -> [&str; 2] {
    if browser.eq_ignore_ascii_case("Safari") {
        ["-b", "com.apple.Safari"]
    } else {
        ["-a", browser]
    }
}

#[test]
fn only_a_rejected_url_can_use_the_alternate_launcher() {
    assert!(!url_accepted(0).unwrap());
    assert!(url_accepted(1).unwrap());
    assert!(url_accepted(-1).is_err());
    assert_eq!(browser_selector("Safari"), ["-b", "com.apple.Safari"]);
    assert_eq!(browser_selector("Firefox"), ["-a", "Firefox"]);
}

#[test]
fn counters_and_activity_symbols_do_not_look_like_another_page() {
    for (before, after) in [
        ("Inbox (3) - Mail", "Inbox (4) - Mail"),
        ("Inbox (1) - Mail", "Inbox - Mail"),
        ("(12) Chat", "Chat"),
        ("⠋ build", "⠙ build"),
        ("✳ build", "· build"),
    ] {
        assert!(same_view(&titled(before), &titled(after)), "{before}");
        assert!(same_destination(&titled(before), &titled(after)));
    }
    for (before, after) in [
        ("Inbox", "Private Browsing"),
        ("Invoice 11", "Invoice 12"),
        ("report (1).pdf", "report (2).pdf"),
        ("Untitled (1) - Docs", "Untitled (2) - Docs"),
        ("(3)", "(4)"),
        ("⠋", "⠙"),
        ("Loading", "Ready"),
    ] {
        assert!(!same_view(&titled(before), &titled(after)), "{before}");
    }
    let before = titled("(3) Chat");
    let mut other = titled("(4) Chat");
    other.id = 4;
    assert!(!same_view(&before, &other));
}
#[test]
fn a_suggestion_list_keeps_the_typing_destination_but_a_new_page_does_not() {
    let win = titled("Search");
    let mut list = titled("");
    list.id = 9;
    assert!(same_destination(&win, &list));
    assert!(!same_destination(&win, &titled("Another page")));
    list.pid = 2;
    assert!(!same_destination(&win, &list));
    let mut moved = win.clone();
    moved.bounds.x += 5.;
    assert!(!same_destination(&win, &moved));
}
#[test]
fn only_a_verified_window_passes_the_private_check() {
    assert!(shield_verdict(0).is_ok());
    assert!(shield_verdict(1)
        .unwrap_err()
        .to_string()
        .contains("Incognito or private"));
    for unknown in [2, -1, 9] {
        let text = shield_verdict(unknown).unwrap_err().to_string();
        assert!(text.contains("nothing was read") && !text.contains("Incognito"));
    }
}
#[test]
fn accessibility_only_never_requests_an_image_or_local_ocr() {
    let mut frame = Frame::default();
    frame.window.bounds = Rect {
        x: 0.,
        y: 0.,
        w: 800.,
        h: 600.,
    };
    frame.spans.push(Span {
        text: "Visible text".into(),
        rect: frame.window.bounds,
    });
    let text = Scan::Standard {
        pixels: false,
        confirmed: None,
    };
    assert!(!text.images() && text.ocr(&frame, false));
    assert!(Scan::Standard {
        pixels: true,
        confirmed: None
    }
    .images());
    assert!(!Scan::AccessibilityOnly.images());
    assert!(!Scan::Monitor.images());
    assert!(!Scan::VisualMonitor.images());
    let preview = Scan::Preview { confirmed: (17, 6) };
    assert!(preview.text_only() && !preview.images());
    assert!(preview.check_front(&frame.window).is_err());
    frame.window.pid = 17;
    frame.window.id = 6;
    assert!(preview.check_front(&frame.window).is_ok());
    for source in ["Accessibility", "Accessibility (partial)"] {
        frame.source = source.into();
        assert!(!preview.ocr(&frame, false));
        assert!(!preview.ocr(&frame, true));
        assert!(!Scan::Monitor.ocr(&frame, false));
        assert!(!Scan::VisualMonitor.ocr(&frame, false));
        assert!(!Scan::Monitor.ocr(&frame, true));
        assert!(!Scan::AccessibilityOnly.ocr(&frame, false));
        assert!(!Scan::AccessibilityOnly.ocr(&frame, true));
    }
    frame.restricted = true;
    assert!(!text.ocr(&frame, false));
}

#[test]
fn confirmed_action_checks_owner_and_window_before_scanning() {
    let mut win = WindowInfo {
        pid: 17,
        id: 6,
        ..Default::default()
    };
    for pixels in [false, true] {
        let scan = Scan::Standard {
            pixels,
            confirmed: Some((17, 6)),
        };
        assert!(scan.check_front(&win).is_ok());
        assert_eq!(scan.images(), pixels);
        win.id = 7;
        assert!(scan.check_front(&win).is_err());
        win.id = 6;
        win.pid = 44;
        assert!(scan.check_front(&win).is_err());
        win.pid = 17;
    }
}

#[test]
fn picked_window_rejects_replacements_and_twins_without_capture() {
    let chosen = WindowInfo {
        id: 10,
        pid: 17,
        app: "Orca".into(),
        bounds: Rect {
            x: -500.,
            y: 5.,
            w: 400.,
            h: 300.,
        },
        ..Default::default()
    };
    let check = |windows| {
        verify_picked(
            &chosen,
            &[Display {
                windows,
                ..Default::default()
            }],
        )
    };
    let mut other = chosen.clone();
    other.id += 1;
    assert!(check(vec![]).is_err());
    assert!(check(vec![other.clone()]).is_err());
    assert!(check(vec![chosen.clone(), other.clone()]).is_err());
    other.bounds.x += 450.;
    assert_eq!(check(vec![other, chosen.clone()]).unwrap(), chosen);
    let picked = Scan::Picked(&chosen);
    assert!(!picked.images());
    for point in [false, true] {
        assert!(!picked.ocr(&Frame::default(), point));
    }
}

#[test]
fn capture_blames_permission_only_when_it_is_missing() {
    let failed = |json: &str| {
        let pixels: Pixels = serde_json::from_str(json).unwrap();
        pixels.check().err().map(|e| e.to_string())
    };
    assert!(failed(r#"{"jpeg":"x","digest":"y","words":[]}"#).is_none());
    assert!(failed(r#"{"error":"permission"}"#)
        .unwrap()
        .starts_with("Screen capture unavailable"));
    for reason in ["window", "image", "later"] {
        let text = failed(&format!(r#"{{"error":"{reason}"}}"#)).unwrap();
        assert!(
            !text.contains("ermission") && !text.contains("Screen"),
            "{text}"
        );
    }
}
#[test]
fn a_failed_read_is_not_an_empty_window_and_many_controls_are_not_a_cut_off_scan() {
    let read = |json: &str| Tree::read(Some(json.as_bytes()));
    assert!(read("not json").unread);
    let invalid = read(r#"{"unread":true,"partial":true,"application_as_window":true}"#);
    assert!(invalid.application_as_window && invalid.unread);
    assert_eq!(invalid.mark(), " (partial)");
    let error = Native.check_window_response(&invalid).unwrap_err();
    assert!(error.to_string().contains("Lock and unlock"));
    assert!(Native.check_window_response(&Tree::read(None)).is_ok());
    assert_eq!(
        read(r#"{"unread":true,"partial":true}"#).mark(),
        " (partial)"
    );
    assert_eq!(
        read(r#"{"many_controls":true}"#).mark(),
        " (partial) (many controls)"
    );
    for cut in ["partial", "changed", "unread"] {
        let tree = read(&format!(r#"{{"{cut}":true,"many_controls":true}}"#));
        assert_eq!(tree.mark(), " (partial)");
    }
    assert_eq!(read("{}").mark(), "");
    // An app without windows for Accessibility is still read by OCR.
    assert!(!Tree::read(None).unread && Tree::read(None).mark().is_empty());
}
#[test]
fn keys_do_not_depend_on_what_covers_the_middle_of_the_window() {
    for keys in [
        Gesture::Enter,
        Gesture::Shortcut {
            key: "reload".into(),
        },
    ] {
        assert!(!needs_pointer(&keys));
    }
    for pointer in [
        Gesture::Click,
        Gesture::Double,
        Gesture::Scroll { lines: 1 },
        Gesture::Drag {
            to: Rect::default(),
        },
        Gesture::Type {
            text: "x".into(),
            submit: true,
        },
    ] {
        assert!(needs_pointer(&pointer));
    }
}

#[test]
fn phase187_root_timeout_requires_responsive_metadata_and_windowserver_title() {
    let mut tree = Tree::read(Some(br#"{"root_busy":true,"changed":true,"title":"Selected window",
        "bounds":{"x":0,"y":0,"w":600,"h":400}}"#));
    let pin = WindowInfo {
        id: 6, pid: 17, title: "Selected window".into(), bounds: tree.bounds, ..Default::default()
    };
    let untitled = WindowInfo { title: String::new(), ..pin.clone() };
    for read in [FeedbackRead::Initial, FeedbackRead::Recovery] {
        let scan = Scan::ClickFeedback(&pin, read);
        let err = scan.check_feedback(&tree, &pin, || Ok(pin.clone())).unwrap_err();
        assert!(matches!(err.downcast_ref::<FeedbackError>(), Some(FeedbackError::AxRootBusy)));
        let err = scan.check_feedback(&tree, &pin, || Ok(untitled.clone())).unwrap_err();
        assert!(!err.is::<FeedbackError>());
        let err = scan.check_feedback(&tree, &untitled, || panic!("no title")).unwrap_err();
        assert!(!err.is::<FeedbackError>());
        let err = scan.check_feedback(&Tree::read(None), &pin, || panic!("no metadata")).unwrap_err();
        assert!(!err.is::<FeedbackError>());
    }
    tree.title.clear();
    for window in [&pin, &untitled] {
        let scan = Scan::ClickFeedback(window, FeedbackRead::Initial);
        let err = scan.check_feedback(&tree, window, || panic!("no AX title")).unwrap_err();
        assert!(!err.is::<FeedbackError>());
    }
}

#[test]
fn phase187_title_rescans_end_at_root_timeout_or_focus_change() {
    let pin = WindowInfo { id: 3, pid: 1, title: "Loading".into(), ..Default::default() };
    let mut next = pin.clone();
    next.title = "Ready".into();
    for read in [FeedbackRead::Initial, FeedbackRead::TitleRetry] {
        let scan = Scan::ClickFeedback(&pin, read);
        assert!(scan.check_rescan(&pin, &next, RESCANS).is_ok());
        let err = scan.check_rescan(&pin, &next, 0).unwrap_err();
        assert!(matches!(err.downcast_ref::<FeedbackError>(), Some(FeedbackError::TitleChanged)));
    }
    let strict = Scan::ClickFeedback(&pin, FeedbackRead::Recovery);
    assert!(!strict.check_rescan(&pin, &next, 0).unwrap_err().is::<FeedbackError>());
    next.id += 1;
    let scan = Scan::ClickFeedback(&pin, FeedbackRead::Initial);
    for left in [0, RESCANS] {
        assert!(!scan.check_rescan(&pin, &next, left).unwrap_err().is::<FeedbackError>());
    }
}

#[test]
fn phase187_only_initial_exact_pin_can_report_a_window_transition() {
    let pin = WindowInfo { id: 6, pid: 17, bounds: Rect { x: 0., y: 0., w: 600., h: 400. }, ..Default::default() };
    let mut next = WindowInfo { id: 7, ..pin.clone() };
    let scan = Scan::ClickFeedback(&pin, FeedbackRead::Initial);
    let err = scan.check_rescan(&pin, &next, RESCANS).unwrap_err();
    assert!(matches!(err.downcast_ref::<FeedbackError>(), Some(FeedbackError::WindowTransition(w)) if *w == next));
    for read in [FeedbackRead::TitleRetry, FeedbackRead::NewWindow, FeedbackRead::Recovery] {
        let err = Scan::ClickFeedback(&pin, read).check_rescan(&pin, &next, 0).unwrap_err();
        assert!(!err.is::<FeedbackError>());
    }
    next.pid += 1;
    assert!(!scan.check_rescan(&pin, &next, RESCANS).unwrap_err().is::<FeedbackError>());
}

#[test]
fn rescan_only_after_title_change_in_the_same_window() {
    let before = WindowInfo {
        id: 3,
        pid: 1,
        app: "Browser".into(),
        title: "Loading".into(),
        ..Default::default()
    };
    let mut end = before.clone();
    end.title = "Ready".into();
    assert!(title_change_only(&before, &end));
    assert!(!title_change_only(
        &before,
        &WindowInfo {
            id: 4,
            ..end.clone()
        }
    ));
    assert!(!title_change_only(
        &before,
        &WindowInfo {
            pid: 2,
            ..end.clone()
        }
    ));
    end.bounds.x += 1.;
    assert!(!title_change_only(&before, &end));
}

struct FieldHandle(std::ptr::NonNull<c_void>);

// The retained immutable AX references have one owner, transferred between blocking workers.
unsafe impl Send for FieldHandle {}

impl Drop for FieldHandle {
    fn drop(&mut self) {
        unsafe { rd_release_field(self.0.as_ptr()) }
    }
}

impl PreparedField for FieldHandle {
    fn verify(&self, expected: &str) -> Result<()> {
        let text = CString::new(expected)?;
        ensure!(
            unsafe { rd_verify_field(self.0.as_ptr(), text.as_ptr()) },
            "The field could not be verified."
        );
        Ok(())
    }

    fn fill(
        &mut self,
        value: &str,
        lock: &Interlock,
        ticket: u64,
        deadline: std::time::Instant,
    ) -> Result<()> {
        extern "C" fn live(context: *const c_void) -> bool {
            // The native setter calls back synchronously just before the single write.
            let (lock, ticket, deadline) =
                unsafe { &*context.cast::<(&Interlock, u64, Instant)>() };
            Instant::now() < *deadline && lock.live(*ticket)
        }
        let context = (lock, ticket, deadline);
        let text = CString::new(value)?;
        let mut attempted = false;
        ensure!(
            unsafe {
                rd_fill_field(
                    self.0.as_ptr(),
                    text.as_ptr(),
                    live,
                    std::ptr::from_ref(&context).cast(),
                    &mut attempted,
                )
            },
            "{}",
            if attempted {
                "Entry attempted but not verified. Inspect the field before trying again."
            } else {
                "Entry blocked before typing. Check the field, focus and approval."
            }
        );
        Ok(())
    }
}

#[test]
fn visual_sample_rejects_unsafe_pins_before_native_capture() {
    let mut window = titled("Document");
    window.bounds.w = 400.;
    window.bounds.h = 300.;
    for title in ["Incognito", "Private Browsing", "Keychain", "bad\0title"] {
        window.title = title.into();
        assert!(Native.visual_sample(&window).is_err());
    }
    window.title = "Document".into();
    for (pid, id) in [(1, 0), (1, u64::MAX), (u32::MAX, 3), (0, 3)] {
        window.pid = pid;
        window.id = id;
        assert!(Native.visual_sample(&window).is_err());
    }
    assert!(Native.visual_sample(&titled("Missing bounds")).is_err());
}

impl DesktopDriver for Native {
    fn release_capture(&self) {
        unsafe { rd_release_capture() }
    }
    fn drive_ready(&self) -> bool {
        if unsafe { rd_drive_ready() } {
            return true;
        }
        // A command can arrive just after a grant or wake, before the next
        // settings refresh. Reattach without opening a permission dialog.
        if !unsafe { rd_listening() } && self.permissions().accessibility {
            if let Some(lock) = MONITOR.get() {
                let _ = self.monitor(lock.clone());
            }
        }
        unsafe { rd_drive_ready() }
    }
    fn permissions(&self) -> Permissions {
        if let Ok(cache) = PERMS_CACHE.lock() {
            if let Some((at, perms)) = *cache {
                if at.elapsed() < Duration::from_millis(350) {
                    return perms;
                }
            }
        }
        let perms = self.fresh_permissions();
        if let Ok(mut cache) = PERMS_CACHE.lock() {
            *cache = Some((Instant::now(), perms));
        }
        perms
    }
    fn fresh_permissions(&self) -> Permissions {
        let p = unsafe { rd_permissions() };
        Permissions {
            capture: p & 1 != 0,
            accessibility: p & 2 != 0,
            monitor: p & 4 != 0,
            microphone: p & 8 != 0,
            monitor_allowed: p & 16 != 0,
        }
    }
    fn permissions_page(&self, kind: &str) -> Result<()> {
        invalidate_perms_cache();
        let (id, section) = match kind {
            "capture" => (1, "ScreenCapture"),
            "accessibility" => (2, "Accessibility"),
            "monitor" => (3, "ListenEvent"),
            "microphone" => (4, "Microphone"),
            _ => bail!("Unknown permission"),
        };
        unsafe { rd_request(id) };
        let url =
            format!("x-apple.systempreferences:com.apple.preference.security?Privacy_{section}");
        if let Ok(c_url) = CString::new(url.as_str()) {
            if url_accepted(unsafe { rd_open_url(c_url.as_ptr(), std::ptr::null(), false) })? {
                return Ok(());
            }
        }
        if let Ok(mut child) = std::process::Command::new("/usr/bin/open").arg(url).spawn() {
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Ok(())
    }
    fn monitor(&self, lock: Arc<Interlock>) -> Result<()> {
        let existing = MONITOR.get_or_init(|| lock.clone());
        ensure!(Arc::ptr_eq(&lock, existing), "Monitor already attached");
        if unsafe { rd_listening() } {
            return Ok(());
        }
        invalidate_perms_cache();
        let access = self.permissions();
        ensure!(
            access.accessibility || access.monitor_allowed,
            "{}",
            access.control_issue()
        );
        let (mu, cv) = &*LISTENER_STATE;
        {
            let mut active = mu.lock().unwrap();
            // If a dying listener thread is exiting after wake/sleep, wait briefly
            // so we actually spawn a replacement instead of bailing silently.
            let deadline = Instant::now() + Duration::from_millis(200);
            while *active && !unsafe { rd_listening() } {
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                let (g, _) = cv.wait_timeout(active, rem).unwrap();
                active = g;
            }
            if unsafe { rd_listening() } {
                invalidate_perms_cache();
                return Ok(());
            }
            if !*active {
                *active = true;
                let spawned = thread::Builder::new()
                    .name("physical-input".into())
                    .spawn(|| {
                        unsafe {
                            rd_on_move(moved);
                            rd_listen(physical)
                        };
                        let (mu, cv) = &*LISTENER_STATE;
                        *mu.lock().unwrap() = false;
                        invalidate_perms_cache();
                        cv.notify_all();
                    });
                if let Err(err) = spawned {
                    *active = false;
                    cv.notify_all();
                    return Err(err.into());
                }
            }
        }
        let deadline = Instant::now() + Duration::from_millis(400);
        loop {
            if unsafe { rd_listening() } {
                invalidate_perms_cache();
                return Ok(());
            }
            let active = mu.lock().unwrap();
            if !*active {
                break;
            }
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                break;
            }
            let _ = cv.wait_timeout(active, rem.min(Duration::from_millis(10)));
        }
        invalidate_perms_cache();
        bail!("{}", self.permissions().control_issue())
    }
    fn observe(&self, pixels: bool) -> Result<Frame> {
        self.read_window(
            Scan::Standard {
                pixels,
                confirmed: None,
            },
            None,
        )
    }
    fn observe_click_feedback(&self, window: &WindowInfo, read: FeedbackRead) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        let rescans = if matches!(read, FeedbackRead::Recovery | FeedbackRead::NewWindow) { 0 } else { RESCANS };
        self.scan_window(Scan::ClickFeedback(window, read), None, None, rescans, false)
    }
    fn observe_confirmed(&self, pixels: bool, expected: (u32, u64)) -> Result<Frame> {
        self.read_window(
            Scan::Standard {
                pixels,
                confirmed: Some(expected),
            },
            None,
        )
    }
    fn observe_pinned(&self, pin: (u32, u64), pixels: bool) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        let expected = top()?;
        ensure!(
            (expected.pid, expected.id) == pin,
            "Focus changed. I stopped before working in a different window."
        );
        self.scan_window(
            Scan::Standard {
                pixels,
                confirmed: None,
            },
            None,
            Some(&expected),
            RESCANS,
            false,
        )
    }
    fn observe_accessibility(&self) -> Result<Frame> {
        self.read_window(Scan::AccessibilityOnly, None)
    }
    fn observe_icons(&self, front: (u32, u64)) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        let expected = top()?;
        ensure!((expected.pid, expected.id) == front, "{WINDOW_CHANGED}");
        self.scan_window(Scan::Icons, None, Some(&expected), 0, false)
    }
    fn observe_preview(&self, confirmed: (u32, u64)) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        self.scan_window(Scan::Preview { confirmed }, None, None, 0, false)
    }
    fn observe_monitor(&self, front: (u32, u64)) -> Result<Frame> {
        self.read_monitor(Scan::Monitor, front)
    }
    fn observe_visual_monitor(&self, front: (u32, u64)) -> Result<Frame> {
        self.read_monitor(Scan::VisualMonitor, front)
    }
    fn observe_for_point(&self, window: &WindowInfo) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        self.scan_window(
            Scan::Standard {
                pixels: false,
                confirmed: None,
            },
            None,
            Some(window),
            0,
            true,
        )
    }
    fn accessibility_windows(&self) -> Result<Vec<Display>> {
        ensure!(
            self.permissions().accessibility,
            "Allow Accessibility for Hover to read window text on this Mac."
        );
        self.displays(true)
    }
    fn observe_peer_window(&self, window: &WindowInfo) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        self.scan_window(Scan::Peer(window), None, Some(window), 0, false)
    }
    fn observe_total_window(&self, window: &WindowInfo) -> Result<Frame> {
        let _guard = SCAN.lock().unwrap();
        self.scan_window(Scan::Total(window), None, Some(window), 0, false)
    }
    fn observe_picked_window(&self, window: &WindowInfo) -> Result<Frame> {
        self.read_window(Scan::Picked(window), None)
    }
    fn observe_display(&self, display: u32, pixels: bool) -> Result<Frame> {
        self.read_window(
            Scan::Standard {
                pixels,
                confirmed: None,
            },
            Some(display),
        )
    }
    fn textedit_stopped(&self) -> bool {
        unsafe { rd_textedit_stopped() }
    }
    fn displays(&self, list_windows: bool) -> Result<Vec<Display>> {
        decode(unsafe { rd_displays(list_windows) }).context("Could not read the display layout")
    }
    fn place_launch(&self, display: u32, info: &LaunchInfo) -> Result<()> {
        let document = std::ffi::CString::new(info.document.as_str())?;
        ensure!(
            unsafe { rd_place_launch(info.pid as i32, info.window, display, document.as_ptr()) },
            "Could not verify the opened window on the requested display"
        );
        Ok(())
    }
    fn open_url_window(&self, url: &str, browser: &str) -> Result<()> {
        let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
        ensure!(
            matches!(parsed.scheme(), "http" | "https")
                && !url.starts_with('-')
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Use an http or https URL"
        );
        let bundle = match browser {
            "Google Chrome" => c"com.google.Chrome",
            "Microsoft Edge" => c"com.microsoft.edgemac",
            "Brave Browser" => c"com.brave.Browser",
            _ => bail!(
                "Choose Chrome, Edge, or Brave to open a page in a separate window on a display"
            ),
        };
        let [executable] = decode::<[String; 1]>(unsafe { rd_browser_executable(bundle.as_ptr()) })
            .with_context(|| format!("{browser} is not installed"))?;
        // The browser forwards the new-window request to its existing instance.
        // Pass the URL as a separate argument after "--" and leave the profile alone.
        thread::spawn({
            let url = url.to_string();
            let mut child = std::process::Command::new(executable)
                .args(["--new-window", "--", &url])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .with_context(|| format!("Could not open {browser}"))?;
            move || {
                let _ = child.wait();
            }
        });
        Ok(())
    }
    fn observe_front_window(&self) -> Option<(u32, u64)> {
        top().ok().map(|w| (w.pid, w.id))
    }
    fn visual_sample(&self, window: &WindowInfo) -> Result<Vec<u8>> {
        let mut rgb = vec![0; 96 * 96 * 3];
        Self::window_sample(window, &mut rgb, std::ptr::null_mut(), 0)?;
        Ok(rgb)
    }
    fn prepare_button_vision(&self) {
        unsafe { rd_prepare_button_vision() }
    }
    fn circled_plus_words(&self, window: &WindowInfo, side: &str) -> Result<Vec<(Target, Option<Rect>)>> {
        // See the point modes in vision-words.h.
        let mode = match side {
            "right of" => 2,
            "left of" => 3,
            "above" => 4,
            "below" => 5,
            _ => anyhow::bail!("Unknown direction."),
        };
        let mut words = std::ptr::null_mut();
        Self::window_sample(window, &mut [], &mut words, mode)?;
        decode(words).context("Could not verify the circled plus.")
    }
    fn square_words(&self, window: &WindowInfo) -> Result<Vec<(Target, Option<Rect>)>> {
        let mut words = std::ptr::null_mut();
        Self::window_sample(window, &mut [], &mut words, 1)?;
        decode(words).context("Could not verify the square.")
    }
    fn button_words(&self, window: &WindowInfo) -> Result<Vec<(Target, Option<Rect>)>> {
        let mut words = std::ptr::null_mut();
        Self::window_sample(window, &mut [], &mut words, 0)?;
        decode(words).context("Could not verify the button.")
    }
    fn point_visible(&self, window: &WindowInfo, r: Rect) -> bool {
        unsafe { rd_point_visible(window.pid as i32, window.id as u32, r.x, r.y, r.w, r.h) }
    }
    fn check_finder_history(&self, window: &WindowInfo, target: &Target) -> Result<()> {
        check_control_hit(window, target, true)
    }
    fn check_gesture_target(&self, window: &WindowInfo, target: &Target) -> Result<()> {
        check_control_hit(window, target, false)
    }
    fn check_dialog(&self, window: &WindowInfo) -> Result<()> {
        ensure!(!self.navigation_dialog(window)?, "Close any dialog or sheet and focus the original window.");
        Ok(())
    }
    fn navigation_dialog(&self, window: &WindowInfo) -> Result<bool> {
        const BLOCKED: &str = "Close any dialog or sheet and focus the original window.";
        let pid = i32::try_from(window.pid).context(BLOCKED)?;
        let wid = u32::try_from(window.id).context(BLOCKED)?;
        let app = CString::new(window.app.as_str()).context(BLOCKED)?;
        let mut modal = false;
        let clear = unsafe { rd_check_dialog(pid, wid, app.as_ptr(), &mut modal) };
        ensure!(clear || modal, BLOCKED);
        Ok(modal)
    }
    fn visible_text_matches(&self, window: &WindowInfo, area: Rect, text: &str) -> bool {
        let _guard = SCAN.lock().unwrap();
        if window.app != "TextEdit" || private_window(window) || top().as_ref().ok() != Some(window)
        {
            return false;
        }
        let image = capture(window, true, false);
        self.release_capture();
        let Ok((picture, _)) = image else {
            return false;
        };
        top().as_ref().ok() == Some(window) && document_words_match(picture.words, area, text)
    }
    fn selected_text(&self, window: &WindowInfo) -> Result<String> {
        const UNAVAILABLE: &str = "Selected text unavailable";
        let pid = i32::try_from(window.pid).context(UNAVAILABLE)?;
        let wid = u32::try_from(window.id).context(UNAVAILABLE)?;
        ensure!(!window.app.trim().is_empty(), UNAVAILABLE);
        let app = CString::new(window.app.as_str()).context(UNAVAILABLE)?;
        let [text] = decode::<[String; 1]>(unsafe { rd_selected_text(pid, wid, app.as_ptr()) })
            .context(UNAVAILABLE)?;
        ensure!(
            !text.trim().is_empty()
                && text.chars().count() <= 120
                && !text.contains(char::is_control)
                && !text.contains(['\u{2028}', '\u{2029}']),
            UNAVAILABLE
        );
        Ok(text)
    }
    fn focus(&self, win: &WindowInfo) -> Result<()> {
        ensure!(
            unsafe { rd_focus(win.pid as i32, win.id as u32) },
            "Focus changed, run the step again"
        );
        Ok(())
    }
    fn activate_window(&self, win: &WindowInfo) -> Result<bool> {
        Ok(unsafe { rd_activate_window(win.pid as i32, win.id as u32) })
    }
    fn browser_tab_strip(&self, window: &WindowInfo) -> Result<Option<TabStrip>> {
        let strip: Option<TabStrip> =
            decode(unsafe { rd_browser_tab_strip_info(window.pid as i32, window.id as u32) });
        let Some(strip) = strip else {
            bail!(TabStripUnavailable);
        };
        Ok(Some(strip))
    }
    fn select_browser_tab(
        &self,
        window: &WindowInfo,
        tab: u64,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        ensure!(lock.live(ticket), "Stopped before switching tabs");
        ensure!(
            unsafe { rd_select_browser_tab(window.pid as i32, window.id as u32, tab) },
            "Could not select the target tab in the browser window"
        );
        Ok(())
    }
    fn move_browser_tab(
        &self,
        window: &WindowInfo,
        tab: u64,
        to_index: usize,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        ensure!(lock.live(ticket), "Stopped before moving the tab");
        let idx = u32::try_from(to_index).context("Invalid tab position")?;
        ensure!(
            unsafe { rd_move_browser_tab(window.pid as i32, window.id as u32, tab, idx) },
            "Could not move the tab in the browser window"
        );
        Ok(())
    }
    fn detach_browser_tab(
        &self,
        window: &WindowInfo,
        tab: u64,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        ensure!(lock.live(ticket), "Stopped before detaching the tab");
        ensure!(
            unsafe { rd_detach_browser_tab(window.pid as i32, window.id as u32, tab) },
            "Could not move the tab to a new browser window"
        );
        Ok(())
    }
    fn close_identified_browser_tab(
        &self,
        window: &WindowInfo,
        tab: u64,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        ensure!(lock.live(ticket), "Stopped before closing the tab");
        match unsafe { rd_close_browser_tab_button(window.pid as i32, window.id as u32, tab) } {
            1 => Ok(()),
            0 => self.close_browser_tab(window, tab, lock, ticket),
            _ => bail!("Could not close the identified tab in the browser window"),
        }
    }
    fn open_url(&self, url: &str) -> Result<()> {
        let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
        ensure!(
            matches!(parsed.scheme(), "http" | "https")
                && !url.starts_with('-')
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Use an http or https URL"
        );
        if let Ok(c_url) = CString::new(url) {
            if url_accepted(unsafe { rd_open_url(c_url.as_ptr(), std::ptr::null(), false) })? {
                return Ok(());
            }
        }
        let status = std::process::Command::new("/usr/bin/open")
            .args(["--", url])
            .status()
            .context("Could not open URL")?;
        ensure!(status.success(), "Could not open URL");
        Ok(())
    }
    fn open_url_in(&self, url: &str, browser: Option<&str>) -> Result<()> {
        let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
        ensure!(
            matches!(parsed.scheme(), "http" | "https")
                && !url.starts_with('-')
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Use an http or https URL"
        );
        let Some(browser) = browser else {
            return self.open_url(url);
        };
        if let (Ok(c_url), Ok(c_app)) = (CString::new(url), CString::new(browser)) {
            if url_accepted(unsafe { rd_open_url(c_url.as_ptr(), c_app.as_ptr(), false) })? {
                return Ok(());
            }
        }
        let status = std::process::Command::new("/usr/bin/open")
            .args(browser_selector(browser))
            .args(["--", url])
            .status()
            .with_context(|| format!("Could not start {browser}"))?;
        ensure!(
            status.success(),
            "Could not open the page in {browser}. Check that it is installed."
        );
        Ok(())
    }
    fn prepare_field(
        &self,
        page: &BrowserPage,
        label: &str,
        anchor: &str,
    ) -> Result<Box<dyn PreparedField>> {
        let owner = CString::new(page.window.app.as_str())?;
        let address = CString::new(page.document.as_str())?;
        let name = CString::new(label)?;
        let anchor = CString::new(anchor)?;
        let raw = unsafe {
            rd_prepare_field(
                page.window.pid.try_into()?,
                page.window.id.try_into()?,
                owner.as_ptr(),
                address.as_ptr(),
                name.as_ptr(),
                anchor.as_ptr(),
            )
        };
        let handle = std::ptr::NonNull::new(raw)
            .context("Focus an empty, editable field with the exact label on the current page.")?;
        Ok(Box::new(FieldHandle(handle)))
    }
    fn browser_page(&self, read_links: bool) -> Result<Option<BrowserPage>> {
        let page: Option<BrowserPage> = decode(unsafe { rd_browser_page(read_links, 0) });
        ensure!(
            !page.as_ref().is_some_and(|p| private_window(&p.window)),
            "Private window excluded"
        );
        Ok(page)
    }
    fn browser_page_on(&self, display: u32) -> Result<Option<BrowserPage>> {
        let page: Option<BrowserPage> = decode(unsafe { rd_browser_page(true, display) });
        ensure!(
            !page.as_ref().is_some_and(|p| private_window(&p.window)),
            "Private window excluded"
        );
        Ok(page)
    }
    fn chrome_close_target(&self, window: &WindowInfo, title: Option<&str>) -> Result<ChromeClose> {
        let name = title.map(CString::new).transpose()?;
        let raw = unsafe {
            rd_chrome_close_target(
                window.pid as i32,
                window.id as u32,
                name.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                std::ptr::null_mut(),
            )
        };
        decode(raw).context(
            "Chrome needs two or more tabs and one exact title with a visible Close button in the front window.",
        )
    }
    fn press_chrome_close(
        &self,
        window: &WindowInfo,
        title: Option<&str>,
        expected: &ChromeClose,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        let name = title.map(CString::new).transpose()?;
        let pid = window.pid as i32;
        let mut button = std::ptr::null_mut();
        let latest: Option<ChromeClose> = decode(unsafe {
            rd_chrome_close_target(
                pid,
                window.id as u32,
                name.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                &mut button,
            )
        });
        let (x, y) = expected.rect.center();
        let checks = (|| -> Result<()> {
            ensure!(
                latest.as_ref() == Some(expected) && !button.is_null(),
                "{}",
                if title.is_none() {
                    crate::engine::TAB_NO_INPUT
                } else {
                    "Chrome tabs changed before closing. No input sent."
                }
            );
            check_hit(window, x, y)?;
            ensure!(lock.live(ticket), "Stopped before closing the tab");
            Ok(())
        })();
        // Consume exactly the AX button found by the final lookup, even on
        // cancellation. Never fall back to Command-W or a coordinate click.
        let sent = unsafe { rd_finish_chrome_close(button, pid, checks.is_ok()) };
        checks?;
        ensure!(
            sent,
            "Chrome did not confirm the Close button press. Check the tab strip before retrying."
        );
        Ok(())
    }
    fn browser_tab_ids(&self, window: &WindowInfo) -> Result<Vec<u64>> {
        decode(unsafe { rd_browser_tab_strip(window.pid as i32, window.id as u32) })
            .context("Bring the browser window where Hover opened those tabs to the front.")
    }
    fn open_browser_tab(
        &self,
        expected: &BrowserPage,
        url: &str,
        pin_document: bool,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        let now = self.browser_destination(expected, pin_document, lock, ticket)?;
        ensure!(
            expected.tabs == now.tabs
                && (!expected.has_tab_ids()
                    || (now.has_tab_ids()
                        && expected.tab_ids.iter().all(|id| now.tab_ids.contains(id)))),
            "The tab strip changed before the next tab opened"
        );
        let url = CString::new(url)?;
        ensure!(lock.live(ticket), "Stopped before opening the tab");
        ensure!(
            unsafe {
                rd_open_browser_tab(now.window.pid as i32, now.window.id as u32, url.as_ptr())
            },
            "The browser did not confirm the tab request"
        );
        Ok(())
    }
    fn close_browser_tab(
        &self,
        window: &WindowInfo,
        tab: u64,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        let (pid, wid) = (window.pid as i32, window.id as u32);
        ensure!(lock.live(ticket), "Stopped before selecting the tab");
        ensure!(
            unsafe { rd_select_browser_tab_for_close(pid, wid, tab) },
            "Could not select the identified tab in the original browser window"
        );
        ensure!(
            unsafe { rd_verify_selected_browser_tab(pid, wid, tab) },
            "Browser focus changed before closing the tab"
        );
        ensure!(lock.live(ticket), "Stopped before closing the tab");
        ensure!(
            unsafe { rd_key(13, true, std::ptr::null(), 0) }, // Command-W
            "Could not send the close shortcut"
        );
        Ok(())
    }
    fn open_browser_window(
        &self,
        expected: &BrowserPage,
        url: &str,
        pin_document: bool,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        self.browser_destination(expected, pin_document, lock, ticket)?;
        ensure!(lock.live(ticket), "Stopped before opening the window");
        self.open_url_window(url, &expected.window.app)
    }
    fn post_info(&self, pid: u32) -> Result<LaunchInfo> {
        Ok(decode(unsafe { rd_post_info(pid as i32) }).unwrap_or_default())
    }
    fn open_post(&self, url: &str, browser: Option<&str>) -> Result<()> {
        let parsed = reqwest::Url::parse(url).context("Invalid URL")?;
        ensure!(
            matches!(parsed.scheme(), "http" | "https")
                && !url.starts_with('-')
                && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
            "Use an http or https URL"
        );
        if let Ok(c_url) = CString::new(url) {
            let c_app = browser.and_then(|b| CString::new(b).ok());
            let app_ptr = c_app.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
            if url_accepted(unsafe { rd_open_url(c_url.as_ptr(), app_ptr, true) })? {
                return Ok(());
            }
        }
        let mut open = std::process::Command::new("/usr/bin/open");
        open.arg("-g");
        if let Some(name) = browser {
            open.args(["-a", name]);
        }
        ensure!(
            open.args(["--", url]).status()?.success(),
            "Could not open the X post"
        );
        Ok(())
    }
    fn post_frame(&self, pid: u32, url: &str) -> Result<Option<Frame>> {
        let _guard = SCAN.lock().unwrap();
        let expected = std::ffi::CString::new(url)?;
        let tree: Option<Tree> =
            decode(unsafe { rd_ax(pid as i32, 0., 0., 0., 0., expected.as_ptr(), false, false) });
        let info = self.post_info(pid)?;
        if info.document.is_empty() {
            return Ok(None);
        }
        ensure!(
            info.pid == pid && info.document == url,
            "The selected post changed."
        );
        // The browser may publish the selected address before its web area.
        // Discard an incomplete or stale snapshot even when the address matches.
        let Some(ax) = tree.filter(|ax| ax.x_page.url == url) else {
            return Ok(None);
        };
        Ok(Some(Frame {
            window: WindowInfo {
                pid,
                title: ax.title,
                app: info.app,
                bounds: ax.bounds,
                ..Default::default()
            },
            restricted: ax.secure,
            field_values: ax.values,
            document: ax.document,
            x_page: ax.x_page,
            spans: ax.spans,
            targets: ax.targets,
            source: "Accessibility".into(),
            ..Default::default()
        }))
    }
    fn launch_info(&self, expected_browser: Option<u32>) -> Result<LaunchInfo> {
        Ok(decode(unsafe { rd_launch_info(expected_browser.unwrap_or(0)) }).unwrap_or_default())
    }
    fn launch_info_auto(&self) -> Result<LaunchInfo> {
        Ok(decode(unsafe { rd_launch_info(u32::MAX) }).unwrap_or_default())
    }
    fn create_item<'a>(
        &'a self,
        item: &'a OrganizerItem,
    ) -> futures_util::future::BoxFuture<'a, Result<()>> {
        Box::pin(organizer::create(item))
    }
    fn open_app(&self, app: &str) -> Result<()> {
        if let Ok(c_app) = CString::new(app) {
            if unsafe { rd_open_app(c_app.as_ptr()) } {
                return Ok(());
            }
        }
        let status = std::process::Command::new("/usr/bin/open")
            .args(["-a", app])
            .status()
            .with_context(|| format!("Could not open {app}"))?;
        ensure!(status.success(), "Could not find or open {app}");
        Ok(())
    }
    fn hide_app(&self, app: &str) -> Result<bool> {
        let c_app = CString::new(app)?;
        Ok(unsafe { rd_hide_app(c_app.as_ptr()) })
    }
    fn window_action(
        &self,
        action: &str,
        display: Option<u32>,
        expected: Option<(u32, u64)>,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<String> {
        let code = match action {
            "left" => 1,
            "right" => 2,
            "maximize" => 3,
            "center" => 4,
            "minimize" => 5,
            "move_display" => 6,
            _ => bail!("Unknown window action"),
        };
        let win = top()?;
        ensure!(
            expected.is_none_or(|target| target == (win.pid, win.id)),
            "The window confirmed with Read screen is no longer in front."
        );
        extern "C" fn live(context: *const c_void) -> bool {
            // The native call is synchronous and never retains the context.
            let (lock, ticket) = unsafe { &*context.cast::<(&Interlock, u64)>() };
            lock.live(*ticket)
        }
        let context = (lock, ticket);
        ensure!(
            unsafe {
                rd_window_action(
                    win.pid as i32,
                    win.id as u32,
                    code,
                    display.unwrap_or(0),
                    live,
                    std::ptr::from_ref(&context).cast(),
                )
            },
            "Could not verify the requested window change. Check the window before trying again."
        );
        let label = match action {
            "left" => format!("Tiled {} to the left half.", win.app),
            "right" => format!("Tiled {} to the right half.", win.app),
            "maximize" => format!("Expanded {} to fill the screen.", win.app),
            "center" => format!("Centered {}.", win.app),
            "minimize" => format!("Minimized {}.", win.app),
            "move_display" => format!("Moved {} to the requested display.", win.app),
            _ => format!("Adjusted {}.", win.app),
        };
        Ok(label)
    }
    fn system_command(&self, raw: &str) -> Result<Option<String>> {
        let clean = raw
            .trim()
            .trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
            .to_lowercase();
        let run_osa = |script: &str| -> Result<()> {
            let ok = std::process::Command::new("/usr/bin/osascript")
                .args(["-e", script])
                .status()?
                .success();
            ensure!(ok, "System command failed");
            Ok(())
        };
        if matches!(
            clean.as_str(),
            "mute" | "mute volume" | "mute mac" | "mute audio"
        ) {
            if unsafe { rd_set_volume(0, 1) } < 0 {
                run_osa("set volume with output muted")?;
            }
            return Ok(Some("Muted system volume.".into()));
        }
        if matches!(
            clean.as_str(),
            "unmute" | "unmute volume" | "unmute mac" | "unmute audio"
        ) {
            if unsafe { rd_set_volume(0, 0) } < 0 {
                run_osa("set volume without output muted")?;
            }
            return Ok(Some("Unmuted system volume.".into()));
        }
        if matches!(
            clean.as_str(),
            "volume up" | "turn volume up" | "louder" | "turn up volume" | "turn up the volume"
        ) {
            let lvl = unsafe { rd_set_volume(2, 12) };
            if lvl >= 0 {
                return Ok(Some(format!("Raised volume to {lvl}%.")));
            }
            run_osa("set volume output volume ((output volume of (get volume settings)) + 12)")?;
            return Ok(Some("Raised system volume.".into()));
        }
        if matches!(
            clean.as_str(),
            "volume down"
                | "turn volume down"
                | "quieter"
                | "lower volume"
                | "turn down volume"
                | "turn down the volume"
        ) {
            let lvl = unsafe { rd_set_volume(2, -12) };
            if lvl >= 0 {
                return Ok(Some(format!("Lowered volume to {lvl}%.")));
            }
            run_osa("set volume output volume ((output volume of (get volume settings)) - 12)")?;
            return Ok(Some("Lowered system volume.".into()));
        }
        let vol_rest = clean
            .strip_prefix("set volume to ")
            .or_else(|| clean.strip_prefix("set the volume to "))
            .or_else(|| clean.strip_prefix("volume to "))
            .or_else(|| clean.strip_prefix("volume "));
        if let Some(rest) = vol_rest {
            if let Ok(lvl) = rest.trim().trim_end_matches('%').trim().parse::<u32>() {
                let clamped = lvl.min(100);
                if unsafe { rd_set_volume(1, clamped as i32) } < 0 {
                    run_osa(&format!("set volume output volume {clamped}"))?;
                }
                return Ok(Some(format!("Set volume to {clamped}%.")));
            }
        }
        if matches!(
            clean.as_str(),
            "dark mode"
                | "dark mode on"
                | "enable dark mode"
                | "turn on dark mode"
                | "switch to dark mode"
        ) {
            run_osa(
                r#"tell application "System Events" to tell appearance preferences to set dark mode to true"#,
            )?;
            return Ok(Some("Enabled dark mode.".into()));
        }
        if matches!(
            clean.as_str(),
            "light mode"
                | "dark mode off"
                | "disable dark mode"
                | "turn off dark mode"
                | "switch to light mode"
        ) {
            run_osa(
                r#"tell application "System Events" to tell appearance preferences to set dark mode to false"#,
            )?;
            return Ok(Some("Switched to light mode.".into()));
        }
        if matches!(clean.as_str(), "toggle dark mode" | "toggle appearance") {
            run_osa(
                r#"tell application "System Events" to tell appearance preferences to set dark mode to not dark mode"#,
            )?;
            return Ok(Some("Toggled dark mode.".into()));
        }
        Ok(None)
    }
    fn dispatch(&self, win: &WindowInfo, action: &Action, lock: &Interlock, t: u64) -> Result<()> {
        self.dispatch_with_endpoint(win, action, lock, t, None)
    }
    fn dispatch_with_endpoint(
        &self,
        win: &WindowInfo,
        action: &Action,
        lock: &Interlock,
        t: u64,
        endpoint: Option<&Target>,
    ) -> Result<()> {
        let check = || -> Result<()> {
            ensure!(lock.live(t), "Input stopped");
            Ok(())
        };
        check().map_err(crate::platform::BeforeInput)?;
        match &action.gesture {
            Gesture::OpenUrl { url } => return self.open_url(url),
            Gesture::OpenApp { app } => return self.open_app(app),
            _ => {}
        }
        let (x, y) = action.target.rect.center();

        if needs_pointer(&action.gesture) {
            check_hit(win, x, y).map_err(crate::platform::BeforeInput)?;
        } else {
            check_keys(win).map_err(crate::platform::BeforeInput)?;
        }
        let check_endpoint = |a, b| -> Result<()> {
            check_hit(win, a, b)?;
            if let Some(target) = endpoint {
                self.check_gesture_target(win, target)?;
            }
            check()
        };
        let mouse = |kind, x, y, n| -> Result<()> {
            if kind != 1 {
                check()?;
            }
            ensure!(unsafe { rd_mouse(kind, x, y, n) }, "Pointer event failed");
            Ok(())
        };
        let click = |n| -> Result<()> {
            mouse(0, x, y, n)?;
            mouse(1, x, y, n)
        };
        let key = |code, cmd, text: &[u16]| -> Result<()> {
            check()?;
            ensure!(
                unsafe { rd_key(code, cmd, text.as_ptr(), text.len() as i32) },
                "Key event failed"
            );
            Ok(())
        };
        match &action.gesture {
            Gesture::Click => click(1)?,
            Gesture::Double => {
                click(1)?;
                thread::sleep(Duration::from_millis(20));
                check_endpoint(x, y).and_then(|_| click(2)).context(
                    "The first click was sent. The double-click was interrupted. Check the app.",
                )?;
            }
            Gesture::Scroll { lines } => {
                let pixels = calibrated_scroll_pixels(*lines, action.target.rect.h);
                mouse(4, x, y, pixels)?
            }
            Gesture::ScrollPixels { pixels, .. } => {
                ensure!(
                    (1..=30_000).contains(&pixels.unsigned_abs()),
                    "Invalid page scroll"
                );
                mouse(4, x, y, *pixels)?;
            }
            Gesture::Drag { to } => {
                drag_once(
                    (x, y),
                    to.center(),
                    |a, b| check_hit(win, a, b),
                    || {
                        let (a, b) = to.center();
                        check_endpoint(a, b)
                    },
                    |kind, a, b| {
                        if kind == 2 {
                            check_keys(win)?;
                        }
                        mouse(kind, a, b, 1)
                    },
                )?;
            }
            Gesture::Enter => key(36, false, &[])?,
            Gesture::Shortcut { key: k } => {
                // mods bitmask: 1=Command, 2=Control, 4=Option, 8=Shift.
                let (code, mods): (i32, u32) = match k.as_str() {
                    "find" => (3, 1),
                    "select_all" => (0, 1),
                    "copy" => (8, 1),
                    "paste" => (9, 1),
                    "undo" => (6, 1),
                    "save" => (1, 1),
                    "address_bar" => (37, 1),
                    "new_tab" => (17, 1),
                    "close_tab" => (13, 1),
                    "next_tab" => (48, 2),            // Control+Tab
                    "previous_tab" => (48, 2 | 8),    // Control+Shift+Tab
                    "move_tab_left" => (116, 2 | 8),  // Control+Shift+PageUp
                    "move_tab_right" => (121, 2 | 8), // Control+Shift+PageDown
                    "reload" => (15, 1),
                    "back" => (33, 1),
                    "forward" => (30, 1),
                    "tab" => (48, 0),
                    "escape" => (53, 0),
                    "enter" => (36, 0),
                    "backspace" => (51, 0),
                    "space" => (49, 0),
                    "up" => (126, 0),
                    "down" => (125, 0),
                    "left" => (123, 0),
                    "right" => (124, 0),
                    _ => bail!("Unknown shortcut"),
                };
                check()?;
                ensure!(
                    unsafe { rd_key_mods(code, mods, std::ptr::null(), 0) },
                    "Key event failed"
                );
            }
            Gesture::Type { text, submit } => {
                unsafe { rd_mark_focus(win.pid as i32) };
                click(1)?;
                if action.target.role == "GrokComposer" {
                    thread::sleep(Duration::from_millis(25));
                    let current = top()?;
                    ensure!(
                        current.id == win.id
                            && current.pid == win.pid
                            && current.bounds == win.bounds
                            && (current.title.is_empty() || current.title == win.title),
                        "Typing destination changed"
                    );
                    let chars = text.encode_utf16().collect::<Vec<_>>();
                    for insert in [true, false] {
                        let mut ok = false;
                        for wait in [0, 20, 50, 100, 200] {
                            if wait > 0 {
                                thread::sleep(Duration::from_millis(wait));
                            }
                            check()?;
                            let result = unsafe {
                                rd_grok_prompt(
                                    win.pid as i32,
                                    chars.as_ptr(),
                                    chars.len() as i32,
                                    insert,
                                )
                            };
                            ensure!(
                                result >= 0,
                                "Grok changed before the edit. No prompt submitted."
                            );
                            if result == 1 {
                                ok = true;
                                break;
                            }
                        }
                        ensure!(
                            ok,
                            "Could not verify the text in Grok. No prompt submitted."
                        );
                        if insert {
                            let mut batch = Vec::with_capacity(16);
                            for ch in text.chars() {
                                if batch.len() + ch.len_utf16() > 16 {
                                    key(0, false, &batch)?;
                                    batch.clear();
                                }
                                batch.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
                            }
                            if !batch.is_empty() {
                                key(0, false, &batch)?;
                            }
                        }
                    }
                    if *submit {
                        key(36, false, &[])?;
                    }
                    return Ok(());
                }
                let focused = || {
                    for pause in [0, 12, 28, 55, 110, 200, 400] {
                        if pause > 0 {
                            thread::sleep(Duration::from_millis(pause));
                        }
                        if !lock.live(t) {
                            return false;
                        }
                        if unsafe { rd_text_focus(win.pid as i32, x, y) } {
                            return true;
                        }
                    }
                    false
                };
                ensure!(focused(), "Typing destination is not a verified text field");
                check_destination(win).context("Typing destination changed")?;
                let mut batch = Vec::with_capacity(16);
                let mut sent_chars = 0usize;
                for ch in text.chars() {
                    if batch.len() + ch.len_utf16() > 16 {
                        key(0, false, &batch)?;
                        batch.clear();
                        sent_chars += 16;
                        if sent_chars.is_multiple_of(64) {
                            ensure!(focused(), "Typing destination is not a verified text field");
                        }
                    }
                    batch.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
                }
                if !batch.is_empty() {
                    key(0, false, &batch)?;
                }
                if *submit {
                    thread::sleep(Duration::from_millis(18));
                    check_destination(win).context("Typing destination changed before Enter")?;
                    ensure!(focused(), "Typing destination changed before Enter");
                    key(36, false, &[])?;
                }
            }
            Gesture::OpenUrl { .. } | Gesture::OpenApp { .. } => {}
        }
        Ok(())
    }
}
