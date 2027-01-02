use super::{scene::Scene, *};
use crate::engine::watch::{CountChange, LayoutReport, MonitorChange, WindowReturn};
use std::time::Instant;

// Keep the usual 400 ms average sleep, but vary the gaps so that
// a repeating animation is less likely to look stationary.
const FIRST_CHANGE_DELAYS: [u64; 7] = [830, 440, 480, 550, 130, 160, 210];

#[derive(Default)]
struct Changes {
    baseline: Option<Scene>,
    recent: Vec<String>,
    updates: usize,
    added: usize,
    removed: usize,
    layout: Option<LayoutReport>,
    clean_baseline: bool,
}

// Only a single loss and an optional same-area gain qualify. A return must
// immediately reverse a single loss, with no intervening verified update.
fn count_change(before: &Scene, after: &Scene, last: Option<CountChange>) -> Option<CountChange> {
    use CountChange::*;
    if after.delta(before).is_some() {
        return None;
    }
    let mut loss = None;
    let mut gain = None;
    for (from, to, slot) in [
        (&before.controls, &after.controls, &mut loss),
        (&after.controls, &before.controls, &mut gain),
    ] {
        for (&key, &count) in from {
            match count.saturating_sub(*to.get(&key).unwrap_or(&0)) {
                0 => (),
                1 if slot.is_none() => *slot = Some(key),
                _ => return None,
            }
        }
    }
    match (loss, gain) {
        (Some((role, area)), None) => Some(Fewer(role, area, None)),
        (Some((role, area)), Some((other, here))) if area == here => Some(Fewer(role, area, Some(other))),
        (None, Some((role, area))) if matches!(last, Some(Fewer(r, a, None)) if (r, a) == (role, area)) =>
            Some(Returned(role, area)),
        _ => None,
    }
}

impl Changes {
    fn verify_layout(&mut self, next: Scene, clean: bool, at: Duration) {
        let fact = self.baseline.as_ref().filter(|_| clean && self.clean_baseline)
            .and_then(|before| count_change(before, &next, self.layout.and_then(|r| r.fact)));
        self.verify(next, &[], true, Some(at));
        self.clean_baseline = clean;
        self.layout = Some(LayoutReport { change: self.updates, seconds: at.as_secs(), fact });
        if let Some(fact) = fact {
            self.recent[0].push(' ');
            self.recent[0].push_str(&fact.summary());
        }
    }

    fn verify(&mut self, next: Scene, regions: &[String], history: bool, at: Option<Duration>) {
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
        if !regions.is_empty() {
            if !description.is_empty() {
                description.push(' ');
            }
            description.push_str(&format!("Visual change in {}.", regions.join(", ")));
        }
        if !details.is_empty() {
            if !description.is_empty() {
                description.push(' ');
            }
            description.push_str(&details.join(", "));
            description.push('.');
        }
        if let Some(at) = at {
            let seconds = at.as_secs();
            description.push_str(&format!(
                " Verified {}:{:02} into the watch.",
                seconds / 60, seconds % 60
            ));
        }
        // Retain only the redacted summaries, never the sampled frames.
        self.recent.truncate(if history { 2 } else { 0 });
        self.recent.insert(
            0,
            format!(
                "Change {}. {} Total added {}, removed {}.",
                self.updates, description, self.added, self.removed
            ),
        );
    }

    fn finish(&self, ever_verified: bool, pending_switch: bool) -> Result<Value> {
        if pending_switch || (ever_verified && self.baseline.is_none()) {
            return Ok(json!({"verified":false,"executed":false,
                "answer":"Watch ended before the new area could be verified. No input sent."}));
        }
        ensure!(self.baseline.is_some(), "Could not verify a stable layout.");
        Ok(
            json!({"verified":true,"executed":false,"changes":self.updates,
            "added":self.added,"removed":self.removed,
            "answer":format!("Watch ended. Verified changes: {}. Controls added: {}. Controls removed: {}. No input sent.", self.updates, self.added, self.removed)}),
        )
    }
}

fn state_timeout(goal: scene::Condition) -> Value {
    json!({"verified":false,"executed":false,
        "answer":format!("Time expired. I could not verify this state: {}. No input sent.", goal.description())})
}

impl MonitorMode {
    fn visual_description(self) -> Option<&'static str> {
        match self {
            Self::Visual => Some("Visual changes"),
            Self::FirstChange => Some("First visual change"),
            Self::Quiet => Some("Quiet"),
            _ => None,
        }
    }
}

impl Run<'_> {
    fn publish_scene(
        &mut self,
        verified: Option<&Changes>,
        follow: Option<(usize, u64)>,
        watch_time: Option<(u64, &str, MonitorMode)>,
        offer: Option<(String, bool, bool, bool)>,
    ) {
        self.progress = Some((1, 2));
        let mut event = json!({"req_id":self.id,"completed":1,"total":2,
            "status":"watching","monitor":true,"detail":"Checking the active window locally"});
        if let Some((number, remaining)) = follow {
            event["following"] = json!(true);
            event["windowNumber"] = json!(number);
            event["remainingSeconds"] = json!(remaining);
        }
        if let Some((remaining, region, mode)) = watch_time {
            let visual = mode.visual();
            if let MonitorMode::State(goal) = mode {
                event["watchState"] = json!(goal.description());
            }
            if !region.is_empty() {
                event[if visual {
                    "visualRegion"
                } else {
                    "layoutRegion"
                }] = json!(region);
            }
            if let Some((revision, location_questions, focusable, restore)) = offer {
                if location_questions {
                    event["canLocateChange"] = json!(true);
                    event["focusable"] = json!(focusable);
                    event["canRestoreWindow"] = json!(restore);
                }
                event["areaRevision"] = json!(revision);
                if verified.is_some_and(|c| c.layout.is_some()) {
                    event["watchMode"] = json!("Layout changes");
                }
                if let Some(label) = mode.visual_description().filter(|_| self.typed_console) {
                    event["watchMode"] = json!(label);
                }
            }
            event[if visual { "visual" } else { "layout" }] = json!(true);
            event["remainingSeconds"] = json!(remaining);
        }
        if let Some(changes) = verified {
            if let Some(scene) = &changes.baseline {
                event["overview"] = json!(scene.overview());
                let latest = changes.recent.first().map(String::as_str);
                event["lastChange"] = json!(latest.unwrap_or("No verified changes yet."));
                event["detail"] = json!(latest.unwrap_or("Watching this window locally"));
                if watch_time.is_some() {
                    event["recentChanges"] = if latest.is_some() {
                        json!(changes.recent.join("\n"))
                    } else {
                        event["lastChange"].clone()
                    };
                }
            }
        }
        self.engine.event("plan_progress", event);
    }

    pub(super) async fn monitor_window(
        &mut self,
        minutes: Option<u64>,
        mode: MonitorMode,
        mut region: &str,
        launched: Option<(&str, (u32, u64))>,
    ) -> Result<Value> {
        let following = mode == MonitorMode::Follow;
        let visual = mode.visual();
        let mut state = match mode {
            MonitorMode::State(goal) => Some(goal),
            _ => None,
        };
        let mut detector = visual::Visual::default();
        let quiet = mode == MonitorMode::Quiet;
        let location_questions = mode == MonitorMode::Visual && self.typed_console && launched.is_none();
        let locate_changes = matches!(mode, MonitorMode::Visual | MonitorMode::FirstChange);
        let mut activity = visual::Activity::default();
        let mut pending: Option<(Vec<u8>, Instant, Instant, Vec<visual::Cover>)> = None;
        let mut delays = FIRST_CHANGE_DELAYS.into_iter().cycle();
        let watch_started = Instant::now();
        let deadline = watch_started + Duration::from_secs(minutes.map_or(5, |n| n * 60));
        self.engine.lock.hands_off(self.ticket);
        let mut changes = Changes::default();
        // A short AX retry discards samples and history. Only remember whether
        // there was a verified reading in this scope and whether it showed loading.
        let mut prior_loading = None;
        let mut previous = None;
        let confirmed = self.confirmed_window.as_ref().map(|pin| (pin.pid, pin.id));
        let mut pin = launched.map(|(_, window)| window);
        let mut window_number = 1;
        let mut last_tick = None;
        let mut app = None;
        let mut context = None;
        let mut failures = 0;
        let mut published = false;
        let mut ever_verified = false;
        if visual {
            ensure!(
                self.engine.prefs.read().unwrap().pixels,
                "Enable Include window images for visual monitoring."
            );
            ensure!(
                self.engine.device.permissions().capture,
                "Visual monitoring requires Screen Recording access."
            );
        }
        // A Device only watch cannot outlive that restriction. Check inside
        // blocking jobs too, between the window pin, AX scan and pixel read.
        let visual_access = {
            let prefs = self.engine.prefs.clone();
            let local = prefs.read().unwrap().local_only;
            let device = self.engine.device.clone();
            move || -> Result<()> {
                if !visual { return Ok(()); }
                let grants = device.fresh_permissions();
                let p = prefs.read().unwrap();
                ensure!(p.screen && p.pixels, "Window images disabled.");
                ensure!(!local || (p.local_only && p.validate().is_ok()), "Device only watch settings changed.");
                ensure!(grants.accessibility && grants.monitor && grants.capture, "Visual watch access required.");
                Ok(())
            }
        };
        let steerable = visual
            || (!following
                && minutes.is_some()
                && self.engine.device.supports().platform == "macos");
        let layout_questions = mode == MonitorMode::Pinned && self.typed_console && steerable && launched.is_none();
        // Only a verified focus from the original whole window grants a return.
        let original_whole = location_questions && region.is_empty();
        let mut restore: Option<std::sync::Arc<WindowReturn>> = None;
        let mut previous_clean = false;
        let mut session = steerable.then(|| self.area_session(deadline));
        while Instant::now() < deadline {
            match tokio::time::timeout_at(deadline.into(), self.ready()).await {
                Ok(ready) => ready?,
                Err(_) if state.is_some() => break,
                Err(_) => anyhow::bail!("Watch expired."),
            }
            self.check_drive_mode()?;
            ensure!(
                self.engine.prefs.read().unwrap().screen,
                "Screen access disabled."
            );
            let mut next = session.as_mut().and_then(|s| s.take());
            if let Some(binding) = &restore {
                if !binding.current(self.engine)? {
                    // Leave the watch in its focused area. If an unverified
                    // return already began, discard its provisional readings.
                    if region.is_empty() {
                        next = Some(MonitorChange::Area(binding.area));
                    } else if next.is_none() || matches!(next, Some(MonitorChange::Restore)) {
                        next = None;
                        if let Some(session) = &mut session { session.suspend(); }
                        published = false;
                    }
                    restore = None;
                }
            }
            if let Some(next) = next {
                // Keep the original deadline, window pin and failure budget.
                // No sample or history from the old area or goal can verify the new one.
                match next {
                    MonitorChange::Focus { area, number, settings } => {
                        ensure!(location_questions && region.is_empty() && changes.updates == number
                            && detector.location(number).is_some() && self.engine.local_watch_access(&settings)?
                            && self.engine.lock.live(self.ticket) && Instant::now() < deadline,
                            "This watch changed or ended.");
                        restore = original_whole.then(|| WindowReturn::new(area, settings));
                        region = area;
                    }
                    MonitorChange::Restore => {
                        ensure!(original_whole && !region.is_empty() && restore.is_some(),
                            "No focused area to restore.");
                        region = "";
                        last_tick = None;
                    }
                    MonitorChange::Area(area) => {
                        restore = None;
                        region = area;
                    }
                    MonitorChange::State(goal) => state = Some(goal),
                }
                prior_loading = None;
                pending = None;
                detector = visual::Visual::default();
                activity = visual::Activity::default();
                previous = None;
                changes = Changes::default();
                published = false;
            }
            if state.is_some() {
                ensure!(
                    self.engine.device.permissions().accessibility,
                    "Check Accessibility in Desktop setup."
                );
            }
            let start = Instant::now();
            let device = self.engine.device.clone();
            // Check the pin before every read, including retries. Never use a screenshot
            // to fill in an unavailable Accessibility tree on Mac.
            let check = visual_access.clone();
            let (front, read) = tokio::task::spawn_blocking(move || -> Result<_> {
                let active = || {
                    check()?;
                    let front = device
                        .observe_front_window()
                        .filter(|&(pid, id)| pid != 0 && id != 0)
                        .context("Cannot verify the active window.")?;
                    check()?;
                    Ok::<_, anyhow::Error>(front)
                };
                let switched = |from: (u32, u64), to: (u32, u64)| -> Result<bool> {
                    ensure!(following || from == to, "Focus changed. Watch stopped.");
                    ensure!(from.0 == to.0, "App changed. Watch stopped.");
                    Ok(from != to)
                };
                let front = active()?;
                ensure!(
                    confirmed.is_none_or(|pin| pin == front),
                    "{}",
                    crate::platform::WINDOW_CHANGED
                );
                if switched(pin.unwrap_or(front), front)? {
                    return Ok((front, None));
                }
                let read = if locate_changes {
                    device.observe_visual_monitor(front)
                } else {
                    device.observe_monitor(front)
                };
                device.release_capture();
                check()?;
                let read = read.and_then(|frame| {
                    ensure!(
                        (frame.window.pid, frame.window.id) == front,
                        "Focus changed. Watch stopped."
                    );
                    device.check_dialog(&frame.window)?;
                    Ok(frame)
                });
                // Even an error can be the result of a switch during the scan.
                // Discard this sample only when a same-process handoff is confirmed.
                if following || state.is_some() || read.is_ok() {
                    let after = active()?;
                    if switched(front, after)? {
                        return Ok((after, None));
                    }
                }
                Ok((front, Some(read)))
            })
            .await??;
            pin = Some(front);
            self.check_drive_mode()?;
            ensure!(self.engine.lock.live(self.ticket), "Stopped");
            if Instant::now() >= deadline {
                break;
            }
            ensure!(
                self.engine.prefs.read().unwrap().screen,
                "Screen access disabled."
            );
            if state.is_some() {
                ensure!(
                    self.engine.device.permissions().accessibility,
                    "Check Accessibility in Desktop setup."
                );
            }
            let remaining = deadline.saturating_duration_since(Instant::now()).as_secs() + 1;
            let Some(read) = read else {
                window_number += 1;
                previous = None;
                context = None;
                changes = Changes::default();
                published = false;
                self.publish_scene(None, Some((window_number, remaining)), None, None);
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            let follow = following.then_some((window_number, remaining));
            let current_mode = state.map_or(mode, MonitorMode::State);
            let watch_time = (!following).then_some((remaining, region, current_mode));
            let tick = last_tick != Some(remaining);
            let mut frame = match read {
                Err(e) if !quiet && failures < 2 && e.to_string() == crate::platform::AX_UNAVAILABLE => {
                    if let Some(area) = session.as_mut() {
                        area.suspend();
                    }
                    failures += 1;
                    if state.is_some() {
                        changes = Changes::default();
                    } else if layout_questions {
                        // Same scope. Keep numbered history, but never infer a fact across a gap.
                        changes.layout = Some(LayoutReport::default());
                        changes.clean_baseline = false;
                    }
                    pending = None;
                    detector = visual::Visual::default();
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
            // Indexing drops partially visible controls centered outside the
            // window. Keep only fixed roles and geometry until the sample is
            // verified. A rejected read or a pending-sample reset drops both.
            let covers = if locate_changes {
                visual::covers(&frame, region)
            } else {
                Vec::new()
            };
            // Veto a whole observation if any cover is untrusted, even outside the chosen area.
            let clean = layout_questions && visual::clear_layout(&frame)
                && !self.engine.secrets().redactor.secret(&frame.all_text());
            frame.index()?;
            let frame = self.engine.check_observation(frame, start)?;
            let f = self.check_agent_frame(frame)?;
            ensure!(
                (f.window.pid, f.window.id) == front
                    && launched.is_none_or(|(app, _)| navigation::same_app(app, &f.window.app))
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
            if following {
                ensure!(
                    !f.window.app.trim().is_empty()
                        && app.get_or_insert_with(|| f.window.app.clone()) == &f.window.app,
                    "App changed. Watch stopped."
                );
            }
            if minutes.is_some() && self.engine.device.supports().platform == "macos" {
                verify_web_area(&f)?;
            }
            let key = (&f.window, &f.document, &f.x_page.url, &f.source);
            let first_window = context.is_none();
            let original = context.get_or_insert_with(|| {
                (
                    f.window.clone(),
                    f.document,
                    f.x_page.url.clone(),
                    f.source.clone(),
                    f.page_digest.clone(),
                )
            });
            // Rebuild the layout after a move or resize. Document, URL and
            // title changes still end the watch at the existing privacy boundary.
            if following && original.0.bounds != f.window.bounds {
                original.0.bounds = f.window.bounds;
                previous = None;
                changes = Changes::default();
            }
            ensure!(
                key == (&original.0, &original.1, &original.2, &original.3)
                    && original.4 == f.page_digest,
                "Window changed during inspection."
            );
            if state.is_some() {
                let secrets = self.engine.secrets();
                ensure!(
                    !secrets.redactor.secret(&f.all_text())
                        && !f.scene_signals.iter().any(|t| {
                            t.protected || secrets.redactor.secret(&t.label) || secrets.redactor.secret(&t.context)
                        }),
                    "Sensitive window excluded."
                );
            }
            if visual {
                ensure!(
                    !self.engine.secrets().redactor.secret(&f.all_text()),
                    "Sensitive window excluded."
                );
                ensure!(
                    self.engine.prefs.read().unwrap().pixels,
                    "Window images disabled."
                );
            }
            // Verify safety across the whole window above. Compare only the
            // selected layout so unrelated activity cannot reset its baseline.
            let scene = Scene::read(&f, region);
            drop(f);
            ensure!(!scene.dialog(), "Close the dialog or sheet and try again.");
            self.check_drive_mode()?;
            ensure!(self.engine.lock.live(self.ticket), "Stopped");
            if Instant::now() >= deadline {
                break;
            }
            visual_access()?;
            if let Some(binding) = &restore {
                if !binding.current(self.engine)? {
                    pending = None;
                    previous = None;
                    continue;
                }
            }
            if previous.as_ref() == Some(&scene) && previous_clean == clean {
                if layout_questions && !clean {
                    changes.layout = Some(LayoutReport::default());
                    changes.clean_baseline = false;
                } else if layout_questions && changes.baseline.as_ref() == Some(&scene) {
                    // Two clean reads re-establish an unchanged baseline after a retry.
                    changes.clean_baseline = true;
                }
                failures = 0;
                if minutes.is_none() {
                    let mut answer = scene.overview();
                    if !region.is_empty() {
                        answer = format!("In the {region}: {answer}");
                    }
                    return Ok(json!({"answer":answer,"verified":true,"executed":false}));
                }
                if let Some(goal) = state {
                    if goal.matches(&scene, prior_loading) {
                        if session.as_mut().is_some_and(|s| !s.suspend()) {
                            continue;
                        }
                        ensure!(self.engine.lock.live(self.ticket), "Stopped");
                        if Instant::now() >= deadline {
                            break;
                        }
                        let timing = if prior_loading.is_none() {
                            "Already visible on the first verified reading"
                        } else {
                            "Observed on a later verified reading"
                        };
                        let area = if region.is_empty() { "whole window" } else { region };
                        self.report(2, 2, "running", "Screen state verified");
                        return Ok(json!({"verified":true,"executed":false,
                            "answer":format!("{timing} ({area}): {}. No input sent.", goal.description())}));
                    }
                    prior_loading = Some(scene.loading);
                }
                // Consume pixels only after the next safe read confirms the same
                // window, document and layout. No pixels enter a frame or event.
                let mut regions = Vec::new();
                if quiet {
                    ensure!(self.engine.device.permissions().capture, "Screen Recording unavailable.");
                    if let Some((sample, _, at, _)) = pending.take() {
                        if let Some((area, seconds)) = activity.observe(sample, at, Instant::now(), region)? {
                            if session.as_mut().is_some_and(|s| !s.suspend()) {
                                continue;
                            }
                            ensure!(self.engine.lock.live(self.ticket), "Stopped");
                            ensure!(Instant::now() < deadline, "Watch expired.");
                            self.report(2, 2, "running", "Quiet interval observed");
                            return Ok(json!({"verified":true,"executed":false,"quietSeconds":seconds,
                                "answer":format!("Last sampled pixel movement in the {area}. No movement detected for {seconds} seconds.")}));
                        }
                        regions.extend(activity.last_movement().filter(|&a| region.is_empty() || a == region).map(String::from));
                    }
                } else if let Some((sample, started, at, prior)) = pending.take() {
                    let changed = if mode == MonitorMode::Visual && self.typed_console
                        && session.is_some() && changes.baseline.is_some()
                    {
                        detector.observe_report(sample, changes.updates + 1, region)?
                    } else {
                        detector.observe(sample, mode == MonitorMode::FirstChange)?
                    };
                    // Apply this read's change after the detector clears marks
                    // for areas relearned on the preceding observation.
                    if prior != covers {
                        detector.geometry_changed();
                    }
                    if location_questions {
                        if let Some(session) = &session {
                            // Answer only from a capture begun after the request and
                            // checked against a subsequent safe, unchanged AX read.
                            if session.answer_location(started, |n| {
                                if !changed.is_empty() || n != changes.updates || changes.baseline.as_ref() != Some(&scene) {
                                    return (None, None);
                                }
                                (detector.location(n), detector.focus_area(n, original.0.bounds, &covers))
                            }) {
                                // Apply before any later sample or publication can change this binding.
                                continue;
                            }
                            if let [area] = changed.as_slice() {
                                if (region.is_empty() || region == *area) && changes.baseline.as_ref() == Some(&scene) {
                                    detector.locate(original.0.bounds, &covers, area, changes.updates + 1, at);
                                }
                            }
                        }
                    }
                    for area in changed {
                        if region.is_empty() || region == area {
                            let suffix = visual::attribute(original.0.bounds, detector.changed_points(area), &prior, &covers);
                            let mut description = format!("{area}{}", suffix.unwrap_or_default());
                            if let Some(number) = detector.returned_before(area) {
                                description.push_str(&format!(", matching its appearance before change {number}"));
                            }
                            regions.push(description);
                        }
                    }
                }

                // Do not commit the restored layout (including for finish at expiry)
                // or offer its revision until pixels can detect a subsequent change.
                let warming = region.is_empty() && restore.is_some() && !detector.has_baseline();
                let updated = changes.baseline.as_ref() != Some(&scene) || !regions.is_empty();
                if !warming && updated {
                    let first = matches!(mode, MonitorMode::FirstChange | MonitorMode::FirstLayout);
                    if quiet {
                        changes.baseline = Some(scene.clone());
                        if let Some(area) = regions.first() {
                            changes.recent.truncate(2);
                            changes.recent.insert(0, format!("Movement in the {area}."));
                        }
                    } else if layout_questions {
                        changes.verify_layout(scene.clone(), clean, watch_started.elapsed());
                    } else {
                        changes.verify(
                            scene.clone(),
                            &regions,
                            !following,
                            (!first).then(|| watch_started.elapsed()),
                        );
                    }
                    if first && changes.updates > 0 {
                        if session.as_mut().is_some_and(|s| !s.suspend()) {
                            continue;
                        }
                        ensure!(self.engine.lock.live(self.ticket), "Stopped");
                        self.report(2, 2, "running", "First change verified");
                        return Ok(json!({"verified":true,"executed":false,"changes":1,
                            "added":changes.added,"removed":changes.removed,
                            "answer":format!("{} Watch ended. No input sent.", changes.recent[0])}));
                    }
                }
                if !warming && (!published || tick || updated) {
                    visual_access()?;
                    if region.is_empty() {
                        if let Some(binding) = &restore {
                            if !binding.current(self.engine)? {
                                pending = None;
                                previous = None;
                                continue;
                            }
                            if Instant::now() >= deadline {
                                break;
                            }
                        }
                        restore = None;
                    }
                    let visual_mode = mode.visual_description().filter(|_| self.typed_console);
                    let revision = session.as_ref().and_then(|s| s.offer(
                        &self.id, region, state, visual_mode, changes.layout, location_questions.then_some(changes.updates),
                        restore.as_ref(),
                    ));
                    if !steerable || revision.is_some() {
                        let focusable = location_questions && region.is_empty()
                            && detector.focus_area(changes.updates, original.0.bounds, &covers).is_some();
                        self.publish_scene(Some(&changes), follow, watch_time, revision.map(|r| (r, location_questions, focusable, restore.is_some())));
                    }
                    last_tick = Some(remaining);
                    published = true;
                    ever_verified = true;
                }
            } else {
                // A changed layout gets its own AX report. Start visual comparison
                // from that layout so the same change is not counted twice.
                if let Some(area) = session.as_mut() {
                    if !area.suspend() && state.is_some() {
                        continue;
                    }
                    detector = visual::Visual::default();
                    if quiet {
                        if let Some((discarded, _, at, _)) = pending.take() {
                            activity.relayout(discarded, at, Instant::now())?;
                        }
                        changes.baseline = None;
                    }
                }
                // Do not announce a wider scope while the return is provisional.
                if minutes.is_some() && !(region.is_empty() && restore.is_some())
                    && (published || previous.is_none() || tick) {
                    visual_access()?;
                    self.publish_scene(None, follow, watch_time, None);
                    last_tick = Some(remaining);
                    published = false;
                }
            }
            // Keep the countdown alive without advertising a provisional scope or revision.
            if region.is_empty() && restore.is_some() && tick {
                visual_access()?;
                ensure!(self.engine.lock.live(self.ticket), "Stopped");
                if Instant::now() >= deadline {
                    break;
                }
                self.engine.event(
                    "plan_progress",
                    json!({
                        "req_id":self.id,"completed":1,"total":2,"status":"watching",
                        "monitor":true,"visual":true,"restorePending":true,
                        "remainingSeconds":remaining,"detail":"Waiting for a stable view."
                    }),
                );
                last_tick = Some(remaining);
            }
            if visual {
                let check = visual_access.clone();
                let device = self.engine.device.clone();
                let window = original.0.clone();
                let lock = self.engine.lock.clone();
                let ticket = self.ticket;
                let sample = tokio::task::spawn_blocking(move || {
                    ensure!(
                        lock.live(ticket) && Instant::now() < deadline,
                        "Watch ended."
                    );
                    check()?;
                    // Return command-bar focus once. Never reclaim it during a watch.
                    if first_window {
                        device.focus(&window)?;
                        check()?;
                        ensure!(
                            lock.live(ticket) && Instant::now() < deadline,
                            "Watch ended."
                        );
                    }
                    let started = Instant::now();
                    let pixels = device.visual_sample(&window)?;
                    let at = Instant::now();
                    ensure!(!quiet || at - started <= Duration::from_millis(750), "Visual capture delayed.");
                    Ok::<_, anyhow::Error>((pixels, started, at))
                })
                .await?;
                // A sample queued at expiry cannot be verified by a later read.
                if Instant::now() >= deadline {
                    break;
                }
                let (pixels, started, at) = sample?;
                visual_access()?;
                pending = Some((pixels, started, at, covers));
                self.check_drive_mode()?;
                ensure!(self.engine.lock.live(self.ticket), "Stopped");
            }
            previous_clean = clean;
            previous = Some(scene);
            let delay = if quiet || mode == MonitorMode::FirstChange {
                delays.next().unwrap()
            } else if minutes.is_some() {
                400
            } else {
                100
            };
            tokio::time::sleep(
                Duration::from_millis(delay)
                    .min(deadline.saturating_duration_since(Instant::now())),
            )
            .await;
        }
        self.check_drive_mode()?;
        ensure!(self.engine.lock.live(self.ticket), "Stopped");
        let result = if quiet {
            json!({"verified":false,"executed":false,"answer":"Time expired before I could verify movement followed by quiet."})
        } else if let Some(goal) = state {
            if session.as_mut().and_then(|s| s.take()).is_some() {
                json!({"verified":false,"executed":false,
                    "answer":"Time expired before I could verify the updated watch. No input sent."})
            } else {
                state_timeout(goal)
            }
        } else if following {
            ensure!(ever_verified, "Could not verify a stable layout.");
            json!({"verified":true,"executed":false,"answer":"Finished following windows in this app. No input sent."})
        } else {
            // A switch can arrive during the last sample or sleep. The deadline
            // has passed, so the queue cannot accept another change after this.
            let pending_switch = session.as_mut().and_then(|s| s.take()).is_some();
            let pending_restore = region.is_empty() && restore.is_some();
            changes.finish(ever_verified, pending_switch || pending_restore)?
        };
        self.report(2, 2, "running", "Watch ended");
        Ok(result)
    }
}

#[cfg(all(target_os = "macos", feature = "desktop"))]
pub(crate) fn layout_self_check() -> bool {
    let mut changes = Changes::default();
    let marker = "FixtureCaption";
    for role in ["AXButton", "AXLink"] {
        let mut frame = Frame { source: "Accessibility".into(), ..Frame::default() };
        frame.window.bounds = Rect { x: 0., y: 0., w: 400., h: 300. };
        frame.targets.push(Target {
            role: role.into(), label: marker.into(),
            rect: Rect { x: 310., y: 20., w: 60., h: 30. },
            ..Default::default()
        });
        changes.verify_layout(Scene::read(&frame, ""), visual::clear_layout(&frame), Duration::ZERO);
    }
    let Some(report) = changes.layout else { return false };
    changes.updates == 1 && ["what disappeared", "what was replaced"].iter().all(|question| {
        report.answer(question).is_ok_and(|answer| {
            answer.contains("One fewer button and one more link in the top right.") && !answer.contains(marker)
        })
    }) && report.answer("what came back").is_ok_and(|s| s.starts_with("No matching") && !s.contains(marker))
        && report.answer("unknown").is_err()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "compiles the offscreen AppKit fixture"]
    fn appkit_layout_count_fixture() {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("layout");
        assert!(Command::new("/usr/bin/clang")
            .args(["-fobjc-arc", "-framework", "Cocoa", "-DHOVER_TEST_LAYOUT", "../scripts/fixture-window.m", "-o"])
            .arg(&bin).status().unwrap().success());
        let output = Command::new(bin).output().unwrap();
        assert!(output.status.success());
        let mut changes = Changes::default();
        for line in std::str::from_utf8(&output.stdout).unwrap().lines() {
            let mut fields = line.split_whitespace();
            let role = fields.next().unwrap().into();
            let mut number = || fields.next().unwrap().parse().unwrap();
            let rect = Rect { x: number(), y: number(), w: number(), h: number() };
            let mut frame = Frame { source: "Accessibility".into(), ..Frame::default() };
            frame.window.bounds = Rect { x: 0., y: 0., w: 400., h: 300. };
            frame.targets.push(Target { role, rect, ..Default::default() });
            changes.verify_layout(Scene::read(&frame, ""), visual::clear_layout(&frame), Duration::ZERO);
        }
        assert_eq!(changes.updates, 1);
        assert!(changes.recent[0].contains("One fewer button and one more link in the top right."));
    }

    #[test]
    fn phase186_counts_are_isolated_label_free_and_only_the_latest_update() {
        let empty = Scene::read(&Frame::default(), "");
        let mut button = empty.clone();
        button.controls.insert(("button", "top right"), 1);
        let mut link = empty.clone();
        link.controls.insert(("link", "top right"), 1);
        let mut changes = Changes::default();
        let at = Duration::from_secs(80);
        changes.verify_layout(button.clone(), true, at);
        changes.verify_layout(empty.clone(), true, at);
        assert!(changes.recent[0].contains("One fewer button in the top right."));
        changes.verify_layout(button.clone(), true, at);
        assert!(changes.recent[0].contains("returned to its previous level"));
        changes.verify_layout(link.clone(), true, at);
        assert!(changes.recent[0].contains("One fewer button and one more link"));
        changes.verify_layout(button.clone(), false, at);
        assert!(changes.layout.unwrap().fact.is_none());
        changes.verify_layout(empty.clone(), true, at);
        assert!(changes.layout.unwrap().fact.is_none());
        assert_eq!(changes.recent.len(), 3);
        assert!(Changes::default().layout.is_none());

        let mut elsewhere = empty.clone();
        elsewhere.controls.insert(("link", "bottom left"), 1);
        let mut loading = empty.clone();
        loading.loading = true;
        let mut two = button.clone();
        two.controls.insert(("button", "top right"), 2);
        for (before, after) in [
            (&button, &button), (&button, &elsewhere), (&button, &loading), (&two, &empty), (&empty, &button),
        ] {
            assert!(count_change(before, after, None).is_none());
        }
    }

    #[test]
    fn phase186_protected_or_editable_covers_veto_a_count() {
        let mut f = Frame { source: "Accessibility".into(), ..Frame::default() };
        f.window.bounds = Rect { x: 0., y: 0., w: 100., h: 100. };
        f.targets.push(Target { role: "AXButton".into(), rect: f.window.bounds, ..Default::default() });
        assert!(visual::clear_layout(&f));
        f.targets[0].protected = true;
        assert!(!visual::clear_layout(&f));
        f.targets[0].protected = false;
        f.targets[0].editable = true;
        assert!(!visual::clear_layout(&f));
    }

    #[test]
    fn phase179_verified_times_stay_with_each_change() {
        let scene = Scene::read(&Frame::default(), "");
        let mut changes = Changes::default();
        changes.verify(scene.clone(), &[], true, None);
        for (ms, time) in [(0, "0:00"), (80000, "1:20"), (80999, "1:20")] {
            changes.verify(scene.clone(), &["top left".into()], true, Some(Duration::from_millis(ms)));
            assert_eq!(changes.recent[0], format!(
                "Change {}. Visual change in top left. Verified {time} into the watch. Total added 0, removed 0.",
                changes.updates
            ));
        }
        let previous = changes.recent.clone();
        let area = "top left, matching its appearance before change 1";
        changes.verify(scene, &[area.into()], true, Some(Duration::from_secs(125)));
        assert_eq!(changes.recent[0], "Change 4. Visual change in top left, matching its appearance before change 1. Verified 2:05 into the watch. Total added 0, removed 0.");
        assert_eq!(changes.recent[1..], previous[..2]);
    }

    #[test]
    fn phase179_new_scope_restarts_numbering_with_watch_elapsed_time() {
        let scene = Scene::read(&Frame::default(), "");
        for history in [true, false] {
            let mut changes = Changes::default();
            changes.verify(scene.clone(), &[], history, Some(Duration::from_secs(120)));
            assert!(changes.recent.is_empty());
            changes.verify(scene.clone(), &["left".into()], history, Some(Duration::from_secs(125)));
            assert_eq!(changes.recent[0], "Change 1. Visual change in left. Verified 2:05 into the watch. Total added 0, removed 0.");
        }
    }

    #[test]
    fn phase142_timeout_never_reports_a_verified_state() {
        let result = state_timeout(scene::Condition::LoadingStopped);
        assert_eq!(result["verified"], false);
        assert_eq!(result["executed"], false);
        assert!(result["answer"].as_str().unwrap().contains("could not verify"));
    }

    #[test]
    fn phase60_timeout_after_area_switch_never_claims_a_verified_result() {
        let changes = Changes::default();
        assert!(changes.finish(false, false).is_err());
        let ended = changes.finish(true, false).unwrap();
        assert_eq!(ended["verified"], false);
        assert!(ended["changes"].is_null());
        assert!(ended["answer"].as_str().unwrap().contains("new area"));

        let old = Changes {
            baseline: Some(Scene::read(&Frame::default(), "")),
            updates: 4,
            ..Default::default()
        };
        assert_eq!(old.finish(true, false).unwrap()["changes"], 4);
        assert_eq!(old.finish(true, true).unwrap(), ended);
    }

    #[test]
    fn phase123_no_half_cycle_contains_all_eight_samples() {
        // For any starting phase, a blink can appear steady only if all
        // sample times fit in one half-cycle. Check the largest circular gap.
        for half in [290, 500, 610] {
            for cost in 0..=600 {
                for start in 0..FIRST_CHANGE_DELAYS.len() {
                    let mut times = [0; 8];
                    for (i, delay) in FIRST_CHANGE_DELAYS
                        .iter()
                        .cycle()
                        .skip(start)
                        .take(7)
                        .enumerate()
                    {
                        times[i + 1] = (times[i] + cost + delay) % (half * 2);
                    }
                    times.sort_unstable();
                    assert!(
                        times[7] > half && times.windows(2).all(|t| t[1] - t[0] < half),
                        "blink {half}, delay {cost}, offset {start}"
                    );
                }
            }
        }
    }

    #[test]
    fn phase123_first_change_avoids_sampling_in_sync_with_a_blink() {
        for half in [290, 500, 610] {
            for reads in [
                &[80, 180, 100, 220, 130, 280, 120][..],
                &[100],
                &[230],
                &[350],
                &[600],
            ] {
                let mut detector = visual::Visual::default();
                let mut elapsed = 0;
                let mut found = false;
                for (i, delay) in FIRST_CHANGE_DELAYS
                    .into_iter()
                    .cycle()
                    .take(100)
                    .enumerate()
                {
                    let mut sample = vec![0; 96 * 96 * 3];
                    if i >= 2 && elapsed % (half * 2) < half {
                        sample[..96].fill(255);
                    }
                    if elapsed >= 30000 {
                        sample[192..288].fill(180);
                    }
                    let changes = detector.observe(sample, true).unwrap();
                    if !changes.is_empty() {
                        assert_eq!(changes, ["top right"], "{half} ms blink at {elapsed}");
                        found = true;
                        break;
                    }
                    elapsed += reads[i % reads.len()] + delay;
                }
                assert!(found, "missed stable update with {half} ms blink");
            }
        }
    }
}
