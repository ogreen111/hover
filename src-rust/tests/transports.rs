// Local HTTP fixture only. The tests use no real credentials, displays or cloud services.
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    Json, Router,
};
use reflexdesk::{
    connections::Connections,
    endpoint::Target,
    engine::{Network, Runtime},
    guard::Redactor,
    model::{signature, Origin},
    platform::Native,
    providers,
    settings::{self, Keys, Prefs, Protocol, Speech, Vessel},
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::Notify, time::timeout};
const WIRES: [Protocol; 4] = [
    Protocol::Chat,
    Protocol::Responses,
    Protocol::Messages,
    Protocol::Ollama,
];
const MARKER: &str = "private-fixture-marker";
const PIXELS: &str = "bm90LXNlbnNpdGl2ZQ==";
#[derive(Default)]
struct StateLog {
    requests: Mutex<Vec<(String, bool, bool, bool)>>,
    waiting: Notify,
    release: Notify,
}
struct Fixture {
    base: String,
    log: Arc<StateLog>,
    handle: tokio::task::JoinHandle<()>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.handle.abort()
    }
}
impl Fixture {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://localhost:{}", listener.local_addr().unwrap().port());
        let log = Arc::new(StateLog::default());
        let app = Router::new().fallback(gateway).with_state(log.clone());
        let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { base, log, handle }
    }
    fn settings(&self, protocol: Protocol, model: &str) -> Prefs {
        Prefs {
            local_only: true,
            vessel: Vessel::Local,
            voice: Speech::Text,
            reflex: false,
            local_protocol: protocol,
            local_url: format!("{}/v1", self.base),
            local_model: model.into(),
            ..Default::default()
        }
    }
    fn count(&self) -> usize {
        self.log.requests.lock().unwrap().len()
    }
}
async fn gateway(
    State(log): State<Arc<StateLog>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path();
    let text = String::from_utf8_lossy(&body);
    log.requests.lock().unwrap().push((
        uri.to_string(),
        headers.contains_key("authorization")
            || headers.contains_key("x-api-key")
            || headers.contains_key("cookie"),
        text.contains(MARKER),
        text.contains(PIXELS),
    ));
    if method == Method::GET && path == "/api/tags" {
        return Json(json!({"models":[{"name":"local"},{"name":"local"},{"model":"abc:1"}]}))
            .into_response();
    }
    if method == Method::GET && path == "/v1/models" {
        return Json(
            json!({"data":[{"id":"local"},"abc:1",{"id":"bad\nid"},{"id":"local"},{"id":MARKER}]}),
        )
        .into_response();
    }
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let model = parsed["model"].as_str().unwrap_or("");
    match model {
        "401" | "403" | "429" | "503" => {
            return (
                StatusCode::from_u16(model.parse().unwrap()).unwrap(),
                format!("never echo {MARKER}"),
            )
                .into_response();
        }
        "redirect" => {
            return (
                StatusCode::TEMPORARY_REDIRECT,
                [("location", "/should-not-be-called")],
                "",
            )
                .into_response()
        }
        "invalid" => return (StatusCode::OK, format!("{{{MARKER}")).into_response(),
        "error" => return Json(json!({"error":{"message":MARKER}})).into_response(),
        "delayed" => {
            log.waiting.notify_one();
            log.release.notified().await;
        }
        _ => {}
    }
    if matches!(model, "see" | "reject-picture") {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let url = parsed["messages"][0]["content"][1]["image_url"]["url"].as_str();
        let Some(data) = url.and_then(|v| v.strip_prefix("data:image/jpeg;base64,")) else {
            return Json(json!({"choices":[{"message":{"role":"assistant","content":"READY"},"finish_reason":"stop"}]})).into_response();
        };
        if model == "reject-picture" {
            return (StatusCode::UNSUPPORTED_MEDIA_TYPE, MARKER).into_response();
        }
        let card = image::load_from_memory(&STANDARD.decode(data).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(card.dimensions(), (480, 144));
        let answer = (0..4)
            .map(|i| {
                let [r, g, b] = card.get_pixel(i * 120 + 60, 72).0;
                if b > 180 {
                    "blue"
                } else if r > 180 && g > 180 {
                    "yellow"
                } else if g > 120 {
                    "green"
                } else {
                    "red"
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        return Json(json!({"choices":[{"message":{"role":"assistant","content":answer},"finish_reason":"stop"}]})).into_response();
    }
    let interrupted = model == "cutoff";
    let value = match path {
        "/v1/chat/completions" => {
            json!({"choices":[{"message":{"role":"assistant","content":"READY"},"finish_reason":if interrupted{"length"}else{"stop"}}]})
        }
        "/v1/responses" => {
            json!({"status":if interrupted{"incomplete"}else{"completed"},"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"READY"}]}]})
        }
        "/v1/messages" => {
            json!({"type":"message","role":"assistant","stop_reason":if interrupted{"max_tokens"}else{"end_turn"},"content":[{"type":"text","text":"READY"}]})
        }
        "/api/chat" => {
            json!({"done":!interrupted,"message":{"role":"assistant","content":"READY"}})
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(value).into_response()
}
fn keys() -> Keys {
    let mut keys = Keys::default();
    keys.redactor = Redactor::new(vec![MARKER.to_string()]);
    keys
}
#[tokio::test]
async fn model_discovery_and_screen_privacy_across_four_wire_formats() {
    let host = Fixture::start().await;
    let k = keys();
    let http = settings::http();
    for protocol in WIRES {
        let mut p = host.settings(protocol, "local");
        let options = Target::new(&p, &k)
            .unwrap()
            .models(&http, &k)
            .await
            .unwrap();
        assert_eq!(options, ["abc:1", "local"]);
        for (pixels, secret) in [(false, false), (true, false), (true, true)] {
            p.pixels = pixels;
            p.screen = pixels;
            let prompt = if secret { MARKER } else { "Read this sample." };
            assert_eq!(
                providers::generate(&http, &k, &p, prompt, Some(PIXELS), true)
                    .await
                    .unwrap(),
                "READY"
            );
            let log = host.log.requests.lock().unwrap();
            let (path, credentials, exposed, image) = log.last().unwrap();
            assert!(!credentials && !exposed);
            assert_eq!(*image, pixels && !secret);
            assert!(!path.contains('?'))
        }
    }
    assert_eq!(host.count(), 16);
    assert!(host
        .log
        .requests
        .lock()
        .unwrap()
        .iter()
        .all(|(_, key, raw, _)| !*key && !*raw));
}
#[tokio::test]
async fn gateway_rejections_and_truncated_replies_never_retry_or_echo() {
    let host = Fixture::start().await;
    let k = keys();
    let http = settings::http();
    for protocol in WIRES {
        for model in [
            "401", "403", "429", "503", "redirect", "invalid", "error", "cutoff",
        ] {
            let p = host.settings(protocol, model);
            let count = host.count();
            let failure = providers::generate(&http, &k, &p, "Check", None, false)
                .await
                .unwrap_err()
                .to_string();
            assert!(!failure.contains(MARKER));
            assert!(!failure.contains("localhost"));
            assert_eq!(host.count(), count + 1);
        }
        let p = host.settings(protocol, "local");
        assert_eq!(
            providers::generate(&http, &k, &p, "Check", None, false)
                .await
                .unwrap(),
            "READY"
        )
    }
    assert_eq!(host.count(), 36);
}
#[tokio::test]
async fn cancelled_provider_check_releases_profile_and_never_saves_its_draft() {
    let host = Fixture::start().await;
    let dir = tempfile::tempdir().unwrap();
    let original = host.settings(Protocol::Ollama, "local");
    let rt = Arc::new(
        Runtime::new(
            dir.path().into(),
            Arc::new(Native),
            keys(),
            original.clone(),
            Arc::new(Network),
            Arc::new(|_, _| {}),
        )
        .unwrap(),
    );
    let panel = Arc::new(Connections::new(false));
    let work = rt.clone();
    let test_panel = panel.clone();
    let draft = host.settings(Protocol::Chat, "delayed");
    let job = tokio::spawn(async move {
        work.interruptible(test_panel.handle(&work, "test_provider", json!({"draft":draft})))
            .await
    });
    timeout(Duration::from_secs(2), host.log.waiting.notified())
        .await
        .unwrap();
    assert!(rt.edit().is_err());
    assert_eq!(rt.preferences(), original);
    rt.stop();
    assert!(timeout(Duration::from_secs(1), job)
        .await
        .unwrap()
        .unwrap()
        .is_err());
    host.log.release.notify_one();
    assert!(rt.edit().is_ok());
    assert!(!dir.path().join("settings.json").exists());
    let next = host.settings(Protocol::Messages, "local");
    panel
        .handle(
            &rt,
            "prefs",
            json!({"draft":next,"expected":signature(&original)}),
        )
        .await
        .unwrap();
    assert_eq!(
        panel.handle(&rt, "test_provider", json!({})).await.unwrap()["ok"],
        true
    );
    assert_eq!(host.count(), 2);
    let remote = Prefs {
        vessel: Vessel::Compatible,
        local_only: false,
        compatible_url: "https://example.com/v1".into(),
        ..next.clone()
    };
    for op in ["test_provider", "list_models", "login"] {
        let err = panel
            .handle(
                &rt,
                op,
                json!({"name":"codex","id":"unused","draft":remote}),
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Device only"));
    }
    assert!(rt
        .collect("https://example.com", "scrape", 1, "", Origin::Mcp)
        .await
        .is_err());
    assert_eq!(
        panel
            .handle(&rt, "auth_status", json!({"draft":remote}))
            .await
            .unwrap()["offline"],
        true
    );
    assert_eq!(rt.preferences(), next);
    assert_eq!(host.count(), 2);
}

#[tokio::test]
async fn setup_checks_use_only_saved_settings_and_never_credit_a_text_fallback() {
    let host = Fixture::start().await;
    let panel = Connections::new(false);
    for (model, status) in [
        ("see", "passed"),
        ("reject-picture", "image_rejected"),
        ("local", "unexpected"),
        ("401", "auth"),
        ("429", "limited"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let prefs = host.settings(Protocol::Chat, model);
        assert!(!prefs.screen && !prefs.pixels);
        let rt = Runtime::new(
            dir.path().into(),
            Arc::new(Native),
            keys(),
            prefs.clone(),
            Arc::new(Network),
            Arc::new(|_, _| {}),
        )
        .unwrap();
        let before = host.count();
        let expected = signature(&prefs);
        for bad in [
            json!({"test":"vision","expected":"stale"}),
            json!({"test":"text","expected":expected,"draft":{"vessel":"gemini"}}),
            json!({"test":"capture","expected":expected}),
            json!({"test":"click","expected":expected}),
        ] {
            assert!(panel.handle(&rt, "check_hover", bad).await.is_err());
        }
        assert_eq!(host.count(), before);
        let check = panel
            .handle(
                &rt,
                "check_hover",
                json!({"test":"vision","expected":expected,"image":MARKER}),
            )
            .await
            .unwrap();
        assert_eq!(check, json!({"status":status}), "{model}");
        assert_eq!(host.count(), before + 1);
        assert!(!host.log.requests.lock().unwrap().last().unwrap().2);
        if model == "reject-picture" {
            let text = panel
                .handle(
                    &rt,
                    "check_hover",
                    json!({"test":"text","expected":expected}),
                )
                .await
                .unwrap();
            assert_eq!(text["status"], "passed");
        }
        assert_eq!(rt.preferences(), prefs);
        assert!(!dir.path().join("settings.json").exists());
    }
}

#[tokio::test]
async fn ollama_checks_ignore_an_unsaved_remote_address_but_save_still_validates_it() {
    let host = Fixture::start().await;
    let dir = tempfile::tempdir().unwrap();
    let original = host.settings(Protocol::Chat, "local");
    let rt = Runtime::new(
        dir.path().into(),
        Arc::new(Native),
        keys(),
        original.clone(),
        Arc::new(Network),
        Arc::new(|_, _| {}),
    )
    .unwrap();
    let panel = Connections::new(false);
    let mut draft = host.settings(Protocol::Ollama, "local");
    draft.local_url = host.base.replace("localhost", "127.0.0.1");
    let call =
        |op, p: &Prefs| panel.handle(&rt, op, json!({"expected":signature(&original), "draft":p}));
    for remote in ["https://127.0.0.1:11434", "http://127.0.0.1:11434"] {
        draft.compatible_url = remote.into();
        let before = host.count();
        let unnamed = Prefs {
            local_model: String::new(),
            ..draft.clone()
        };
        assert_eq!(
            call("list_models", &unnamed).await.unwrap()["provider"],
            "local"
        );
        assert!(call("test_provider", &unnamed).await.is_err());
        assert_eq!(call("test_provider", &draft).await.unwrap()["ok"], true);
        assert_eq!(call("auth_status", &draft).await.unwrap()["offline"], true);
        let err = call("prefs", &draft).await.unwrap_err().to_string();
        assert!(err.contains("Undo Compatible API edits"), "{err}");
        assert_eq!(rt.preferences(), original);
        let active_remote = Prefs {
            vessel: Vessel::Compatible,
            local_only: false,
            ..draft.clone()
        };
        let err = call("test_provider", &active_remote)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("Remote") || err.contains("HTTPS"), "{err}");
        let wrong = Prefs {
            local_url: "https://example.com".into(),
            ..draft.clone()
        };
        assert!(call("test_provider", &wrong).await.is_err());
        assert_eq!(host.count(), before + 2);
    }
    let requests = host.log.requests.lock().unwrap().clone();
    let (pairs, remainder) = requests.as_chunks::<2>();
    assert!(remainder.is_empty());
    for pair in pairs {
        assert_eq!(pair[0], ("/api/tags".into(), false, false, false));
        assert_eq!(pair[1], ("/api/chat".into(), false, false, false));
    }
    draft.compatible_url = original.compatible_url.clone();
    call("prefs", &draft).await.unwrap();
    assert_eq!(rt.preferences(), draft);
    assert_eq!(host.count(), 4);
}
