// Recovery stays inside the final text generation. Never retry a task, plan or tool.
use super::*;
use crate::providers::SubscriptionFailure;
use crate::settings::{AnswerRoute, HttpFailure, Vessel};

#[derive(Default)]
pub(crate) struct Health(Mutex<Vec<Observation>>);

struct Observation {
    vessel: Vessel,
    paused_at: Option<Instant>,
    at: Instant,
    latency_ms: u128,
    kind: &'static str,
    status: String,
    attempts: u64,
    failures: u64,
}

impl Observation {
    fn cooldown_secs(&self) -> u64 {
        if let Some(start) = self.paused_at {
            60u64.saturating_sub(start.elapsed().as_secs())
        } else {
            0
        }
    }

    fn label(&self) -> &'static str {
        // Never keep URLs, user-defined model names, response bodies or prompts.
        match self.vessel {
            Vessel::Codex => "Codex",
            Vessel::Claude => "Claude",
            Vessel::Gemini => "Gemini Neon",
            Vessel::Carbon => "Gemini Carbon",
            Vessel::Helium => "Gemini Helium",
            Vessel::Openai => "OpenAI",
            Vessel::Anthropic => "Anthropic",
            Vessel::Local => "Local",
            Vessel::Compatible => "Compatible",
        }
    }
}

fn transient(err: &anyhow::Error) -> bool {
    err.downcast_ref::<HttpFailure>()
        .is_some_and(|f| !f.has_retry_after && matches!(f.status, 429 | 500 | 502 | 503 | 504))
}

impl Health {
    pub(crate) fn record(
        &self,
        vessel: Vessel,
        kind: &'static str,
        started: Instant,
        result: &Result<String>,
    ) {
        let failure = result
            .as_ref()
            .err()
            .and_then(|err| err.downcast_ref::<SubscriptionFailure>());
        let cooling = kind != "test"
            && (failure.is_some()
                || matches!(vessel, Vessel::Gemini | Vessel::Carbon | Vessel::Helium)
                    && result.as_ref().is_err_and(transient));
        let status = match (result, failure) {
            (Ok(_), _) => "Available".into(),
            (_, Some(reason)) => reason.to_string(),
            (Err(e), _) => crate::settings::failed_status(e)
                .map(|code| format!("HTTP {code}"))
                .unwrap_or_else(|| "Failed".into()),
        };
        let mut rows = self.0.lock().unwrap();
        let (attempts, failures, prior_pause) = rows
            .iter()
            .position(|r| r.vessel == vessel)
            .map(|i| {
                let old = rows.remove(i);
                (old.attempts, old.failures, old.paused_at)
            })
            .unwrap_or_default();
        rows.insert(
            0,
            Observation {
                vessel,
                paused_at: if cooling {
                    Some(Instant::now())
                } else if kind == "test" && result.is_err() {
                    prior_pause
                } else {
                    None
                },
                at: Instant::now(),
                latency_ms: started.elapsed().as_millis(),
                kind,
                status,
                attempts: attempts + 1,
                failures: failures + u64::from(result.is_err()),
            },
        );
    }

    pub(super) fn snapshot(&self) -> Vec<Value> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|r| {
                json!({
                    "model":r.label(), "cooldown_secs":r.cooldown_secs(), "kind":r.kind, "status":r.status,
                    "latency_ms":r.latency_ms, "age_secs":r.at.elapsed().as_secs(),
                    "attempts":r.attempts, "failures":r.failures
                })
            })
            .collect()
    }
}

fn route(p: &Prefs, google_available: bool) -> Vec<Vessel> {
    use Vessel::*;
    if p.local_only {
        return vec![Local];
    }
    match (p.answer_route, p.vessel) {
        (AnswerRoute::Subscription, Codex) => vec![Codex, Claude, Local],
        (AnswerRoute::Subscription, Claude) => vec![Claude, Codex, Local],
        (AnswerRoute::Rescue, Codex) if google_available => vec![Helium, Local, Codex],
        (AnswerRoute::Rescue, Gemini | Carbon) => vec![p.vessel, Helium, Local],
        (AnswerRoute::Rescue, Helium) => vec![Helium, Local],
        (AnswerRoute::LocalFallback, Gemini | Carbon | Helium) => vec![p.vessel, Local],
        (AnswerRoute::Local, _) => vec![Local],
        (AnswerRoute::Helium, Codex) if google_available => vec![Helium, Codex],
        (AnswerRoute::Helium, Gemini | Carbon | Helium) => vec![p.vessel, Helium],
        (AnswerRoute::Retry, Gemini | Carbon | Helium) => vec![p.vessel, p.vessel],
        _ => vec![p.vessel],
    }
}

impl Run<'_> {
    async fn answer_attempt(
        &mut self,
        c: &Session<'_>,
        prompt: &str,
        vessel: Vessel,
        kind: &'static str,
    ) -> Result<String> {
        self.ready().await?;
        let mut prefs = c.p.clone();
        prefs.vessel = vessel;
        self.via = prefs.executor();
        let started = Instant::now();
        let result = async {
            if prefs.answer_route == AnswerRoute::Subscription
                && matches!(c.p.vessel, Vessel::Codex | Vessel::Claude)
            {
                if vessel == Vessel::Local {
                    // Never attach a configured gateway key to automatic recovery.
                    let mut keys = c.k.clone();
                    keys.disable_local();
                    return providers::generate(c.http, &keys, &prefs, prompt, None, false).await;
                }
                let name = if vessel == Vessel::Codex {
                    "codex"
                } else {
                    "claude"
                };
                let account = crate::accounts::Account::from_prefs(name, &prefs)?;
                if !account.subscription_ready(c.k).await? {
                    return Err(anyhow::Error::msg(SubscriptionFailure::Unavailable));
                }
                self.ready().await?;
            }
            providers::generate(c.http, c.k, &prefs, prompt, None, false).await
        }
        .await;
        self.engine
            .answer_health
            .record(vessel, kind, started, &result);
        result
    }

    pub(super) async fn plain_answer(&mut self, c: &Session<'_>, prompt: &str) -> Result<String> {
        let mut path = route(c.p, c.k.present("google"));
        let subscription = c.p.answer_route == AnswerRoute::Subscription
            && matches!(c.p.vessel, Vessel::Codex | Vessel::Claude);
        if subscription || c.p.answer_route == AnswerRoute::Rescue {
            let rows = self.engine.answer_health.0.lock().unwrap();
            path.retain(|model| {
                let eligible = if subscription {
                    matches!(model, Vessel::Codex | Vessel::Claude)
                } else {
                    matches!(model, Vessel::Gemini | Vessel::Carbon | Vessel::Helium)
                };
                !eligible
                    || !rows
                        .iter()
                        .any(|r| r.vessel == *model && r.cooldown_secs() > 0)
            });
        }
        let mut attempts = path.into_iter();
        let mut current = attempts.next().context("No answer model available")?;
        let mut result = self.answer_attempt(c, prompt, current, "primary").await;
        for (index, next) in attempts.enumerate() {
            let Err(err) = &result else { break };
            let refused = current == Vessel::Local
                && err
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused);
            let recover = if subscription {
                err.is::<SubscriptionFailure>()
            } else {
                transient(err) || refused
            };
            if !recover {
                break;
            }
            let (kind, message) = if next == current {
                ("retry", "Retrying the answer once")
            } else if index == 0 {
                ("fallback", "Trying the alternate answer model")
            } else {
                ("rescue", "Trying the final answer model")
            };
            self.log("recovering", message, "", None, None, None)?;
            tokio::time::sleep(Duration::from_secs(1)).await;
            result = self.answer_attempt(c, prompt, next, kind).await;
            current = next;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Vessel::*;

    #[test]
    fn routing_is_opt_in_and_bounded() {
        let mut p: Prefs = serde_json::from_str("{}").unwrap();
        for model in [
            Codex, Claude, Openai, Anthropic, Local, Compatible, Gemini, Carbon, Helium,
        ] {
            p.vessel = model;
            assert_eq!(route(&p, true), [model]);
        }
        p.answer_route = AnswerRoute::Subscription;
        for model in [Openai, Anthropic, Local, Compatible, Gemini, Carbon, Helium] {
            p.vessel = model;
            assert_eq!(route(&p, true), [model]);
        }
        p.vessel = Codex;
        assert_eq!(route(&p, true), [Codex, Claude, Local]);
        p.vessel = Claude;
        assert_eq!(route(&p, false), [Claude, Codex, Local]);
        p.local_only = true;
        assert_eq!(route(&p, true), [Local]);
        p.local_only = false;
        p.local_model = "remote:Cloud".into();
        assert!(p.validate().is_err());
        p.local_model = "fixture".into();
        p.answer_route = AnswerRoute::Helium;
        for model in [Claude, Openai, Anthropic, Local, Compatible] {
            p.vessel = model;
            assert_eq!(route(&p, true), [model]);
        }
        p.vessel = Codex;
        assert_eq!(route(&p, false), [Codex]);
        assert_eq!(route(&p, true), [Helium, Codex]);
        p.vessel = Carbon;
        assert_eq!(route(&p, true), [Carbon, Helium]);
        p.answer_route = AnswerRoute::Retry;
        assert_eq!(route(&p, true), [Carbon, Carbon]);
        p.answer_route = AnswerRoute::Rescue;
        assert_eq!(route(&p, true), [Carbon, Helium, Local]);
        p.vessel = Codex;
        assert_eq!(route(&p, false), [Codex]);
        assert_eq!(route(&p, true), [Helium, Local, Codex]);
        p.vessel = Helium;
        assert_eq!(route(&p, true), [Helium, Local]);
        p.local_model = "remote:cloud".into();
        assert!(p.validate().is_err());
        p.answer_route = AnswerRoute::Local;
        assert_eq!(route(&p, true), [Local]);
        p.local_model = "remote:Cloud".into();
        assert!(p.validate().is_err());
        p.answer_route = AnswerRoute::Helium;
        p.local_only = true;
        assert_eq!(route(&p, true), [Local]);
    }

    #[tokio::test]
    async fn only_an_actual_refusal_keeps_a_retryable_transport_kind() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/sensitive", socket.local_addr().unwrap());
        drop(socket);
        let client = Client::builder().no_proxy().build().unwrap();
        let err = crate::settings::request(client.post(url), "Local model")
            .await
            .unwrap_err();
        assert_eq!(
            err.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::ConnectionRefused
        );
        assert!(!format!("{err:?}").contains("sensitive"));
    }

    #[test]
    fn failed_probe_does_not_reset_or_extend_a_pause() {
        let health = Health::default();
        let err = Err(anyhow::anyhow!("test failure"));
        health.record(Helium, "primary", Instant::now(), &err);
        let paused = Instant::now() - Duration::from_secs(30);
        health.0.lock().unwrap()[0].paused_at = Some(paused);
        health.record(Helium, "test", Instant::now(), &err);
        let mut rows = health.0.lock().unwrap();
        assert_eq!(rows[0].paused_at, Some(paused));
        rows[0].paused_at = Some(Instant::now() - Duration::from_secs(60));
        assert_eq!(rows[0].cooldown_secs(), 0);
    }

    #[test]
    fn health_only_retains_latest_safe_observation_and_counts() {
        let health = Health::default();
        let err = Err(anyhow::anyhow!("private data"));
        health.record(Helium, "test", Instant::now(), &err);
        assert!(!json!(health.snapshot()).to_string().contains("private"));
        health.record(Carbon, "primary", Instant::now(), &err);
        health.record(Helium, "fallback", Instant::now(), &Ok("secret".into()));
        let rows = health.snapshot();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["attempts"], 2);
        assert_eq!(rows[0]["failures"], 1);
        assert_eq!(rows[0]["kind"], "fallback");
        assert!(!json!(rows).to_string().contains("secret"));
    }
}
