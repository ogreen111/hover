// Steering is available only between reads of an active control watch.
// A replacement carries the same kind of target and an optional area, never an executable task.
use super::*;
use explicit::spatial::Condition;

pub(super) struct Replacement {
    pub label: Option<String>,
    pub alternative: Option<String>,
    pub area: Option<String>,
    pub keep_steps: bool,
    pub skip: bool,
}

pub(super) struct PendingWatch {
    ticket: u64,
    id: String,
    accepts_area: bool,
    region: String,
    text: bool,
    pair: bool,
    deadline: Instant,
    guide: Option<(usize, usize)>,
    paused: bool,
    resumed: bool,
    later: Vec<String>,
    replacement: Option<Replacement>,
}

impl PendingWatch {
    fn seconds_left(&self) -> u64 {
        self.deadline
            .saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000_000) as u64
    }
}

impl Runtime {
    pub(crate) fn watch_area(area: &str) -> Option<&'static str> {
        let area = area.replace('-', " ");
        if area == "whole window" {
            return Some("");
        }
        explicit::REGIONS.iter().flatten().copied().find(|&r| r == area)
    }

    pub(crate) fn correction_area(area: &str) -> Option<(&'static str, Option<usize>)> {
        let Some((region, step)) = area.split_once(" for step ") else {
            return Some((Self::watch_area(area)?, None));
        };
        Some((Self::watch_area(region)?, Some(Self::step_number(step)?)))
    }

    fn step_number(step: &str) -> Option<usize> {
        Some(match step {
            "one" | "1" => 1,
            "two" | "2" => 2,
            "three" | "3" => 3,
            "four" | "4" => 4,
            "five" | "5" => 5,
            _ => return None,
        })
    }

    fn numbered_target(watch: &str) -> Option<(&str, usize)> {
        let (target, number) = watch.rsplit_once(" for step ")?;
        Some((target, Self::step_number(number)?))
    }

    pub(crate) fn voice_watch_time(&self, ticket: u64) -> Result<Value> {
        self.voice_watch_status(ticket, false)
    }

    pub(crate) fn voice_watch_status(&self, ticket: u64, scope: bool) -> Result<Value> {
        let pending = self.pending_watch.lock().unwrap();
        let watch = pending
            .as_ref()
            .filter(|w| w.ticket == ticket && self.lock.live(ticket))
            .context("Watch unavailable.")?;
        let seconds = watch.seconds_left();
        ensure!(seconds > 0, "Watch expired.");
        let unit = if seconds == 1 { "second" } else { "seconds" };
        let time = format!("{seconds} {unit} left.");
        let answer = if watch.paused {
            format!("Guide paused. {time}")
        } else if scope {
            ensure!(!watch.text && watch.replacement.is_none(), "Watch unavailable.");
            let area = if watch.region.is_empty() {
                "whole window"
            } else {
                Self::watch_area(&watch.region).context("Watch unavailable.")?
            };
            let kind = if watch.pair { "either of two controls" } else { "a control" };
            let step = watch.guide.map_or_else(String::new, |(step, count)| format!("Step {step} of {count}. "));
            format!("{step}Watching for {kind} in the {area}. {time}")
        } else {
            time
        };
        Ok(json!({"remainingSeconds":seconds,"answer":answer}))
    }

    pub fn steer_watch(&self, id: &str, goal: &str) -> Result<bool> {
        self.queue_watch_change(goal, |watch| watch.id == id)
    }

    pub(super) fn queue_watch_change(
        &self,
        goal: &str,
        matches: impl FnOnce(&PendingWatch) -> bool,
    ) -> Result<bool> {
        let request = crate::utterance::core(goal).to_lowercase();
        if matches!(request.as_str(), "pause the guide" | "resume the guide") {
            let mut slot = self.pending_watch.lock().unwrap();
            let pending = slot.as_mut().context("No guide is active.")?;
            let pause = request == "pause the guide";
            ensure!(matches(pending) && self.lock.live(pending.ticket)
                && Instant::now() < pending.deadline && pending.guide.is_some()
                && !pending.text && !pending.pair && pending.replacement.is_none()
                && pending.paused != pause, "That guide change is unavailable.");
            pending.paused = pause;
            pending.resumed = !pause;
            return Ok(false);
        }
        if let Some(number) = request.strip_prefix("skip step ") {
            let step = Self::step_number(number).context("Name one guide step.")?;
            return self.update_watch(matches, |pending| {
                ensure!(!pending.text && !pending.pair
                    && pending.guide.is_some_and(|(current, count)| current == step && current < count),
                    "Only the current control step with a later step can be skipped.");
                Ok(Replacement { label: None, alternative: None, area: None, keep_steps: true, skip: true })
            });
        }
        let watch = request
            .strip_suffix(" instead")
            .context("End the correction with instead.")?;
        if let Some(area) = watch.strip_prefix("watch the ") {
            let (region, step) = Self::correction_area(area).context("Choose one watch area.")?;
            return self.update_watch(matches, |pending| {
                ensure!(pending.accepts_area, "Start a timed or scoped watch to change areas.");
                if let Some(step) = step {
                    ensure!(pending.guide.is_some_and(|(current, _)| current == step), "That guide step is not active.");
                }
                Ok(Replacement { label: None, alternative: None, area: Some(region.to_owned()), skip: false, keep_steps: step.is_some() })
            });
        }
        watch
            .strip_prefix("watch for ")
            .context("Name one replacement control.")?;
        // Only an OCR watch treats the suffix as literal text. Native controls
        // can also start with “Text”, as in “Text Size button”.
        let (watch, step) = Self::numbered_target(watch)
            .filter(|_| !self.pending_watch.lock().unwrap().as_ref().is_some_and(|w| w.text))
            .map_or((watch, None), |(target, step)| (target, Some(step)));
        let whole = watch.strip_suffix(" in the whole window");
        let core = whole.unwrap_or(watch);
        let pair = core.contains(" or the ");
        let guide = match explicit::spatial::plan(core) {
            Some(tasks::Task::Guide(guide)) if !pair => guide,
            _ => {
                let raw = core
                    .strip_prefix("watch for the ")
                    .context("Name a watch target.")?;
                // A control label can contain “in the”. Only a trailing area scopes a pair.
                let split = if pair && !raw.starts_with("text ") {
                    raw.rsplit_once(" in the ").filter(|(_, area)| {
                        let area = area.replace('-', " ");
                        explicit::REGIONS.iter().flatten().any(|&r| r == area)
                    })
                } else {
                    raw.split_once(" in the ")
                };
                let (names, scope) = split.map_or((raw, ""), |(name, _)| (name, &raw[name.len()..]));
                ensure!(
                    !names
                        .split_whitespace()
                        .any(|w| matches!(w, "instead" | "appears"))
                        && !scope.contains(" for ")
                        && !goal.contains(char::is_control),
                    "Use the same kind of watch and one optional area."
                );
                let request = format!("watch this window until the {names} appears{scope}");
                let Some(tasks::Task::Guide(guide)) = explicit::spatial::plan(&request) else {
                    anyhow::bail!("Name a phrase or a matching pair of phrases or controls.");
                };
                ensure!(
                    guide.alternative.is_some() == pair && (guide.visual || pair),
                    "Name a phrase or a matching pair of phrases or controls."
                );
                guide
            }
        };
        let text = guide.visual;
        ensure!(
            whole.is_none() || guide.region.is_empty(),
            "Choose one area or the whole window."
        );
        let label = guide.label.context("Name one replacement control.")?;
        ensure!(
            !self.secrets().redactor.secret(&label)
                && !guide
                    .alternative
                    .as_ref()
                    .is_some_and(|other| self.secrets().redactor.secret(other)),
            "Use one safe control name."
        );
        self.update_watch(matches, |pending| {
            ensure!(
                pending.text == text && pending.pair == pair,
                "Keep the same kind of watch."
            );
            ensure!(
                pending.accepts_area || whole.is_none(),
                "Already watching the whole window. Leave out the area to change controls."
            );
            ensure!(
                pending.accepts_area || guide.region.is_empty(),
                "Start a new watch with an area before changing areas."
            );
            let area = (whole.is_some() || !guide.region.is_empty()).then_some(guide.region);
            if let Some(step) = step {
                ensure!(!text && !pair && pending.guide.is_some_and(|(current, _)| current == step),
                    "Name one control for the active guide step.");
                ensure!(!pending.later.contains(&label), "That control is already a later step.");
            }
            Ok(Replacement { label: Some(label), alternative: guide.alternative, area, skip: false, keep_steps: step.is_some() })
        })
    }

    fn update_watch(
        &self,
        matches: impl FnOnce(&PendingWatch) -> bool,
        change: impl FnOnce(&PendingWatch) -> Result<Replacement>,
    ) -> Result<bool> {
        let mut slot = self.pending_watch.lock().unwrap();
        let pending = slot
            .as_mut()
            .context("No watch is waiting for a control.")?;
        ensure!(
            matches(pending) && self.lock.live(pending.ticket) && Instant::now() < pending.deadline,
            "This watch ended."
        );
        ensure!(
            pending.replacement.is_none() && !pending.paused,
            "A change is already pending or the guide is paused."
        );
        let replacement = change(pending)?;
        let drops_steps = !replacement.keep_steps && pending.guide.is_some_and(|(step, count)| step < count);
        pending.replacement = Some(replacement);
        Ok(drops_steps)
    }

    pub(crate) fn voice_watch_ticket(&self, chat: &Mutex<Chat>) -> Option<u64> {
        let ticket = chat.lock().unwrap().watch_ticket?;
        self.pending_watch
            .lock()
            .unwrap()
            .as_ref()
            .filter(|w| w.ticket == ticket && self.lock.live(ticket))
            .map(|w| w.ticket)
    }

    pub(crate) fn voice_watch_change(&self, chat: &Mutex<Chat>, goal: &str) -> Result<Value> {
        self.change_voice_watch_at(self.voice_watch_ticket(chat), goal)
    }

    pub(crate) fn change_voice_watch_at(&self, ticket: Option<u64>, goal: &str) -> Result<Value> {
        let mut text_watch = false;
        if self.queue_watch_change(goal, |watch| {
            text_watch = watch.text;
            ticket == Some(watch.ticket)
        })? {
            return Ok(json!({"answer":"Correction requested. This replaces the remaining steps and keeps the deadline."}));
        }
        let request = crate::utterance::core(goal).to_lowercase();
        if request == "pause the guide" {
            return Ok(json!({"answer":"Guide pause requested. The timer keeps running."}));
        }
        if request == "resume the guide" {
            return Ok(json!({"answer":"Resume requested. I will check the same window again."}));
        }
        if request.starts_with("skip step ") {
            return Ok(json!({"answer":"Requested a skip. The deadline stays the same. Nothing clicked."}));
        }
        if request.starts_with("watch the ") {
            return Ok(json!({"answer":"Requested a new watch area. The targets and deadline stay the same."}));
        }
        if !text_watch && request.strip_suffix(" instead").and_then(Self::numbered_target).is_some() {
            return Ok(json!({"answer":"Requested a new control. Later steps and the deadline stay the same."}));
        }
        Ok(json!({"answer":"Requested a new watch target. No input sent."}))
    }

    pub(super) fn take_watch(&self, ticket: u64) -> Option<Replacement> {
        let mut slot = self.pending_watch.lock().unwrap();
        if slot.as_ref().is_some_and(|w| w.ticket == ticket) {
            return slot.take()?.replacement;
        }
        None
    }
}

impl Run<'_> {
    // Check before reading, and atomically close the steering slot after a read.
    // Never use samples from opposite sides of a pause as one verification.
    pub(super) async fn guide_checkpoint(&self, consume: bool) -> Result<Option<(Option<Replacement>, bool)>> {
        let mut announced = false;
        loop {
            {
                let mut slot = self.engine.pending_watch.lock().unwrap();
                let Some(watch) = slot.as_mut().filter(|w| w.ticket == self.ticket) else {
                    return Ok(Some((None, false)));
                };
                ensure!(self.engine.lock.live(self.ticket), "Stopped");
                if Instant::now() >= watch.deadline { return Ok(None); }
                if !watch.paused {
                    let resumed = std::mem::take(&mut watch.resumed);
                    let change = if consume { slot.take().and_then(|w| w.replacement) } else { None };
                    return Ok(Some((change, resumed)));
                }
            }
            if !announced {
                self.update_progress("watching", "Guide paused. Timer running. Say or type Resume the guide.");
                announced = true;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub(super) fn offer_watch(
        &self,
        accepts_area: bool,
        target: &explicit::spatial::Guide,
        deadline: Instant,
        guide: Option<(usize, usize)>,
    ) {
        if self.origin == Origin::Voice {
            if let Some(chat) = self.chat {
                chat.lock().unwrap().watch_ticket = Some(self.ticket);
            }
        }
        *self.engine.pending_watch.lock().unwrap() = Some(PendingWatch {
            ticket: self.ticket,
            id: self.id.clone(),
            accepts_area,
            region: target.region.clone(),
            text: target.visual,
            pair: target.alternative.is_some(),
            paused: false,
            resumed: false,
            later: target.next.iter().map(|(name, _)| name.clone()).collect(),
            deadline,
            guide,
            replacement: None,
        });
    }

    pub(super) fn active_watch_status(&self) -> Option<(bool, bool, u64, String, bool, bool)> {
        self.engine
            .pending_watch
            .lock()
            .unwrap()
            .as_ref()
            .filter(|w| w.ticket == self.ticket)
            .map(|w| (w.text, w.pair, w.seconds_left(), w.region.clone(), w.guide.is_some(), w.paused))
            .filter(|(_, _, seconds, _, _, _)| *seconds > 0)
    }
}

// Area and state changes compete for the same verified revision.
pub(super) enum MonitorChange {
    Focus { area: &'static str, number: usize, settings: String },
    Restore,
    Area(&'static str),
    State(Condition),
}

// A count change cannot establish control identity or exact position.
#[derive(Clone, Copy, Default)]
pub(super) struct LayoutReport {
    pub change: usize,
    pub seconds: u64,
    pub fact: Option<CountChange>,
}

#[derive(Clone, Copy)]
pub(super) enum CountChange {
    Fewer(&'static str, &'static str, Option<&'static str>),
    Returned(&'static str, &'static str),
}

impl CountChange {
    pub(super) fn summary(self) -> String {
        match self {
            Self::Fewer(role, area, None) => format!("One fewer {role} in the {area}."),
            Self::Fewer(role, area, Some(other)) =>
                format!("One fewer {role} and one more {other} in the {area}."),
            Self::Returned(role, area) =>
                format!("The {role} count in the {area} returned to its previous level."),
        }
    }
}

impl LayoutReport {
    pub(super) fn answer(self, command: &str) -> Result<String> {
        use CountChange::*;
        let found = match command {
            "what disappeared" => matches!(self.fact, Some(Fewer(..))),
            "what was replaced" => matches!(self.fact, Some(Fewer(_, _, Some(_)))),
            "what came back" => matches!(self.fact, Some(Returned(..))),
            _ => bail!("Ask what disappeared, what was replaced or what came back."),
        };
        if !found {
            return Ok("No matching count change in the latest verified layout update. No input sent.".into());
        }
        Ok(format!("Change {}. Verified {}:{:02} into the watch. {} Counts alone cannot identify controls. No input sent.",
            self.change, self.seconds / 60, self.seconds % 60, self.fact.unwrap().summary()))
    }
}

struct LocationQuestion {
    focus_settings: Option<String>,
    number: usize,
    asked: Instant,
    reply: oneshot::Sender<Option<String>>,
}

// A mismatch seen by either the console or the read loop permanently
// retires this focus, even if preferences revert before the next read.
// A change and reversion entirely between checks is not observable.
pub(super) struct WindowReturn {
    pub area: &'static str,
    settings: String,
    revoked: std::sync::atomic::AtomicBool,
}

impl WindowReturn {
    pub(super) fn new(area: &'static str, settings: String) -> Arc<Self> {
        Arc::new(Self { area, settings, revoked: false.into() })
    }

    pub(super) fn current(&self, engine: &Runtime) -> Result<bool> {
        use std::sync::atomic::Ordering;
        let (settings, pixels) = engine.watch_permissions()?;
        ensure!(pixels, "Visual watch access required.");
        if settings != self.settings {
            self.revoked.store(true, Ordering::Release);
        }
        Ok(!self.revoked.load(Ordering::Acquire))
    }
}

pub(super) struct AreaOffer {
    restore: Option<Arc<WindowReturn>>,
    question: Option<LocationQuestion>,
    latest: Option<usize>,
    ticket: u64,
    id: String,
    generation: u64,
    updating: bool,
    current: String,
    deadline: Instant,
    state: Option<Condition>,
    visual_mode: Option<&'static str>,
    layout: Option<LayoutReport>,
    replacement: Option<MonitorChange>,
}

impl Runtime {
    pub fn steer_visual_area(&self, id: &str, revision: &str, area: &str) -> Result<()> {
        let region = if area == "whole window" {
            ""
        } else {
            explicit::REGIONS
                .iter()
                .flatten()
                .copied()
                .find(|&r| r == area)
                .context("Choose one window area.")?
        };
        self.queue_monitor_change(id, revision, MonitorChange::Area(region))
    }

    pub fn steer_state(&self, id: &str, revision: &str, goal: &str) -> Result<()> {
        let (_, target) = Condition::parse(goal)
            .filter(|(length, _)| *length == goal.len())
            .context("Choose one supported screen state.")?;
        self.queue_monitor_change(id, revision, MonitorChange::State(target))
    }

    pub(super) fn local_watch_access(&self, settings: &str) -> Result<bool> {
        let (current, pixels) = self.watch_permissions()?;
        ensure!(current == settings, "Use Device only and Safety with screen access on this Mac.");
        Ok(pixels)
    }

    fn watch_permissions(&self) -> Result<(String, bool)> {
        let prefs = self.preferences();
        let grants = self.device.fresh_permissions();
        ensure!(
            prefs.local_only
                && prefs.screen
                && prefs.validate().is_ok()
                && *self.mode.lock().unwrap() == Mode::Drive
                && self.device.supports().platform == "macos"
                && grants.accessibility
                && grants.monitor,
            "Use Device only and Safety with screen access on this Mac."
        );
        Ok((signature(&prefs), prefs.pixels && grants.capture))
    }

    pub async fn watch_location(&self, id: &str, revision: &str, settings: &str, number: usize) -> Result<Value> {
        self.check_location(id, revision, settings, number, false).await
    }

    pub async fn watch_focus_latest(&self, id: &str, revision: &str, settings: &str, number: usize) -> Result<Value> {
        self.check_location(id, revision, settings, number, true).await
    }

    async fn check_location(&self, id: &str, revision: &str, settings: &str, number: usize, focus: bool) -> Result<Value> {
        ensure!(self.local_watch_access(settings)?, "Visual watch access required.");
        let (reply, rx) = oneshot::channel();
        {
            let mut slot = self.pending_area.lock().unwrap();
            let offer = self.monitor_offer(&mut slot, id, revision, false)?;
            ensure!(offer.latest == Some(number) && number > 0, "Choose the latest visual change.");
            ensure!(offer.question.as_ref().is_none_or(|q| q.reply.is_closed()), "Already checking this change.");
            ensure!(!focus || (offer.current.is_empty() && offer.visual_mode == Some("Visual changes")),
                "Use a whole-window visual watch.");
            offer.question = Some(LocationQuestion {
                number, asked: Instant::now(), reply, focus_settings: focus.then(|| settings.to_owned()),
            });
        }
        let answer = tokio::time::timeout(Duration::from_secs(3), rx).await
            .context("Watch recheck timed out.")?.context("Watch changed or ended.")?;
        if focus {
            // The monitor committed the replacement before acknowledging it.
            return Ok(json!({"executed":false,"queued":answer.is_some(),"areaChanged":answer.is_some(),
                "answer":answer.as_deref().unwrap_or("Choose one area, like “Watch the top right instead”.")}));
        }
        ensure!(self.local_watch_access(settings)?, "Visual watch access required.");
        let mut slot = self.pending_area.lock().unwrap();
        let offer = self.monitor_offer(&mut slot, id, revision, false)?;
        ensure!(offer.latest == Some(number), "The watch has changed.");
        Ok(json!({"executed":false,"answer":answer.as_deref().unwrap_or(
            "I could not verify one location for that change. No input sent.")}))
    }

    // A reviewed console transcript can address only the offer captured before recording.
    // Never submit it as a new task, even if the watch ended during transcription.
    pub fn local_voice_watch(
        &self,
        id: &str,
        revision: &str,
        settings: &str,
        goal: &str,
    ) -> Result<Value> {
        let visual_access = self.local_watch_access(settings)?;
        ensure!(
            goal.len() <= 128
                && !goal.contains(char::is_control)
                && !self.secrets().redactor.secret(goal),
            "Review a short, non-sensitive watch command."
        );
        let command = goal
            .trim()
            .trim_end_matches(['.', '?', '!'])
            .to_ascii_lowercase();
        let mut slot = self.pending_area.lock().unwrap();
        let stop = matches!(command.as_str(), "stop" | "stop watching" | "stop the watch");
        let offer = self.monitor_offer(&mut slot, id, revision, stop)?;
        let mode = match (offer.state, offer.visual_mode) {
            (Some(state), None) => state.description(),
            (None, Some(mode)) if visual_access => mode,
            (None, None) if offer.layout.is_some() => "Layout changes",
            _ => bail!("Use a verified state or visual watch."),
        };
        let seconds = offer
            .deadline
            .saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000_000) as u64;
        ensure!(seconds > 0, "Watch expired.");
        if stop {
            // Finish only this ticket, never a newer task or a queued edit.
            self.lock.finish(offer.ticket);
            return Ok(json!({"answer":"Watch stopped.","executed":false,"queued":false,"areaChanged":false}));
        }
        if let Some(layout) = offer.layout {
            let answer = layout.answer(&command)?;
            return Ok(json!({"answer":answer,"executed":false,"queued":false,"areaChanged":false}));
        }
        let answer = match command.as_str() {
            "what are you waiting for" | "what are you watching" => {
                let area = if offer.current.is_empty() {
                    "whole window"
                } else {
                    &offer.current
                };
                format!("{mode} · {area} · {seconds} seconds left.")
            }
            "how long is left" | "how much time is left" => format!("{seconds} seconds left."),
            "watch the center instead" | "watch the whole window instead" => {
                let region = if command == "watch the center instead" { "center" } else { "" };
                ensure!(offer.current != region, "Choose a different area.");
                offer.replacement = Some(MonitorChange::Area(region));
                "Area change queued. Waiting for two fresh readings.".into()
            }
            _ => {
                let state = offer.state.context("Use a screen state watch.")?;
                let request = match command.as_str() {
                    "watch for 100% instead" => "tell me when the progress bar reaches 100%",
                    "watch for loading to stop instead" => "tell me when loading stops",
                    "watch for an error instead" => "tell me when an error appears",
                    "watch for save failure instead" => "tell me when a save failure appears",
                    "watch for sync failure instead" => "tell me when a sync failure appears",
                    "watch for saved instead" => "tell me when it says saved",
                    "watch for saving instead" => "tell me when it says saving",
                    "watch for synced instead" => "tell me when it says synced",
                    "watch for syncing instead" => "tell me when it says syncing",
                    _ => command
                        .strip_prefix("actually, ")
                        .or_else(|| command.strip_prefix("actually "))
                        .context("Ask about the watch, change one state or say Stop.")?,
                };
                let (_, target) = Condition::parse(request)
                    .filter(|(length, _)| *length == request.len())
                    .context("Choose one supported screen state.")?;
                ensure!(state != target, "Choose a different state.");
                offer.replacement = Some(MonitorChange::State(target));
                "Change queued. Waiting for two fresh readings.".into()
            }
        };
        Ok(json!({"answer":answer,"executed":false,"queued":offer.replacement.is_some(),
            "areaChanged":matches!(offer.replacement, Some(MonitorChange::Area(_)))}))
    }

    fn monitor_offer<'a>(
        &self,
        slot: &'a mut Option<AreaOffer>,
        id: &str,
        revision: &str,
        stop: bool,
    ) -> Result<&'a mut AreaOffer> {
        let offer = slot
            .as_mut()
            .context("Wait for a verified layout or visual watch.")?;
        // Generations start at zero and advance once per published offer.
        // Only Stop may use an earlier revision from this very same ticket.
        let generation = revision
            .split_once('-')
            .and_then(|(_, n)| n.parse::<u64>().ok())
            .context("Invalid watch revision.")?;
        ensure!(
            offer.id == id
                && revision == format!("{}-{generation}", offer.ticket)
                && generation <= offer.generation
                && (stop || generation == offer.generation)
                && self.lock.live(offer.ticket)
                && Instant::now() < offer.deadline,
            "This watch changed or ended."
        );
        ensure!(
            stop || (!offer.updating && offer.replacement.is_none()),
            "Wait for the watch to update."
        );
        Ok(offer)
    }

    pub fn watch_restore_window(&self, id: &str, revision: &str, settings: &str) -> Result<()> {
        let mut slot = self.pending_area.lock().unwrap();
        let offer = self.monitor_offer(&mut slot, id, revision, false)?;
        let restore = offer.restore.as_ref().context("No focused area to restore.")?;
        ensure!(restore.area == offer.current && offer.visual_mode == Some("Visual changes"),
            "No focused area to restore.");
        ensure!(offer.question.as_ref().is_none_or(|q| q.reply.is_closed()), "Wait for the current check.");
        ensure!(restore.current(self)? && restore.settings == settings, "No focused area to restore.");
        offer.replacement = Some(MonitorChange::Restore);
        Ok(())
    }

    fn queue_monitor_change(&self, id: &str, revision: &str, change: MonitorChange) -> Result<()> {
        let mut slot = self.pending_area.lock().unwrap();
        let offer = self.monitor_offer(&mut slot, id, revision, false)?;
        match change {
            MonitorChange::Focus { .. } | MonitorChange::Restore => bail!("Use a verified change."),
            MonitorChange::Area(region) => ensure!(offer.current != region, "Choose a different area."),
            MonitorChange::State(target) => ensure!(
                offer.state.is_some_and(|current| current != target),
                "Choose a different state during a screen state watch."
            ),
        }
        offer.replacement = Some(change);
        Ok(())
    }
}

pub(super) struct AreaSession<'a> {
    engine: &'a Runtime,
    ticket: u64,
    generation: u64,
    deadline: Instant,
}

impl Drop for AreaSession<'_> {
    fn drop(&mut self) {
        let mut slot = self.engine.pending_area.lock().unwrap();
        if slot
            .as_ref()
            .is_some_and(|offer| offer.ticket == self.ticket)
        {
            *slot = None;
        }
    }
}

impl<'a> Run<'a> {
    pub(super) fn area_session(&self, deadline: Instant) -> AreaSession<'a> {
        AreaSession {
            engine: self.engine,
            ticket: self.ticket,
            generation: 0,
            deadline,
        }
    }
}

impl AreaSession<'_> {
    pub(super) fn answer_location(&self, started: Instant,
        answer: impl FnOnce(usize) -> (Option<String>, Option<&'static str>)) -> bool {
        let mut slot = self.engine.pending_area.lock().unwrap();
        let Some(offer) = slot.as_mut().filter(|o| o.ticket == self.ticket &&
            o.generation == self.generation && !o.updating && o.replacement.is_none()) else { return false };
        let Some(q) = offer.question.take_if(|q| q.asked <= started) else { return false };
        let (location, area) = answer(q.number);
        let Some(settings) = q.focus_settings else {
            let _ = q.reply.send(location);
            return false;
        };
        let Some(area) = area.filter(|_| location.is_some() && offer.current.is_empty()
            && offer.latest == Some(q.number) && self.engine.local_watch_access(&settings).unwrap_or(false)
            && self.engine.lock.live(self.ticket) && Instant::now() < offer.deadline
            && q.asked.elapsed() < Duration::from_secs(3)) else {
            let _ = q.reply.send(None);
            return false;
        };
        // Both the acknowledgement and the replacement belong to this locked revision.
        offer.replacement = Some(MonitorChange::Focus { area, number: q.number, settings });
        if q.reply.send(Some(format!("Area change queued for {area}. Waiting for two fresh readings. No input sent."))).is_err() {
            offer.replacement = None;
            return false;
        }
        true
    }

    // A queued area change takes precedence over completing the watch.
    pub(super) fn suspend(&mut self) -> bool {
        let mut slot = self.engine.pending_area.lock().unwrap();
        // An accepted change is still consumed at the next loop boundary.
        if let Some(offer) = slot.as_ref().filter(|o| o.ticket == self.ticket) {
            // A return can arrive after take() but before a settings mismatch.
            // Retire that revision without consuming a different queued edit.
            let stale_return = matches!(offer.replacement, Some(MonitorChange::Restore))
                && offer.restore.as_ref().is_some_and(|r| r.revoked.load(std::sync::atomic::Ordering::Acquire));
            if offer.replacement.is_some() && !stale_return {
                return false;
            }
            if !offer.updating {
                *slot = None;
                self.generation += 1;
            }
        }
        true
    }

    pub(super) fn take(&mut self) -> Option<MonitorChange> {
        let mut slot = self.engine.pending_area.lock().unwrap();
        let offer = slot.as_mut().filter(|o| o.ticket == self.ticket)?;
        if offer.generation != self.generation { return None; }
        let next = offer.replacement.take()?;
        offer.question = None;
        // Keep a Stop-only binding until two fresh readings verify the change.
        offer.updating = true;
        self.generation += 1;
        Some(next)
    }

    pub(super) fn offer(
        &self,
        id: &str,
        region: &str,
        state: Option<Condition>,
        visual_mode: Option<&'static str>,
        layout: Option<LayoutReport>,
        latest: Option<usize>,
        restore: Option<&Arc<WindowReturn>>,
    ) -> Option<String> {
        let mut slot = self.engine.pending_area.lock().unwrap();
        if !self.engine.lock.live(self.ticket) || Instant::now() >= self.deadline {
            return None;
        }
        if let Some(current) = slot.as_mut().filter(|o| o.ticket == self.ticket && !o.updating) {
            current.layout = layout;
            current.latest = latest;
            return current
                .replacement
                .is_none()
                .then(|| format!("{}-{}", current.ticket, current.generation));
        }
        let revision = format!("{}-{}", self.ticket, self.generation);
        *slot = Some(AreaOffer {
            restore: restore.cloned(),
            question: None,
            latest,
            ticket: self.ticket,
            id: id.to_owned(),
            generation: self.generation,
            updating: false,
            current: region.to_owned(),
            state,
            visual_mode,
            layout,
            deadline: self.deadline,
            replacement: None,
        });
        Some(revision)
    }
}

#[test]
fn phase199_location_requires_a_later_capture_and_yields_to_area_replacement() {
    let (rt, _dir) = local_no_screen_runtime();
    let ticket = rt.lock.begin().unwrap();
    let mut session = AreaSession {
        engine: &rt, ticket, generation: 0, deadline: Instant::now() + Duration::from_secs(30),
    };
    let rev = session.offer("id", "", None, Some("Visual changes"), None, Some(2), None).unwrap();
    let asked = Instant::now();
    let (reply, mut rx) = oneshot::channel();
    rt.pending_area.lock().unwrap().as_mut().unwrap().question =
        Some(LocationQuestion { number: 2, asked, reply, focus_settings: None });
    session.answer_location(asked - Duration::from_millis(1), |_| panic!("old capture"));
    assert!(matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)));
    rt.steer_visual_area("id", &rev, "center").unwrap();
    session.answer_location(Instant::now(), |_| panic!("replacement waiting"));
    assert!(matches!(session.take(), Some(MonitorChange::Area("center"))));
    assert!(matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Closed)));
    assert!(rt.monitor_offer(&mut rt.pending_area.lock().unwrap(), "id", &rev, false).is_err());
    let fresh = session.offer("id", "center", None, Some("Visual changes"), None, Some(2), None).unwrap();
    assert_ne!(fresh, rev);
    assert!(rt.monitor_offer(&mut rt.pending_area.lock().unwrap(), "id", &rev, false).is_err());
    rt.pending_area.lock().unwrap().as_mut().unwrap().deadline = Instant::now();
    assert!(rt.monitor_offer(&mut rt.pending_area.lock().unwrap(), "id", &fresh, false).is_err());
}

#[test]
fn phase205_revocation_discards_only_a_return_queued_after_take() {
    let (rt, _dir) = local_no_screen_runtime();
    let mut session = AreaSession {
        engine: &rt, ticket: rt.lock.begin().unwrap(), generation: 0,
        deadline: Instant::now() + Duration::from_secs(30),
    };
    for manual in [false, true] {
        let binding = WindowReturn::new("center", "settings".into());
        let offer = |s: &AreaSession<'_>, restore| s.offer("id", "center", None,
            Some("Visual changes"), None, Some(0), restore).unwrap();
        let rev = offer(&session, Some(&binding));
        assert!(session.take().is_none());
        // The console wins the slot between take() and the mismatch check.
        rt.pending_area.lock().unwrap().as_mut().unwrap().replacement = Some(if manual {
            MonitorChange::Area("top left")
        } else {
            MonitorChange::Restore
        });
        binding.revoked.store(true, std::sync::atomic::Ordering::Release);
        if manual {
            assert!(!session.suspend());
            assert!(matches!(session.take(), Some(MonitorChange::Area("top left"))));
        } else {
            assert!(session.suspend());
            assert!(session.take().is_none());
            assert_ne!(offer(&session, None), rev);
            let slot = rt.pending_area.lock().unwrap();
            let kept = slot.as_ref().unwrap();
            assert_eq!(kept.current, "center");
            assert!(kept.restore.is_none());
            drop(slot);
            assert!(session.suspend());
        }
    }
}

#[test]
fn phase205_restore_rejects_expired_or_replaced_offer_before_access() {
    let (rt, _dir) = local_no_screen_runtime();
    let mut session = AreaSession {
        engine: &rt, ticket: rt.lock.begin().unwrap(), generation: 0,
        deadline: Instant::now() + Duration::from_secs(30),
    };
    let rev = session.offer("id", "center", None, Some("Visual changes"), None, Some(0), Some(&WindowReturn::new("center", "settings".into()))).unwrap();
    let (reply, _rx) = oneshot::channel();
    rt.pending_area.lock().unwrap().as_mut().unwrap().question =
        Some(LocationQuestion { number: 1, asked: Instant::now(), reply, focus_settings: None });
    let restore = || rt.watch_restore_window("id", &rev, "settings").unwrap_err().to_string();
    assert_eq!(restore(), "Wait for the current check.");
    rt.pending_area.lock().unwrap().as_mut().unwrap().deadline = Instant::now();
    assert_eq!(restore(), "This watch changed or ended.");
    assert!(session.suspend());
    session.offer("id", "center", None, Some("Visual changes"), None, Some(0), Some(&WindowReturn::new("center", "settings".into()))).unwrap();
    assert_eq!(restore(), "This watch changed or ended.");
}

#[test]
fn phase158_stop_binding_survives_revalidation_but_not_expiry_or_replacement() {
    let (rt, _dir) = local_no_screen_runtime();
    let ticket = rt.lock.begin().unwrap();
    let mut session = AreaSession {
        engine: &rt,
        ticket,
        generation: 0,
        deadline: Instant::now() + std::time::Duration::from_secs(30),
    };
    let rev = session.offer("id", "", None, Some("Quiet"), None, None, None).unwrap();
    rt.steer_visual_area("id", &rev, "center").unwrap();
    assert!(session.take().is_some());
    assert!(session.take().is_none());
    assert!(session.suspend());
    assert!(rt.steer_visual_area("id", &rev, "center").is_err());
    {
        let mut slot = rt.pending_area.lock().unwrap();
        assert!(rt.monitor_offer(&mut slot, "id", &rev, true).is_ok());
        slot.as_mut().unwrap().deadline = Instant::now();
        assert!(rt.monitor_offer(&mut slot, "id", &rev, false).is_err());
        assert!(rt.monitor_offer(&mut slot, "id", &rev, true).is_err());
    }
    drop(session);
    rt.lock.finish(ticket);
    let next = AreaSession {
        engine: &rt,
        ticket: rt.lock.begin().unwrap(),
        generation: 0,
        deadline: Instant::now() + std::time::Duration::from_secs(30),
    };
    next.offer("id", "", None, Some("Quiet"), None, None, None).unwrap();
    assert!(rt.monitor_offer(&mut rt.pending_area.lock().unwrap(), "id", &rev, true).is_err());
    assert!(rt.lock.live(next.ticket));
    rt.lock.finish(next.ticket);
}
