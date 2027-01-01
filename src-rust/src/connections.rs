//! The native side of the Providers panel. Previewing a model or checking a
//! connection never commits the draft. Setting writes are compare-and-swap.
use crate::{
    accounts::{self, Account, LoginManager},
    endpoint::Target,
    engine::Runtime,
    model::signature,
    providers,
    settings::{self, Keys, Prefs, Vessel},
};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    future::Future,
    sync::Mutex,
    time::{Duration, Instant},
};

/// What the chosen execution model still needs, in plain words, or nothing.
/// The bar shows this instead of "Ready" until the model can run.
pub(crate) fn needs(p: &Prefs, k: &Keys) -> String {
    let key = |service: &str, name: &str| {
        if k.present(service) {
            String::new()
        } else if k.blocked(service) {
            format!("Hover could not read the saved {name} key. Allow access in your system credential store, then press Refresh in Connections")
        } else {
            let article = if matches!(name, "Google" | "TrustedRouter") {
                "a"
            } else {
                "an"
            };
            format!("Add {article} {name} API key, or choose another model in Connections")
        }
    };
    let missing = |name: &str| providers::executable(name).is_none();
    match p.vessel {
        Vessel::Gemini | Vessel::Carbon | Vessel::Helium => key("google", "Google"),
        Vessel::Openai => key("openai", "OpenAI"),
        Vessel::Anthropic => key("anthropic", "Anthropic"),
        Vessel::Codex if missing("codex") => {
            "Install the Codex command line tool, or choose another model in Connections".into()
        }
        Vessel::Claude if missing("claude") => {
            "Install Claude Code, or choose another model in Connections".into()
        }
        // Another gateway may not ask for a key. These routers always do.
        Vessel::Compatible => {
            match settings::api_base(&p.compatible_url, false, p.compatible_protocol) {
                Ok(b) if k.compatible_key(&b).is_some() => String::new(),
                Ok(b) if b == settings::ROUTER_BASE => key("compatible", "OpenRouter"),
                Ok(b) if b == settings::TRUSTEDROUTER_BASE => key("compatible", "TrustedRouter"),
                _ => String::new(),
            }
        }
        Vessel::Local
            if settings::api_base(&p.local_url, true, p.local_protocol)
                .is_ok_and(|b| !crate::endpoint::listening(&b)) =>
        {
            format!(
                "No model server is running at {}. Start it, or choose another model in Connections",
                p.local_url
            )
        }
        _ => String::new(),
    }
}
/// The execution model a saved key can run.
fn vessel_for(service: &str) -> Option<Vessel> {
    Some(match service {
        "google" => Vessel::Gemini,
        "openai" => Vessel::Openai,
        "anthropic" => Vessel::Anthropic,
        "compatible" => Vessel::Compatible,
        _ => return None,
    })
}
/// Confirm nothing is using the connection, then wait for the browser without
/// holding it. A forgotten sign-in must not block every other request.
async fn sign_in(rt: &Runtime, flow: impl Future<Output = Result<()>>) -> Result<()> {
    drop(rt.edit()?);
    flow.await
}

pub struct Connections {
    login: LoginManager,
    vault: bool,
    status_cache: Mutex<Option<(String, Instant, Value)>>,
    codex_models_cache: Mutex<HashMap<String, (Instant, Vec<String>)>>,
}
impl Connections {
    pub fn new(vault: bool) -> Self {
        Self {
            login: LoginManager::default(),
            vault,
            status_cache: Mutex::new(None),
            codex_models_cache: Mutex::new(HashMap::new()),
        }
    }
    fn invalidate_caches(&self) {
        accounts::clear_auth_cache();
        providers::clear_executable_cache();
        crate::fish::clear_agent_cache();
        if let Ok(mut c) = self.status_cache.lock() {
            *c = None;
        }
        if let Ok(mut c) = self.codex_models_cache.lock() {
            c.clear();
        }
    }
    fn keys(&self, rt: &Runtime, p: &Prefs) -> Result<Keys> {
        let k = rt.secrets();
        if matches!(p.vessel, Vessel::Compatible | Vessel::Local) && !k.matches_endpoint(p)? {
            return Keys::for_prefs(self.vault, p);
        }
        Ok(k)
    }
    fn revision(&self, rt: &Runtime, data: &Value) -> Result<Prefs> {
        let p = rt.preferences();
        ensure!(
            data["expected"] == signature(&p),
            "Settings changed in another window. Refresh and review your changes."
        );
        Ok(p)
    }
    pub(crate) fn write(&self, rt: &Runtime, p: Prefs) -> Result<()> {
        let previous = rt.preferences();
        // Only the explicit mode control can change how actions are approved.
        ensure!(
            p.control_mode == previous.control_mode,
            "Choose a control mode in the widget or Session"
        );
        p.validate()?;
        let old = rt.secrets();
        let next = if old.matches_endpoint(&p)?
            && previous.local_url == p.local_url
            && previous.local_protocol == p.local_protocol
        {
            None
        } else {
            Some(Keys::for_prefs(self.vault, &p)?)
        };
        ensure!(
            !old.redactor.secret(&serde_json::to_string(&p)?),
            "Keep credentials out of preferences"
        );
        settings::save_prefs(&rt.dir, &p, next.as_ref().unwrap_or(&old))?;
        if let Some(next) = next {
            rt.replace_keys(next);
        }
        let enabled_vision = !Runtime::button_vision_preferences(&previous)
            && Runtime::button_vision_preferences(&p);
        if p != (Prefs {
            theme: p.theme,
            fish_voice: p.fish_voice.clone(),
            gemini_voice: p.gemini_voice.clone(),
            duplex_voice: p.duplex_voice.clone(),
            ..previous
        }) {
            rt.clear_chat();
        }
        *rt.prefs.write().unwrap() = p;
        if enabled_vision {
            rt.prime_button_vision();
        }
        self.invalidate_caches();
        rt.event("settings", rt.snapshot());
        Ok(())
    }
    /// Use a service that was just connected, but only when the current model
    /// cannot run and cloud services are allowed. A model that works is never
    /// replaced. The caller holds the settings lock. Returns what to tell the user.
    fn adopt(&self, rt: &Runtime, next: Prefs) -> Option<String> {
        let now = rt.preferences();
        let keys = rt.secrets();
        if now.local_only
            || now.vessel == next.vessel
            || needs(&now, &keys).is_empty()
            || !needs(&next, &keys).is_empty()
        {
            return None;
        }
        let message = format!(
            "Hover now uses {}, because {} was not ready. You can change this in Connections.",
            next.executor(),
            now.executor()
        );
        self.write(rt, next).ok()?;
        rt.event("notice", json!({"message":message,"error":false}));
        Some(message)
    }
    fn draft(&self, rt: &Runtime, op: &str, data: &Value) -> Result<Prefs> {
        let mut p: Prefs = if let Some(draft) = data.get("draft") {
            serde_json::from_value(draft.clone()).context("Invalid connection settings")?
        } else {
            rt.preferences()
        };
        // The form retains edits when switching providers. A local probe
        // must not validate or resolve keys for an unfinished remote draft.
        // Saving still validates both servers exactly as entered.
        if p.vessel == Vessel::Local
            && matches!(op, "list_models" | "test_provider" | "auth_status")
        {
            let saved = rt.preferences();
            p.compatible_url = saved.compatible_url;
            p.compatible_protocol = saved.compatible_protocol;
            p.compatible_model = saved.compatible_model;
            p.compatible_json = saved.compatible_json;
            if op == "list_models" && p.local_model.is_empty() {
                p.local_model = saved.local_model;
            }
        } else if p.vessel == Vessel::Local && op == "prefs" {
            settings::api_base(&p.compatible_url, false, p.compatible_protocol)
                .context("Review the Compatible API address or choose Undo Compatible API edits before saving.")?;
        }
        p.validate()?;
        ensure!(
            !rt.secrets().redactor.secret(&serde_json::to_string(&p)?),
            "Keep credentials out of preferences"
        );
        Ok(p)
    }
    pub async fn handle(&self, rt: &Runtime, op: &str, data: Value) -> Result<Value> {
        let arg = |key: &str| data[key].as_str().context("Missing connection setting");
        match op {
            "select_model" => {
                // The floating picker can switch one named service. It never
                // accepts a connection draft, endpoint, secret or access flag.
                let _guard = rt.edit()?;
                let mut p = self.revision(rt, &data)?;
                let field = arg("field")?;
                // Device only can still switch the model on its local server.
                ensure!(
                    !p.local_only || (field == "model" && p.vessel == Vessel::Local),
                    "Device only keeps cloud services off"
                );
                match field {
                    "vessel" => match arg("choice")? {
                        "codex" | "astra_fast" | "sol_ultrafast" => {
                            p.vessel = Vessel::Codex;
                            p.codex_preset = match arg("choice")? {
                                "astra_fast" => settings::CodexPreset::AstraFast,
                                "sol_ultrafast" => settings::CodexPreset::SolUltrafast,
                                _ => settings::CodexPreset::Standard,
                            };
                        }
                        _ => p.vessel = serde_json::from_value(data["choice"].clone())?,
                    },
                    "model" => p.set_model(arg("choice")?)?,
                    "voice" => p.voice = serde_json::from_value(data["choice"].clone())?,
                    _ => bail!("Choose an execution model or voice service"),
                }
                self.write(rt, p)?;
            }
            "prefs" => {
                let _guard = rt.edit()?;
                self.revision(rt, &data)?;
                let p = self.draft(rt, op, &data)?;
                self.write(rt, p)?;
            }
            "key" | "reload_keys" => {
                let _guard = rt.edit()?;
                let p = self.revision(rt, &data)?;
                let next = if op == "key" {
                    ensure!(self.vault, "A credential store is required");
                    ensure!(
                        arg("name")? != "local",
                        "Use Test key to save a local server key"
                    );
                    Keys::save(arg("name")?, arg("value")?.trim(), &p)?
                } else {
                    Keys::for_prefs(self.vault, &p)?
                };
                rt.replace_keys(next);
                self.invalidate_caches();
                rt.clear_chat();
                rt.event("settings", rt.snapshot());
                let connected = (op == "key")
                    .then(|| arg("name").ok())
                    .flatten()
                    .filter(|name| rt.secrets().present(name))
                    .and_then(vessel_for);
                if let Some(vessel) = connected {
                    if let Some(notice) = self.adopt(rt, Prefs { vessel, ..p }) {
                        return Ok(json!({"ok":true,"notice":notice}));
                    }
                }
            }
            "local_key" => {
                // The explicit test runs against the saved address only. A
                // draft cannot point a key at a different port.
                let _guard = rt.edit()?;
                let p = self.revision(rt, &data)?;
                let base = settings::api_base(&p.local_url, true, p.local_protocol)?;
                // End an earlier grant before a new test or removal, even
                // if the server is now unreachable or the vault fails.
                if rt.keys.write().unwrap().disable_local() {
                    rt.bump_keys_rev();
                    rt.clear_chat();
                    rt.event("settings", rt.snapshot());
                }
                let next = match arg("action")? {
                    "test" => {
                        let typed = data["value"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let bound = Keys::for_prefs(self.vault, &p)?;
                        let key = typed.or(bound.local_key(&base)).context(
                            "Enter the server key, or set LOCAL_API_KEY with LOCAL_BASE_URL",
                        )?;
                        ensure!(
                            key.len() <= 2048 && !key.chars().any(char::is_whitespace),
                            "Invalid credential"
                        );
                        ensure!(
                            typed.is_none() || self.vault,
                            "A credential store is required. Set LOCAL_API_KEY with LOCAL_BASE_URL."
                        );
                        Target::test_local_key(&base, p.local_protocol, key).await?;
                        if let Some(value) = typed {
                            Keys::store_local(&p, value)?;
                        }
                        let mut next = Keys::for_prefs(self.vault, &p)?;
                        next.mark_tested(&p, key)?;
                        next
                    }
                    "forget" => {
                        if self.vault {
                            Keys::store_local(&p, "")?;
                        }
                        Keys::for_prefs(self.vault, &p)?
                    }
                    _ => bail!("Unknown local key action"),
                };
                rt.replace_keys(next);
                self.invalidate_caches();
                rt.clear_chat();
                rt.event("settings", rt.snapshot());
            }
            "auth_status" => {
                let p = self.draft(rt, op, &data)?;
                let k = rt.secrets();
                let active = rt.preferences();
                let login_state = self.login.state();
                // The state is null when no sign-in is running. It has no
                // "active" field, so test for presence.
                let login_active = !login_state.is_null();
                let force = data["refresh"] == true;
                let cache_key = format!(
                    "{}|{}|{}|{}|{}|{}",
                    p.codex_profile,
                    p.claude_profile,
                    p.claude_use_token,
                    active.workspace,
                    active.local_only || p.local_only,
                    k.present("claude")
                );
                if !force && !login_active {
                    if let Ok(cache) = self.status_cache.lock() {
                        if let Some((key, at, val)) = cache.as_ref() {
                            if *key == cache_key && at.elapsed() < Duration::from_secs(12) {
                                let mut out = val.clone();
                                out["login"] = login_state;
                                return Ok(out);
                            }
                        }
                    }
                }
                let codex = Account::from_prefs("codex", &p)?;
                let claude = Account::from_prefs("claude", &p)?;
                let gws = Account::from_prefs("gws", &active)?;
                let mut result = json!({"profiles":{"codex":codex.profiles(),"claude":claude.profiles()},
                    "gws":providers::executable("gws").is_some(),
                    "drafts":providers::executable("gws-mail").is_some(),
                    "login":login_state});
                if active.local_only || p.local_only {
                    result["offline"] = json!(true);
                    return Ok(result);
                }
                let (cx, cl, workspace) =
                    tokio::join!(codex.status(&k), claude.status(&k), async {
                        active.workspace && gws.status(&k).await.signed_in()
                    });
                result["accounts"] = json!({"codex":cx,"claude":cl});
                result["workspace_signed_in"] = json!(workspace);
                if !login_active {
                    if let Ok(mut cache) = self.status_cache.lock() {
                        *cache = Some((cache_key, Instant::now(), result.clone()));
                    }
                }
                return Ok(result);
            }
            "login_state" => return Ok(self.login.state()),
            "login_control" => {
                self.invalidate_caches();
                self.login.control(
                    arg("id")?,
                    arg("action")?,
                    data["code"].as_str().unwrap_or(""),
                )?;
            }
            "login" => {
                self.invalidate_caches();
                let active = rt.preferences();
                active.require_network()?;
                let p = self.draft(rt, op, &data)?;
                p.require_network()?;
                let name = arg("name")?;
                ensure!(name != "gws" || active.workspace, "Turn on Workspace first");
                let keys = rt.secrets();
                let account = Account::from_prefs(name, &p)?;
                sign_in(rt, self.login.login(arg("id")?, account, &keys)).await?;
                self.invalidate_caches();
                // A task may have started meanwhile. Then leave the model alone.
                if let Ok(_guard) = rt.edit() {
                    let mut next = rt.preferences();
                    next.vessel = if name == "codex" {
                        next.codex_profile = p.codex_profile;
                        Vessel::Codex
                    } else {
                        next.claude_profile = p.claude_profile;
                        next.claude_use_token = false;
                        Vessel::Claude
                    };
                    if name != "gws" {
                        if let Some(notice) = self.adopt(rt, next) {
                            return Ok(json!({"ok":true,"notice":notice}));
                        }
                    }
                }
            }
            "setup_guide" => accounts::setup_guide(arg("name")?)?,
            "check_hover" => {
                // Serialize checks with work and edits. A stale dialog cannot choose
                // an endpoint, supply input or grant itself screen access.
                let _guard = rt.edit()?;
                let p = self.revision(rt, &data)?;
                p.validate()?;
                ensure!(data.get("draft").is_none(), "Use the saved model");
                let test = arg("test")?;
                if test == "capture" {
                    ensure!(
                        p.screen && p.pixels && rt.device.permissions().capture,
                        "Window images are off or unavailable"
                    );
                    #[cfg(all(target_os = "macos", feature = "desktop"))]
                    {
                        let passed = tokio::task::spawn_blocking(|| {
                            extern "C" {
                                fn rd_check_sample() -> bool;
                            }
                            unsafe { rd_check_sample() }
                        })
                        .await?;
                        return Ok(json!({"status":if passed {"passed"} else {"capture_failed"}}));
                    }
                    #[cfg(not(all(target_os = "macos", feature = "desktop")))]
                    bail!("This platform has no isolated capture test");
                }
                if p.vessel != Vessel::Local {
                    p.require_network()?;
                }
                rt.require_keys_ready()?;
                let k = self.keys(rt, &p)?;
                let required = match p.vessel {
                    Vessel::Openai => Some("openai"),
                    Vessel::Anthropic => Some("anthropic"),
                    Vessel::Gemini | Vessel::Carbon | Vessel::Helium => Some("google"),
                    _ => None,
                };
                if required.is_some_and(|key| k.need(key).is_err()) {
                    return Ok(json!({"status":"auth"}));
                }
                if p.vessel == Vessel::Local {
                    let base = settings::api_base(&p.local_url, true, p.local_protocol)?;
                    if !crate::endpoint::listening(&base) {
                        return Ok(json!({"status":"server_offline"}));
                    }
                    if k.local_key(&base).is_some() && k.tested_local_key(&p).is_none() {
                        return Ok(json!({"status":"local_key_untested"}));
                    }
                }
                if matches!(p.vessel, Vessel::Codex | Vessel::Claude) {
                    let cli_name = if p.vessel == Vessel::Codex {
                        "codex"
                    } else {
                        "claude"
                    };
                    if let Ok(account) = Account::from_prefs(cli_name, &p) {
                        let auth = account.status(&k).await;
                        if !auth.signed_in() {
                            return Ok(json!({"status":"cli_signed_out"}));
                        }
                    }
                }
                let result = match test {
                    "text" => {
                        let prompt = "A connection test. Reply with only the single word READY in upper case. No tools.";
                        providers::generate(&rt.http, &k, &p, prompt, None, false)
                            .await
                            .map(|s| ready(&s))
                    }
                    "vision" => providers::check_vision(&rt.http, &k, &p).await,
                    _ => bail!("Unknown setup check"),
                };
                // Only fixed status codes can reach the report or webview.
                let status = match result {
                    Ok(true) => "passed",
                    Ok(false) => "unexpected",
                    Err(e) => {
                        let msg = e.to_string();
                        match settings::failed_status(&e) {
                            Some(401 | 403) => "auth",
                            Some(429) => "limited",
                            Some(404) if test == "text" && p.vessel == Vessel::Local => {
                                "model_not_found"
                            }
                            Some(400 | 404 | 415 | 422) if test == "vision" => "image_rejected",
                            _ if msg.contains("Sign in")
                                || msg.contains("sign-in expired")
                                || msg.contains("Install the") =>
                            {
                                "cli_signed_out"
                            }
                            _ if p.vessel == Vessel::Local && msg.contains("could not connect") => {
                                "server_offline"
                            }
                            _ => "failed",
                        }
                    }
                };
                return Ok(json!({"status":status}));
            }
            "test_provider" | "list_models" => {
                let _guard = rt.session()?;
                // A chat picker may only query the saved provider it opened on.
                if op == "list_models" && data.get("draft").is_none() {
                    self.revision(rt, &data)?;
                }
                let p = self.draft(rt, op, &data)?;
                if p.vessel != Vessel::Local {
                    rt.preferences().require_network()?
                }
                let k = self.keys(rt, &p)?;
                if op == "list_models" {
                    let models = match p.vessel {
                        Vessel::Codex => {
                            let force = data["refresh"] == true;
                            let cached = if !force {
                                self.codex_models_cache.lock().ok().and_then(|c| {
                                    c.get(&p.codex_profile)
                                        .filter(|(at, _)| at.elapsed() < Duration::from_secs(180))
                                        .map(|(_, list)| list.clone())
                                })
                            } else {
                                None
                            };
                            if let Some(list) = cached {
                                list
                            } else {
                                let list = Account::from_prefs("codex", &p)?.models(&k).await?;
                                if let Ok(mut c) = self.codex_models_cache.lock() {
                                    c.insert(
                                        p.codex_profile.clone(),
                                        (Instant::now(), list.clone()),
                                    );
                                }
                                list
                            }
                        }
                        Vessel::Local | Vessel::Compatible | Vessel::Openai | Vessel::Anthropic => {
                            Target::new(&p, &k)?.models(&rt.http, &k).await?
                        }
                        _ => bail!("This provider uses its own model list"),
                    };
                    return Ok(json!({"models":models,"provider":p.vessel}));
                }
                let time = Instant::now();
                let response = providers::generate(
                    &rt.http, &k, &p,
                    "A connection test. Reply with only the single word READY in upper case. No tools.",
                    None, false,
                ).await.and_then(|reply| {
                    ensure!(ready(&reply), "Unexpected reply. Check the selected model.");
                    Ok(reply)
                });
                rt.answer_health.record(p.vessel, "test", time, &response);
                response?;
                return Ok(json!({"ok":true,"provider":p.vessel,"ms":time.elapsed().as_millis()}));
            }
            _ => bail!("Unknown connection control"),
        }
        Ok(json!({"ok":true}))
    }
}
fn ready(s: &str) -> bool {
    s.trim()
        .trim_end_matches(['.', '!'])
        .eq_ignore_ascii_case("READY")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex as Lock};

    type Events = Arc<Lock<Vec<(String, Value)>>>;
    fn runtime(dir: &std::path::Path, p: Prefs, k: Keys) -> (Runtime, Events) {
        let events = Events::default();
        let sink = events.clone();
        let rt = Runtime::new(
            dir.into(),
            Arc::new(crate::platform::Native),
            k,
            p,
            Arc::new(crate::engine::Network),
            Arc::new(move |name, v| sink.lock().unwrap().push((name.into(), v))),
        )
        .unwrap();
        (rt, events)
    }
    fn stranded() -> Prefs {
        Prefs {
            vessel: Vessel::Local,
            // A reserved port no model server uses.
            local_url: "http://127.0.0.1:1/v1".into(),
            ..Default::default()
        }
    }
    #[test]
    fn a_model_that_cannot_run_is_never_reported_ready() {
        let dir = tempfile::tempdir().unwrap();
        let (rt, _) = runtime(dir.path(), stranded(), Keys::default());
        let shown = rt.snapshot()["needs"].as_str().unwrap().to_owned();
        assert!(shown.contains("No model server is running"), "{shown}");

        let up = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ready = Prefs {
            local_url: format!("http://127.0.0.1:{}/v1", up.local_addr().unwrap().port()),
            ..stranded()
        };
        assert_eq!(needs(&ready, &Keys::default()), "");

        let router = Prefs {
            vessel: Vessel::Compatible,
            ..Default::default()
        };
        assert!(needs(&router, &Keys::default()).contains("OpenRouter"));
        assert_eq!(needs(&router, &Keys::with("openrouter")), "");
        let trusted = Prefs {
            compatible_url: settings::TRUSTEDROUTER_BASE.into(),
            ..router
        };
        assert!(needs(&trusted, &Keys::with("openrouter")).starts_with("Add a TrustedRouter API"));
        assert_eq!(needs(&trusted, &Keys::with("trustedrouter")), "");
        let gemini = Prefs::default();
        assert!(needs(&gemini, &Keys::default()).starts_with("Add a Google API key"));
        assert!(needs(&gemini, &Keys::with_blocked("google")).contains("could not read"));
        assert_eq!(needs(&gemini, &Keys::with("google")), "");
    }
    #[test]
    fn a_new_connection_replaces_only_a_model_that_cannot_run() {
        let panel = Connections::new(false);
        let gemini = |p: &Prefs| Prefs {
            vessel: Vessel::Gemini,
            ..p.clone()
        };
        let dir = tempfile::tempdir().unwrap();
        let start = stranded();
        let (rt, events) = runtime(dir.path(), start.clone(), Keys::with("google"));
        let notice = panel.adopt(&rt, gemini(&start)).unwrap();
        assert_eq!(rt.preferences().vessel, Vessel::Gemini);
        assert!(notice.contains("now uses Gemini 4 Neon") && notice.contains("was not ready"));
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|(name, v)| name == "notice" && v["message"] == notice.as_str()));

        // A working choice, Device only, and an unusable replacement all stay put.
        let up = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let working = Prefs {
            local_url: format!("http://127.0.0.1:{}/v1", up.local_addr().unwrap().port()),
            ..stranded()
        };
        let offline = Prefs {
            local_only: true,
            reflex: false,
            voice: settings::Speech::Text,
            ..stranded()
        };
        for (p, keys) in [
            (working, Keys::with("google")),
            (offline, Keys::with("google")),
            (stranded(), Keys::default()),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (rt, events) = runtime(dir.path(), p.clone(), keys);
            assert!(panel.adopt(&rt, gemini(&p)).is_none());
            assert_eq!(rt.preferences(), p);
            assert!(events.lock().unwrap().is_empty());
        }
    }
    #[tokio::test]
    async fn a_pending_sign_in_does_not_block_other_work() {
        let dir = tempfile::tempdir().unwrap();
        let (rt, _) = runtime(dir.path(), Prefs::default(), Keys::default());
        let (open, waiting) = (tokio::sync::Notify::new(), tokio::sync::Notify::new());
        let flow = async {
            waiting.notify_one();
            open.notified().await;
            Ok(())
        };
        let other = async {
            waiting.notified().await;
            assert!(rt.session().is_ok());
            assert!(rt.edit().is_ok());
            open.notify_one();
        };
        let (done, ()) = tokio::join!(sign_in(&rt, flow), other);
        done.unwrap();
        // It still cannot begin while a task or call is running.
        let _busy = rt.session().unwrap();
        assert!(sign_in(&rt, async { Ok(()) }).await.is_err());
    }
    #[test]
    fn check_is_a_positive_reply() {
        for s in ["READY", "Ready.", " ready! \n"] {
            assert!(ready(s))
        }
        for s in [
            "",
            "",
            "NOT READY",
            "already",
            "READY but offline",
            "<ready>",
        ] {
            assert!(!ready(s))
        }
    }

    #[tokio::test]
    async fn keychain_wait_preserves_theme_edit_and_loads_delayed_keys() {
        let dir = tempfile::tempdir().unwrap();
        let initial = Prefs::default();
        let (rt, _) = runtime(dir.path(), initial.clone(), Keys::default());
        rt.set_keychain_wait(true);
        let rev = rt.keys_rev();
        let mut edited = initial.clone();
        edited.theme = crate::theme::Theme::Dark;
        Connections::new(false).write(&rt, edited).unwrap();

        let mut loaded = Keys::with("google");
        loaded.agent = "fixture-agent".into();
        rt.complete_keychain_load(initial.clone(), loaded, rev, &initial)
            .await;
        assert_eq!(rt.preferences().agent_id, "fixture-agent");
        assert!(rt.secrets().present("google"));
        assert_eq!(rt.preferences().theme, crate::theme::Theme::Dark);
    }

    #[tokio::test]
    async fn keychain_wait_blocks_sessions_and_preserves_user_edits_on_completion() {
        let dir = tempfile::tempdir().unwrap();
        let initial_prefs = Prefs::default();
        let (rt, events) = runtime(dir.path(), initial_prefs.clone(), Keys::default());
        rt.set_keychain_wait(true);
        assert!(rt.keychain_waiting());
        assert!(rt.session().is_err());
        assert!(rt.require_keys_ready().is_err());
        assert_eq!(rt.snapshot()["keychain_wait"], true);
        assert_eq!(rt.snapshot()["needs"], "");
        // Mode selection stays responsive while waiting for Keychain.
        assert!(rt.select_mode(crate::model::Mode::Drive, false).is_ok());

        // Case 1: No user edits while waiting -> delayed vault keys apply cleanly.
        let rev0 = rt.keys_rev();
        rt.complete_keychain_load(
            Prefs {
                vessel: Vessel::Openai,
                ..Prefs::default()
            },
            Keys::with("openai"),
            rev0,
            &initial_prefs,
        )
        .await;
        assert!(!rt.keychain_waiting());
        assert!(rt.session().is_ok());
        assert!(rt.secrets().present("openai"));
        assert_eq!(rt.preferences().vessel, Vessel::Openai);
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|(kind, v)| kind == "settings" && v["keychain_wait"] == false));

        // Case 2: User edits keys while waiting -> stale Keychain snapshot cannot clobber them.
        rt.set_keychain_wait(true);
        let rev_before = rt.keys_rev();
        rt.replace_keys(Keys::with("anthropic"));
        assert!(rt.keys_rev() > rev_before);
        let stale_keys = Keys::with("google");
        rt.complete_keychain_load(Prefs::default(), stale_keys, rev_before, &rt.preferences())
            .await;
        assert!(!rt.keychain_waiting());
        assert!(rt.secrets().present("anthropic"));
        assert!(!rt.secrets().present("google"));
    }

    #[tokio::test]
    async fn check_hover_distinguishes_offline_local_server_untested_key_and_missing_model() {
        use axum::{http::StatusCode, routing::post, Router};
        let panel = Connections::new(false);
        let dir = tempfile::tempdir().unwrap();
        let offline = stranded();
        let (rt, _) = runtime(dir.path(), offline.clone(), Keys::default());
        let expected = signature(&offline);
        let res = panel
            .handle(
                &rt,
                "check_hover",
                json!({"expected":expected,"test":"text"}),
            )
            .await
            .unwrap();
        assert_eq!(res["status"], "server_offline");

        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/v1", socket.local_addr().unwrap());
        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async { StatusCode::NOT_FOUND }),
        );
        let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let local_prefs = Prefs {
            vessel: Vessel::Local,
            local_url: base.clone(),
            local_model: "missing:latest".into(),
            ..Default::default()
        };
        let (rt_untested, _) = runtime(
            dir.path(),
            local_prefs.clone(),
            Keys::with_local_key(&base, "fixture-local"),
        );
        let res = panel
            .handle(
                &rt_untested,
                "check_hover",
                json!({"expected":signature(&local_prefs),"test":"text"}),
            )
            .await
            .unwrap();
        assert_eq!(res["status"], "local_key_untested");

        let (rt_missing, _) = runtime(dir.path(), local_prefs.clone(), Keys::default());
        let res = panel
            .handle(
                &rt_missing,
                "check_hover",
                json!({"expected":signature(&local_prefs),"test":"text"}),
            )
            .await
            .unwrap();
        assert_eq!(res["status"], "model_not_found");
        server.abort();
    }
}
