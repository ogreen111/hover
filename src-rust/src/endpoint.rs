//! Pure request codecs for interchangeable model servers. A request has exactly one
//! destination, message format and credential. Protocol failures are never retried.
use crate::settings::{
    api_base, failed_status, request, valid_model, Keys, Prefs, Protocol, Vessel,
};
use anyhow::{bail, ensure, Context, Result};
use reqwest::{Client, RequestBuilder};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

static LOOPBACK: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .no_proxy()
        .resolve_to_addrs(
            "localhost",
            &[
                std::net::SocketAddr::from(([127, 0, 0, 1], 0)),
                std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 0)),
            ],
        )
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(120))
        .pool_idle_timeout(Duration::from_secs(90))
        .http1_only()
        .tcp_nodelay(true)
        .build()
        .expect("Loopback client")
});

/// Whether anything listens at a loopback base. Opens a connection and closes
/// it without sending a request or key. The answer is kept for a few seconds.
pub(crate) fn listening(base: &str) -> bool {
    static SEEN: LazyLock<Mutex<HashMap<String, (Instant, bool)>>> = LazyLock::new(Mutex::default);
    let Ok(url) = reqwest::Url::parse(base) else {
        return false;
    };
    let Some(port) = url.port_or_known_default() else {
        return false;
    };
    if let Some((at, up)) = SEEN.lock().unwrap().get(base) {
        if at.elapsed() < Duration::from_secs(3) {
            return *up;
        }
    }
    let v4 = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let v6 = std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port));
    let probe = |a| std::net::TcpStream::connect_timeout(a, Duration::from_millis(200)).is_ok();
    let up = match url.host_str() {
        Some("127.0.0.1") => probe(&v4),
        Some("[::1]") => probe(&v6),
        Some("localhost") => probe(&v4) || probe(&v6),
        _ => false,
    };
    let mut seen = SEEN.lock().unwrap();
    if seen.len() > 32 {
        seen.clear();
    }
    seen.insert(base.to_owned(), (Instant::now(), up));
    up
}

/// Time allowed for a long reply.
pub(crate) const LONG_REPLY: Duration = Duration::from_secs(180);
const NO_ROOM: &str = "The model ran out of output room before answering. Reasoning models need a larger budget: choose a faster model for desktop steps.";
/// Output room for a single step or a short answer.
const STEP_TOKENS: u32 = 4000;
/// A step from a small local model is short. Stop one that rambles.
const LOCAL_STEP_TOKENS: u32 = 1400;

pub struct Target<'a> {
    base: String,
    protocol: Protocol,
    model: &'a str,
    key: Option<&'a str>,
    local: bool,
    json_mode: bool,
    room: Option<u32>,
}
impl<'a> Target<'a> {
    pub fn new(p: &'a Prefs, k: &'a Keys) -> Result<Self> {
        p.validate()?;
        let (base, model, protocol, key, json_mode) = match p.vessel {
            Vessel::Openai => (
                "https://api.openai.com/v1".into(),
                &p.openai_model,
                Protocol::Responses,
                Some(k.need("openai")?),
                true,
            ),
            Vessel::Anthropic => (
                "https://api.anthropic.com/v1".into(),
                &p.anthropic_model,
                Protocol::Messages,
                Some(k.need("anthropic")?),
                false,
            ),
            Vessel::Local => {
                let base = api_base(&p.local_url, true, p.local_protocol)?;
                // A key goes only to the tested base it is bound to.
                let key = k.tested_local_key(p);
                (base, &p.local_model, p.local_protocol, key, p.local_json)
            }
            Vessel::Compatible => {
                let base = api_base(&p.compatible_url, false, p.compatible_protocol)?;
                let key = k.compatible_key(&base);
                (
                    base,
                    &p.compatible_model,
                    p.compatible_protocol,
                    key,
                    p.compatible_json,
                )
            }
            _ => bail!("This provider uses a native connection"),
        };
        Ok(Self {
            base,
            model,
            protocol,
            key,
            local: p.vessel == Vessel::Local,
            json_mode,
            room: None,
        })
    }
    /// Ask for a long reply, such as a complete source file.
    pub(crate) fn with_room(mut self, tokens: Option<u32>) -> Self {
        self.room = tokens;
        self
    }
    fn client<'b>(&self, http: &'b Client) -> &'b Client {
        if self.local {
            &LOOPBACK
        } else {
            http
        }
    }
    fn authorize(&self, mut req: RequestBuilder) -> RequestBuilder {
        if self.protocol == Protocol::Messages {
            req = req.header("anthropic-version", "2023-06-01");
            if let Some(key) = self.key {
                req = req.header("x-api-key", key);
            }
        } else if let Some(key) = self.key {
            req = req.bearer_auth(key);
        }
        req
    }
    fn directory(&self) -> String {
        let path = match self.protocol {
            Protocol::Ollama => "api/tags",
            _ => "models",
        };
        format!("{}/{path}", self.base)
    }
    pub fn sends_key(&self) -> bool {
        self.key.is_some()
    }
    /// The explicit local key test: one request to the saved loopback base,
    /// with the key and no redirects. Only a direct success binds the key.
    pub async fn test_local_key(base: &str, protocol: Protocol, key: &str) -> Result<()> {
        ensure!(
            api_base(base, true, protocol)? == base,
            "Save a canonical local API base before testing"
        );
        let target = Target {
            base: base.to_owned(),
            protocol,
            model: "",
            key: Some(key),
            local: true,
            json_mode: false,
            room: None,
        };
        let reply = target
            .authorize(LOOPBACK.get(target.directory()))
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "Local server {}",
                    if e.is_timeout() {
                        "timed out"
                    } else {
                        "could not connect"
                    }
                )
            })?;
        let status = reply.status();
        ensure!(
            !status.is_redirection(),
            "Local server redirected the key test. Hover sends a key only to the saved address."
        );
        ensure!(
            !matches!(status.as_u16(), 401 | 403),
            "Local server rejected this key"
        );
        ensure!(status.is_success(), "Local server returned {status}");
        Ok(())
    }
    pub async fn models(&self, http: &Client, k: &Keys) -> Result<Vec<String>> {
        let req = self.authorize(self.client(http).get(self.directory()));
        let data = request(req.timeout(Duration::from_secs(12)), "Model directory").await?;
        let items = data["data"]
            .as_array()
            .or_else(|| data["models"].as_array())
            .or_else(|| data.as_array())
            .context("This server has no model directory. Enter a model ID.")?;
        let names: BTreeSet<_> = items
            .iter()
            .filter_map(|item| {
                item["id"]
                    .as_str()
                    .or_else(|| item["name"].as_str())
                    .or_else(|| item["model"].as_str())
                    .or_else(|| item.as_str())
            })
            .filter(|s| valid_model(s) && !k.redactor.secret(s))
            .take(2000)
            .map(str::to_owned)
            .collect();
        ensure!(
            !names.is_empty(),
            "No models listed. Install a model or enter its ID."
        );
        Ok(names.into_iter().collect())
    }
    // Check the configured wire format once. A text fallback would defeat a vision test.
    pub(crate) async fn sample_image(
        &self,
        http: &Client,
        prompt: &str,
        jpeg: &str,
    ) -> Result<String> {
        let (path, body) = self.encode(prompt, Some(jpeg), false);
        self.post(http, path, body).await
    }
    pub async fn generate(
        &self,
        http: &Client,
        text: &str,
        image: Option<&str>,
        structured: bool,
    ) -> Result<String> {
        let build = |image: Option<&str>| {
            let (path, mut body) = self.encode(text, image, structured);
            if self.local && structured {
                if self.protocol == Protocol::Ollama {
                    body["options"]["temperature"] = json!(0);
                } else {
                    body["temperature"] = json!(0);
                }
            }
            (path, body)
        };
        let (path, body) = build(image);
        match self.post(http, path, body).await {
            // A text-only model rejects a request that carries a screenshot.
            // The window's text description is still in the prompt, so ask
            // again without the picture instead of failing the step. Gateways
            // such as OpenRouter answer 404 when no route accepts images.
            Err(error)
                if image.is_some()
                    && matches!(failed_status(&error), Some(400 | 404 | 415 | 422)) =>
            {
                crate::trace::fallback(
                    "model",
                    "this model rejected the screenshot, asked again with text only",
                );
                let (path, body) = build(None);
                self.post(http, path, body).await
            }
            other => other,
        }
    }
    pub(crate) async fn button_plan(&self, http: &Client, prompt: &str) -> Result<String> {
        ensure!(self.local, "Local planner required");
        let (path, mut body) = self.encode(prompt, None, true);
        let schema = json!({"type":"object","additionalProperties":false,"properties":{
            "steps":{"type":"array","maxItems":10,"items":{"type":"object","additionalProperties":false,
            "properties":{"goal":{"type":"string"}},"required":["goal"]}}},"required":["steps"]});
        if self.json_mode {
            match self.protocol {
                Protocol::Chat => {
                    body["response_format"] =
                        json!({"type":"json_schema","json_schema":{"name":"plan","schema":schema}})
                }
                Protocol::Responses => {
                    body["text"] =
                        json!({"format":{"type":"json_schema","name":"plan","schema":schema}})
                }
                Protocol::Ollama => body["format"] = schema,
                Protocol::Messages => {}
            }
        }
        if self.protocol != Protocol::Ollama {
            body["temperature"] = json!(0);
        }
        self.post(http, path, body).await
    }
    fn provider_label(&self) -> &'static str {
        if self.local {
            "Local model"
        } else if self.base == "https://api.openai.com/v1" {
            "OpenAI API"
        } else if self.base == "https://api.anthropic.com/v1" {
            "Anthropic API"
        } else if self.base == crate::settings::ROUTER_BASE {
            "OpenRouter"
        } else if self.base == crate::settings::TRUSTEDROUTER_BASE {
            "TrustedRouter"
        } else {
            "Compatible API"
        }
    }
    async fn post(&self, http: &Client, path: &str, body: Value) -> Result<String> {
        let mut req = self.authorize(self.client(http).post(format!("{}/{path}", self.base)));
        if self.room.is_some() {
            req = req.timeout(LONG_REPLY);
        }
        let data = request(req.json(&body), self.provider_label()).await?;
        self.protocol.decode(&data)
    }
    fn encode(&self, text: &str, image: Option<&str>, structured: bool) -> (&'static str, Value) {
        let model = self.model;
        let json_mode = structured && self.json_mode;
        let room = self.room.unwrap_or(if self.local && structured {
            LOCAL_STEP_TOKENS
        } else {
            STEP_TOKENS
        });
        let suppress_thinking = self.local && model.to_lowercase().starts_with("qwen3");
        let uri = |s: &str| format!("data:image/jpeg;base64,{s}");
        match self.protocol {
            Protocol::Chat => {
                let content = if let Some(jpeg) = image {
                    // The thinking switch is part of the text, so keep it with an image too.
                    let text = if suppress_thinking {
                        format!("{text}\n/no_think")
                    } else {
                        text.to_owned()
                    };
                    json!([{"type":"text","text":text},{"type":"image_url","image_url":{"url":uri(jpeg)}}])
                } else if suppress_thinking {
                    json!(format!("{text}\n/no_think"))
                } else {
                    json!(text)
                };
                let mut body = json!({"model":model,"messages":[{"role":"user","content":content}],"max_tokens":room});
                if json_mode {
                    body["response_format"] = json!({"type":"json_object"})
                }
                ("chat/completions", body)
            }
            Protocol::Responses => {
                let mut content = vec![json!({"type":"input_text","text":text})];
                if let Some(jpeg) = image {
                    content.push(json!({"type":"input_image","image_url":uri(jpeg)}))
                }
                let mut body = json!({"model":model,"input":[{"role":"user","content":content}],"store":false,"max_output_tokens":room});
                if json_mode {
                    body["text"] = json!({"format":{"type":"json_object"}})
                }
                ("responses", body)
            }
            Protocol::Messages => {
                let mut parts = vec![json!({"type":"text","text":text})];
                if let Some(jpeg) = image {
                    parts.push(json!({"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":jpeg}}))
                }
                (
                    "messages",
                    json!({"model":model,"max_tokens":room,"messages":[{"role":"user","content":parts}]}),
                )
            }
            Protocol::Ollama => {
                let mut message = json!({"role":"user","content":text});
                if let Some(jpeg) = image {
                    message["images"] = json!([jpeg]);
                }
                let mut body = json!({"model":model,"stream":false,"messages":[message],"options":{"num_predict":room,"temperature":0.1}});
                if json_mode {
                    body["format"] = json!("json")
                }
                if suppress_thinking {
                    body["think"] = json!(false)
                }
                ("api/chat", body)
            }
        }
    }
}
fn text_parts(data: &Value, kind: &str) -> Result<String> {
    let items = data.as_array().context("Missing text content")?;
    ensure!(
        !items.iter().any(|p| matches!(
            p["type"].as_str(),
            Some(
                "refusal"
                    | "tool_use"
                    | "tool_call"
                    | "server_tool_use"
                    | "function_call"
                    | "tool_result"
            )
        )),
        "The model did not return a plain answer"
    );
    Ok(items
        .iter()
        .filter(|p| p["type"] == kind)
        .filter_map(|p| p["text"].as_str())
        .collect())
}
impl Protocol {
    fn decode(self, data: &Value) -> Result<String> {
        ensure!(data["error"].is_null(), "Model server returned an error");
        let text = match self {
            Self::Messages => {
                ensure!(data["stop_reason"] != "max_tokens", NO_ROOM);
                ensure!(
                    (data["role"].is_null() || data["role"] == "assistant")
                        && (data["stop_reason"].is_null()
                            || matches!(
                                data["stop_reason"].as_str(),
                                Some("end_turn" | "stop_sequence" | "stop")
                            )),
                    "The model stopped before answering"
                );
                text_parts(&data["content"], "text")?
            }
            Self::Responses => {
                ensure!(
                    data["incomplete_details"]["reason"] != "max_output_tokens",
                    NO_ROOM
                );
                ensure!(
                    (data["status"].is_null() || data["status"] == "completed")
                        && data["incomplete_details"].is_null(),
                    "Incomplete model response"
                );
                let mut out = String::new();
                if let Some(items) = data["output"].as_array() {
                    for item in items {
                        match item["type"].as_str() {
                            Some("message") if item["role"] == "assistant" => {
                                ensure!(
                                    item["status"].is_null() || item["status"] == "completed",
                                    "Incomplete assistant message"
                                );
                                out += &text_parts(&item["content"], "output_text")?
                            }
                            Some("reasoning") => {}
                            _ => bail!("Unexpected response type"),
                        }
                    }
                } else if let Some(t) = data["output_text"].as_str() {
                    out.push_str(t);
                }
                out
            }
            Self::Chat | Self::Ollama => {
                let message = if self == Self::Chat {
                    let first = &data["choices"][0];
                    ensure!(first["finish_reason"] != "length", NO_ROOM);
                    ensure!(
                        first["finish_reason"].is_null()
                            || matches!(
                                first["finish_reason"].as_str(),
                                Some("stop" | "end_turn" | "eos" | "eos_token")
                            ),
                        "The model stopped before answering"
                    );
                    &first["message"]
                } else {
                    ensure!(data["done_reason"] != "length", NO_ROOM);
                    ensure!(
                        (data["done"].is_null() || data["done"] == true)
                            && (data["done_reason"].is_null() || data["done_reason"] == "stop"),
                        "Incomplete local response"
                    );
                    &data["message"]
                };
                ensure!(
                    (message["role"].is_null() || message["role"] == "assistant")
                        && message["refusal"].is_null()
                        && message["function_call"].is_null()
                        && (message["tool_calls"].is_null()
                            || message["tool_calls"]
                                .as_array()
                                .is_some_and(|a| a.is_empty())),
                    "Expected a plain assistant reply"
                );
                if let Some(s) = message["content"].as_str() {
                    s.to_owned()
                } else {
                    text_parts(&message["content"], "text")?
                }
            }
        };
        ensure!(!text.trim().is_empty(), "No usable model response");
        Ok(text)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const WIRES: [Protocol; 4] = [
        Protocol::Chat,
        Protocol::Responses,
        Protocol::Messages,
        Protocol::Ollama,
    ];
    #[test]
    fn request_shape_tracks_modality_and_wire_format() {
        for protocol in WIRES {
            for structured in [false, true] {
                for attach in [false, true] {
                    let p = Prefs {
                        vessel: Vessel::Local,
                        local_protocol: protocol,
                        ..Default::default()
                    };
                    let keys = Keys::default();
                    let target = Target::new(&p, &keys).unwrap();
                    let (path, body) = target.encode(
                        "JSON question",
                        attach.then_some("fixture_image"),
                        structured,
                    );
                    assert!(body.to_string().contains("JSON question"));
                    assert_eq!(body.to_string().contains("fixture_image"), attach);
                    assert!(body.get("tools").is_none());
                    match protocol {
                        Protocol::Chat => {
                            assert_eq!(path, "chat/completions");
                            assert_eq!(body["response_format"].is_object(), structured);
                        }
                        Protocol::Messages => {
                            assert_eq!(path, "messages");
                            assert_eq!(body["messages"][0]["content"][0]["type"], "text");
                        }
                        Protocol::Responses => {
                            assert_eq!(path, "responses");
                            assert_eq!(body["store"], false);
                            assert_eq!(body["text"].is_object(), structured);
                        }
                        Protocol::Ollama => {
                            assert_eq!(path, "api/chat");
                            assert_eq!(body["stream"], false);
                            assert_eq!(body["format"] == "json", structured);
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn long_replies_get_room_and_a_full_one_says_so() {
        let keys = Keys::default();
        let field = |protocol, body: &Value| match protocol {
            Protocol::Responses => body["max_output_tokens"].clone(),
            Protocol::Ollama => body["options"]["num_predict"].clone(),
            _ => body["max_tokens"].clone(),
        };
        for protocol in WIRES {
            let p = Prefs {
                vessel: Vessel::Local,
                local_protocol: protocol,
                ..Default::default()
            };
            let step = Target::new(&p, &keys).unwrap().encode("x", None, true).1;
            assert_eq!(field(protocol, &step), LOCAL_STEP_TOKENS);
            let long = Target::new(&p, &keys).unwrap().with_room(Some(11_000));
            assert_eq!(field(protocol, &long.encode("x", None, true).1), 11_000);
        }
        for (protocol, reply) in [
            (
                Protocol::Chat,
                json!({"choices":[{"message":{"content":"par"},"finish_reason":"length"}]}),
            ),
            (
                Protocol::Responses,
                json!({"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}),
            ),
            (
                Protocol::Messages,
                json!({"stop_reason":"max_tokens","content":[{"type":"text","text":"par"}]}),
            ),
            (
                Protocol::Ollama,
                json!({"done":true,"done_reason":"length","message":{"content":"par"}}),
            ),
        ] {
            let error = protocol.decode(&reply).unwrap_err().to_string();
            assert!(error.contains("ran out of output room"), "{error}");
        }
    }
    #[test]
    fn only_an_open_loopback_port_counts_as_a_running_server() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let open = format!(
            "http://localhost:{}/v1",
            socket.local_addr().unwrap().port()
        );
        assert!(listening(&open));
        assert!(listening(&open.replace("localhost", "127.0.0.1")));
        assert!(!listening(&open.replace("localhost", "[::1]")));
        assert!(!listening(&open.replace("localhost", "example.org")));
        assert!(!listening("http://127.0.0.1:1/v1"));
    }
    #[test]
    fn a_local_key_reaches_only_its_tested_loopback_base() {
        let client = crate::settings::http();
        let base = "http://127.0.0.1:8317/v1";
        let header = |p: &Prefs, k: &Keys| {
            let t = Target::new(p, k).unwrap();
            let req = t.authorize(client.get(&t.base)).build().unwrap();
            let h = req.headers();
            h.get("authorization")
                .or_else(|| h.get("x-api-key"))
                .map(|v| v.to_str().unwrap().to_owned())
        };
        let mut p = Prefs {
            vessel: Vessel::Local,
            local_url: base.into(),
            ..Default::default()
        };
        let mut keys = Keys::with_local_key(base, "fixture-local");
        assert_eq!(header(&p, &keys), None, "bound but untested");
        keys.mark_tested(&p, "fixture-local").unwrap();
        assert_eq!(header(&p, &keys).as_deref(), Some("Bearer fixture-local"));
        assert_eq!(header(&p, &Keys::default()), None);
        let elsewhere = Keys::with_local_key("http://127.0.0.1:8318/v1", "fixture-local");
        assert_eq!(header(&p, &elsewhere), None, "key bound to another port");
        p.local_url = "http://127.0.0.1:8318/v1".into();
        assert_eq!(header(&p, &keys), None, "tested base differs");
        assert_eq!(header(&p, &elsewhere), None, "tested base differs");
        p.local_url = base.into();
        p.local_protocol = Protocol::Messages;
        assert_eq!(header(&p, &keys), None);
        keys.mark_tested(&p, "fixture-local").unwrap();
        assert_eq!(header(&p, &keys).as_deref(), Some("fixture-local"));
        p.vessel = Vessel::Compatible;
        assert!(Target::new(&p, &keys).unwrap().key.is_none());
    }
    #[test]
    fn partial_refused_and_tool_responses_cannot_turn_into_actions() {
        let chat = json!({"choices":[{"message":{"content":"safe"},"finish_reason":"stop"}]});
        assert_eq!(Protocol::Chat.decode(&chat).unwrap(), "safe");
        for payload in [
            json!({"choices":[{"message":{"content":"safe","role":"user"}}]}),
            json!({"choices":[{"message":{"content":"safe"},"finish_reason":"cancelled"}]}),
            json!({"choices":[{"message":{"content":"safe","tool_calls":[{}]}}]}),
            json!({"choices":[{"message":{"content":"safe","refusal":"no"}}]}),
            json!({"choices":[{"message":{"content":"safe"},"finish_reason":"length"}]}),
            json!({"error":{"message":"private"},"choices":[{"message":{"content":"safe"}}]}),
        ] {
            assert!(Protocol::Chat.decode(&payload).is_err());
        }
        assert!(Protocol::Responses.decode(&json!({"status":"completed","output":[{"type":"message","status":"incomplete","role":"assistant","content":[{"type":"output_text","text":"safe"}]}]})).is_err());
        assert!(Protocol::Messages
            .decode(&json!({"stop_reason":"pause_turn","content":[{"type":"text","text":"safe"}]}))
            .is_err());
        assert!(Protocol::Responses
            .decode(&json!({"status":"incomplete","output_text":"safe"}))
            .is_err());
        assert!(Protocol::Ollama
            .decode(&json!({"done":false,"message":{"content":"safe"}}))
            .is_err());
        assert!(Protocol::Messages
            .decode(&json!({"stop_reason":"tool_use","content":[{"type":"text","text":"safe"}]}))
            .is_err());
        assert_eq!(Protocol::Messages.decode(&json!({"content":[{"type":"thinking","text":"internal"},{"type":"text","text":"safe"}]})).unwrap(),"safe");
        assert_eq!(Protocol::Responses.decode(&json!({"output":[{"type":"reasoning"},{"type":"message","role":"assistant","content":[{"type":"output_text","text":"safe"}]}]})).unwrap(),"safe");
        for wire in WIRES {
            for invalid in [
                Value::Null,
                json!({}),
                json!({"message":{"content":""}}),
                json!({"error":true}),
            ] {
                assert!(wire.decode(&invalid).is_err());
            }
        }
    }
    #[test]
    fn wire_credentials_are_exclusive_and_never_become_url_parameters() {
        let client = crate::settings::http();
        for protocol in WIRES {
            let target = Target {
                base: "https://provider.example/v1".into(),
                model: "test",
                key: Some("fixture"),
                protocol,
                local: false,
                json_mode: false,
                room: None,
            };
            let req = target.authorize(client.get(&target.base)).build().unwrap();
            assert!(req.url().query().is_none());
            assert!(!req.headers().contains_key("x-title"));
            assert_eq!(
                req.headers().contains_key("authorization"),
                protocol != Protocol::Messages
            );
            assert_eq!(
                req.headers().contains_key("x-api-key"),
                protocol == Protocol::Messages
            );
            let target = Target {
                key: None,
                local: true,
                ..target
            };
            let req = target
                .authorize(client.get("http://localhost:1980/v1"))
                .build()
                .unwrap();
            assert!(
                !req.headers().contains_key("authorization")
                    && !req.headers().contains_key("x-api-key")
            );
        }
    }
    #[test]
    fn trustedrouter_uses_its_bound_key_without_app_attribution() {
        let prefs = Prefs {
            vessel: Vessel::Compatible,
            compatible_url: crate::settings::TRUSTEDROUTER_BASE.into(),
            ..Default::default()
        };
        let keys = Keys::with("trustedrouter");
        let target = Target::new(&prefs, &keys).unwrap();
        assert_eq!(target.provider_label(), "TrustedRouter");
        let req = target
            .authorize(crate::settings::http().get(target.directory()))
            .build()
            .unwrap();
        assert_eq!(
            req.url().as_str(),
            "https://api.trustedrouter.com/v1/models"
        );
        assert_eq!(req.headers()["authorization"], "Bearer fixture");
        assert!(!req.headers().contains_key("x-title"));
        assert!(!req.headers().contains_key("http-referer"));
        let (path, body) = target.encode("fixture", None, true);
        assert_eq!(path, "chat/completions");
        assert_eq!(body["messages"][0]["content"], "fixture");
        assert!(!body.to_string().contains("Bearer"));
        assert!(!Target::new(&prefs, &Keys::with("openrouter"))
            .unwrap()
            .sends_key());
    }
}
