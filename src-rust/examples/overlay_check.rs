// Exercise the production highlight in isolation, with no runtime or input driver.
use anyhow::{ensure, Context, Result};
use reflexdesk::{model::Rect, shell};
use serde_json::{json, Value};
use std::time::Duration;
use tauri::{AppHandle, WebviewWindow};

fn target(app: &AppHandle, step: u64) -> Result<Value> {
    if let Ok(raw) = std::env::var("HOVER_FIXTURE_POINT") {
        let point: Value = serde_json::from_str(&raw)?;
        ensure!(point["step"] == step && point["phase"] == "point");
        return Ok(point);
    }
    let monitor = app.primary_monitor()?.context("No primary monitor")?;
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let offset = if step == 1 { 0.35 } else { 0.65 };
    let rect = Rect {
        x: (area.position.x as f64 + area.size.width as f64 * offset) / scale - 75.,
        y: (area.position.y as f64 + area.size.height as f64 * offset) / scale - 18.,
        w: 150.,
        h: 36.,
    };
    Ok(json!({"step":step,"phase":"point","rect":rect}))
}

fn point(app: &AppHandle, window: &WebviewWindow, step: u64) -> Result<()> {
    let payload = target(app, step)?;
    let rect = serde_json::from_value(payload["rect"].clone())?;
    shell::show_target(app, rect, &payload);
    window.eval(format!("{}({step})", include_str!("overlay-check.js")))?;
    Ok(())
}

async fn check(app: &AppHandle, window: &WebviewWindow, data: Value) -> Result<()> {
    ensure!(data["ok"] == true, "{}", data["message"]);
    let step = data["step"].as_u64().context("Missing step")?;
    let rect: Rect = serde_json::from_value(target(app, step)?["rect"].take())?;
    let css: Rect = serde_json::from_value(data)?;
    let pos = window.outer_position()?;
    let scale = window.scale_factor()?;
    let (x, y) = css.center();
    let (cx, cy) = rect.center();
    ensure!(
        window.is_visible()? && !window.is_focused()?,
        "Unexpected overlay visibility or focus"
    );
    ensure!(
        (pos.x as f64 / scale + x - cx).abs() <= 1.5
            && (pos.y as f64 / scale + y - cy).abs() <= 1.5
            && css.w >= rect.w
            && css.h >= rect.h,
        "Highlight missed target {step}"
    );
    if step == 1 {
        let missing = Rect {
            x: -1_000_000.,
            ..rect
        };
        shell::show_target(app, missing, &json!({"phase":"point","rect":missing}));
        ensure!(!window.is_visible()?, "Stale highlight on missing display");
        point(app, window, 2)?;
    } else {
        ensure!(step == 2);
        tokio::time::sleep(Duration::from_millis(5100)).await;
        ensure!(!window.is_visible()?, "Highlight did not expire");
        println!("Native overlay checks passed");
        app.exit(0);
    }
    Ok(())
}

#[tauri::command]
async fn control(app: AppHandle, window: WebviewWindow, op: String, data: Value) -> Value {
    let result = match op.as_str() {
        "appearance" => {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let live = std::env::var_os("HOVER_FIXTURE_POINT").is_some();
            point(&app, &window, if live { 2 } else { 1 })
        }
        "overlay_probe" => check(&app, &window, data).await,
        _ => Err(anyhow::anyhow!("Unexpected overlay operation")),
    };
    if let Err(error) = result {
        eprintln!("Overlay check failed: {error:#}");
        app.exit(1);
    }
    json!({"theme":"light"})
}

fn main() -> Result<()> {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![control])
        .setup(|app| {
            shell::create_overlay_window(app.handle(), true)?;
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(20));
                eprintln!("Overlay check timed out");
                std::process::exit(1);
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(|_, _| {});
    Ok(())
}
