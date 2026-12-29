use anyhow::Result;
use axum::{
    extract::State,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use reflexdesk::{
    decision,
    engine::{Network, Runtime},
    guard::Interlock,
    model::{Action, Frame, Origin, Permissions, WindowInfo},
    platform::DesktopDriver,
    settings::{Keys, Prefs, Speech},
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::time::{sleep, timeout, Duration};

struct Desk;
impl DesktopDriver for Desk {
    fn permissions(&self) -> Permissions {
        Permissions::default()
    }
    fn permissions_page(&self, _: &str) -> Result<()> {
        panic!("unexpected permissions request")
    }
    fn monitor(&self, _: Arc<Interlock>) -> Result<()> {
        Ok(())
    }
    fn observe(&self, _: bool) -> Result<Frame> {
        Ok(Frame::default())
    }
    fn system_command(&self, _: &str) -> Result<Option<String>> {
        panic!("unexpected system command")
    }
    fn dispatch(&self, _: &WindowInfo, _: &Action, _: &Interlock, _: u64) -> Result<()> {
        panic!("unexpected desktop input")
    }
}

const NEON: &str = "/models/gemini-4-neon:generateContent";
const HELIUM: &str = "/models/gemini-helium:generateContent";
const QUESTION: &str = "Why is the sky blue?";

struct Fixture {
    calls: Vec<String>,
    neon: StatusCode,
    outage: bool,
    local_down: bool,
    incidental_input: Option<Arc<Interlock>>,
}

async fn generate(
    State(state): State<Arc<Mutex<Fixture>>>,
    uri: Uri,
    Json(body): Json<Value>,
) -> Response {
    let mut fixture = state.lock().unwrap();
    fixture.calls.push(uri.path().into());
    if let Some(lock) = fixture.incidental_input.take() {
        lock.input(false, 10);
        assert_eq!(lock.state(), "running");
    }
    if uri.path() == "/api/chat" {
        if fixture.local_down {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        assert_eq!(body["model"], "fixture");
        assert!(body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains(QUESTION));
        return Json(json!({"message":{"content":"Local answer."}})).into_response();
    }
    if body["contents"][0]["parts"][0]["text"]
        .as_str()
        .unwrap()
        .starts_with("A connection test.")
    {
        if fixture.outage && uri.path() == HELIUM {
            return Json(json!({"candidates":[{"content":{"parts":[{"text":"READY"}]}}]}))
                .into_response();
        }
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({}))).into_response();
    }
    assert!(body["contents"][0]["parts"][0]["text"]
        .as_str()
        .unwrap()
        .contains(QUESTION));
    let error = Json(json!({"error":{"message":"private-upstream-detail"}}));
    match uri.path() {
        NEON if fixture.outage => (StatusCode::TOO_MANY_REQUESTS, error).into_response(),
        HELIUM if fixture.outage => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        HELIUM => {
            Json(json!({"candidates":[{"content":{"parts":[{"text":"Rayleigh scattering."}]}}]}))
                .into_response()
        }
        NEON if fixture.neon == StatusCode::TOO_MANY_REQUESTS => {
            (fixture.neon, [("retry-after", "2")], error).into_response()
        }
        NEON => (fixture.neon, error).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

// Both the Google base and the isolated profile are process-wide.
#[tokio::test]
async fn typed_answers_fail_over_once_and_respect_terminal_errors_and_stop() {
    let profile = tempfile::tempdir().unwrap();
    std::env::set_var("HOVER_DATA_DIR", profile.path());
    std::env::remove_var("HOVER_ENV_FILE");
    std::env::set_var("GOOGLE_API_KEY", "fixture-google-key-0000");
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    decision::set_loopback_base(&base).unwrap();
    let fixture = Arc::new(Mutex::new(Fixture {
        calls: vec![],
        neon: StatusCode::SERVICE_UNAVAILABLE,
        outage: false,
        local_down: false,
        incidental_input: None,
    }));
    let app = Router::new()
        .route("/models/{model}", post(generate))
        .route("/api/chat", post(generate))
        .with_state(fixture.clone());
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });

    let runtime = |route: &str| {
        let dir = tempfile::tempdir_in(profile.path()).unwrap().keep();
        let mut prefs: Prefs = serde_json::from_value(json!({"answer_route":route})).unwrap();
        if route == "local" {
            prefs.vessel = reflexdesk::settings::Vessel::Local;
        }
        prefs.local_model = "fixture".into();
        prefs.local_protocol = reflexdesk::settings::Protocol::Ollama;
        prefs.local_url = base.clone();
        prefs.voice = Speech::Text;
        prefs.embedding = false;
        prefs.workspace = false;
        prefs.reflex = false;
        Runtime::new(
            dir,
            Arc::new(Desk),
            Keys::load(false),
            prefs,
            Arc::new(Network),
            Arc::new(|_, _| {}),
        )
        .unwrap()
    };
    // Even desktop-shaped speech can only reach the answer provider. The
    // fixture requires QUESTION, which is present only in the prior exchange.
    let voice = runtime("local");
    let snapshot = voice.snapshot();
    let settings = snapshot["settings_id"].as_str().unwrap();
    let ask = |id: &str| voice.local_question(id.into(), "Open Safari", QUESTION, settings);
    assert!(voice
        .local_question("stale".into(), QUESTION, "", "changed")
        .await
        .is_err());
    fixture.lock().unwrap().incidental_input = Some(voice.lock.clone());
    let follow = ask("follow").await.unwrap();
    assert_eq!(follow["answer"], "Local answer.");
    assert_eq!(follow["answer_only"], true);
    assert!(ask("follow").await.is_err());
    assert!(voice.store.conversation().unwrap().is_empty());
    assert_eq!(voice.snapshot()["state"], "idle");
    assert_eq!(fixture.lock().unwrap().calls, ["/api/chat"]);
    fixture.lock().unwrap().calls.clear();
    let rt = runtime("helium");
    assert!(rt
        .local_question(
            "blocked".into(),
            QUESTION,
            "",
            rt.snapshot()["settings_id"].as_str().unwrap()
        )
        .await
        .is_err());
    let ask = |id: &str| rt.run(id.into(), QUESTION.into(), Origin::Local);
    fixture.lock().unwrap().incidental_input = Some(rt.lock.clone());
    let reply = ask("sky").await.unwrap();
    assert_eq!(reply["answer"], "Rayleigh scattering.");
    assert!(ask("sky").await.is_err());
    assert_eq!(fixture.lock().unwrap().calls, [NEON, HELIUM]);
    let turns = rt.store.conversation().unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0]["text"], reply["answer"]);

    let health = rt.snapshot()["answer_health"].clone();
    assert_eq!(health.as_array().unwrap().len(), 2);
    assert_eq!(health[0]["model"], "Gemini Helium");
    assert_eq!(health[1]["model"], "Gemini Neon");
    assert_eq!(health[0]["status"], "Available");
    assert_eq!(health[0]["kind"], "fallback");
    assert_eq!(health[1]["status"], "HTTP 503");
    assert_eq!(health[1]["kind"], "primary");
    for (i, row) in health.as_array().unwrap().iter().enumerate() {
        assert_eq!(row["attempts"], 1);
        assert_eq!(row["failures"], i);
        assert!(row["latency_ms"].is_u64());
        assert!(row["age_secs"].is_u64());
    }
    for (id, status) in [
        ("auth", StatusCode::UNAUTHORIZED),
        ("limited", StatusCode::TOO_MANY_REQUESTS),
    ] {
        rt.clear_chat();
        fixture.lock().unwrap().neon = status;
        assert!(ask(id).await.is_err());
        let latest = &rt.snapshot()["answer_health"][0];
        assert_eq!(latest["model"], "Gemini Neon");
        assert_eq!(latest["status"], format!("HTTP {}", status.as_u16()));
    }
    assert_eq!(fixture.lock().unwrap().calls, [NEON, HELIUM, NEON, NEON]);
    let snapshot = rt.snapshot().to_string();
    assert!(!snapshot.contains("private-upstream-detail"));
    assert!(!snapshot.contains("fixture-google-key-0000"));

    fixture.lock().unwrap().neon = StatusCode::SERVICE_UNAVAILABLE;
    let retry = runtime("retry");
    let cancel = async {
        while retry.snapshot()["answer_health"][0]["status"] != "HTTP 503" {
            sleep(Duration::from_millis(10)).await;
        }
        retry.stop();
    };
    let request = retry.run("stop".into(), QUESTION.into(), Origin::Local);
    let (result, ()) = timeout(Duration::from_secs(3), async {
        tokio::join!(request, cancel)
    })
    .await
    .unwrap();
    assert!(result.unwrap_err().to_string().contains("Stopped"));
    sleep(Duration::from_secs(1)).await;
    assert_eq!(
        fixture.lock().unwrap().calls,
        [NEON, HELIUM, NEON, NEON, NEON]
    );
    fixture.lock().unwrap().calls.clear();
    retry.clear_chat();
    assert!(retry
        .run("twice".into(), QUESTION.into(), Origin::Local)
        .await
        .is_err());
    assert_eq!(fixture.lock().unwrap().calls, [NEON, NEON]);
    let latest = retry.snapshot()["answer_health"][0].clone();
    assert_eq!(latest["kind"], "retry");
    assert_eq!(latest["failures"], 3);

    for route in ["local", "local_fallback"] {
        fixture.lock().unwrap().calls.clear();
        let local = runtime(route);
        let result = local
            .run("local".into(), QUESTION.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(result["answer"], "Local answer.");
        let expected = if route == "local" {
            vec!["/api/chat"]
        } else {
            vec![NEON, "/api/chat"]
        };
        assert_eq!(fixture.lock().unwrap().calls, expected);
        assert_eq!(local.snapshot()["answer_health"][0]["model"], "Local");
    }
    // An explicit connection test must report the chosen model, never a rescue.
    fixture.lock().unwrap().calls.clear();
    let connections = reflexdesk::connections::Connections::new(false);
    let probe = connections
        .handle(&rt, "test_provider", json!({"draft":rt.preferences()}))
        .await;
    assert!(probe.is_err());
    assert_eq!(fixture.lock().unwrap().calls, [NEON]);
    assert_eq!(rt.snapshot()["answer_health"][0]["kind"], "test");

    let default = runtime("off");
    fixture.lock().unwrap().calls.clear();
    assert!(default
        .run("default".into(), QUESTION.into(), Origin::Local)
        .await
        .is_err());
    assert_eq!(fixture.lock().unwrap().calls, [NEON]);

    rt.clear_chat();
    fixture.lock().unwrap().calls.clear();
    rt.prefs.write().unwrap().vessel = reflexdesk::settings::Vessel::Codex;
    let answer = ask("codex").await.unwrap();
    assert_eq!(answer["answer"], "Rayleigh scattering.");
    assert_eq!(fixture.lock().unwrap().calls, [HELIUM]);
    assert_eq!(rt.preferences().vessel, reflexdesk::settings::Vessel::Codex);
    // No prior conversation context may be disclosed to a fallback provider.
    rt.prefs.write().unwrap().vessel = reflexdesk::settings::Vessel::Gemini;
    assert!(ask("followup").await.is_err());
    assert_eq!(fixture.lock().unwrap().calls, [HELIUM, NEON]);

    // Reproduce the live 429 then 503 without using a real model or account.
    let rescue = runtime("rescue");
    fixture.lock().unwrap().outage = true;
    fixture.lock().unwrap().calls.clear();
    let question = |id: &str| rescue.run(id.into(), QUESTION.into(), Origin::Local);
    assert_eq!(question("double").await.unwrap()["answer"], "Local answer.");
    assert!(question("double").await.is_err());
    assert_eq!(fixture.lock().unwrap().calls, [NEON, HELIUM, "/api/chat"]);
    assert_eq!(rescue.store.conversation().unwrap().len(), 1);
    let rows = rescue.snapshot()["answer_health"].clone();
    assert_eq!(rows[0]["kind"], "rescue");
    assert_eq!(rows[0]["cooldown_secs"], 0);
    assert_eq!(rows[1]["status"], "HTTP 503");
    assert_eq!(rows[2]["status"], "HTTP 429");
    for row in [&rows[1], &rows[2]] {
        assert!((1..=60).contains(&row["cooldown_secs"].as_u64().unwrap()));
    }
    fixture.lock().unwrap().calls.clear();
    rescue.clear_chat();
    assert_eq!(
        question("cooldown").await.unwrap()["answer"],
        "Local answer."
    );
    assert_eq!(fixture.lock().unwrap().calls, ["/api/chat"]);

    // A successful explicit probe restores only that model.
    let mut draft = rescue.preferences();
    draft.vessel = reflexdesk::settings::Vessel::Helium;
    connections
        .handle(&rescue, "test_provider", json!({"draft":draft}))
        .await
        .unwrap();
    assert_eq!(rescue.snapshot()["answer_health"][0]["cooldown_secs"], 0);
    fixture.lock().unwrap().outage = false;
    fixture.lock().unwrap().calls.clear();
    rescue.clear_chat();
    assert_eq!(
        question("restored").await.unwrap()["answer"],
        "Rayleigh scattering."
    );
    assert_eq!(fixture.lock().unwrap().calls, [HELIUM]);

    // Exhaustion stops after the local attempt, even when every service returns a transient error.
    let exhausted = runtime("rescue");
    {
        let mut state = fixture.lock().unwrap();
        state.outage = true;
        state.local_down = true;
        state.calls.clear();
    }
    assert!(exhausted
        .run("all".into(), QUESTION.into(), Origin::Local)
        .await
        .is_err());
    assert_eq!(fixture.lock().unwrap().calls, [NEON, HELIUM, "/api/chat"]);
    assert_eq!(
        exhausted.snapshot()["answer_health"][0]["status"],
        "HTTP 503"
    );
    assert!(exhausted
        .run("all".into(), QUESTION.into(), Origin::Local)
        .await
        .is_err());
    assert_eq!(fixture.lock().unwrap().calls.len(), 3);

    let stopped = runtime("rescue");
    fixture.lock().unwrap().calls.clear();
    let cancel = async {
        while stopped.snapshot()["answer_health"][0]["status"] != "HTTP 503" {
            sleep(Duration::from_millis(10)).await;
        }
        stopped.stop();
    };
    let request = stopped.run("stop-final".into(), QUESTION.into(), Origin::Local);
    let (result, ()) = timeout(Duration::from_secs(4), async {
        tokio::join!(request, cancel)
    })
    .await
    .unwrap();
    assert!(result.is_err());
    assert_eq!(fixture.lock().unwrap().calls, [NEON, HELIUM]);
    #[cfg(unix)]
    {
        // Verify the subscription leg without consulting the real CLI or its account.
        use std::os::unix::fs::PermissionsExt;
        std::env::set_var("HOME", profile.path());
        let bin = profile.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let cli = bin.join("codex");
        std::fs::write(
            &cli,
            r#"#!/bin/sh
case "$1" in
  login) echo "Logged in using ChatGPT" ;;
  exec) cat >/dev/null; echo "Subscription fixture." ;;
  *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();
        reflexdesk::providers::clear_executable_cache();
        assert_eq!(reflexdesk::providers::executable("codex"), Some(cli));
        let codex = runtime("rescue");
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        {
            let mut prefs = codex.prefs.write().unwrap();
            prefs.vessel = reflexdesk::settings::Vessel::Codex;
            prefs.local_url = format!("http://{}", socket.local_addr().unwrap());
        }
        drop(socket);
        fixture.lock().unwrap().calls.clear();
        let answer = codex
            .run("refused".into(), QUESTION.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(answer["answer"], "Subscription fixture.");
        assert_eq!(fixture.lock().unwrap().calls, [HELIUM]);
        let rows = codex.snapshot()["answer_health"].clone();
        assert_eq!(rows[0]["model"], "Codex");
        assert_eq!(rows[0]["kind"], "rescue");
        assert_eq!(rows[1]["model"], "Local");
        assert_eq!(rows[2]["status"], "HTTP 503");

        use reflexdesk::settings::Vessel;
        let claude = bin.join("claude");
        std::fs::write(&claude, r#"#!/bin/sh
if [ "$1" = auth ]; then
  echo '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","subscriptionType":"pro"}'
  exit 0
fi
cat >/dev/null
echo 'Claude answer.'
"#).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o700)).unwrap();
        reflexdesk::providers::clear_executable_cache();
        assert_eq!(
            reflexdesk::providers::executable("claude"),
            Some(claude.clone())
        );
        let subscription = || {
            let rt = runtime("subscription");
            rt.prefs.write().unwrap().vessel = Vessel::Codex;
            rt
        };
        fixture.lock().unwrap().calls.clear();
        fixture.lock().unwrap().local_down = false;
        let first = subscription();
        let fresh = tempfile::tempdir().unwrap();
        let defaults = reflexdesk::settings::load_prefs(fresh.path(), &first.secrets());
        assert_eq!(defaults.vessel, Vessel::Codex);
        assert!(!defaults.reflex);
        assert_eq!(json!(defaults)["answer_route"], "off");
        let ask = |id: &str| first.run(id.into(), QUESTION.into(), Origin::Local);
        assert_eq!(
            ask("primary").await.unwrap()["answer"],
            "Subscription fixture."
        );
        let reverse = subscription();
        reverse.prefs.write().unwrap().vessel = Vessel::Claude;
        let reverse_ask = |id: &str| reverse.run(id.into(), QUESTION.into(), Origin::Local);
        assert_eq!(
            reverse_ask("claude").await.unwrap()["answer"],
            "Claude answer."
        );
        reverse.clear_chat();
        reverse.prefs.write().unwrap().claude_use_token = true;
        assert_eq!(
            reverse_ask("token").await.unwrap()["answer"],
            "Subscription fixture."
        );
        let rows = reverse.snapshot()["answer_health"].clone();
        assert_eq!(rows[0]["model"], "Codex");
        assert_eq!(rows[1]["status"], "Subscription unavailable");
        // The saved route must survive opening Hover again, even with a Google key present.
        reflexdesk::settings::save_prefs(fresh.path(), &first.preferences(), &first.secrets())
            .unwrap();
        assert_eq!(
            reflexdesk::settings::load_prefs(fresh.path(), &first.secrets()),
            first.preferences()
        );
        // A reviewed local transcript is independent of a prior typed chat.
        let spoken = subscription();
        spoken.prefs.write().unwrap().reflex = true;
        let before = spoken.preferences();
        for id in ["voice-one", "voice-two"] {
            let reply = spoken
                .run_local_voice(id.into(), QUESTION.into())
                .await
                .unwrap();
            assert_eq!(reply["answer"], "Subscription fixture.");
            assert_eq!(reply["answer_only"], true);
        }
        assert_eq!(spoken.preferences(), before);
        assert!(fixture.lock().unwrap().calls.is_empty());
        let blocked = runtime("helium");
        assert!(blocked
            .run_local_voice("blocked".into(), QUESTION.into())
            .await
            .is_err());
        assert!(fixture.lock().unwrap().calls.is_empty());

        let codex_path = bin.join("codex");
        std::fs::write(
            &codex_path,
            r#"#!/bin/sh
if [ "$1" = login ]; then echo "Logged in using ChatGPT"; exit 0; fi
cat >/dev/null
echo "ERROR: You've hit your usage limit. private-fixture" >&2
exit 1
"#,
        )
        .unwrap();
        // Existing conversation must not cross accounts.
        assert!(ask("followup").await.is_err());
        first.clear_chat();
        assert_eq!(ask("quota").await.unwrap()["answer"], "Claude answer.");
        let health = first.snapshot()["answer_health"].clone();
        assert_eq!(health[0]["kind"], "fallback");
        assert_eq!(health[1]["status"], "Usage limit");
        assert!(!health.to_string().contains("private-fixture"));
        first.clear_chat();
        assert_eq!(ask("cooling").await.unwrap()["answer"], "Claude answer.");
        assert_eq!(first.snapshot()["answer_health"][1]["attempts"], 2);
        assert!(fixture.lock().unwrap().calls.is_empty());

        std::fs::write(
            &claude,
            r#"#!/bin/sh
if [ "$1" = auth ]; then
  echo '{"loggedIn":true,"authMethod":"api_key"}'
  exit 0
fi
echo 'Unexpected billed call'
"#,
        )
        .unwrap();
        first.clear_chat();
        assert_eq!(ask("api-key").await.unwrap()["answer"], "Local answer.");
        assert_eq!(fixture.lock().unwrap().calls, ["/api/chat"]);
        assert_eq!(
            first.snapshot()["answer_health"][1]["status"],
            "Subscription unavailable"
        );
        first.clear_chat();
        assert_eq!(ask("both-paused").await.unwrap()["answer"], "Local answer.");
        assert_eq!(first.snapshot()["answer_health"][0]["kind"], "primary");

        let both = subscription();
        let answer = both
            .run("double".into(), QUESTION.into(), Origin::Local)
            .await
            .unwrap();
        assert_eq!(answer["answer"], "Local answer.");
        assert_eq!(both.snapshot()["answer_health"][0]["kind"], "rescue");
        let stopped = subscription();
        let cancel = async {
            while stopped.snapshot()["answer_health"][0]["status"] != "Usage limit" {
                sleep(Duration::from_millis(10)).await;
            }
            stopped.stop();
        };
        let request = stopped.run("cancel".into(), QUESTION.into(), Origin::Local);
        let (result, ()) = timeout(Duration::from_secs(5), async {
            tokio::join!(request, cancel)
        })
        .await
        .unwrap();
        assert!(result.is_err());
        assert_eq!(
            stopped.snapshot()["answer_health"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let unknown = subscription();
        std::fs::write(
            &codex_path,
            r#"#!/bin/sh
if [ "$1" = login ]; then echo 'Logged in using ChatGPT'; exit 0; fi
cat >/dev/null
echo 'unrecognized failure' >&2
exit 1
"#,
        )
        .unwrap();
        assert!(unknown
            .run("unknown".into(), QUESTION.into(), Origin::Local)
            .await
            .is_err());
        assert_eq!(
            unknown.snapshot()["answer_health"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(fixture.lock().unwrap().calls, ["/api/chat"; 3]);
    }
    assert_eq!(json!(Prefs::default())["answer_route"], "off");
}
