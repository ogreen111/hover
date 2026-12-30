// Steering is available only between reads of an active control watch.
// A replacement carries one control label, never an executable task.
use super::*;

pub(super) struct PendingWatch {
    ticket: u64,
    id: String,
    replacement: Option<String>,
}

impl Runtime {
    pub fn steer_watch(&self, id: &str, goal: &str) -> Result<()> {
        self.queue_watch_change(goal, |watch| watch.id == id)
    }

    pub(super) fn queue_watch_change(
        &self,
        goal: &str,
        matches: impl FnOnce(&PendingWatch) -> bool,
    ) -> Result<()> {
        let request = crate::utterance::core(goal).to_lowercase();
        let watch = request
            .strip_suffix(" instead")
            .context("End the correction with instead.")?;
        let label = watch
            .strip_prefix("watch for ")
            .context("Name one replacement control.")?;
        ensure!(
            matches!(explicit::spatial::plan(watch), Some(tasks::Task::Guide(_)))
                && !self.secrets().redactor.secret(label),
            "Use one safe control name."
        );
        let mut slot = self.pending_watch.lock().unwrap();
        let pending = slot
            .as_mut()
            .context("No watch is waiting for a control.")?;
        ensure!(
            matches(pending) && self.lock.live(pending.ticket),
            "This watch ended."
        );
        ensure!(
            pending.replacement.is_none(),
            "A change is already pending."
        );
        pending.replacement = Some(label.strip_prefix("the ").unwrap_or(label).to_owned());
        Ok(())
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
        self.queue_watch_change(goal, |watch| ticket == Some(watch.ticket))?;
        Ok(json!({"answer":"Requested a new watch target. No input sent."}))
    }

    pub(super) fn take_watch(&self, ticket: u64) -> Option<String> {
        let mut slot = self.pending_watch.lock().unwrap();
        if slot.as_ref().is_some_and(|w| w.ticket == ticket) {
            return slot.take()?.replacement;
        }
        None
    }
}

impl Run<'_> {
    pub(super) fn offer_watch(&self) {
        if self.origin == Origin::Voice {
            if let Some(chat) = self.chat {
                chat.lock().unwrap().watch_ticket = Some(self.ticket);
            }
        }
        *self.engine.pending_watch.lock().unwrap() = Some(PendingWatch {
            ticket: self.ticket,
            id: self.id.clone(),
            replacement: None,
        });
    }

    pub(super) fn watch_steerable(&self) -> bool {
        self.engine
            .pending_watch
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|w| w.ticket == self.ticket)
    }
}
