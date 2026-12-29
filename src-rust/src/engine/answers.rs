// Recovery stays inside the final text generation. Never retry a task, plan or tool.
use super::*;
use crate::settings::{AnswerRoute, HttpFailure, Vessel};

#[derive(Default)]
pub(crate) struct Health(Mutex<Vec<Observation>>);

struct Observation {
    model: &'static str,
    at: Instant,
    latency_ms: u128,
    kind: &'static str,
    status: String,
    attempts: u64,
    failures: u64,
}

impl Health {
    pub(crate) fn record(
        &self,
        vessel: Vessel,
        kind: &'static str,
        started: Instant,
        result: &Result<String>,
    ) {
        // Never keep URLs, user-defined model names, response bodies or prompts.
        let model = match vessel {
            Vessel::Codex => "Codex",
            Vessel::Claude => "Claude",
            Vessel::Gemini => "Gemini Neon",
            Vessel::Carbon => "Gemini Carbon",
            Vessel::Helium => "Gemini Helium",
            Vessel::Openai => "OpenAI",
            Vessel::Anthropic => "Anthropic",
            Vessel::Local => "Local",
            Vessel::Compatible => "Compatible",
        };
        let status = match result {
            Ok(_) => "Available".into(),
            Err(e) => crate::settings::failed_status(e)
                .map(|code| format!("HTTP {code}"))
                .unwrap_or_else(|| "Failed".into()),
        };
        let mut rows = self.0.lock().unwrap();
        let (attempts, failures) = rows
            .iter()
            .position(|r| r.model == model)
            .map(|i| {
                let old = rows.remove(i);
                (old.attempts, old.failures)
            })
            .unwrap_or_default();
        rows.insert(
            0,
            Observation {
                model,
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
                    "model":r.model, "kind":r.kind, "status":r.status,
                    "latency_ms":r.latency_ms, "age_secs":r.at.elapsed().as_secs(),
                    "attempts":r.attempts, "failures":r.failures
                })
            })
            .collect()
    }
}

fn route(p: &Prefs, google_available: bool) -> (Vessel, Option<Vessel>) {
    use Vessel::*;
    if p.local_only {
        return (Local, None);
    }
    match (p.answer_route, p.vessel) {
        (AnswerRoute::LocalFallback, Gemini | Carbon | Helium) => (p.vessel, Some(Local)),
        (AnswerRoute::Local, _) => (Local, None),
        (AnswerRoute::Helium, Codex) if google_available => (Helium, Some(Codex)),
        (AnswerRoute::Helium, Gemini | Carbon | Helium) => (p.vessel, Some(Helium)),
        (AnswerRoute::Retry, Gemini | Carbon | Helium) => (p.vessel, Some(p.vessel)),
        _ => (p.vessel, None),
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
        let result = providers::generate(c.http, c.k, &prefs, prompt, None, false).await;
        self.engine
            .answer_health
            .record(vessel, kind, started, &result);
        result
    }

    pub(super) async fn plain_answer(&mut self, c: &Session<'_>, prompt: &str) -> Result<String> {
        let (first, second) = route(c.p, c.k.present("google"));
        let err = match self.answer_attempt(c, prompt, first, "primary").await {
            Ok(reply) => return Ok(reply),
            Err(err) => err,
        };
        let Some(next) = second else { return Err(err) };
        let Some(failure) = err.downcast_ref::<HttpFailure>() else {
            return Err(err);
        };
        if failure.has_retry_after || !matches!(failure.status, 429 | 500 | 502 | 503 | 504) {
            return Err(err);
        }
        let (kind, message) = if first == next {
            ("retry", "Retrying the answer once")
        } else {
            ("fallback", "Trying the alternate answer model")
        };
        self.log("recovering", message, "", None, None, None)?;
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.answer_attempt(c, prompt, next, kind).await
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
            assert_eq!(route(&p, true), (model, None));
        }
        p.answer_route = AnswerRoute::Helium;
        for model in [Claude, Openai, Anthropic, Local, Compatible] {
            p.vessel = model;
            assert_eq!(route(&p, true), (model, None));
        }
        p.vessel = Codex;
        assert_eq!(route(&p, false), (Codex, None));
        assert_eq!(route(&p, true), (Helium, Some(Codex)));
        p.vessel = Carbon;
        assert_eq!(route(&p, true), (Carbon, Some(Helium)));
        p.answer_route = AnswerRoute::Retry;
        assert_eq!(route(&p, true), (Carbon, Some(Carbon)));
        p.answer_route = AnswerRoute::Local;
        assert_eq!(route(&p, true), (Local, None));
        p.local_model = "remote:Cloud".into();
        assert!(p.validate().is_err());
        p.answer_route = AnswerRoute::Helium;
        p.local_only = true;
        assert_eq!(route(&p, true), (Local, None));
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
