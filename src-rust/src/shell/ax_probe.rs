//! HOVER_SMOKE_AX=1 with no arguments. No profile, webview or input driver.
use serde_json::Value;
use std::{
    ffi::{c_char, CStr, OsString},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

extern "C" {
    fn rd_ax_probe_ready() -> bool;
    fn rd_ax_fixture();
    fn rd_ax_fixture_read(pid: i32) -> *mut c_char;
    fn rd_free(ptr: *mut c_char);
}

fn near(rect: &Value, expected: [f64; 4]) -> bool {
    ["x", "y", "w", "h"]
        .into_iter()
        .zip(expected)
        .all(|(key, value)| rect[key].as_f64().is_some_and(|n| (n - value).abs() <= 6.))
}

fn matches_fixture(scan: &Value) -> bool {
    let Some(buttons) = scan["targets"].as_array() else {
        return false;
    };
    let Some(signals) = scan["scene_signals"].as_array() else {
        return false;
    };
    // AppKit may expose the title bar as static text.
    let title_only = signals.len() == 1
        && signals[0]["role"] == "AXStaticText"
        && signals[0]["label"] == "Hover AX Fixture";
    scan["title"] == "Hover AX Fixture"
        && near(&scan["bounds"], [80., 90., 480., 280.])
        && ["secure", "partial", "changed", "root_busy", "many_controls"]
            .iter()
            .all(|key| scan[*key] == false)
        && (signals.is_empty() || title_only)
        && buttons.len() == 2
        && [("Amber", 120.), ("Indigo", 380.)]
            .iter()
            .all(|&(label, x)| {
                buttons.iter().any(|b| {
                    b["role"] == "AXButton"
                        && b["label"] == label
                        && b["editable"] == false
                        && near(&b["rect"], [x, 254., 140., 36.])
                })
            })
}

struct Fixture(Child);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn observe() -> Option<()> {
    if !unsafe { rd_ax_probe_ready() } {
        return None;
    }
    let mut fixture = Fixture(
        Command::new(std::env::current_exe().ok()?)
            .env_clear()
            .env("HOVER_SMOKE_AX", "fixture")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?,
    );
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut seen = false;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(150));
        if fixture.0.try_wait().ok()?.is_some() {
            return None;
        }
        // Only this unreaped child's PID can reach the scanner.
        let raw = unsafe { rd_ax_fixture_read(fixture.0.id() as i32) };
        if raw.is_null() {
            if seen {
                return None;
            }
            continue;
        }
        let scan = unsafe {
            let parsed = serde_json::from_slice(CStr::from_ptr(raw).to_bytes());
            rd_free(raw);
            parsed.ok()?
        };
        if !matches_fixture(&scan)
            || fixture.0.try_wait().ok()?.is_some()
            || Instant::now() >= deadline
        {
            return None;
        }
        if seen {
            return Some(());
        }
        seen = true;
    }
    None
}

pub fn run(mode: OsString) -> i32 {
    if std::env::args_os().len() != 1
        || std::env::vars_os()
            .any(|(key, _)| key.to_string_lossy().starts_with("HOVER_") && key != "HOVER_SMOKE_AX")
    {
        return 3;
    }
    if mode == "fixture" {
        unsafe { rd_ax_fixture() };
        return 3;
    }
    if mode != "1" {
        return 3;
    }
    let start = Instant::now();
    let ready = observe().is_some();
    println!(
        "{}",
        serde_json::json!({
            "surface":"fixture-ax", "status":if ready {"ready"} else {"unavailable"},
            "elapsed_ms":start.elapsed().as_millis()
        })
    );
    if ready {
        0
    } else {
        3
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn phase204_exact_fixture_only() {
        let mut scan = json!({
            "title":"Hover AX Fixture", "secure":false, "changed":false, "partial":false,
            "root_busy":false, "many_controls":false, "scene_signals":[],
            "bounds":{"x":80,"y":90,"w":480,"h":280},
            "targets":[
                {"role":"AXButton","label":"Amber","editable":false,"rect":{"x":120,"y":254,"w":140,"h":36}},
                {"role":"AXButton","label":"Indigo","editable":false,"rect":{"x":380,"y":254,"w":140,"h":36}}
            ]
        });
        assert!(matches_fixture(&scan));
        scan["targets"].as_array_mut().unwrap().reverse();
        assert!(matches_fixture(&scan));
        for (key, value) in [
            ("/title", json!("Other")),
            ("/partial", json!(true)),
            ("/secure", json!(true)),
            ("/root_busy", json!(true)),
            ("/changed", json!(true)),
            ("/many_controls", json!(true)),
            ("/scene_signals", json!([{}])),
            ("/bounds/x", json!(0)),
            ("/targets/0/role", json!("AXLink")),
            ("/targets/0/label", json!("Amber")),
            ("/targets/1/editable", json!(true)),
            ("/targets/0/rect/x", json!(120)),
            ("/targets/1/rect/w", Value::Null),
        ] {
            let mut wrong = scan.clone();
            *wrong.pointer_mut(key).unwrap() = value;
            assert!(!matches_fixture(&wrong), "{key}");
        }
        scan["scene_signals"] = json!([{"role":"AXStaticText","label":"Hover AX Fixture"}]);
        assert!(matches_fixture(&scan));
        let extra = scan["targets"][0].clone();
        scan["targets"].as_array_mut().unwrap().push(extra);
        assert!(!matches_fixture(&scan));
    }
}
