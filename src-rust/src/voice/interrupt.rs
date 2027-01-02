// These controls can cancel work or redirect a single pending target. They cannot start a task.
use super::*;

pub(super) const CHOICE_REFUSAL: &str =
    "I can’t change that choice by voice. Check the current task before continuing.";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Interruption {
    Stop,
    UnclearStop,
    UnsupportedChoice,
    Pause,
    Silence,
    TimeLeft,
    WatchStatus,
    Watch(String),
    Destination(String),
    Target(String),
}

// Capture before waiting for transcription or scheduling provider work.
// Never look up a newer target when a delayed correction runs.
#[derive(Clone, Default)]
pub(super) enum Steering {
    #[default]
    None,
    Desktop(u64),
    Watch(u64),
    Route(String),
}

impl Steering {
    pub(super) fn pause_ticket(&self) -> Option<u64> {
        match self {
            Self::Desktop(t) | Self::Watch(t) => Some(*t),
            _ => None,
        }
    }

    pub(super) fn active(&self) -> bool {
        matches!(self, Self::Watch(_) | Self::Route(_))
    }

    pub(super) fn capture(rt: &Runtime, chat: &Mutex<Chat>) -> Self {
        if let Some(ticket) = rt.voice_watch_ticket(chat) {
            Self::Watch(ticket)
        } else {
            rt.voice_route_nonce(chat).map_or_else(
                || rt.lock.desktop_ticket().map_or(Self::None, Self::Desktop),
                Self::Route,
            )
        }
    }
}

pub(crate) fn is_correction(text: &str, active: bool) -> bool {
    matches!(
        Interruption::parse_for(text, active),
        Some(
            Interruption::UnsupportedChoice
                | Interruption::WatchStatus
                | Interruption::Watch(_)
                | Interruption::Destination(_)
                | Interruption::Target(_)
        )
    )
}

impl Interruption {
    #[cfg(test)]
    pub(super) fn parse(text: &str) -> Option<Self> {
        Self::parse_for(text, false)
    }

    pub(super) fn parse_for(text: &str, active: bool) -> Option<Self> {
        if text.len() > 4096 {
            return None;
        }
        if crate::engine::desktop_pause_request(text) {
            return Some(Self::Pause);
        }
        let core = crate::utterance::core(text).to_lowercase();
        let command = core
            .strip_prefix("actually, ")
            .or_else(|| core.strip_prefix("actually "))
            .or_else(|| core.strip_prefix("no, "))
            .unwrap_or(&core);
        match crate::engine::stop_intent(command) {
            crate::engine::StopIntent::Stop => return Some(Self::Stop),
            crate::engine::StopIntent::Unclear => return Some(Self::UnclearStop),
            crate::engine::StopIntent::Other => {}
        }
        if matches!(
            command,
            "stop the desktop task" | "cancel the desktop task" | "stop the watch" | "stop watching"
        ) {
            return Some(Self::Stop);
        }
        if matches!(command, "stop speaking" | "stop talking" | "pause speaking") {
            return Some(Self::Silence);
        }
        if matches!(command, "what are you watching" | "where are you watching") {
            return Some(Self::WatchStatus);
        }
        if matches!(command, "pause the guide" | "resume the guide") || command.starts_with("skip step ") {
            return Some(Self::Watch(command.to_owned()));
        }
        // An explicit replacement can arrive after the original task has ended.
        // It is never a new task or a redirect of a watch or navigation review.
        if command
            .strip_prefix("choose ")
            .and_then(|s| s.strip_suffix(" instead"))
            .is_some_and(|label| !label.trim().is_empty())
        {
            return Some(Self::UnsupportedChoice);
        }
        // A delayed region change must never start a new desktop task.
        if let Some(area) = command
            .strip_prefix("watch the ")
            .and_then(|s| s.strip_suffix(" instead"))
        {
            Runtime::correction_area(area)?;
            return Some(Self::Watch(command.to_owned()));
        }
        // Outside a watch or review these may be ordinary search or travel requests.
        if active {
            if matches!(command, "how long is left" | "how much time is left") {
                return Some(Self::TimeLeft);
            }
            let without_instead = command.strip_suffix(" instead").unwrap_or(command);
            if let Some(label) = without_instead
                .strip_prefix("change the destination to ")
                .or_else(|| without_instead.strip_prefix("change destination to "))
            {
                return Some(Self::Destination(label.into()));
            }
            if let Some(label) = without_instead
                .strip_prefix("change the target to ")
                .or_else(|| without_instead.strip_prefix("change target to "))
            {
                return Some(Self::Target(label.into()));
            }
            if let Some(target) = command.strip_suffix(" instead") {
                if let Some(label) = target
                    .strip_prefix("find ")
                    .or_else(|| target.strip_prefix("look for "))
                {
                    return Some(Self::Target(label.into()));
                }
            }
        }
        let label = if let Some(label) = command.strip_prefix("change the watch to ") {
            label.trim_end_matches(" instead")
        } else {
            let target = command.strip_suffix(" instead")?;
            if let Some(label) = target.strip_prefix("watch for ") {
                label
            } else {
                let label = target.strip_prefix("the ")?;
                let control = label
                    .rsplit_once(" in the ")
                    .map_or(label, |(name, _)| name);
                if ![
                    " button",
                    " link",
                    " tab",
                    " checkbox",
                    " switch",
                    " menu item",
                ]
                .iter()
                .any(|kind| label.ends_with(kind) || control.ends_with(kind))
                {
                    return None;
                }
                label
            }
        };
        Some(Self::Watch(format!("watch for {label} instead")))
    }

    pub(super) fn tool(name: &str, args: &Value) -> Option<Self> {
        Self::tool_for(name, args, &Steering::None)
    }

    pub(super) fn tool_for(name: &str, args: &Value, steering: &Steering) -> Option<Self> {
        match name {
            STOP => Some(Self::Stop),
            "run_desktop_task" => {
                Self::parse_for(crate::tools::argument(name, args).ok()?, steering.active())
            }
            _ => None,
        }
    }

    pub(super) fn from_call(call: &Value) -> Option<Self> {
        Self::tool(call["name"].as_str()?, &call["args"])
    }

    pub(super) fn apply(
        self,
        rt: &Runtime,
        id: &str,
        chat: &Mutex<Chat>,
        steering: &Steering,
    ) -> Result<Value> {
        if self == Self::UnclearStop {
            return Ok(json!({"error":crate::engine::UNCLEAR_STOP}));
        }
        rt.event(
            "voice",
            json!({"type":"interrupt","id":id,"playbackOnly":self == Self::Silence}),
        );
        match (self, steering) {
            (Self::UnsupportedChoice, _) => Ok(json!({"error":CHOICE_REFUSAL})),
            (Self::Silence, _) => {
                Ok(json!({"answer":"Speech interrupted. Keep listening without replying."}))
            }
            (Self::WatchStatus, Steering::Watch(ticket)) => {
                ensure!(
                    rt.voice_watch_ticket(chat) == Some(*ticket),
                    "Watch unavailable."
                );
                rt.voice_watch_status(*ticket, true)
            }
            (Self::TimeLeft, Steering::Watch(ticket)) => rt.voice_watch_time(*ticket),
            (Self::Watch(goal), Steering::Watch(ticket)) => {
                rt.change_voice_watch_at(Some(*ticket), &goal)
            }
            (Self::Target(label), Steering::Watch(ticket)) => {
                rt.change_voice_watch_at(Some(*ticket), &format!("watch for {label} instead"))
            }
            (Self::Destination(label) | Self::Target(label), Steering::Route(nonce)) => {
                rt.change_voice_route_at(chat, Some(nonce), &label)
            }
            (Self::Stop, _) => {
                rt.stop_task();
                rt.cancel_pending_browser(chat);
                Ok(json!({"stopped":true}))
            }
            _ => bail!("No matching control watch or navigation review."),
        }
    }
}

impl Voice {
    pub(super) fn steering(&self, rt: &Runtime, id: &str) -> Steering {
        let chat = self
            .call
            .lock()
            .unwrap()
            .as_ref()
            .filter(|c| c.id == id && c.ready)
            .map(|c| c.chat.clone());
        chat.map_or(Steering::None, |chat| Steering::capture(rt, &chat))
    }

    // Only finalized, turn-matched user speech reaches here. Never dispatch
    // arbitrary transcript text as a tool or treat a correction as approval.
    pub(super) fn transcribed_control(
        &self,
        rt: &Runtime,
        id: &str,
        control: Interruption,
        steering: &Steering,
    ) -> Result<Value> {
        let chat = {
            let state = self.call.lock().unwrap();
            let call = state
                .as_ref()
                .filter(|c| c.id == id && c.ready)
                .context("Inactive session")?;
            call.chat.clone()
        };
        if control == Interruption::Pause {
            // Only a finalized transcript may pause. A provider tool call
            // cannot take a fresh snapshot after the original task ends.
            return Ok(if rt.lock.pause_desktop(steering.pause_ticket()) {
                json!({"paused":true})
            } else {
                json!({"paused":false,"error":"Desktop pause did not take effect."})
            });
        }
        if control == Interruption::Stop {
            self.permit(id, "", STOP)?;
        }
        let status = control == Interruption::WatchStatus;
        let timing = matches!(control, Interruption::TimeLeft | Interruption::WatchStatus);
        let goal = match &control {
            Interruption::WatchStatus => "what are you watching".to_owned(),
            Interruption::TimeLeft => "how long is left".to_owned(),
            Interruption::Watch(goal) => goal.clone(),
            Interruption::Destination(label) | Interruption::Target(label) => {
                format!("change the target to {label}")
            }
            _ => return control.apply(rt, id, &chat, steering),
        };
        if self
            .restriction
            .as_ref()
            .is_some_and(|check| !check("run_desktop_task", &json!({"goal":goal})))
        {
            return Ok(
                json!({"error": if timing { "Watch timer unavailable for this call." } else { "Corrections unavailable for this call." }}),
            );
        }
        Ok(control.apply(rt, id, &chat, steering).unwrap_or_else(|_| {
            if status {
                json!({"error":"Watch status unavailable. If a correction is pending, ask again after it takes effect."})
            } else if timing {
                json!({"error":"Watch expired or unavailable."})
            } else {
                json!({"error":"Could not change this target. Check the current watch or review."})
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phase92_time_question_requires_an_active_turn_and_exact_words() {
        for cue in ["How long is left?", "How much time is left?"] {
            assert_eq!(Interruption::parse(cue), None);
            assert_eq!(
                Interruption::parse_for(cue, true),
                Some(Interruption::TimeLeft)
            );
        }
        assert_eq!(
            Interruption::parse_for("How long is left then click Save", true),
            None
        );
    }

    #[test]
    fn phase45_explicit_corrections_leave_ordinary_requests_alone() {
        for goal in [
            "Actually, change destination to Preview.",
            "Change the destination to Preview",
        ] {
            assert_eq!(
                Interruption::parse_for(goal, true),
                Some(Interruption::Destination("preview".into()))
            );
        }
        for goal in [
            "No, look for Preview instead!",
            "Actually, find Preview instead.",
            "Hover, change target to Preview",
        ] {
            assert_eq!(
                Interruption::parse_for(goal, true),
                Some(Interruption::Target("preview".into()))
            );
        }
        for goal in [
            "Find Preview in this window",
            "What if I change the destination to Preview?",
            "Stop",
            "Use sources instead",
        ] {
            assert!(!is_correction(goal, true));
        }
    }

    #[test]
    fn phase183_stop_matches_whole_transcripts() {
        for active in [false, true] {
            for text in crate::engine::TASK_STOPS {
                assert_eq!(Interruption::parse_for(text, active), Some(Interruption::Stop), "{text}");
            }
            for text in crate::engine::NOT_TASK_STOPS {
                assert_ne!(Interruption::parse_for(text, active), Some(Interruption::Stop), "{text}");
            }
            for text in crate::engine::UNCLEAR_TASK_STOPS {
                assert_eq!(Interruption::parse_for(text, active), Some(Interruption::UnclearStop), "{text}");
            }
            assert_eq!(Interruption::parse_for("Pause the desktop task.", active), Some(Interruption::Pause));
        }
    }

    #[test]
    fn phase42_controls_are_whole_utterances() {
        for cue in [
            "Hover, stop the desktop task.",
            "cancel that",
            "Stop watching!",
        ] {
            assert_eq!(Interruption::parse(cue), Some(Interruption::Stop));
        }
        for cue in ["Stop speaking.", "Please stop talking"] {
            assert_eq!(Interruption::parse(cue), Some(Interruption::Silence));
        }
        for cue in [
            "Actually, the Preview button instead.",
            "No, watch for Preview button instead!",
            "Change the watch to Preview button",
        ] {
            assert_eq!(
                Interruption::parse(cue),
                Some(Interruption::Watch(
                    "watch for preview button instead".into()
                ))
            );
        }
        assert_eq!(
            Interruption::parse("Actually, the Preview link in the bottom right instead."),
            Some(Interruption::Watch(
                "watch for preview link in the bottom right instead".into()
            ))
        );
        for cue in [
            "don't stop",
            "Stop by the store",
            "What did she mean by stop?",
            "click Save instead",
            "Stop talking and send it",
            "Use sources instead",
            "Actually, the second one instead.",
            "No, the Chicago one instead.",
        ] {
            assert_eq!(Interruption::parse(cue), None);
        }
    }
}
