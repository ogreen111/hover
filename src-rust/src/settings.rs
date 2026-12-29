use crate::guard::Redactor;
use anyhow::{anyhow, bail, ensure, Context, Result};
use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, SystemTime},
};

pub fn http() -> Client {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(7))
        .timeout(Duration::from_secs(55))
        .pool_idle_timeout(Duration::from_secs(85))
        .pool_max_idle_per_host(8)
        .http2_keep_alive_interval(Some(Duration::from_secs(20)))
        .http2_keep_alive_while_idle(true)
        .http2_adaptive_window(true)
        .tcp_nodelay(true)
        .build()
        .expect("HTTP client")
}
/// A reply with an error status. Callers match on the status, never the text.
#[derive(Debug)]
pub(crate) struct HttpFailure {
    pub status: u16,
    pub has_retry_after: bool,
    message: String,
}
impl std::fmt::Display for HttpFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for HttpFailure {}
/// The status of a failed model request, if a server answered at all.
pub(crate) fn failed_status(error: &anyhow::Error) -> Option<u16> {
    error.downcast_ref::<HttpFailure>().map(|f| f.status)
}
/// Google answers a wrong API key with 400. Look only for its fixed reason
/// code. Nothing else from the body is kept, shown or logged.
async fn rejected_key(mut response: reqwest::Response) -> bool {
    const LIMIT: usize = 16 * 1024;
    let gzipped = response
        .headers()
        .get(reqwest::header::CONTENT_ENCODING)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"gzip"));
    let mut bytes = Vec::new();
    while let Ok(Some(part)) = response.chunk().await {
        if bytes.len() + part.len() > LIMIT {
            return false;
        }
        bytes.extend_from_slice(&part);
    }
    if gzipped {
        let mut out = Vec::new();
        let mut decoder =
            flate2::read::MultiGzDecoder::new(bytes.as_slice()).take(LIMIT as u64 * 4);
        if decoder.read_to_end(&mut out).is_err() {
            return false;
        }
        bytes = out;
    }
    serde_json::from_slice::<Value>(&bytes).is_ok_and(|v| {
        v["error"]["details"]
            .as_array()
            .is_some_and(|d| d.iter().any(|item| item["reason"] == "API_KEY_INVALID"))
    })
}
pub async fn request(req: RequestBuilder, provider: &str) -> Result<Value> {
    const LIMIT: usize = 32 * 1024 * 1024;
    let mut response = req
        .header(reqwest::header::ACCEPT_ENCODING, "gzip")
        .send()
        .await
        .map_err(|e| {
            // Retain only the refusal kind. The original error may contain a private URL.
            if provider == "Local model" && e.is_connect() && !e.is_timeout() {
                let mut source = std::error::Error::source(&e);
                while let Some(err) = source {
                    if err
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|io| io.kind() == std::io::ErrorKind::ConnectionRefused)
                    {
                        return std::io::Error::new(
                            std::io::ErrorKind::ConnectionRefused,
                            format!("{provider} could not connect"),
                        )
                        .into();
                    }
                    source = err.source();
                }
            }
            anyhow!(
                "{provider} {}",
                if e.is_timeout() {
                    "timed out"
                } else {
                    "could not connect"
                }
            )
        })?;
    let status = response.status();
    if !status.is_success() {
        // Never mirror error bodies. A gateway may echo keys or private prompts.
        let code = status.as_u16();
        let has_retry_after = response.headers().contains_key("retry-after");
        let wrong_key = code == 400 && rejected_key(response).await;
        let why = match code {
            400 if wrong_key => "Google did not accept this API key. Update it in Connections",
            401 if provider == "Anthropic API" => "Update the Anthropic API key in Connections, or choose Claude subscription to use your CLI sign-in",
            401 if provider == "OpenAI API" => "Update the OpenAI API key in Connections, or choose Codex (ChatGPT) to use your CLI sign-in",
            401 | 403 => "Check your credentials or access",
            402 => "Check available credit",
            429 => "Rate limited, try again later",
            400 | 422 => "The service rejected this request",
            404 => "Not found. Check the model, voice or address in Connections",
            409 => "Check the published version",
            500..=599 => "The service is busy or unavailable. Try again in a minute",
            _ => "Request failed",
        };
        return Err(HttpFailure {
            status: code,
            has_retry_after,
            message: format!("{provider} returned {status}. {why}"),
        }
        .into());
    }
    let gzipped = response
        .headers()
        .get(reqwest::header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("gzip"));
    let cap = response
        .content_length()
        .map(|n| (n as usize).min(4 * 1024 * 1024))
        .unwrap_or(0);
    let mut bytes = Vec::with_capacity(cap);
    while let Some(part) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("{provider} incomplete reply"))?
    {
        ensure!(
            bytes.len() + part.len() < LIMIT,
            "{provider} response too large"
        );
        bytes.extend_from_slice(&part);
    }
    let body = if gzipped && !bytes.is_empty() {
        let mut decoder = flate2::read::MultiGzDecoder::new(bytes.as_slice()).take(LIMIT as u64);
        let mut out = Vec::with_capacity((bytes.len() * 3).min(4 * 1024 * 1024));
        decoder
            .read_to_end(&mut out)
            .map_err(|_| anyhow!("{provider} returned invalid gzip"))?;
        ensure!(out.len() < LIMIT, "{provider} response too large");
        out
    } else {
        bytes
    };
    serde_json::from_slice(&body).map_err(|_| anyhow!("{provider} returned invalid JSON"))
}

#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Vessel {
    Codex,
    Claude,
    Anthropic,
    #[default]
    Gemini,
    Carbon,
    Helium,
    Local,
    Compatible,
    Openai,
}
#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speech {
    #[default]
    Fish,
    FishRealtime,
    Gemini,
    Duplex,
    Gemini4,
    Text,
}
#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    #[default]
    Chat,
    Responses,
    Messages,
    Ollama,
}

pub const ROUTER_BASE: &str = "https://openrouter.ai/api/v1";
pub const TRUSTEDROUTER_BASE: &str = "https://api.trustedrouter.com/v1";
/// A router's own key goes only to its address.
const ROUTERS: [(&str, &str); 2] = [
    (ROUTER_BASE, "openrouter"),
    (TRUSTEDROUTER_BASE, "trustedrouter"),
];
pub const LOCAL_BASE: &str = "http://127.0.0.1:11434/v1";

/// Normalize a pasted root or request URL before choosing its credential.
pub fn api_base(raw: &str, local: bool, protocol: Protocol) -> Result<String> {
    ensure!(
        raw.len() <= 1024
            && !raw.contains(['\\', '@'])
            && !raw.chars().any(|c| c.is_control() || c.is_whitespace()),
        "Enter a server URL without spaces or credentials"
    );
    let u = reqwest::Url::parse(raw).context("Invalid provider URL")?;
    ensure!(
        u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
            && u.host_str().is_some(),
        "Use a server base URL without credentials"
    );
    if local {
        ensure!(
            matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
                && matches!(u.scheme(), "http" | "https"),
            "Local models must run on loopback"
        );
    } else {
        ensure!(u.scheme() == "https", "Remote models require HTTPS");
        let host = u
            .host_str()
            .unwrap_or("")
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let is_private_v4 = |v4: std::net::Ipv4Addr| {
            let oct = v4.octets();
            let cgnat = oct[0] == 100 && (oct[1] & 0xc0) == 64;
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || cgnat
        };
        let blocked_host = matches!(
            host.as_str(),
            "localhost" | "127.0.0.1" | "[::1]" | "0.0.0.0"
        ) || host.ends_with(".localhost")
            || host.ends_with(".local")
            || host.ends_with(".internal")
            || host
                .trim_matches(|c| c == '[' || c == ']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| match ip {
                    std::net::IpAddr::V4(v4) => is_private_v4(v4),
                    std::net::IpAddr::V6(v6) => {
                        v6.is_loopback()
                            || v6.is_unspecified()
                            || v6.is_unique_local()
                            || v6.is_unicast_link_local()
                            || v6.to_ipv4_mapped().is_some_and(is_private_v4)
                    }
                });
        ensure!(
            !blocked_host,
            "Remote models cannot target loopback or private network addresses"
        );
    }
    let origin = &u.as_str()[..u.as_str().len() - u.path().len()];
    let path = u.path().trim_end_matches('/');
    let mut base = path;
    for tail in [
        "/chat/completions",
        "/responses",
        "/messages",
        "/models",
        "/api/chat",
        "/api/tags",
    ] {
        if let Some(prefix) = path.strip_suffix(tail) {
            base = prefix;
            break;
        }
    }
    let base = if protocol == Protocol::Ollama {
        base.strip_suffix("/v1")
            .or_else(|| base.strip_suffix("/api"))
            .unwrap_or(base)
    } else if base.is_empty() {
        "/v1"
    } else {
        base
    };
    Ok(format!("{origin}{base}"))
}

pub fn valid_model(model: &str) -> bool {
    (1..=180).contains(&model.len())
        && !model.starts_with(['-', '/', '.'])
        && !model.contains("..")
        && model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-:/+@".contains(&c))
}

pub fn valid_profile(profile: &str) -> bool {
    profile.len() <= 24
        && profile
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Fixed opt-in Codex combinations. Retain the user's custom CLI default
/// when switching to and from a faster service tier.
#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodexPreset {
    #[default]
    Standard,
    AstraFast,
    SolUltrafast,
}

impl CodexPreset {
    pub fn model_and_tier(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Standard => None,
            Self::AstraFast => Some(("gpt-6.3-astra", "fast")),
            Self::SolUltrafast => Some(("gpt-6.2-sol", "ultrafast")),
        }
    }
}

#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerRoute {
    #[default]
    Off,
    Subscription,
    Retry,
    Helium,
    LocalFallback,
    Rescue,
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Prefs {
    #[serde(skip)]
    pub recovery: bool,
    pub vessel: Vessel,
    pub answer_route: AnswerRoute,
    pub voice: Speech,
    pub reflex: bool,
    pub local_only: bool,
    pub screen: bool,
    pub incognito_shield: bool,
    pub client_yolo: bool,
    pub pixels: bool,
    pub thumbnails: bool,
    pub codex_profile: String,
    pub claude_profile: String,
    pub claude_use_token: bool,
    pub codex_model: String,
    pub codex_preset: CodexPreset,
    pub claude_model: String,
    pub openai_model: String,
    pub anthropic_model: String,
    pub local_protocol: Protocol,
    pub compatible_protocol: Protocol,
    pub local_json: bool,
    pub compatible_json: bool,
    pub local_url: String,
    pub local_model: String,
    pub compatible_url: String,
    pub compatible_model: String,
    pub agent_id: String,
    pub fish_voice: String,
    pub gemini_voice: String,
    pub gemini_locale: String,
    pub duplex_voice: String,
    pub mic: String,
    pub direct_mic: bool,
    pub start_muted: bool,
    pub onboarded: bool,
    pub control_mode: crate::model::Mode,
    pub workspace: bool,
    pub embedding: bool,
    pub display_name: String,
    pub timezone: String,
    pub budget: f64,
    /// `#rrggbb`, or empty for the built-in blue.
    pub accent: String,
    pub highlight: crate::theme::Highlight,
    pub highlight_size: crate::theme::HighlightSize,
    pub cursor_size: crate::theme::CursorSize,
    pub theme: crate::theme::Theme,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            recovery: false,
            vessel: Vessel::Gemini,
            answer_route: AnswerRoute::Off,
            voice: Speech::Fish,
            reflex: true,
            local_only: false,
            screen: false,
            incognito_shield: true,
            client_yolo: false,
            pixels: false,
            thumbnails: false,
            codex_profile: String::new(),
            claude_profile: String::new(),
            claude_use_token: false,
            codex_model: String::new(),
            codex_preset: CodexPreset::Standard,
            claude_model: String::new(),
            openai_model: "gpt-4.1-mini".into(),
            anthropic_model: "claude-sonnet-4-6".into(),
            local_protocol: Protocol::Chat,
            compatible_protocol: Protocol::Chat,
            local_json: true,
            compatible_json: true,
            local_url: LOCAL_BASE.into(),
            local_model: "qwen3:0.6b".into(),
            compatible_url: ROUTER_BASE.into(),
            compatible_model: "openai/gpt-4.1-mini".into(),
            agent_id: String::new(),
            fish_voice: String::new(),
            gemini_voice: "Aoede".into(),
            gemini_locale: String::new(),
            duplex_voice: "Fola".into(),
            mic: String::new(),
            direct_mic: false,
            start_muted: false,
            onboarded: false,
            control_mode: crate::model::Mode::Drive,
            workspace: false,
            embedding: false,
            display_name: String::new(),
            timezone: "local".into(),
            budget: 1.0,
            theme: crate::theme::Theme::System,
            accent: String::new(),
            highlight: Default::default(),
            highlight_size: Default::default(),
            cursor_size: Default::default(),
        }
    }
}
impl Prefs {
    pub fn executor(&self) -> String {
        let (name, model) = match self.vessel {
            Vessel::Gemini => return "Gemini 4 Neon · Google API".into(),
            Vessel::Carbon => return "Gemini 4 Carbon · Google API".into(),
            Vessel::Helium => return "Gemini Helium · Google API".into(),
            Vessel::Claude => ("Claude CLI", &self.claude_model),
            Vessel::Codex => {
                if let Some((model, tier)) = self.codex_preset.model_and_tier() {
                    return format!("{model} · {tier} · Codex CLI");
                }
                ("Codex CLI", &self.codex_model)
            }
            Vessel::Openai => ("OpenAI API", &self.openai_model),
            Vessel::Anthropic => ("Anthropic API", &self.anthropic_model),
            Vessel::Local => ("Local", &self.local_model),
            Vessel::Compatible => ("Compatible API", &self.compatible_model),
        };
        if model.is_empty() {
            name.into()
        } else {
            format!("{model} · {name}")
        }
    }
    /// Choose the model for the selected harness. An empty ID means the CLI
    /// default and is only accepted by a subscription CLI.
    pub fn set_model(&mut self, choice: &str) -> Result<()> {
        let choice = choice.trim().to_owned();
        let field = match self.vessel {
            Vessel::Codex => {
                self.codex_preset = CodexPreset::Standard;
                &mut self.codex_model
            }
            Vessel::Claude => &mut self.claude_model,
            Vessel::Openai => &mut self.openai_model,
            Vessel::Anthropic => &mut self.anthropic_model,
            Vessel::Local => &mut self.local_model,
            Vessel::Compatible => &mut self.compatible_model,
            Vessel::Gemini | Vessel::Carbon | Vessel::Helium => {
                bail!("Gemini has fixed models. Choose Neon, Carbon or Helium.")
            }
        };
        *field = choice;
        Ok(())
    }
    pub fn require_network(&self) -> Result<()> {
        ensure!(
            !self.local_only,
            "Device only is on. Turn it off in Connections to contact a cloud service."
        );
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        if self.local_only {
            ensure!(
                self.vessel == Vessel::Local
                    && !self.reflex
                    && self.voice == Speech::Text
                    && !self.embedding
                    && !self.workspace,
                "Device only requires Local, Text only, local search and model targeting"
            );
        }
        if self.local_only
            || matches!(
                self.answer_route,
                AnswerRoute::Local
                    | AnswerRoute::LocalFallback
                    | AnswerRoute::Rescue
                    | AnswerRoute::Subscription
            )
        {
            ensure!(
                !self.local_model.to_ascii_lowercase().ends_with("cloud"),
                "Choose a local model for Device only or local answers"
            );
        }
        api_base(&self.local_url, true, self.local_protocol)?;
        api_base(&self.compatible_url, false, self.compatible_protocol)?;
        ensure!(
            valid_profile(&self.claude_profile) && valid_profile(&self.codex_profile),
            "Profile names need lowercase letters, numbers, underscores or hyphens"
        );
        for name in [&self.codex_model, &self.claude_model] {
            ensure!(
                name.is_empty() || valid_model(name),
                "Enter a valid subscription model ID"
            );
        }
        for name in [
            &self.openai_model,
            &self.anthropic_model,
            &self.local_model,
            &self.compatible_model,
        ] {
            ensure!(valid_model(name), "Enter a valid model ID");
        }
        ensure!(
            self.budget.is_finite() && self.budget >= 0.0 && self.budget <= 10000.0,
            "Invalid Decision budget"
        );
        ensure!(
            self.gemini_locale.is_empty() || crate::voice::catalog::locale(&self.gemini_locale),
            "Choose a supported voice locale"
        );
        for v in [
            &self.agent_id,
            &self.fish_voice,
            &self.gemini_voice,
            &self.duplex_voice,
        ] {
            ensure!(
                v.len() <= 130
                    && v.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
                "Invalid identifier"
            )
        }
        ensure!(
            self.display_name.chars().count() <= 32
                && !self.display_name.chars().any(char::is_control)
                && self.timezone.len() <= 64,
            "Invalid local profile"
        );
        ensure!(
            self.accent.is_empty() || valid_accent(&self.accent),
            "Choose an accent colour such as #8e4ec6"
        );
        ensure!(
            serde_json::to_vec(self)?.len() <= 8192,
            "Settings too large"
        );
        Ok(())
    }
}
fn valid_accent(value: &str) -> bool {
    value.strip_prefix('#').is_some_and(|hex| {
        hex.len() == 6 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}
pub const SERVICES: [&str; 8] = [
    "google",
    "fish",
    "firecrawl",
    "google_places",
    "anthropic",
    "openai",
    "compatible",
    "local",
];
#[cfg(any(windows, target_os = "macos"))]
const SERVICE: &str = "app.reflexdesk.desktop";
#[cfg(target_os = "macos")]
mod vault {
    use super::*;
    use security_framework::passwords::*;
    const LOCAL: &str = "app.reflexdesk.hoverlocal";
    static ACTIVE: LazyLock<&str> = LazyLock::new(|| {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        if config["identifier"] == LOCAL {
            LOCAL
        } else {
            SERVICE
        }
    });

    fn copy_missing(
        name: &str,
        read: impl Fn(&str, &str) -> Result<Option<String>>,
        write: impl Fn(&str, &str) -> Result<()>,
    ) -> Result<bool> {
        if read(LOCAL, name)?.is_some() {
            return Ok(false);
        }
        let Some(value) = read(SERVICE, name)? else {
            return Ok(false);
        };
        ensure!(!value.is_empty(), "Empty Keychain item");
        write(name, &value)?;
        ensure!(
            read(LOCAL, name)?.as_ref() == Some(&value),
            "Keychain verification failed"
        );
        Ok(true)
    }

    // Only the explicit import can read the original app's service.
    pub fn import() -> Result<usize> {
        ensure!(
            *ACTIVE == LOCAL && use_vault(),
            "Only available in Hover Local"
        );
        let prefs = saved_prefs(&data_dir()).context("Missing preferences")?;
        ensure!(!prefs.recovery, "Cannot recover endpoint settings");
        let (remote, local) = Keys::bases(&prefs)?;
        let mut copied = 0;
        for provider in SERVICES {
            let name = match provider {
                "compatible" => Keys::endpoint_vault(provider, &remote),
                "local" => Keys::endpoint_vault(provider, &local),
                _ => provider.to_owned(),
            };
            if copy_missing(&name, read, set)? {
                copied += 1;
            }
        }
        Ok(copied)
    }

    #[test]
    fn migration_preserves_existing_keys_and_propagates_denial() {
        let existing = |_: &str, _: &str| Ok(Some("local".to_owned()));
        assert!(!copy_missing("google", existing, |_, _| panic!("overwrite")).unwrap());
        let denied = |_: &str, _: &str| bail!("denied");
        assert!(copy_missing("google", denied, |_, _| panic!("overwrite")).is_err());
        let missing = |_: &str, _: &str| Ok(None);
        assert!(!copy_missing("google", missing, |_, _| panic!("empty")).unwrap());
        let local = std::cell::RefCell::new(None);
        let read = |service: &str, _: &str| {
            Ok(if service == SERVICE {
                Some("fake".to_owned())
            } else {
                local.borrow().clone()
            })
        };
        assert!(copy_missing("google", read, |_, value| {
            *local.borrow_mut() = Some(value.to_owned());
            Ok(())
        })
        .unwrap());
        assert!(!copy_missing("google", read, |_, _| panic!("repeat")).unwrap());
        *local.borrow_mut() = None;
        assert!(copy_missing("google", read, |_, _| Ok(())).is_err());
    }
    const NOT_FOUND: i32 = -25300;
    #[cfg(hover_local_xpc)]
    mod xpc {
        use super::*;
        use std::ffi::{c_char, CStr, CString};
        use std::ptr;

        unsafe extern "C" {
            fn hover_local_vault(
                account: *const c_char,
                value: *const c_char,
                output: *mut *mut c_char,
            ) -> i32;
            fn hover_local_free(output: *mut c_char);
        }

        pub(super) fn read(name: &str) -> Result<Option<String>> {
            let account = CString::new(name)?;
            let mut output = ptr::null_mut();
            // A null value requests a read. Success transfers a C string to us.
            let status = unsafe { hover_local_vault(account.as_ptr(), ptr::null(), &mut output) };
            if status == NOT_FOUND {
                return Ok(None);
            }
            ensure!(status == 0, "Keychain XPC read failed ({status})");
            ensure!(!output.is_null(), "Missing Keychain XPC output");
            let value = unsafe { CStr::from_ptr(output) }
                .to_str()
                .map(str::to_owned);
            unsafe { hover_local_free(output) };
            Ok(Some(value.map_err(|_| anyhow!("Invalid Keychain item"))?))
        }

        pub(super) fn set(name: &str, value: &str) -> Result<()> {
            let account = CString::new(name)?;
            let delete = value.is_empty();
            let value = CString::new(value).map_err(|_| anyhow!("Invalid Keychain item"))?;
            // Both strings live through the call. An empty value requests deletion.
            let status =
                unsafe { hover_local_vault(account.as_ptr(), value.as_ptr(), ptr::null_mut()) };
            ensure!(
                status == 0 || (delete && status == NOT_FOUND),
                "Keychain XPC update failed ({status})"
            );
            Ok(())
        }
    }

    /// `Err` means the Keychain refused, which is not the same as no key.
    pub fn get(name: &str) -> Result<Option<String>> {
        read(&ACTIVE, name)
    }
    fn read(service: &str, name: &str) -> Result<Option<String>> {
        #[cfg(hover_local_xpc)]
        if *ACTIVE == LOCAL && service == LOCAL {
            return xpc::read(name);
        }
        match get_generic_password(service, name) {
            Ok(data) => Ok(Some(
                String::from_utf8(data).map_err(|_| anyhow!("Invalid Keychain item"))?,
            )),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn set(name: &str, value: &str) -> Result<()> {
        #[cfg(hover_local_xpc)]
        if *ACTIVE == LOCAL {
            return xpc::set(name, value);
        }
        if value.is_empty() {
            if get(name)?.is_some() {
                delete_generic_password(&ACTIVE, name)?
            }
        } else {
            set_generic_password(&ACTIVE, name, value.as_bytes())?
        }
        Ok(())
    }
}
#[cfg(target_os = "macos")]
pub use vault::import as import_hover_keychain;
#[cfg(windows)]
mod vault {
    use super::*;
    use windows::{
        core::{PCWSTR, PWSTR},
        Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*},
    };
    fn target(n: &str) -> Vec<u16> {
        format!("{SERVICE}/{n}\0").encode_utf16().collect()
    }
    /// `Err` means Credential Manager refused, which is not the same as no key.
    pub fn get(name: &str) -> Result<Option<String>> {
        unsafe {
            let key = target(name);
            let mut c = std::ptr::null_mut();
            match CredReadW(PCWSTR(key.as_ptr()), CRED_TYPE_GENERIC, None, &mut c) {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
                Err(e) => return Err(e.into()),
            }
            let cred = &*c;
            let v = if cred.CredentialBlobSize == 0 || cred.CredentialBlob.is_null() {
                None
            } else {
                std::str::from_utf8(std::slice::from_raw_parts(
                    cred.CredentialBlob,
                    cred.CredentialBlobSize as usize,
                ))
                .ok()
                .map(str::to_owned)
            };
            CredFree(c.cast());
            Ok(v)
        }
    }
    pub fn set(name: &str, value: &str) -> Result<()> {
        let mut key = target(name);
        unsafe {
            if value.is_empty() {
                if get(name)?.is_some() {
                    CredDeleteW(PCWSTR(key.as_ptr()), CRED_TYPE_GENERIC, None)?;
                }
            } else {
                let cred = CREDENTIALW {
                    Type: CRED_TYPE_GENERIC,
                    TargetName: PWSTR(key.as_mut_ptr()),
                    CredentialBlobSize: value.len() as u32,
                    CredentialBlob: value.as_ptr() as *mut u8,
                    Persist: CRED_PERSIST_LOCAL_MACHINE,
                    ..Default::default()
                };
                CredWriteW(&cred, 0)?;
            }
        }
        Ok(())
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
mod vault {
    use super::*;
    pub fn get(_: &str) -> Result<Option<String>> {
        Ok(None)
    }
    pub fn set(_: &str, _: &str) -> Result<()> {
        bail!("OS credential storage unavailable")
    }
}

pub fn private_dir(p: &Path) -> Result<()> {
    fs::create_dir_all(p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}
/// `HOVER_DATA_DIR` selects an isolated profile: its own data folder, its
/// own instance lock, no OS credential store and no `~/.env`. It exists so a
/// second copy can run for testing, or a first try can happen, without
/// touching the default profile. A value that is not an absolute path is a
/// hard error. It never falls back to the default profile.
pub fn isolated_dir() -> Option<PathBuf> {
    let raw = std::env::var_os("HOVER_DATA_DIR").filter(|v| !v.is_empty())?;
    let path = PathBuf::from(raw);
    assert!(
        path.is_absolute(),
        "HOVER_DATA_DIR must be an absolute path"
    );
    Some(path)
}
pub fn data_dir() -> PathBuf {
    isolated_dir().unwrap_or_else(|| {
        dirs::data_local_dir()
            .expect("User application data")
            .join("ReflexDesk")
    })
}
/// The OS credential store belongs to the default profile only.
pub fn use_vault() -> bool {
    isolated_dir().is_none() && crate::platform::capabilities().credential_store
}
/// The environment file this profile reads keys from, if any.
fn env_file() -> Option<PathBuf> {
    if isolated_dir().is_some() {
        return std::env::var_os("HOVER_ENV_FILE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
    }
    dirs::home_dir().map(|p| p.join(".env"))
}
type EnvCache = (PathBuf, Option<(SystemTime, u64)>, HashMap<String, String>);
static HOME_ENV_CACHE: LazyLock<Mutex<Option<EnvCache>>> = LazyLock::new(|| Mutex::new(None));

fn load_home_env() -> HashMap<String, String> {
    let Some(path) = env_file() else {
        return HashMap::new();
    };
    let stamp = fs::metadata(&path)
        .ok()
        .and_then(|m| Some((m.modified().ok()?, m.len())));
    if let Ok(cache) = HOME_ENV_CACHE.lock() {
        if let Some((cached_path, cached_stamp, cached_map)) = cache.as_ref() {
            if *cached_path == path && *cached_stamp == stamp {
                return cached_map.clone();
            }
        }
    }
    let mut map = HashMap::new();
    if let Ok(iter) = dotenvy::from_path_iter(&path) {
        for (k, v) in iter.flatten() {
            map.insert(k, v);
        }
    }
    if let Ok(mut cache) = HOME_ENV_CACHE.lock() {
        *cache = Some((path, stamp, map.clone()));
    }
    map
}

#[derive(Clone)]
pub struct Keys {
    values: Arc<HashMap<String, String>>,
    compatible_base: Arc<str>,
    local_base: Arc<str>,
    // Runtime only. Neither a preferences file nor a renderer draft can
    // grant access, and replacing credentials always ends the session.
    tested_local: Option<(String, Protocol)>,
    sources: Arc<BTreeMap<&'static str, &'static str>>,
    // Services whose saved key exists or may exist, but could not be read.
    blocked: Arc<Vec<&'static str>>,
    pub redactor: Redactor,
    pub voice: String,
    pub agent: String,
}
impl Default for Keys {
    fn default() -> Self {
        // An empty in-memory profile must remain empty on ordinary settings
        // changes. Loading the system store is an explicit operation.
        Self {
            values: Arc::default(),
            compatible_base: Arc::from(ROUTER_BASE),
            local_base: Arc::from(LOCAL_BASE),
            tested_local: None,
            sources: Arc::default(),
            blocked: Arc::default(),
            redactor: Default::default(),
            voice: String::new(),
            agent: String::new(),
        }
    }
}
pub fn env_flag(name: &str) -> bool {
    let truthy = |v: &str| {
        let s = v.trim();
        !s.is_empty()
            && !matches!(
                s.to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            )
    };
    if let Some(v) = std::env::var_os(name) {
        return v.to_str().is_some_and(truthy);
    }
    load_home_env().get(name).is_some_and(|v| truthy(v))
}
/// A server root means its v1 API for Chat, Responses and Messages. A native
/// Ollama base can also bind an exact, explicitly entered root.
fn binds(raw: &str, base: &str, local: bool) -> bool {
    api_base(raw, local, Protocol::Chat).is_ok_and(|b| b == base)
        || (raw.trim_end_matches('/') == base
            && api_base(raw, local, Protocol::Ollama).is_ok_and(|b| b == base))
}
impl Keys {
    pub fn load(use_vault: bool) -> Self {
        let base = load_home_env()
            .get("LOCAL_BASE_URL")
            .cloned()
            .or_else(|| std::env::var("LOCAL_BASE_URL").ok())
            .and_then(|v| api_base(&v, true, Protocol::Chat).ok())
            .filter(|v| api_base(v, true, Protocol::Chat).as_ref().ok() == Some(v))
            .unwrap_or_else(|| LOCAL_BASE.to_owned());
        Self::load_for(use_vault, ROUTER_BASE, &base)
    }
    fn endpoint_vault(scope: &str, base: &str) -> String {
        use sha2::{Digest, Sha256};
        format!("{scope}/{:x}", Sha256::digest(base.as_bytes()))
    }
    fn bases(p: &Prefs) -> Result<(String, String)> {
        Ok((
            api_base(&p.compatible_url, false, p.compatible_protocol)?,
            api_base(&p.local_url, true, p.local_protocol)?,
        ))
    }
    pub fn for_prefs(use_vault: bool, p: &Prefs) -> Result<Self> {
        let (remote, local) = Self::bases(p)?;
        Ok(Self::load_for(use_vault, &remote, &local))
    }
    fn load_for(use_vault: bool, base: &str, local_base: &str) -> Self {
        let mut env = load_home_env();
        let file_keys: std::collections::HashSet<_> = env.keys().cloned().collect();
        for (k, v) in std::env::vars_os() {
            if let (Ok(k), Ok(v)) = (k.into_string(), v.into_string()) {
                env.entry(k).or_insert(v);
            }
        }
        let mut values = HashMap::new();
        let mut sources = BTreeMap::new();
        let mut blocked = Vec::new();
        let remote_match = env
            .get("COMPATIBLE_BASE_URL")
            .is_some_and(|s| binds(s, base, false));
        // LOCAL_API_KEY belongs to the one loopback base LOCAL_BASE_URL names.
        let local_match = file_keys.contains("LOCAL_API_KEY")
            == file_keys.contains("LOCAL_BASE_URL")
            && env
                .get("LOCAL_BASE_URL")
                .is_some_and(|s| binds(s, local_base, true));
        let mut hidden: Vec<_> = env
            .iter()
            .filter(|(k, _)| {
                let upper = k.to_ascii_uppercase();
                ["TOKEN", "PASSWORD", "SECRET", "KEY"]
                    .iter()
                    .any(|label| upper.contains(label))
            })
            .map(|(_, v)| v.to_owned())
            .collect();
        for (n, names) in [
            ("google", &["GOOGLE_API_KEY", "GEMINI_API_KEY"][..]),
            ("fish", &["FISH_API_KEY", "FISH_AUDIO_API_KEY"]),
            ("anthropic", &["ANTHROPIC_API_KEY"]),
            ("openai", &["OPENAI_API_KEY"]),
            ("compatible", &["COMPATIBLE_API_KEY"]),
            ("local", &["LOCAL_API_KEY"]),
            ("openrouter", &["OPENROUTER_API_KEY"]),
            ("trustedrouter", &["TRUSTEDROUTER_API_KEY"]),
            ("firecrawl", &["FIRECRAWL_API_KEY"]),
            ("google_places", &["GOOGLE_PLACES_API_KEY"]),
            ("claude", &["CLAUDE_CODE_OAUTH_TOKEN"]),
        ] {
            let read = if use_vault && SERVICES.contains(&n) {
                if n == "compatible" {
                    // Unscoped legacy keys require explicit re-entry for a specific endpoint.
                    vault::get(&Self::endpoint_vault(n, base))
                } else if n == "local" {
                    vault::get(&Self::endpoint_vault(n, local_base))
                } else {
                    vault::get(n)
                }
            } else {
                Ok(None)
            };
            let refused = read.is_err();
            let stored = read.unwrap_or_default();
            let candidate = names.iter().find_map(|k| {
                env.get(*k)
                    .filter(|s| !s.trim().is_empty())
                    .map(|v| (*k, v))
            });
            let value = match (stored, candidate) {
                (Some(v), _) => Some(("vault", v)),
                (None, Some((key, v)))
                    if (n != "compatible" || remote_match) && (n != "local" || local_match) =>
                {
                    Some((
                        if file_keys.contains(key) {
                            "home"
                        } else {
                            "environment"
                        },
                        v.clone(),
                    ))
                }
                _ => None,
            };
            if let Some((source, v)) = value {
                sources.insert(n, source);
                hidden.push(v.clone());
                values.insert(n.to_string(), v);
            } else if refused {
                blocked.push(n);
            }
        }
        let voice = env.get("FISH_VOICE_ID").cloned().unwrap_or_default();
        let agent = env
            .get("FISH_AGENT_ID")
            .filter(|id| crate::fish::valid_id(id))
            .cloned()
            .unwrap_or_default();
        Self {
            values: Arc::new(values),
            compatible_base: Arc::from(base),
            local_base: Arc::from(local_base),
            tested_local: None,
            sources: Arc::new(sources),
            blocked: Arc::new(blocked),
            voice,
            agent,
            redactor: Redactor::new(hidden),
        }
    }
    pub(crate) fn disable_google_ai(&mut self) {
        Arc::make_mut(&mut self.values).remove("google");
    }
    pub fn present(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }
    /// The system credential store refused to hand over this service's key.
    pub fn blocked(&self, name: &str) -> bool {
        self.blocked.contains(&name)
    }
    pub fn status(&self) -> BTreeMap<&'static str, bool> {
        SERVICES.into_iter().map(|k| (k, self.present(k))).collect()
    }
    pub fn source(&self, service: &str) -> Option<&'static str> {
        self.sources.get(service).copied()
    }
    pub fn sources(&self) -> &BTreeMap<&'static str, &'static str> {
        &self.sources
    }
    pub fn matches_endpoint(&self, p: &Prefs) -> Result<bool> {
        let (remote, local) = Self::bases(p)?;
        Ok(*self.compatible_base == remote && *self.local_base == local)
    }
    #[cfg(test)]
    pub fn with(service: &str) -> Self {
        Self {
            values: Arc::new(HashMap::from([(service.to_owned(), "fixture".to_owned())])),
            ..Default::default()
        }
    }
    #[cfg(test)]
    pub fn with_blocked(service: &'static str) -> Self {
        Self {
            blocked: Arc::new(vec![service]),
            ..Default::default()
        }
    }
    #[cfg(test)]
    pub fn with_local_key(base: &str, key: &str) -> Self {
        Self {
            local_base: Arc::from(base),
            values: Arc::new(HashMap::from([("local".to_owned(), key.to_owned())])),
            ..Default::default()
        }
    }
    /// A local server key only follows the base it was loaded for.
    pub fn local_key(&self, base: &str) -> Option<&str> {
        (base == &*self.local_base)
            .then(|| self.need("local").ok())
            .flatten()
    }
    pub(crate) fn tested_local_key(&self, p: &Prefs) -> Option<&str> {
        let (url, protocol) = self.tested_local.as_ref()?;
        if p.local_url != *url || p.local_protocol != *protocol {
            return None;
        }
        self.local_key(&api_base(url, true, *protocol).ok()?)
    }
    pub(crate) fn disable_local(&mut self) -> bool {
        self.tested_local.take().is_some()
    }
    pub(crate) fn mark_tested(&mut self, p: &Prefs, tested: &str) -> Result<()> {
        ensure!(
            self.local_key(&Self::bases(p)?.1) == Some(tested),
            "Local key changed. Test it again."
        );
        self.tested_local = Some((p.local_url.clone(), p.local_protocol));
        Ok(())
    }
    pub(crate) fn store_local(p: &Prefs, value: &str) -> Result<()> {
        vault::set(&Self::endpoint_vault("local", &Self::bases(p)?.1), value)
            .map_err(|_| anyhow!("Could not update the local key in your system credential store"))
    }
    pub fn compatible_key(&self, base: &str) -> Option<&str> {
        (base == &*self.compatible_base)
            .then(|| self.need("compatible").ok())
            .flatten()
            .or_else(|| {
                let (_, router) = ROUTERS.iter().find(|(address, _)| *address == base)?;
                self.need(router).ok()
            })
    }
    pub fn need(&self, n: &str) -> Result<&str> {
        let label = match n {
            "google" => "a Google AI",
            "google_places" => "a Google Places",
            "fish" => "a Fish Audio",
            "firecrawl" => "a Firecrawl",
            "anthropic" => "an Anthropic",
            "openai" => "an OpenAI",
            "compatible" => "a Compatible API",
            "local" => "a local server",
            "openrouter" => "an OpenRouter",
            "trustedrouter" => "a TrustedRouter",
            "claude" => "a Claude OAuth",
            _ => n,
        };
        self.values
            .get(n)
            .map(|s| s.as_str())
            .ok_or_else(|| anyhow!("Add {label} key in Connections"))
    }
    pub fn save(n: &str, s: &str, p: &Prefs) -> Result<Self> {
        ensure!(
            SERVICES.contains(&n) && s.len() <= 2048 && !s.chars().any(char::is_whitespace),
            "Invalid credential"
        );
        let key = if n == "compatible" {
            Self::endpoint_vault(n, &Self::bases(p)?.0)
        } else if n == "local" {
            anyhow::bail!("Test the local server key in Connections");
        } else {
            n.to_owned()
        };
        vault::set(&key, s)
            .map_err(|_| anyhow!("Your system credential store refused this change. Allow access for Hover, then try again"))?;
        Self::for_prefs(true, p)
    }
}
/// Older releases reject unknown preferences. Omit unchanged additions on
/// disk only. The UI still needs the complete set of fields for editing.
fn saved_form(p: &Prefs) -> Result<String> {
    let mut saved = serde_json::to_value(p)?;
    let fields = saved
        .as_object_mut()
        .context("Expected a settings object")?;
    for (key, unchanged) in [
        ("accent", p.accent.is_empty()),
        (
            "highlight",
            p.highlight == crate::theme::Highlight::default(),
        ),
        (
            "highlight_size",
            p.highlight_size == crate::theme::HighlightSize::default(),
        ),
        (
            "cursor_size",
            p.cursor_size == crate::theme::CursorSize::default(),
        ),
    ] {
        if unchanged {
            fields.remove(key);
        }
    }
    Ok(serde_json::to_string_pretty(&saved)?)
}

fn parse_saved(data: &[u8]) -> Option<Prefs> {
    serde_json::from_slice::<Prefs>(data)
        .ok()
        .filter(|p| p.validate().is_ok())
}

fn saved_prefs(dir: &Path) -> Option<Prefs> {
    match fs::read(dir.join("settings.json")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Ok(data) => {
            if let Some(p) = parse_saved(&data) {
                return Some(p);
            }
        }
        Err(_) => {}
    }
    // Existing settings may have explicitly disabled every cloud service.
    // Never treat a corrupt or newer profile as permission to use API keys.
    Some(Prefs {
        recovery: true,
        local_only: true,
        vessel: Vessel::Local,
        reflex: false,
        voice: Speech::Text,
        ..Default::default()
    })
}

pub fn save_prefs(dir: &Path, p: &Prefs, keys: &Keys) -> Result<()> {
    p.validate()?;
    private_dir(dir)?;
    let data = saved_form(p)?;
    ensure!(
        !keys.redactor.secret(&data),
        "Keep credentials out of preferences"
    );
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    fs::write(tmp.path(), data)?;
    let path = dir.join("settings.json");
    match fs::read(&path) {
        Ok(original) if parse_saved(&original).is_none() => {
            let backup = tempfile::Builder::new()
                .prefix("settings-recovery-")
                .suffix(".json")
                .tempfile_in(dir)?;
            fs::write(backup.path(), original)?;
            backup.keep()?;
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    tmp.persist(path)?;
    crate::guard::set_incognito_shield(p.incognito_shield);
    Ok(())
}
/// Shown neutrally while Hover waits for the OS credential store at launch.
pub const KEYCHAIN_WAIT: &str =
    "Waiting for system credential store access. Check for a macOS Keychain prompt behind other windows.";

pub fn load_prefs_and_keys(dir: &Path, use_vault: bool) -> (Prefs, Keys) {
    if let Some(p) = saved_prefs(dir) {
        crate::guard::set_incognito_shield(p.incognito_shield);
        let keys = Keys::for_prefs(use_vault, &p).unwrap_or_else(|_| Keys::load(use_vault));
        return (p, keys);
    }
    let keys = Keys::load(use_vault);
    let prefs = load_prefs(dir, &keys);
    crate::guard::set_incognito_shield(prefs.incognito_shield);
    (prefs, keys)
}

/// Load preferences and saved keys without blocking UI startup indefinitely if
/// the OS credential store raises a hidden authorization prompt. When `budget`
/// elapses, returns an empty `Keys` placeholder and the channel carrying the
/// eventual vault result; callers must block provider/voice calls until done.
pub fn load_prefs_and_keys_within(
    dir: PathBuf,
    use_vault: bool,
    budget: Duration,
) -> (
    Prefs,
    Keys,
    Option<std::sync::mpsc::Receiver<(Prefs, Keys)>>,
) {
    if !use_vault {
        let (prefs, keys) = load_prefs_and_keys(&dir, false);
        return (prefs, keys, None);
    }
    let fallback_dir = dir.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let loaded = load_prefs_and_keys(&dir, true);
        let _ = tx.send(loaded);
    });
    match rx.recv_timeout(budget) {
        Ok((prefs, keys)) => (prefs, keys, None),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            let empty = Keys::default();
            let prefs =
                saved_prefs(&fallback_dir).unwrap_or_else(|| load_prefs(&fallback_dir, &empty));
            crate::guard::set_incognito_shield(prefs.incognito_shield);
            (prefs, empty, Some(rx))
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            let (prefs, keys) = load_prefs_and_keys(&fallback_dir, false);
            (prefs, keys, None)
        }
    }
}
pub fn load_prefs(dir: &Path, keys: &Keys) -> Prefs {
    saved_prefs(dir).unwrap_or_else(|| {
        let mut p = Prefs {
            local_url: keys.local_base.to_string(),
            ..Default::default()
        };
        // Prefer the signed-in CLI path on a new install. Never enable
        // cross-provider sharing or Gemini Decision just by finding a CLI.
        if !keys.present("local") && crate::providers::executable("codex").is_some() {
            p.vessel = Vessel::Codex;
            p.reflex = false;
        } else if !keys.present("google") {
            if keys.present("openai") {
                p.vessel = Vessel::Openai;
            } else if keys.present("anthropic") {
                p.vessel = Vessel::Anthropic;
            } else if keys.present("openrouter") {
                p.vessel = Vessel::Compatible;
                p.compatible_url = ROUTER_BASE.into();
                p.compatible_protocol = Protocol::Chat;
            } else if keys.present("compatible") {
                p.vessel = Vessel::Compatible;
            } else if keys.present("local") {
                // Selection does not grant permission to send the key.
                p.vessel = Vessel::Local;
            } else if keys.present("claude") {
                p.claude_use_token = true;
                p.vessel = Vessel::Claude;
            } else if crate::providers::executable("claude").is_some() {
                p.vessel = Vessel::Claude;
            } else {
                p.vessel = Vessel::Local;
            }
        }
        if !keys.present("fish") {
            p.voice = if keys.present("google") {
                Speech::Gemini
            } else {
                Speech::Text
            };
        } else if keys.agent.is_empty() {
            // Live 3 needs a private Fish Agent to be set up first.
            // Realtime works with the key alone.
            p.voice = Speech::FishRealtime;
        }
        p
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn failed_replies_say_what_to_fix_without_repeating_the_body() {
        use axum::{http::StatusCode, routing::get, Router};
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        let google = r#"{"error":{"code":400,"message":"private echo","details":[{"reason":"API_KEY_INVALID"}]}}"#;
        let app = Router::new()
            .route(
                "/key",
                get(move || async move { (StatusCode::BAD_REQUEST, google) }),
            )
            .route(
                "/bad",
                get(|| async { (StatusCode::BAD_REQUEST, "private echo") }),
            )
            .route(
                "/gone",
                get(|| async { (StatusCode::NOT_FOUND, "private echo") }),
            )
            .route(
                "/busy",
                get(|| async { (StatusCode::SERVICE_UNAVAILABLE, "private echo") }),
            );
        let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        for (path, status, text) in [
            ("key", 400, "did not accept this API key"),
            ("bad", 400, "rejected this request"),
            ("gone", 404, "Check the model"),
            ("busy", 503, "busy or unavailable"),
        ] {
            let error = request(http().get(format!("{url}/{path}")), "Fixture")
                .await
                .unwrap_err();
            assert_eq!(failed_status(&error), Some(status), "{path}");
            assert!(error.to_string().contains(text), "{path}: {error}");
            assert!(!error.to_string().contains("private echo"));
        }
        server.abort();
    }
    #[test]
    fn normalized_bases_reject_credentials_and_non_loopback_local_hosts() {
        for (value, wire, expected) in [
            (
                "http://127.0.0.1:11434/",
                Protocol::Chat,
                "http://127.0.0.1:11434/v1",
            ),
            (
                "http://127.0.0.1:11434/v1/chat/completions/",
                Protocol::Chat,
                "http://127.0.0.1:11434/v1",
            ),
            (
                "http://localhost:1234/v1/models",
                Protocol::Chat,
                "http://localhost:1234/v1",
            ),
            (
                "http://[::1]:1234/v1/responses",
                Protocol::Responses,
                "http://[::1]:1234/v1",
            ),
            (
                "http://localhost:9876/api/chat",
                Protocol::Ollama,
                "http://localhost:9876",
            ),
            (
                "http://localhost:9876/v1",
                Protocol::Ollama,
                "http://localhost:9876",
            ),
            (
                "http://localhost:9876/proxy/api/tags",
                Protocol::Ollama,
                "http://localhost:9876/proxy",
            ),
        ] {
            assert_eq!(api_base(value, true, wire).unwrap(), expected);
            assert_eq!(api_base(expected, true, wire).unwrap(), expected);
        }
        for value in [
            "http://localhost.invalid",
            "https://127.0.0.1.example.org",
            "https://example.org",
            "http://0.0.0.0",
            "http://[::]",
            "http://192.168.0.2",
            "http://localhost@other.test",
        ] {
            assert!(api_base(value, true, Protocol::Chat).is_err());
        }
        for value in [
            "file:///v1",
            "http://remote.test/",
            "https://user:password@remote.test",
            "https://remote.test/?key=anything",
            "https://remote.test#hash",
            "https://remote.test/ white",
            "https://remote.test/\nnext",
            "https://remote.test\\test",
        ] {
            assert!(api_base(value, false, Protocol::Messages).is_err());
        }
    }
    #[test]
    fn credentials_never_follow_a_different_server_or_path() {
        let base = "https://gateway.example.test/work/v1";
        let mut values = HashMap::new();
        values.insert("compatible".into(), "fixture-a".into());
        values.insert("openrouter".into(), "fixture-b".into());
        values.insert("trustedrouter".into(), "fixture-c".into());
        let k = Keys {
            compatible_base: Arc::from(base),
            values: Arc::new(values),
            ..Default::default()
        };
        assert_eq!(k.compatible_key(base), Some("fixture-a"));
        assert_eq!(k.compatible_key(ROUTER_BASE), Some("fixture-b"));
        assert_eq!(k.compatible_key(TRUSTEDROUTER_BASE), Some("fixture-c"));
        assert!(Keys::with("openrouter")
            .compatible_key(TRUSTEDROUTER_BASE)
            .is_none());
        assert!(Keys::with("trustedrouter")
            .compatible_key(ROUTER_BASE)
            .is_none());
        for changed in [
            "https://gateway.example.test/other/v1",
            "https://gateway.example.test/work/v2",
            "https://openrouter.ai/api",
            "https://openrouter.ai.example.org/api/v1",
            "https://api.trustedrouter.com.example.org/v1",
            "https://api.trustedrouter.com:8443/v1",
            "https://api.trustedrouter.com/v2",
            "https://gateway.example.test:8443/work/v1",
        ] {
            assert!(k.compatible_key(changed).is_none());
            assert_ne!(
                Keys::endpoint_vault("compatible", base),
                Keys::endpoint_vault("compatible", changed)
            );
        }
    }
    #[test]
    fn each_harness_keeps_its_own_model_choice() {
        let mut p = Prefs {
            vessel: Vessel::Codex,
            codex_preset: CodexPreset::AstraFast,
            ..Default::default()
        };
        p.set_model(" gpt-custom ").unwrap();
        assert_eq!(
            (p.codex_model.as_str(), p.codex_preset),
            ("gpt-custom", CodexPreset::Standard)
        );
        for (vessel, model) in [
            (Vessel::Claude, "opus"),
            (Vessel::Openai, "gpt-4.1"),
            (Vessel::Anthropic, "claude-sonnet-4-6"),
            (Vessel::Local, "qwen3:8b"),
            (Vessel::Compatible, "org/model"),
        ] {
            p.vessel = vessel;
            p.set_model(model).unwrap();
            p.validate().unwrap();
            assert!(p.executor().starts_with(model), "{vessel:?}");
        }
        assert_eq!(p.codex_model, "gpt-custom");
        assert_eq!(p.claude_model, "opus");
        p.vessel = Vessel::Claude;
        p.set_model("").unwrap();
        assert_eq!(p.executor(), "Claude CLI");
        p.validate().unwrap();
        p.vessel = Vessel::Local;
        p.set_model("").unwrap();
        assert!(p.validate().is_err());
        p.vessel = Vessel::Gemini;
        assert!(p.set_model("gemini-other").is_err());
        p.vessel = Vessel::Claude;
        p.set_model("--dangerously-skip-permissions").unwrap();
        assert!(p.validate().is_err());
    }
    #[test]
    fn local_server_keys_follow_only_their_own_loopback_base() {
        let base = "http://127.0.0.1:8317/v1";
        let k = Keys::with_local_key(base, "fixture-local");
        assert_eq!(k.local_key(base), Some("fixture-local"));
        assert!(k.compatible_key(base).is_none());
        for changed in [
            "http://127.0.0.1:8318/v1",
            "http://127.0.0.1:8317/v2",
            "http://localhost:8317/v1",
            "https://127.0.0.1:8317/v1",
            LOCAL_BASE,
        ] {
            assert!(k.local_key(changed).is_none());
            assert_ne!(
                Keys::endpoint_vault("local", base),
                Keys::endpoint_vault("local", changed)
            );
        }
        assert_ne!(
            Keys::endpoint_vault("local", base),
            Keys::endpoint_vault("compatible", base)
        );
        for (raw, bound) in [
            ("http://127.0.0.1:8317", true),
            ("http://127.0.0.1:8317/v1/", true),
            ("http://127.0.0.1:8317/v1/chat/completions", true),
            ("http://127.0.0.1:8318/v1", false),
            ("https://proxy.example/v1", false),
        ] {
            assert_eq!(binds(raw, base, true), bound, "{raw}");
        }
        let mut p = Prefs {
            local_url: "http://127.0.0.1:8317".into(),
            ..Default::default()
        };
        assert!(k.matches_endpoint(&p).unwrap());
        assert!(!Keys::default().matches_endpoint(&p).unwrap());
        assert!(k.tested_local_key(&p).is_none());
        let refused = Keys::save("local", "fixture-local", &p).err().unwrap();
        assert!(refused.to_string().contains("Test the local server key"));
        let mut keys = k;
        assert!(keys.mark_tested(&p, "different").is_err());
        keys.mark_tested(&p, "fixture-local").unwrap();
        assert_eq!(keys.tested_local_key(&p), Some("fixture-local"));
        p.local_url = "http://127.0.0.1:8318/v1".into();
        assert!(keys.tested_local_key(&p).is_none());
    }
    #[test]
    fn appearance_choices_are_validated_and_optional() {
        let old: Prefs = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(old.accent.is_empty());
        assert_eq!(old.highlight, crate::theme::Highlight::Corners);
        assert_eq!(old.highlight_size, crate::theme::HighlightSize::Standard);
        assert_eq!(old.cursor_size, crate::theme::CursorSize::Standard);
        for accent in ["", "#8e4ec6", "#000000"] {
            let p = Prefs {
                accent: accent.into(),
                ..Default::default()
            };
            p.validate().unwrap();
        }
        for accent in ["red", "#abc", "#8E4EC6", "#8e4ec6;}", "url(x)", "#8e4ec600"] {
            let p = Prefs {
                accent: accent.into(),
                ..Default::default()
            };
            assert!(p.validate().is_err(), "{accent}");
        }
        for bad in [
            r#"{"highlight":"none"}"#,
            r#"{"highlight_size":"0"}"#,
            r#"{"cursor_size":"hidden"}"#,
        ] {
            assert!(serde_json::from_str::<Prefs>(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn default_appearance_choices_stay_out_of_the_saved_file() {
        const NAMES: [&str; 4] = ["accent", "highlight", "highlight_size", "cursor_size"];
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let keys = Keys::default();
        let mut p = Prefs::default();
        save_prefs(dir.path(), &p, &keys).unwrap();
        // An earlier Hover rejects fields it does not know.
        let saved = fs::read_to_string(&file).unwrap();
        for name in NAMES {
            assert!(!saved.contains(&format!("\"{name}\":")), "{name}");
        }
        assert_eq!(serde_json::from_str::<Prefs>(&saved).unwrap(), p);
        // The windows still receive every field.
        let sent = serde_json::to_value(&p).unwrap();
        assert!(NAMES.iter().all(|name| sent.get(name).is_some()));

        p.accent = "#8e4ec6".into();
        p.cursor_size = crate::theme::CursorSize::Large;
        save_prefs(dir.path(), &p, &keys).unwrap();
        let saved = fs::read_to_string(&file).unwrap();
        assert!(saved.contains("\"accent\": \"#8e4ec6\""));
        assert!(saved.contains("\"cursor_size\": \"large\""));
        assert!(!saved.contains("\"highlight"));
        let restored = load_prefs(dir.path(), &keys);
        assert!(!restored.recovery);
        assert_eq!(restored.accent, p.accent);
        assert_eq!(restored.cursor_size, p.cursor_size);
    }
    #[test]
    fn old_preferences_gain_explicit_defaults_without_changing_selected_service() {
        let p:Prefs=serde_json::from_value(serde_json::json!({"vessel":"claude","voice":"gemini","reflex":false,"screen":true,"onboarded":true})).unwrap();
        p.validate().unwrap();
        assert_eq!(p.vessel, Vessel::Claude);
        assert!(!p.claude_use_token && p.claude_profile.is_empty());
        assert!(p.screen && !p.reflex && p.onboarded);
        assert_eq!(p.voice, Speech::Gemini);
        assert!(!p.start_muted);
        assert_eq!(p.local_protocol, Protocol::Chat);
    }
    #[test]
    fn device_only_fails_closed_for_every_outbound_setting() {
        let p = Prefs {
            local_only: true,
            voice: Speech::Text,
            vessel: Vessel::Local,
            reflex: false,
            ..Default::default()
        };
        p.validate().unwrap();
        for field in [
            "embedding",
            "reflex",
            "workspace",
            "vessel",
            "voice",
            "local_model",
        ] {
            let mut v = serde_json::json!(p);
            v[field] = match field {
                "vessel" => "codex".into(),
                "voice" => "fish".into(),
                "local_model" => "remote:cloud".into(),
                _ => true.into(),
            };
            assert!(
                serde_json::from_value::<Prefs>(v)
                    .unwrap()
                    .validate()
                    .is_err(),
                "{field}"
            );
        }
    }
    #[test]
    fn cli_and_gateway_model_arguments_are_typed() {
        for name in [
            "--help",
            "../../etc",
            "a\nb",
            "a;b",
            "a$(x)",
            "path\\to",
            "@untrusted x",
            "",
        ] {
            assert!(!valid_model(name), "{name}")
        }
        for name in [
            "qwen3:0.6b",
            "org/small-2:free",
            "gpt-4.1-mini",
            "sonnet",
            "model@latest",
        ] {
            assert!(valid_model(name))
        }
    }
    #[test]
    fn unreadable_settings_keep_cloud_services_off_and_preserve_the_original() {
        for data in [
            r#"{"local_only":true,"future_field":true}"#,
            "{",
            r#"{"local_only":true,"reflex":true}"#,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("settings.json");
            fs::write(&file, data).unwrap();
            let keys = Keys {
                values: Arc::new(HashMap::from([("google".into(), "test-key".into())])),
                ..Default::default()
            };
            let p = load_prefs(dir.path(), &keys);
            assert!(p.recovery && p.local_only && !p.reflex && !p.screen);
            assert_eq!(p.voice, Speech::Text);
            assert_eq!(p.vessel, Vessel::Local);
            assert_eq!(fs::read_to_string(&file).unwrap(), data);
            save_prefs(dir.path(), &p, &keys).unwrap();
            let restored = load_prefs(dir.path(), &keys);
            assert!(!restored.recovery && restored.local_only);
            let backup = fs::read_dir(dir.path())
                .unwrap()
                .flatten()
                .find(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("settings-recovery-")
                })
                .unwrap();
            assert_eq!(fs::read_to_string(backup.path()).unwrap(), data);
        }
    }

    #[test]
    fn first_run_prefers_codex_but_respects_an_explicit_local_key() {
        let dir = tempfile::tempdir().unwrap();
        for (service, expected) in [
            ("google", Vessel::Gemini),
            ("openai", Vessel::Openai),
            ("anthropic", Vessel::Anthropic),
            ("openrouter", Vessel::Compatible),
            ("claude", Vessel::Claude),
            ("local", Vessel::Local),
        ] {
            let mut values = HashMap::new();
            values.insert(service.into(), "test-key".into());
            let keys = Keys {
                values: Arc::new(values),
                ..Default::default()
            };
            let prefs = load_prefs(dir.path(), &keys);
            if service != "local" && crate::providers::executable("codex").is_some() {
                assert_eq!(prefs.vessel, Vessel::Codex);
                assert!(!prefs.reflex);
                continue;
            }
            assert_eq!(prefs.vessel, expected, "service={service}");
            if service == "claude" {
                assert!(prefs.claude_use_token);
            }
            if service == "openrouter" {
                assert_eq!(prefs.compatible_url, ROUTER_BASE);
            }
        }
        // A shared home environment must not opt the user into a new gateway.
        let prefs = load_prefs(dir.path(), &Keys::with("trustedrouter"));
        assert_ne!(prefs.compatible_url, TRUSTEDROUTER_BASE);
        let mut fish_only = HashMap::new();
        fish_only.insert("fish".into(), "test-fish".into());
        let fish_prefs = load_prefs(
            dir.path(),
            &Keys {
                values: Arc::new(fish_only),
                ..Default::default()
            },
        );
        assert_eq!(fish_prefs.voice, Speech::FishRealtime);
    }

    #[tokio::test]
    async fn openai_and_anthropic_401_distinguish_subscription_and_api_key() {
        use axum::{http::StatusCode, routing::get, Router};
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        let app = Router::new().route("/401", get(|| async { StatusCode::UNAUTHORIZED }));
        let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let openai = request(http().get(format!("{url}/401")), "OpenAI API")
            .await
            .unwrap_err()
            .to_string();
        assert!(
            openai.contains("OpenAI API key") && openai.contains("Codex"),
            "{openai}"
        );
        let anthropic = request(http().get(format!("{url}/401")), "Anthropic API")
            .await
            .unwrap_err()
            .to_string();
        assert!(
            anthropic.contains("Anthropic API key") && anthropic.contains("Claude subscription"),
            "{anthropic}"
        );
        assert!(
            !KEYCHAIN_WAIT.to_ascii_lowercase().contains("always allow"),
            "Keychain prompt guidance must remain neutral"
        );
        let offline = Prefs {
            local_only: true,
            vessel: Vessel::Local,
            reflex: false,
            voice: Speech::Text,
            ..Default::default()
        };
        let err = offline.require_network().unwrap_err().to_string();
        assert!(
            err.contains("Connections") && !err.contains("Providers"),
            "{err}"
        );
        server.abort();
    }
}
