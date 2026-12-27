//! Decisions the Windows adapter makes, kept apart from the Windows calls so
//! `tests/windows_rules.rs` can check them on every platform.
use crate::model::Rect;
use std::{
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

/// What one top-level window says about itself.
#[derive(Clone, Copy, Debug, Default)]
pub struct Surface<'a> {
    pub own: bool,
    pub visible: bool,
    pub minimized: bool,
    pub cloaked: bool,
    pub click_through: bool,
    /// A tool window, or one that never takes focus.
    pub helper: bool,
    pub topmost: bool,
    pub class: &'a str,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Take,
    /// Use this window only when no ordinary window follows it.
    Spare,
    Skip,
}

/// Whether a window in the stacking order can be the one the user means.
/// `front` is the window that has focus. While Hover itself has focus, the
/// windows below it are read instead, and those start with the taskbar and
/// anything else that is always on top.
pub fn choose(s: &Surface, front: bool) -> Choice {
    let shell = matches!(
        s.class,
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW"
    );
    if s.own
        || !s.visible
        || s.minimized
        || s.cloaked
        || s.click_through
        || shell
        || s.width <= 96.
        || s.height <= 60.
    {
        Choice::Skip
    } else if front {
        Choice::Take
    } else if s.helper {
        Choice::Skip
    } else if s.topmost {
        Choice::Spare
    } else {
        Choice::Take
    }
}

/// Repeats `probe` until it has an answer or `limit` passes. It always asks
/// at least once.
pub fn poll<T>(limit: Duration, step: Duration, mut probe: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + limit;
    loop {
        if let Some(found) = probe() {
            return Some(found);
        }
        if Instant::now() >= end {
            return None;
        }
        thread::sleep(step);
    }
}

/// Runs `read` again once when the first try failed only because a control
/// disappeared while it was being read.
pub fn reread<T, E>(
    gone: impl Fn(&E) -> bool,
    mut read: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    match read() {
        Err(e) if gone(&e) => read(),
        first => first,
    }
}

/// The order to read controls in, and whether any on the screen fall outside
/// `limit`. Controls on the screen come first, in tree order, then the ones
/// scrolled out of view.
pub fn reading_order(offscreen: &[bool], limit: usize) -> (Vec<usize>, bool) {
    let part = |hidden: bool| (0..offscreen.len()).filter(move |&i| offscreen[i] == hidden);
    let visible = offscreen.iter().filter(|hidden| !**hidden).count();
    (part(false).chain(part(true)).collect(), visible > limit)
}

/// Whether the control under the pointer is the one Hover chose. `Text field`
/// is the name Hover gives a field that has none.
pub fn same_control(label: &str, rect: Rect, name: &str, at: Rect) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= 1.5;
    let named = if name.trim().is_empty() {
        label == "Text field"
    } else {
        label.trim() == name.trim()
    };
    named
        && rect.valid()
        && at.valid()
        && near(rect.x, at.x)
        && near(rect.y, at.y)
        && near(rect.w, at.w)
        && near(rect.h, at.h)
}

/// Only the Notepad editor reported in #33. A writable document alone
/// does not identify a safe typing destination.
pub fn notepad_editor(
    app: &str,
    pid: u32,
    owner: i32,
    class: &str,
    read_only: Option<bool>,
) -> bool {
    app.eq_ignore_ascii_case("notepad.exe")
        && pid != 0
        && u32::try_from(owner) == Ok(pid)
        && class == "RichEditD2DPT"
        && read_only == Some(false)
}

/// Start with an empty document. If focus moves or another writer changes
/// the contents, the next check must stop the remaining keystrokes.
pub fn matches_typed_prefix(value: &[u16], text: &str, sent: usize) -> bool {
    value.len() == sent && value.iter().copied().eq(text.encode_utf16().take(sent))
}

/// A writable, keyboard-focusable UIA Document control owned by the foreground
/// window process. Typing into it still goes through Safety review.
pub fn writable_document(pid: u32, owner: i32, read_only: Option<bool>, focusable: bool) -> bool {
    pid != 0 && u32::try_from(owner) == Ok(pid) && read_only == Some(false) && focusable
}

/// Match result for typing into a blank or existing Notepad document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaMatch {
    Unchanged,
    At(usize),
}

/// Verify that typing `sent` UTF-16 units of `text` into a Notepad document
/// that started with `initial` produced `value` at one consistent insertion
/// offset, with no external edits or focus drift.
pub fn matches_typed_delta(
    initial: &[u16],
    value: &[u16],
    text: &str,
    sent: usize,
    locked_offset: Option<usize>,
) -> Option<DeltaMatch> {
    if sent == 0 {
        return (value == initial).then_some(DeltaMatch::Unchanged);
    }
    if initial.is_empty() && locked_offset.is_none_or(|k| k == 0) {
        return matches_typed_prefix(value, text, sent).then_some(DeltaMatch::At(0));
    }
    let inserted: Vec<u16> = text.encode_utf16().take(sent).collect();
    if inserted.len() != sent || value.len() != initial.len() + sent {
        return None;
    }
    let fits = |k: usize| {
        k <= initial.len()
            && value[..k] == initial[..k]
            && value[k..k + sent] == inserted[..]
            && value[k + sent..] == initial[k..]
    };
    if let Some(k) = locked_offset {
        return fits(k).then_some(DeltaMatch::At(k));
    }
    if fits(initial.len()) {
        return Some(DeltaMatch::At(initial.len()));
    }
    (0..initial.len()).find(|&k| fits(k)).map(DeltaMatch::At)
}

/// Convert a Windows HWND handle value into `LaunchInfo.window`.
pub fn launch_window_id(hwnd: u64) -> u32 {
    u32::try_from(hwnd).unwrap_or(0)
}

/// Whether a window found behind Hover may be reported as the launched target
/// before Hover yields focus to it. Never report a background app while a
/// different external application holds foreground focus.
pub fn launch_candidate_visible(
    fg_is_target: bool,
    fg_is_own: bool,
    target_minimized: bool,
) -> bool {
    fg_is_target || (fg_is_own && !target_minimized)
}

/// Only keep retrying `SetForegroundWindow` while foreground is transitioning
/// (null) or still belongs to Hover. If another user app took focus, stop.
pub fn retry_focus_on_foreground(fg_is_target: bool, fg_is_own: bool, fg_is_null: bool) -> bool {
    !fg_is_target && (fg_is_own || fg_is_null)
}

/// Keyboard-only gestures follow keyboard focus and must not be blocked by
/// Hover's bar or a small popup overlapping the center of the window.
pub fn needs_pointer(gesture: &crate::model::Gesture) -> bool {
    !matches!(
        gesture,
        crate::model::Gesture::Enter | crate::model::Gesture::Shortcut { .. }
    )
}

/// Convert Hover's 3-tier logical scroll units (small=2, normal=6, large=12)
/// into calibrated Win32 `MOUSEEVENTF_WHEEL` deltas (120 = 1 wheel notch).
pub fn scroll_wheel_delta(lines: i32) -> i32 {
    if lines == 0 {
        return 0;
    }
    let sign = lines.signum();
    let mag = lines.unsigned_abs();
    let delta = if mag <= 2 {
        120
    } else if mag <= 6 {
        360
    } else if mag <= 12 {
        720
    } else {
        (mag.min(24) as i32) * 60
    };
    sign * delta
}

/// `MOUSEEVENTF` down and up flags for the button that clicks. Input is sent
/// as a physical button, so a swapped mouse clicks with the right one.
pub fn primary_button(swapped: bool) -> (u32, u32) {
    if swapped {
        (0x0008, 0x0010)
    } else {
        (0x0002, 0x0004)
    }
}

/// Store apps draw inside a window that belongs to this process.
pub fn hosts_store_apps(process: &str) -> bool {
    process.eq_ignore_ascii_case("ApplicationFrameHost.exe")
}

/// Chromium builds the tree for a page only after something asks for it, so the
/// first read shows a toolbar around an empty page. `controls` are the
/// rectangles of everything read except the page itself.
pub fn page_pending(
    class: &str,
    document: Option<Rect>,
    mut controls: impl Iterator<Item = Rect>,
) -> bool {
    class.starts_with("Chrome_WidgetWin")
        && document.is_none_or(|page| !controls.any(|r| r.valid() && page.contains(r.center())))
}

/// How much to shrink a picture so its longest side fits `limit`.
pub fn shrink(width: u32, height: u32, limit: u32) -> f64 {
    let longest = width.max(height).max(1);
    if limit == 0 || longest <= limit {
        1.
    } else {
        limit as f64 / longest as f64
    }
}

/// Program names to try, in order, for one recognized application.
pub fn programs(exe: &str) -> Vec<&str> {
    match exe {
        // The current Teams. The older name is kept for machines that have it.
        "teams.exe" => vec!["ms-teams.exe", exe],
        _ => vec![exe],
    }
}

/// Start menu names for a recognized application that Windows cannot find by
/// its program name. Many apps installed for one user register only these.
fn shortcut_names(exe: &str) -> Vec<&str> {
    let stem = exe.strip_suffix(".exe").unwrap_or(exe);
    match stem {
        "code" => vec!["Visual Studio Code"],
        "zoom" => vec!["Zoom Workplace", "Zoom"],
        "teams" => vec!["Microsoft Teams"],
        _ => vec![stem],
    }
}

/// The Start menu shortcut for `exe` under `roots`, by exact name.
pub fn shortcut(roots: &[PathBuf], exe: &str) -> Option<PathBuf> {
    fn find(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
        let mut folders = Vec::new();
        for entry in std::fs::read_dir(dir).ok()?.flatten().take(512) {
            let (path, Ok(kind)) = (entry.path(), entry.file_type()) else {
                continue;
            };
            let is = |part: Option<&std::ffi::OsStr>, wanted: &str| {
                part.and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(wanted))
            };
            if kind.is_file() && is(path.extension(), "lnk") && is(path.file_stem(), name) {
                return Some(path);
            }
            if kind.is_dir() && depth > 0 {
                folders.push(path);
            }
        }
        folders.iter().find_map(|f| find(f, name, depth - 1))
    }
    shortcut_names(exe)
        .iter()
        .find_map(|name| roots.iter().find_map(|root| find(root, name, 2)))
}

/// Stable non-zero 64-bit identity derived from a Windows UIA `RuntimeId`.
pub fn runtime_id_hash(runtime_id: &[i32]) -> u64 {
    use sha2::{Digest, Sha256};
    if runtime_id.is_empty() {
        return 0;
    }
    let mut h = Sha256::new();
    for &part in runtime_id {
        h.update(part.to_le_bytes());
    }
    let digest = h.finalize();
    let val = u64::from_le_bytes(digest[..8].try_into().unwrap());
    if val == 0 {
        1
    } else {
        val
    }
}

/// Choose the display with the largest intersection area for `window`.
pub fn display_for_rect(window: Rect, screens: &[(u32, Rect)]) -> Option<u32> {
    if !window.valid() {
        return None;
    }
    let mut best = None;
    let mut largest = 0.0_f64;
    for &(id, screen) in screens {
        if !screen.valid() {
            continue;
        }
        let left = window.x.max(screen.x);
        let top = window.y.max(screen.y);
        let right = (window.x + window.w).min(screen.x + screen.w);
        let bottom = (window.y + window.h).min(screen.y + screen.h);
        if right > left && bottom > top {
            let area = (right - left) * (bottom - top);
            if area > largest {
                largest = area;
                best = Some(id);
            }
        }
    }
    best
}

/// Number of `Ctrl+Shift+PageUp` (negative) or `Ctrl+Shift+PageDown` (positive)
/// steps needed to move a tab from `from_index` to `to_index`.
pub fn tab_move_steps(from_index: usize, to_index: usize, len: usize) -> Option<(bool, usize)> {
    if len < 2 || from_index >= len || to_index >= len || from_index == to_index {
        return None;
    }
    if to_index > from_index {
        Some((true, to_index - from_index))
    } else {
        Some((false, from_index - to_index))
    }
}

/// Use physical pixels throughout, including negative desktop coordinates.
/// Give an odd spare pixel to the right half so the halves meet exactly.
pub fn tile_half(work: Rect, side: &str) -> Option<Rect> {
    if !work.valid() || work.w < 2. {
        return None;
    }
    let split = (work.w / 2.).floor();
    match side {
        "left" => Some(Rect { w: split, ..work }),
        "right" => Some(Rect {
            x: work.x + split,
            w: work.w - split,
            ..work
        }),
        _ => None,
    }
}

/// SetWindowPos takes the outer rectangle, including invisible resize borders.
/// Preserve each individual inset, as the title bar and bottom can differ.
pub fn tile_outer(half: Rect, visible: Rect, outer: Rect) -> Option<Rect> {
    if !half.valid() || !visible.valid() || !outer.valid() {
        return None;
    }
    let left = visible.x - outer.x;
    let top = visible.y - outer.y;
    let right = outer.w - visible.w - left;
    let bottom = outer.h - visible.h - top;
    if ![left, top, right, bottom]
        .into_iter()
        .all(|v| (0.0..=64.).contains(&v))
    {
        return None;
    }
    let r = Rect {
        x: half.x - left,
        y: half.y - top,
        w: half.w + left + right,
        h: half.h + top + bottom,
    };
    r.valid().then_some(r)
}

pub fn tile_matches(actual: Rect, half: Rect) -> bool {
    actual.valid()
        && half.valid()
        && (actual.x - half.x).abs() <= 2.
        && (actual.y - half.y).abs() <= 2.
        && (actual.x + actual.w - half.x - half.w).abs() <= 2.
        && (actual.y + actual.h - half.y - half.h).abs() <= 2.
}
