//! `reflexdesk doctor`: a read-only report of what this copy can do on this
//! machine. It opens no window, sends no input and prints no secret values.
use crate::{
    platform::{self, DesktopDriver},
    providers, settings,
};
use serde_json::{json, Value};
use std::time::Duration;

/// Local model servers answer on loopback only. A closed port fails fast.
async fn local_server(url: &str) -> Value {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_millis(400))
        .timeout(Duration::from_millis(1200))
        .build();
    let Ok(client) = client else {
        return json!({"reachable":false});
    };
    match client.get(url).send().await {
        Ok(reply) if matches!(reply.status().as_u16(), 401 | 403) => {
            json!({"reachable":true,"key_required":true})
        }
        Ok(mut reply) if reply.status().is_success() => {
            let mut bytes = Vec::new();
            while let Ok(Some(chunk)) = reply.chunk().await {
                if bytes.len() + chunk.len() > 1024 * 1024 {
                    return json!({"reachable":false});
                }
                bytes.extend_from_slice(&chunk);
            }
            let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            let models = body["models"]
                .as_array()
                .or_else(|| body["data"].as_array())
                .map(Vec::len);
            json!({"reachable":models.is_some(),"models":models})
        }
        _ => json!({"reachable":false}),
    }
}

pub async fn report() -> Value {
    let dir = settings::data_dir();
    let isolated = settings::isolated_dir().is_some();
    let (prefs, keys) = settings::load_prefs_and_keys(&dir, settings::use_vault());
    let supports = platform::capabilities();
    let permissions = platform::Native.permissions();
    let clis: serde_json::Map<String, Value> = ["codex", "claude", "agy", "gws"]
        .into_iter()
        .map(|name| {
            (
                name.to_owned(),
                json!(providers::executable(name).is_some()),
            )
        })
        .collect();
    let (ollama, lm_studio, cli_proxy) = tokio::join!(
        local_server("http://127.0.0.1:11434/api/tags"),
        local_server("http://127.0.0.1:1234/v1/models"),
        local_server("http://127.0.0.1:8317/v1/models")
    );
    let decision = if !supports.desktop_control {
        "unavailable: no desktop adapter for this session"
    } else if prefs.local_only {
        "off: Device only"
    } else if !prefs.reflex {
        "off: turned off in Connections"
    } else if !keys.present("google") {
        "off: no Google API key"
    } else {
        "on"
    };
    let mut keys_present = keys.status();
    keys_present.insert("openrouter", keys.present("openrouter"));
    keys_present.insert("trustedrouter", keys.present("trustedrouter"));
    keys_present.insert("claude", keys.present("claude"));
    let mut report = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "profile": if isolated { "isolated" } else { "default" },
        "first_run": !dir.join("settings.json").is_file(),
        "supports": supports,
        "permissions": permissions,
        "desktop": platform::host_report(),
        "executor": prefs.executor(),
        "voice": prefs.voice,
        "decision_2": decision,
        "incognito_shield": prefs.incognito_shield,
        "client_yolo": prefs.client_yolo,
        "keys_present": keys_present,
        "key_sources": keys.sources(),
        "command_line_tools": clis,
        "local_servers": {"ollama": ollama, "lm_studio": lm_studio, "cli_proxy": cli_proxy},
    });
    if cfg!(target_os = "linux") {
        report["display_session"] = json!(platform::linux_session());
    }
    report
}

fn access_rows(report: &Value, windows: bool) -> [(&'static str, &'static str); 4] {
    let yes = |ok: bool| if ok { "yes" } else { "no" };
    let access = |name: &str| report["permissions"][name] == true;
    [
        ("Accessibility", yes(access("accessibility"))),
        (
            "Input monitoring",
            yes(access("monitor_allowed") || access("monitor")),
        ),
        ("Screen recording", yes(access("capture"))),
        (
            "Microphone",
            if windows {
                "not checked by doctor"
            } else {
                yes(access("microphone"))
            },
        ),
    ]
}

fn line(label: &str, value: impl std::fmt::Display) {
    println!("{label:<22}{value}");
}

/// Returns the process exit code.
pub fn run(args: &[String]) -> i32 {
    let as_json = args.iter().any(|a| a == "--json");
    let Ok(runtime) = tokio::runtime::Runtime::new() else {
        eprintln!("Could not start the report");
        return 1;
    };
    let report = runtime.block_on(report());
    if as_json {
        println!("{report}");
        return 0;
    }
    let yes = |v: &Value| if v == true { "yes" } else { "no" };
    line("Hover", report["version"].as_str().unwrap_or_default());
    line(
        "System",
        format!(
            "{} {}",
            report["os"].as_str().unwrap_or_default(),
            report["arch"].as_str().unwrap_or_default()
        ),
    );
    if let Some(session) = report["display_session"].as_str() {
        line("Display session", session);
    }
    line("Profile", report["profile"].as_str().unwrap_or_default());
    println!();
    for (label, key) in [
        ("Desktop control", "desktop_control"),
        ("Takeover and stop", "takeover_monitor"),
        ("Screen capture", "screen_capture"),
        ("Tab batches", "tab_batches"),
        ("Display targeting", "displays"),
        ("Window actions", "window_actions"),
        ("System commands", "system_commands"),
        ("Credential store", "credential_store"),
        ("Global shortcut", "global_shortcut"),
    ] {
        line(label, yes(&report["supports"][key]));
    }
    println!();
    let desktop = &report["desktop"];
    if desktop.is_object() {
        line(
            "Compositor",
            desktop["compositor"].as_str().unwrap_or("unknown"),
        );
        line(
            "AT-SPI for browsers",
            match desktop["accessibility_enabled"].as_bool() {
                Some(true) => "on",
                Some(false) => "off: turn on in Desktop setup",
                None => "bus unavailable",
            },
        );
        line(
            "Double Escape stop",
            if desktop["escape_stop"] == true {
                "supported, checked again before input"
            } else {
                "unavailable"
            },
        );
        if let Some(issue) = desktop["issue"].as_str() {
            line("Next step", issue);
        }
        println!();
    }
    if report["supports"]["desktop_control"] == true {
        for (label, value) in access_rows(&report, cfg!(windows)) {
            line(label, value);
        }
        println!();
    }
    line(
        "Execution model",
        report["executor"].as_str().unwrap_or_default(),
    );
    line(
        "Decision 2",
        report["decision_2"].as_str().unwrap_or_default(),
    );
    line(
        "Incognito shield",
        if report["incognito_shield"] == true {
            "on"
        } else {
            "off"
        },
    );
    line(
        "YOLO for clients",
        if report["client_yolo"] == true {
            "on"
        } else {
            "off"
        },
    );
    let present: Vec<_> = report["keys_present"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| *v == true)
        .map(|(k, _)| k.as_str())
        .collect();
    line(
        "Keys found",
        if present.is_empty() {
            "none".into()
        } else {
            present.join(", ")
        },
    );
    let tools: Vec<_> = report["command_line_tools"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| *v == true)
        .map(|(k, _)| k.as_str())
        .collect();
    line(
        "Command line tools",
        if tools.is_empty() {
            "none".into()
        } else {
            tools.join(", ")
        },
    );
    for (label, key) in [
        ("Ollama", "ollama"),
        ("LM Studio", "lm_studio"),
        ("CLI proxy", "cli_proxy"),
    ] {
        let server = &report["local_servers"][key];
        line(
            label,
            if server["key_required"] == true {
                "authentication required".into()
            } else if server["reachable"] == true {
                format!("running, {} models", server["models"])
            } else {
                "not running".into()
            },
        );
    }
    0
}

#[tokio::test]
async fn diagnostics_contact_loopback_without_credentials_or_redirects() {
    use axum::{
        http::{HeaderMap, StatusCode},
        routing::get,
        Router,
    };
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let app = Router::new()
        .route(
            "/models",
            get(|h: HeaderMap| async move {
                if h.contains_key("authorization") || h.contains_key("x-api-key") {
                    StatusCode::BAD_REQUEST
                } else {
                    StatusCode::UNAUTHORIZED
                }
            }),
        )
        .route(
            "/redirect",
            get(|| async { axum::response::Redirect::temporary("/models") }),
        );
    let task = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    assert_eq!(
        local_server(&format!("{url}/models")).await["key_required"],
        true
    );
    assert_eq!(
        local_server(&format!("{url}/redirect")).await["reachable"],
        false
    );
    task.abort();
}

#[test]
fn windows_does_not_report_an_unchecked_microphone_as_missing() {
    // The Windows adapter has no microphone check and always reports false.
    let report = json!({"permissions":{"accessibility":true,"capture":true,"microphone":false}});
    let windows = access_rows(&report, true);
    assert_eq!(windows[3], ("Microphone", "not checked by doctor"));
    assert_eq!(access_rows(&report, false)[3], ("Microphone", "no"));
    assert_eq!(windows[0], ("Accessibility", "yes"));
    assert_eq!(windows[1], ("Input monitoring", "no"));
}
