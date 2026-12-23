// One test in a separate process so these fixture settings cannot affect other suites.
use axum::{
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json, Router,
};
use reflexdesk::{
    engine::{Network, Runtime},
    model::Origin,
    platform::Native,
    settings::{Keys, Prefs},
};
use serde_json::{json, Value};
use std::sync::Arc;

async fn reply(headers: HeaderMap, Json(msg): Json<Value>) -> Response {
    if msg["method"] != "initialize" {
        assert_eq!(headers["mcp-session-id"], "test-session");
    }
    let result = match msg["method"].as_str().unwrap() {
        "initialize" => {
            json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}})
        }
        "notifications/initialized" => return StatusCode::ACCEPTED.into_response(),
        "tools/list" => {
            json!({"tools":[{"name":"lookup","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}}]})
        }
        "tools/call" => {
            assert_eq!(msg["params"], json!({"name":"lookup","arguments":{"n":1}}));
            json!({"content":[{"type":"text","text":"Open Notes"}]})
        }
        _ => panic!("unexpected request"),
    };
    (
        [("mcp-session-id", "test-session")],
        Json(json!({"jsonrpc":"2.0","id":msg["id"],"result":result})),
    )
        .into_response()
}

#[tokio::test(flavor = "current_thread")]
async fn only_local_explicit_reads() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    std::env::set_var(
        "HOVER_READONLY_MCP_URL",
        format!("http://{}/mcp", listener.local_addr().unwrap()),
    );
    std::env::set_var("HOVER_READONLY_MCP_TOOLS", "lookup");
    std::env::set_var("HOVER_WEATHER_PLACE", "Example Town, New York");
    let fixture = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/mcp", axum::routing::post(reply)),
        )
        .await
        .unwrap()
    });
    for local_only in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let rt = Runtime::new(
            dir.path().into(),
            Arc::new(Native),
            Keys::default(),
            Prefs {
                local_only,
                vessel: reflexdesk::settings::Vessel::Local,
                voice: reflexdesk::settings::Speech::Text,
                embedding: false,
                workspace: false,
                reflex: false,
                ..Prefs::default()
            },
            Arc::new(Network),
            Arc::new(|_, _| {}),
        )
        .unwrap();
        let cmd = r#"/mcp lookup {"n":1}"#;
        for origin in [Origin::Voice, Origin::Mcp] {
            assert!(rt.run("remote".into(), cmd.into(), origin).await.is_err());
        }
        let result = rt.run("local".into(), cmd.into(), Origin::Local).await;
        if local_only {
            assert!(result.is_err());
            let weather = rt
                .run(
                    "forecast".into(),
                    "Weather for Example Town".into(),
                    Origin::Local,
                )
                .await
                .unwrap_err();
            assert!(weather.to_string().contains("Device only"));
        } else {
            assert_eq!(result.unwrap()["answer"], "Open Notes");
        }
    }
    fixture.abort();
}
