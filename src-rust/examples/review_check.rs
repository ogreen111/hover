// Exercise the production review surface without starting the desktop runtime.
use serde_json::{json, Value};
use std::time::Duration;
use tauri::{AppHandle, Emitter, WebviewWindow};

fn card(field: bool) -> Value {
    let id = if field { "field" } else { "link" };
    let (label, details) = if field {
        (
            "Fill field 1 of 2",
            "https://forms.example · City · Charleston".to_owned(),
        )
    } else {
        (
            "Review and open “Support” in a new tab",
            format!(
                "Open in a new tab · https://forms.example/support/{}",
                "policy/".repeat(26)
            ),
        )
    };
    json!({
        "nonce":id,"req_id":id,"label":label,"details":details,"context":"Google Chrome",
        "rect":{"x":0,"y":0,"w":0,"h":0},"probability":0,
        "reason":"Fixture only. No desktop actions are available.",
        "expires":(time::OffsetDateTime::now_utc().unix_timestamp_nanos()/1_000_000) as i64 + if field { 1500 } else { 45000 }
    })
}

fn probe(window: &WebviewWindow, card: &Value) -> tauri::Result<()> {
    window.eval(format!("{}({card})", include_str!("review-check.js")))
}

#[cfg(target_os = "macos")]
fn check_handoff(window: &WebviewWindow) -> anyhow::Result<()> {
    use anyhow::{ensure, Context};
    use reflexdesk::platform::{DesktopDriver, Native};
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    extern "C" {
        fn rd_track_external_apps();
        fn rd_widget_active(handle: *mut std::ffi::c_void) -> bool;
    }
    // Use the same external app tracking as the widget, without starting it.
    unsafe { rd_track_external_apps() };
    window.hide()?;
    let mut chrome = Command::new("node")
        .args(["../scripts/phase13-chrome.mjs", "--focus-only"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> anyhow::Result<()> {
        let mut input = chrome.stdin.take().unwrap();
        let mut output = BufReader::new(chrome.stdout.take().unwrap()).lines();
        let mut read = || -> anyhow::Result<Value> {
            Ok(serde_json::from_str(
                &output.next().context("Chrome fixture closed")??,
            )?)
        };
        let pid: u32 = serde_json::from_value(read()?["pid"].take())?;
        sleep(Duration::from_millis(500));
        ensure!(
            matches!(Native.observe_front_window(), Some((id, _)) if id == pid),
            "Fixture not in front"
        );
        let page = Native.browser_page(true)?.context("Missing Chrome page")?;
        ensure!(page.window.pid == pid && page.document == "https://forms.example/hover");
        let city = Native.prepare_field(&page, "City", "City")?;
        window.show()?;
        window.set_focus()?;
        sleep(Duration::from_millis(350));
        let handle = window.ns_window()?;
        ensure!(
            unsafe { rd_widget_active(handle) },
            "Review did not take native focus"
        );
        window.hide()?;
        Native.focus(&page.window)?;
        city.verify("")?;
        writeln!(input, "focus")?;
        ensure!(
            read()?["focused"] == true,
            "Original input did not regain focus"
        );
        Ok(())
    })();
    let status = chrome.wait()?;
    result?;
    ensure!(status.success());
    println!("Chrome focus handoff passed");
    Ok(())
}

#[tauri::command]
async fn control(
    app: AppHandle,
    window: WebviewWindow,
    op: String,
    data: Value,
) -> Result<Value, String> {
    let field = card(true);
    match op.as_str() {
        "appearance" => return Ok(json!({"theme":"light"})),
        "card" => {
            probe(&window, &field).map_err(|e| e.to_string())?;
            return Ok(field);
        }
        "probe" if data["ok"] == true && data["nonce"] == "field" => {
            let link = card(false);
            app.emit_to("confirm", "desk", json!({"kind":"review","payload":link}))
                .map_err(|e| e.to_string())?;
            probe(&window, &link).map_err(|e| e.to_string())?;
        }
        "probe" if data["ok"] == true && data["nonce"] == "link" => {
            let navigation = json!({
                "nonce":"navigation", "req_id":"navigation", "steerable":true, "takeover":true,
                "label":"Click Tools", "context":"Example · Tools",
                "details":"Click Tools\nExample · Tools", "reason":"Check Tools before continuing.",
                "rect":{"x":10,"y":10,"w":60,"h":20}, "probability":0.15,
                "expires":card(false)["expires"]
            });
            app.emit_to(
                "confirm",
                "desk",
                json!({"kind":"review","payload":navigation}),
            )
            .map_err(|e| e.to_string())?;
            probe(&window, &navigation).map_err(|e| e.to_string())?;
        }
        "probe" if data["ok"] == true && data["nonce"] == "navigation" => {
            let manual = json!({
                "nonce":"manual", "req_id":"navigation", "manual":true,
                "label":"Click Tools", "context":"Example · Tools",
                "details":"Click Tools\nExample · Tools", "reason":"Check Tools before continuing.",
                "rect":{"x":10,"y":10,"w":60,"h":20}, "probability":0.15,
                "expires":data["expires"]
            });
            app.emit_to("confirm", "desk", json!({"kind":"review","payload":manual}))
                .map_err(|e| e.to_string())?;
            probe(&window, &manual).map_err(|e| e.to_string())?;
        }
        "probe" if data["ok"] == true && data["nonce"] == "manual" => {
            #[cfg(target_os = "macos")]
            if std::env::args().any(|arg| arg == "--chrome") {
                if let Err(error) = check_handoff(&window) {
                    eprintln!("Handoff failed: {error:#}");
                    app.exit(1);
                    return Ok(Value::Null);
                }
            }
            println!("Native review checks passed");
            app.exit(0);
        }
        _ => {
            eprintln!("Unexpected decision or failed check: {}", data["message"]);
            app.exit(1);
        }
    }
    Ok(Value::Null)
}

fn main() -> anyhow::Result<()> {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![control])
        .setup(|app| {
            let window = reflexdesk::shell::create_review_window(app.handle(), true)?;
            window.center()?;
            window.show()?;
            window.set_focus()?;
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(45));
                eprintln!("Review window timed out");
                std::process::exit(1);
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(|_, _| {});
    Ok(())
}
