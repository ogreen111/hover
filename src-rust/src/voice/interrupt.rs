// These controls can cancel work or replace a watch label. They cannot start a task.
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Interruption {
    Stop,
    Silence,
    Watch(String),
}

impl Interruption {
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text.len() > 4096 {
            return None;
        }
        let core = crate::utterance::core(text).to_lowercase();
        let command = core
            .strip_prefix("actually, ")
            .or_else(|| core.strip_prefix("actually "))
            .or_else(|| core.strip_prefix("no, "))
            .unwrap_or(&core);
        if crate::engine::stop_request(command)
            || matches!(
                command,
                "stop the desktop task"
                    | "cancel the desktop task"
                    | "stop the watch"
                    | "stop watching"
            )
        {
            return Some(Self::Stop);
        }
        if matches!(command, "stop speaking" | "stop talking" | "pause speaking") {
            return Some(Self::Silence);
        }
        let label = if let Some(label) = command.strip_prefix("change the watch to ") {
            label.trim_end_matches(" instead")
        } else {
            let target = command.strip_suffix(" instead")?;
            if let Some(label) = target.strip_prefix("watch for ") {
                label
            } else {
                let label = target.strip_prefix("the ")?;
                if ![
                    " button",
                    " link",
                    " tab",
                    " checkbox",
                    " switch",
                    " menu item",
                ]
                .iter()
                .any(|kind| label.ends_with(kind))
                {
                    return None;
                }
                label
            }
        };
        Some(Self::Watch(format!("watch for {label} instead")))
    }

    pub(super) fn tool(name: &str, args: &Value) -> Option<Self> {
        match name {
            STOP => Some(Self::Stop),
            "run_desktop_task" => Self::parse(crate::tools::argument(name, args).ok()?),
            _ => None,
        }
    }

    pub(super) fn from_call(call: &Value) -> Option<Self> {
        Self::tool(call["name"].as_str()?, &call["args"])
    }

    pub(super) fn apply(self, rt: &Runtime, id: &str, chat: &Mutex<Chat>) -> Result<Value> {
        rt.event(
            "voice",
            json!({"type":"interrupt","id":id,"playbackOnly":self == Self::Silence}),
        );
        match self {
            Self::Silence => {
                Ok(json!({"answer":"Speech interrupted. Keep listening without replying."}))
            }
            Self::Watch(goal) => rt.voice_watch_change(chat, &goal),
            Self::Stop => {
                rt.stop_task();
                rt.cancel_pending_browser(chat);
                Ok(json!({"stopped":true}))
            }
        }
    }
}

impl Voice {
    // Only finalized, turn-matched user speech reaches here. Never dispatch
    // arbitrary transcript text as a tool or treat a correction as approval.
    pub(super) fn transcribed_control(
        &self,
        rt: &Runtime,
        id: &str,
        control: Interruption,
        watch: Option<u64>,
    ) -> Result<Value> {
        let chat = {
            let state = self.call.lock().unwrap();
            let call = state
                .as_ref()
                .filter(|c| c.id == id && c.ready)
                .context("Inactive session")?;
            call.chat.clone()
        };
        if control == Interruption::Stop {
            self.permit(id, "", STOP)?;
        }
        if let Interruption::Watch(goal) = &control {
            if watch.is_none()
                || watch != rt.voice_watch_ticket(&chat)
                || self
                    .restriction
                    .as_ref()
                    .is_some_and(|check| !check("run_desktop_task", &json!({"goal":goal})))
            {
                return Ok(json!({"error":"No matching control watch."}));
            }
            return Ok(rt
                .change_voice_watch_at(watch, goal)
                .unwrap_or_else(|_| json!({"error":"Could not change this watch."})));
        }
        control.apply(rt, id, &chat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
