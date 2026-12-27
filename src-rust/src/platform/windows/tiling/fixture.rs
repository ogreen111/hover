//! Run separately on an idle Windows desktop. Operate only on a disposable
//! child form. No screenshots, credentials, model calls, keystrokes or clicks.

use crate::{
    engine::{Network, Runtime},
    model::{Mode, Origin},
    platform::Native,
    settings::{Keys, Prefs, Speech, Vessel},
};
use ::windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS},
        Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL},
    },
    System::Threading::CREATE_NO_WINDOW,
    UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        WindowsAndMessaging::{
            FindWindowW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
            IsWindowVisible, IsZoomed, ShowWindowAsync, SW_MAXIMIZE,
        },
    },
};
use anyhow::{ensure, Context, Result};
use std::{
    env,
    mem::size_of,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::Duration,
};
use tokio::time::{sleep, timeout};

use ::windows::core::HSTRING;
use std::sync::atomic::{AtomicU32, Ordering};

// Hosted service desktops may have no global foreground. Bind only the
// foreground lookup to our visible sample in this test binary. The runtime,
// UIA scan, window movement, DPI handling and verification remain native.
static SAMPLE: AtomicU32 = AtomicU32::new(0);
pub(super) fn sample_window() -> Option<HWND> {
    let pid = SAMPLE.load(Ordering::Acquire);
    (pid != 0).then(|| lookup(pid).unwrap_or_default())
}

fn lookup(pid: u32) -> Option<HWND> {
    unsafe {
        let title = HSTRING::from(format!("Hover tiling fixture {pid}"));
        let w = FindWindowW(None, &title).ok()?;
        let mut owner = 0;
        GetWindowThreadProcessId(w, Some(&mut owner));
        (owner == pid && IsWindowVisible(w).as_bool()).then_some(w)
    }
}

struct Form(Child);
impl Drop for Form {
    fn drop(&mut self) {
        SAMPLE.store(0, Ordering::Release);
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Form {
    async fn open(style: &str) -> Result<Self> {
        let shell = PathBuf::from(env::var_os("SystemRoot").context("Windows directory")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let mut form = Self(
            Command::new(shell)
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-STA",
                    "-Command",
                    r#"
                $ErrorActionPreference = 'Stop'
                Add-Type -AssemblyName System.Windows.Forms
                $f = New-Object System.Windows.Forms.Form
                $f.Text = "Hover tiling fixture $PID"
                $f.FormBorderStyle = $env:HOVER_TEST_BORDER
                $f.StartPosition = 'CenterScreen'
                $f.Size = New-Object Drawing.Size(420, 260)
                $f.Add_Shown({ $f.Activate() })
                [System.Windows.Forms.Application]::Run($f)
            "#,
                ])
                .env("HOVER_TEST_BORDER", style)
                .creation_flags(CREATE_NO_WINDOW.0)
                .stdin(Stdio::null())
                .spawn()?,
        );
        timeout(Duration::from_secs(20), async {
            while form.front().is_none() {
                ensure!(form.0.try_wait()?.is_none(), "Fixture exited");
                sleep(Duration::from_millis(50)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await
        .context("No visible fixture window")??;
        sleep(Duration::from_millis(450)).await;
        let w = form.front().context("Sample disappeared")?;
        let fg = unsafe { GetForegroundWindow() };
        if fg == w {
            println!("Using actual foreground focus");
        } else {
            ensure!(
                env::var("GITHUB_ACTIONS").as_deref() == Ok("true"),
                "Focus the fixture first"
            );
            println!("Service desktop. Simulating foreground selection for the fixture PID only.");
            SAMPLE.store(form.0.id(), Ordering::Release);
        }
        env::set_var("REFLEXDESK_TARGET_PID", form.0.id().to_string());
        Ok(form)
    }
    fn front(&self) -> Option<HWND> {
        lookup(self.0.id())
    }
    fn bounds(&self) -> Result<RECT> {
        let w = self.front().context("Lost fixture focus")?;
        let mut r = RECT::default();
        unsafe {
            if DwmGetWindowAttribute(
                w,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut r as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            )
            .is_err()
            {
                GetWindowRect(w, &mut r)?;
            }
        }
        Ok(r)
    }
}

async fn request(rt: &Runtime, side: &str, approve: bool) -> Result<()> {
    let task = rt.run(
        uuid::Uuid::new_v4().to_string(),
        format!("Tile this window {side}"),
        Origin::Local,
    );
    tokio::pin!(task);
    let mut reviewed = false;
    let reply = loop {
        tokio::select! {
            result=&mut task => break result,
            _=sleep(Duration::from_millis(20)) => {
                if let Some(card)=rt.card(){
                    ensure!(!reviewed && card.label==format!("Tile window {side}"),"Unexpected review");
                    rt.respond(&card.nonce,approve)?;
                    reviewed=true;
                }
            }
        }
    };
    ensure!(
        reviewed,
        "Expected a sensitive-app review for the PowerShell fixture, got {reply:?}"
    );
    if approve {
        let value = reply?;
        ensure!(
            value["verified"] == true && value["route"] == "window.procedure",
            "Missing verification"
        );
    } else {
        ensure!(reply.is_err(), "Cancellation ignored");
    }
    Ok(())
}

#[tokio::test]
#[ignore = "opens temporary Windows forms on an idle desktop"]
async fn tile_current_window_end_to_end() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    }
    let temp = tempfile::tempdir()?;
    let prefs = Prefs {
        vessel: Vessel::Local,
        local_only: true,
        voice: Speech::Text,
        reflex: false,
        workspace: false,
        embedding: false,
        screen: true,
        pixels: false,
        ..Default::default()
    };
    let rt = Runtime::new(
        temp.path().into(),
        Arc::new(Native),
        Keys::default(),
        prefs,
        Arc::new(Network),
        Arc::new(|_, _| {}),
    )?;
    rt.device.monitor(rt.lock.clone())?;
    let form = Form::open("Sizable").await?;
    let w = form.front().context("No sample window")?;
    let original = form.bounds()?;
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    ensure!(
        unsafe { GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONULL), &mut info) }
            .as_bool()
    );
    let work = info.rcWork;
    rt.select_mode(Mode::DryRun, false)?;
    let preview = rt
        .run(
            "preview".into(),
            "Tile this window left".into(),
            Origin::Local,
        )
        .await?;
    ensure!(preview["proposed"].is_string() && form.bounds()? == original);
    rt.select_mode(Mode::Drive, false)?;
    timeout(Duration::from_secs(15), request(&rt, "right", false)).await??;
    ensure!(form.bounds()? == original);
    println!("Preview and cancelled review left the sample unchanged");
    for side in ["left", "right", "left"] {
        if side == "right" {
            ensure!(form.front() == Some(w));
            ensure!(unsafe { ShowWindowAsync(w, SW_MAXIMIZE) }.as_bool());
            sleep(Duration::from_millis(700)).await;
            ensure!(unsafe { IsZoomed(w) }.as_bool(), "Fixture did not maximize");
        }
        timeout(Duration::from_secs(15), request(&rt, side, true)).await??;
        sleep(Duration::from_millis(300)).await;
        let r = form.bounds()?;
        let split = work.left + (work.right - work.left) / 2;
        let (x, end) = if side == "left" {
            (work.left, split)
        } else {
            (split, work.right)
        };
        println!("{side} observed {r:?} on {work:?}");
        ensure!(
            form.front() == Some(w)
                && (r.left - x).abs() <= 2
                && (r.right - end).abs() <= 2
                && (r.top - work.top).abs() <= 2
                && (r.bottom - work.bottom).abs() <= 2
        );
    }
    drop(form);
    let fixed = Form::open("FixedDialog").await?;
    let before = fixed.bounds()?;
    let result = timeout(
        Duration::from_secs(10),
        rt.run("fixed".into(), "Tile left".into(), Origin::Local),
    )
    .await?;
    ensure!(result.unwrap_err().to_string().contains("resizable") && before == fixed.bounds()?);
    println!("Fixed window refused and unchanged");
    Ok(())
}
