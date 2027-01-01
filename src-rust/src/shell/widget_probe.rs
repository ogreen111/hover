//! The isolated widget check never constructs Desktop or Runtime. No normal
//! commands, shortcuts, monitors, credentials, catalog or network startup.
use super::*;
use std::path::PathBuf;

const LABEL: &str = "widget-probe";

struct Probe {
    id: String,
    path: PathBuf,
    prefs: settings::Prefs,
}

fn fixture() -> settings::Prefs {
    settings::Prefs {
        local_only: true,
        vessel: settings::Vessel::Local,
        control_mode: Mode::Drive,
        voice: Speech::Text,
        onboarded: true,
        reflex: false,
        screen: false,
        pixels: false,
        ..Default::default()
    }
}

fn load() -> Result<Probe> {
    let id = Uuid::parse_str(&std::env::var("HOVER_SMOKE_WIDGET")?)?.to_string();
    let dir = PathBuf::from(std::env::var("HOVER_DATA_DIR")?);
    ensure!(
        dir.is_absolute() && !dir.is_symlink(),
        "Invalid probe directory"
    );
    let path = smoke_file().context("Missing receipt")?;
    let profile = dir.join("settings.json");
    ensure!(
        cfg!(target_os = "macos")
            && dir.canonicalize()?.parent() == Some(std::env::temp_dir().canonicalize()?.as_path())
            && dir
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("hover-widget-"))
            && profile.is_file()
            && !profile.is_symlink()
            && path == dir.join(format!("{id}.json"))
            && !path.try_exists()?
            && std::env::var("HOVER_SMOKE_EXIT").as_deref() == Ok("1"),
        "Invalid probe paths"
    );
    let prefs: settings::Prefs = serde_json::from_slice(&std::fs::read(profile)?)?;
    ensure!(prefs == fixture(), "Expected offline Safety fixture");
    profile_lock(&dir)?;
    Ok(Probe { id, path, prefs })
}

// Query only aggregate idle time. No event tap or input payload.
#[cfg(target_os = "macos")]
fn idle() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
    }
    // kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };
    seconds.is_finite() && seconds >= 15.
}

#[cfg(not(target_os = "macos"))]
fn idle() -> bool {
    false
}

impl Probe {
    fn finish(&self, status: &str) -> Result<()> {
        let receipt = json!({
            "id": self.id, "surface": LABEL, "status": status,
            "elapsed_ms": STARTED.elapsed().as_millis() as u64,
        });
        let tmp = tempfile::NamedTempFile::new_in(self.path.parent().context("Missing folder")?)?;
        std::fs::write(tmp.path(), receipt.to_string())?;
        tmp.persist_noclobber(&self.path)?;
        std::process::exit(if status == "ready" { 0 } else { 3 });
    }
}

fn allowed(label: &str, op: &str) -> bool {
    label == LABEL && matches!(op, "snapshot" | "smoke_ready")
}

#[tauri::command]
async fn control(
    window: WebviewWindow,
    state: tauri::State<'_, Probe>,
    op: String,
    data: Value,
) -> std::result::Result<Value, String> {
    if !allowed(window.label(), &op) {
        return Err("Read-only widget check".into());
    }
    if op == "snapshot" {
        return Ok(json!({
            "widget_probe":state.id, "smoke":true, "isolated_profile":true,
            "mode":Mode::Drive, "prefs":state.prefs, "state":"idle",
            "permissions":{}, "keys":{}, "native_glass":true, "widget_width":BAR.0,
        }));
    }
    if data["id"] != state.id {
        return Err("Stale widget check".into());
    }
    let front = idle() && widget_in_front(&window, true);
    if data["ping"] == true {
        return Ok(json!({"front":front}));
    }
    state
        .finish(match data["status"].as_str() {
            Some("ready") if front => "ready",
            Some("ready" | "unavailable") => "unavailable",
            _ => "failed",
        })
        .map_err(|_| "Receipt unavailable")?;
    Ok(Value::Null)
}

pub(super) fn run() -> Result<()> {
    let probe = load()?;
    if !idle() {
        return probe.finish("unavailable");
    }
    tauri::Builder::default()
        .manage(probe)
        .invoke_handler(tauri::generate_handler![control])
        .setup(|app| {
            floating_window(app.handle(), LABEL, BAR.0, BAR.1, true)?;
            if !idle() {
                app.state::<Probe>().finish("unavailable")?;
            }
            show(app.handle(), LABEL, true);
            Ok(())
        })
        .run(app_context())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn widget_probe_is_read_only() {
        assert!(allowed(LABEL, "snapshot") && allowed(LABEL, "smoke_ready"));
        for op in [
            "run",
            "prefs",
            "key",
            "permissions",
            "enable_screen",
            "voice_open",
            "resize_widget",
            "stop",
            "quit",
        ] {
            assert!(!allowed(LABEL, op));
        }
        for label in ["console", "widget", "overlay", "confirm"] {
            assert!(!allowed(label, "snapshot") && !allowed(label, "smoke_ready"));
        }
    }
    #[test]
    fn widget_probe_requires_offline_safety_profile() {
        let p: settings::Prefs = serde_json::from_value(json!({
            "local_only":true, "vessel":"local", "voice":"text", "reflex":false,
            "onboarded":true, "screen":false, "pixels":false, "control_mode":"drive"
        }))
        .unwrap();
        assert!(p == fixture());
        assert!(
            settings::Prefs {
                local_only: false,
                ..p.clone()
            } != fixture()
        );
        assert!(
            settings::Prefs {
                control_mode: Mode::Yolo,
                ..p.clone()
            } != fixture()
        );
        assert!(settings::Prefs { pixels: true, ..p } != fixture());
    }
}
