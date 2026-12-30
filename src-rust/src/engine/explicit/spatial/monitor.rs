use super::{scene::Scene, *};
use std::time::Instant;

#[derive(Default)]
struct Changes {
    baseline: Option<Scene>,
    latest: Option<String>,
    updates: usize,
    added: usize,
    removed: usize,
}

impl Changes {
    fn verify(&mut self, next: Scene) {
        let Some(previous) = self.baseline.replace(next) else {
            return;
        };
        let next = self.baseline.as_ref().unwrap();
        let mut details = Vec::new();
        for (from, to, action, total) in [
            (&previous.controls, &next.controls, "added", &mut self.added),
            (
                &next.controls,
                &previous.controls,
                "removed",
                &mut self.removed,
            ),
        ] {
            for (&(role, area), &count) in to {
                let n = count.saturating_sub(*from.get(&(role, area)).unwrap_or(&0));
                if n > 0 {
                    *total += n;
                    if details.len() < 3 {
                        details.push(format!("{role} ({area}) {action} ×{n}"));
                    } else if details.len() == 3 {
                        details.push("…".into());
                    }
                }
            }
        }
        self.updates += 1;
        let mut description = next.delta(&previous).unwrap_or_default();
        if !details.is_empty() {
            if !description.is_empty() {
                description.push(' ');
            }
            description.push_str(&details.join(", "));
            description.push('.');
        }
        self.latest = Some(format!(
            "Change {}. {} Total added {}, removed {}.",
            self.updates, description, self.added, self.removed
        ));
    }

    fn finish(&self) -> Result<Value> {
        ensure!(self.baseline.is_some(), "Could not verify a stable layout.");
        Ok(
            json!({"verified":true,"executed":false,"changes":self.updates,
            "added":self.added,"removed":self.removed,
            "answer":format!("Watch ended. Verified changes: {}. Controls added: {}. Controls removed: {}. No input sent.", self.updates, self.added, self.removed)}),
        )
    }
}

impl Run<'_> {
    fn publish_scene(&mut self, verified: Option<&Changes>) {
        self.progress = Some((1, 2));
        let mut event = json!({"req_id":self.id,"completed":1,"total":2,
            "status":"watching","monitor":true,"detail":"Checking the active window locally"});
        if let Some(changes) = verified {
            if let Some(scene) = &changes.baseline {
                event["overview"] = json!(scene.overview());
                event["lastChange"] = json!(changes
                    .latest
                    .as_deref()
                    .unwrap_or("No verified changes yet."));
                event["detail"] = json!(changes
                    .latest
                    .as_deref()
                    .unwrap_or("Watching this window locally"));
            }
        }
        self.engine.event("plan_progress", event);
    }

    pub(super) async fn monitor_window(&mut self, minutes: Option<u64>) -> Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(minutes.map_or(5, |n| n * 60));
        self.engine.lock.hands_off(self.ticket);
        let mut changes = Changes::default();
        let mut previous = None;
        let mut pin = None;
        let mut context = None;
        let mut failures = 0;
        let mut published = false;
        while Instant::now() < deadline {
            tokio::time::timeout_at(deadline.into(), self.ready())
                .await
                .context("Watch expired.")??;
            self.check_drive_mode()?;
            let start = Instant::now();
            let device = self.engine.device.clone();
            // Check the pin before every read, including retries. Never use a screenshot
            // to fill in an unavailable Accessibility tree on Mac.
            let (front, read) = tokio::task::spawn_blocking(move || -> Result<_> {
                let front = device
                    .observe_front_window()
                    .filter(|&(pid, id)| pid != 0 && id != 0)
                    .context("Cannot verify the active window.")?;
                ensure!(
                    pin.is_none_or(|last| last == front),
                    "Focus changed. Watch stopped."
                );
                let read = device.observe_monitor(front);
                device.release_capture();
                Ok((front, read))
            })
            .await??;
            pin = Some(front);
            self.check_drive_mode()?;
            ensure!(self.engine.lock.live(self.ticket), "Stopped");
            if Instant::now() >= deadline {
                break;
            }
            let mut frame = match read {
                Err(e) if failures < 2 && e.to_string() == crate::platform::AX_UNAVAILABLE => {
                    failures += 1;
                    previous = None;
                    published = false;
                    self.report(
                        1,
                        2,
                        "recovering",
                        "Accessibility did not respond. Rechecking the same window.",
                    );
                    tokio::time::sleep(Duration::from_millis(200 * failures)).await;
                    continue;
                }
                other => other?,
            };
            frame.index()?;
            let frame = self.engine.check_observation(frame, start)?;
            let f = self.check_agent_frame(frame)?;
            ensure!(
                (f.window.pid, f.window.id) == front
                    && f.window.bounds.valid()
                    && !guard::private_frame(&f)
                    && !guard::sensitive_window(&f.window)
                    && guard::injection_region(&f).is_none()
                    && !f.browser_alert
                    && !f.controls_capped
                    && !f.source.contains("(partial)")
                    && !f.targets.iter().any(|t| t.protected),
                "Cannot verify a complete, safe window."
            );
            let key = (&f.window, &f.document, &f.x_page.url, &f.source);
            let original = context.get_or_insert_with(|| {
                (
                    f.window.clone(),
                    f.document,
                    f.x_page.url.clone(),
                    f.source.clone(),
                )
            });
            ensure!(
                key == (&original.0, &original.1, &original.2, &original.3),
                "Window changed during inspection."
            );
            let scene = Scene::read(&f);
            let window = f.window.clone();
            drop(f);
            let device = self.engine.device.clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                device.check_dialog(&window)?;
                ensure!(
                    device.observe_front_window() == Some(front),
                    "Focus changed. Watch stopped."
                );
                Ok(())
            })
            .await??;
            ensure!(!scene.dialog(), "Close the dialog or sheet and try again.");
            self.check_drive_mode()?;
            ensure!(self.engine.lock.live(self.ticket), "Stopped");
            if Instant::now() >= deadline {
                break;
            }
            if previous.as_ref() == Some(&scene) {
                failures = 0;
                if minutes.is_none() {
                    return Ok(json!({"answer":scene.overview(),"verified":true,"executed":false}));
                }
                if changes.baseline.as_ref() != Some(&scene) {
                    changes.verify(scene.clone());
                }
                if !published {
                    self.publish_scene(Some(&changes));
                    published = true;
                }
            } else if minutes.is_some() && (published || previous.is_none()) {
                self.publish_scene(None);
                published = false;
            }
            previous = Some(scene);
            let delay = if minutes.is_some() { 400 } else { 100 };
            tokio::time::sleep(
                Duration::from_millis(delay)
                    .min(deadline.saturating_duration_since(Instant::now())),
            )
            .await;
        }
        self.check_drive_mode()?;
        ensure!(self.engine.lock.live(self.ticket), "Stopped");
        let result = changes.finish()?;
        self.report(2, 2, "running", "Watch ended");
        Ok(result)
    }
}
