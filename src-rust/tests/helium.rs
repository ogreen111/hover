use axum::{routing::post, Json, Router};
use reflexdesk::{
    decision, providers,
    settings::{Keys, Prefs, Vessel},
};
use serde_json::{json, Value};

// Keep the process-wide loopback override isolated from other tests.
#[tokio::test]
async fn helium_uses_the_native_google_route() {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    decision::set_loopback_base(&format!("http://{}", socket.local_addr().unwrap())).unwrap();
    let profile = tempfile::tempdir().unwrap();
    std::env::set_var("HOVER_DATA_DIR", profile.path());
    std::env::set_var("GOOGLE_API_KEY", "fixture-google-key-0000");
    let app = Router::new().route(
        "/models/gemini-helium:generateContent",
        post(|Json(body): Json<Value>| async move {
            assert_eq!(body["contents"][0]["parts"][0]["text"], "Say READY");
            Json(json!({"candidates":[{"content":{"parts":[{"text":"READY"}]}}]}))
        }),
    );
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let mut prefs = Prefs::default();
    assert_eq!(prefs.vessel, Vessel::Gemini);
    prefs.vessel = serde_json::from_str(r#""helium""#).unwrap();
    assert_eq!(prefs.executor(), "Gemini Helium · Google API");
    assert!(prefs.set_model("other").is_err());
    let reply = providers::generate(
        &reqwest::Client::new(),
        &Keys::load(false),
        &prefs,
        "Say READY",
        None,
        false,
    )
    .await
    .unwrap();
    assert_eq!(reply, "READY");
}
