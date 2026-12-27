//! Current-monitor placement. Never send global shortcuts or retarget after review.
use super::*;
use ::windows::Win32::{
    Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONULL},
    UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    },
};

// Worker threads are pooled. Restore their previous DPI mode on every return.
struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    fn physical() -> Result<Self> {
        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        ensure!(!previous.0.is_null(), "Could not determine display scale.");
        Ok(Self(previous))
    }
}
impl Drop for Dpi {
    fn drop(&mut self) {
        unsafe {
            let _ = SetThreadDpiAwarenessContext(self.0);
        }
    }
}

fn work_area(w: HWND) -> Result<(HMONITOR, Rect)> {
    let monitor = unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONULL) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    ensure!(
        !monitor.is_invalid() && unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool(),
        "Could not read the current monitor's work area."
    );
    Ok((monitor, rect(info.rcWork)))
}

#[cfg(test)]
mod fixture;

fn foreground_handle() -> HWND {
    #[cfg(test)]
    if let Some(w) = fixture::sample_window() {
        return w;
    }
    unsafe { GetForegroundWindow() }
}

// Hover may own focus while its bar or approval card is visible. Never
// skip a different app's focused dialog to reach a window behind it.
fn current(expected: Option<HWND>) -> Result<WindowInfo> {
    unsafe {
        let fg = foreground_handle();
        ensure!(!fg.is_invalid(), "Focus a resizable window first.");
        let info = window_from(fg, expected)?;
        let w = hwnd(&info);
        ensure!(
            fg == w || pid(fg) == GetCurrentProcessId(),
            "Foreground window changed."
        );
        ensure!(!private_window(&info), "Protected window excluded.");
        let style = GetWindowLongW(w, GWL_STYLE) as u32;
        let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
        ensure!(
            style & WS_THICKFRAME.0 != 0
                && style & (WS_CHILD.0 | WS_DISABLED.0) == 0
                && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
                && GetAncestor(w, GA_ROOT) == w
                && GetWindow(w, GW_OWNER).is_err()
                && !IsHungAppWindow(w).as_bool()
                && !IsIconic(w).as_bool()
                && !cloaked(w)
                && !click_through(w),
            "Choose a responsive, resizable app window, not a dialog."
        );
        ensure!(foreground_handle() == fg, "Foreground window changed.");
        Ok(info)
    }
}

pub(super) fn target() -> Result<Frame> {
    let _dpi = Dpi::physical()?;
    let win = current(None)?;
    let mut frame = unsafe { scan(&win) }.context("Could not inspect the window for tiling")?;
    ensure!(
        current(Some(hwnd(&win)))? == win,
        "Window changed during inspection."
    );
    annotate(&mut frame);
    Ok(frame)
}

pub(super) fn apply(win: &WindowInfo, side: &str, lock: &Interlock, ticket: u64) -> Result<()> {
    let _dpi = Dpi::physical()?;
    let w = hwnd(win);
    let area = work_area(w)?;
    let half = rules::tile_half(area.1, side).context("Choose the left or right half.")?;
    let checked = || -> Result<WindowInfo> {
        let now = current(Some(w))?;
        ensure!(
            same_window(&now, win) && now.app == win.app && now.title == win.title,
            "The selected window changed. Tiling stopped."
        );
        ensure!(
            work_area(w)? == area,
            "Display layout changed. Tiling stopped."
        );
        ensure!(
            lock.live(ticket) && RUNNING.load(Ordering::Acquire),
            "Window action stopped."
        );
        Ok(now)
    };
    let mut now = checked()?;
    ensure!(now.bounds == win.bounds, "Window moved before tiling.");
    if unsafe { IsZoomed(w) }.as_bool() {
        // Restoring can change the frame insets or return to a different display.
        ensure!(
            unsafe { ShowWindowAsync(w, SW_SHOWNOACTIVATE) }.as_bool(),
            "Could not restore the maximized window."
        );
        let deadline = Instant::now() + Duration::from_millis(900);
        loop {
            thread::sleep(Duration::from_millis(30));
            now = checked()?;
            if !unsafe { IsZoomed(w) }.as_bool() {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "Restore was not confirmed. Tiling stopped."
            );
        }
    }
    let mut outer = RECT::default();
    unsafe { GetWindowRect(w, &mut outer) }?;
    let target = rules::tile_outer(half, now.bounds, rect(outer))
        .context("Could not measure the window borders.")?;
    ensure!(
        checked()?.bounds == now.bounds,
        "Window changed before placement."
    );
    unsafe {
        SetWindowPos(
            w,
            None,
            target.x as i32,
            target.y as i32,
            target.w as i32,
            target.h as i32,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
        )
    }
    .context("Windows refused to move this window")?;

    // The target may enforce its own minimum size. Never report success
    // from the return code alone, or keep resending a move it refused.
    let deadline = Instant::now() + Duration::from_millis(1200);
    let mut matched = false;
    loop {
        thread::sleep(Duration::from_millis(35));
        let actual = checked()?;
        let fits = rules::tile_matches(actual.bounds, half) && !unsafe { IsZoomed(w) }.as_bool();
        if fits && matched {
            return Ok(());
        }
        matched = fits;
        ensure!(
            Instant::now() < deadline,
            "Windows did not confirm the requested half. Check the window's minimum size."
        );
    }
}
