// A marker is an ordinal in a short-lived, read-only view, never an action target.
use super::*;
use sha2::{Digest, Sha256};

pub(in crate::engine) enum Request {
    Number { buttons: bool },
    Highlight(usize),
    Next,
    Previous,
    Show,
    Clear,
}

pub(super) fn parse(text: &str) -> Option<Task> {
    let core = crate::utterance::core(text).to_ascii_lowercase();
    Some(Task::Markers(match core.as_str() {
        "number the controls in this window" => Request::Number { buttons: false },
        "number the buttons in this window" => Request::Number { buttons: true },
        "next marker" => Request::Next,
        "previous marker" => Request::Previous,
        "show markers again" => Request::Show,
        "clear markers" => Request::Clear,
        _ => {
            let n = core.strip_prefix("highlight number ")?;
            if !matches!(n.as_bytes(), [b'1'..=b'8']) {
                return Some(Task::Invalid(
                    "Try “Highlight number 2” with a number from 1 to 8.",
                ));
            }
            Request::Highlight(usize::from(n.as_bytes()[0] - b'0'))
        }
    }))
}

pub(in crate::engine) struct Map {
    fingerprint: [u8; 32],
    window: (u32, u64),
    deadline: Instant,
    buttons: bool,
    count: usize,
    active: Option<usize>,
}

impl Map {
    fn remaining_ms(&self, now: Instant) -> Result<u64> {
        let ms = self.deadline.saturating_duration_since(now).as_millis() as u64;
        ensure!(ms > 0, STALE);
        Ok(ms)
    }
}

impl Runtime {
    pub(in crate::engine) fn clear_markers(&self) {
        if self.markers.lock().unwrap().take().is_some() {
            self.event("clear_markers", json!({}));
        }
    }
}

fn fingerprint(f: &Frame) -> Result<[u8; 32]> {
    Ok(Sha256::digest(serde_json::to_vec(&(
        &f.window,
        f.document,
        &f.x_page.url,
        &f.targets,
    ))?)
    .into())
}

fn controls(f: &Frame, buttons: bool) -> Result<Vec<&Target>> {
    let mut items: Vec<_> = f
        .targets
        .iter()
        .filter(|t| {
            let role = t.role.trim_start_matches("AX").to_ascii_lowercase();
            !t.editable
                && !t.protected
                && (role == "button"
                    || (!buttons
                        && matches!(
                            role.as_str(),
                            "link" | "tab" | "tabbutton" | "checkbox" | "switch"
                        )))
                && screen_map::layout::describe(t, f.window.bounds, f.document).is_some()
        })
        .collect();
    ensure!(!items.is_empty(), "No eligible controls in this window.");
    items.sort_by(|a, b| {
        a.rect
            .y
            .total_cmp(&b.rect.y)
            .then(a.rect.x.total_cmp(&b.rect.x))
    });
    items.truncate(8);
    for (i, t) in items.iter().enumerate() {
        let r = t.rect;
        ensure!(
            !items[..i].iter().any(|other| {
                let o = other.rect;
                r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h
            }),
            "Controls overlap. Try numbering just the buttons."
        );
    }
    Ok(items)
}

const STALE: &str = "Markers expired or the window changed. Number the controls again.";

impl Run<'_> {
    pub(super) async fn mark_controls(
        &mut self,
        c: &Session<'_>,
        request: Request,
    ) -> Result<Value> {
        ensure!(
            self.origin == Origin::Local,
            "Type marker requests directly in Hover."
        );
        if matches!(self.mode, Mode::DryRun | Mode::Guide) {
            let preview = "Preview numbered guidance in this window without sending input.";
            return Ok(json!({"executed":false,"proposed":preview,"message":preview}));
        }
        ensure!(
            self.mode == Mode::Drive && self.engine.device.supports().platform == "macos",
            "Use Safety mode on Mac."
        );
        let old = {
            let mut saved = self.engine.markers.lock().unwrap();
            if let (Request::Highlight(n), Some(map)) = (&request, saved.as_ref()) {
                map.remaining_ms(Instant::now())?;
                ensure!(*n <= map.count, "Choose a marker from 1 to {}.", map.count);
            }
            saved.take()
        };
        if old.is_some() {
            self.engine.event("clear_markers", json!({}));
        }
        if matches!(request, Request::Clear) {
            return Ok(json!({"executed":false,"answer":"Markers cleared."}));
        }
        ensure!(c.p.screen, "Enable Read the active window.");
        let (buttons, prior) = match request {
            Request::Number { buttons } => (buttons, None),
            _ => {
                let map = old.context(STALE)?;
                map.remaining_ms(Instant::now())?;
                (map.buttons, Some(map))
            }
        };
        self.check_drive_mode()?;
        self.engine
            .event("desktop", json!({"req_id":self.id,"mode":self.mode}));
        if let Some(map) = &prior {
            let dev = self.engine.device.clone();
            let front = tokio::task::spawn_blocking(move || dev.observe_front_window()).await?;
            ensure!(front == Some(map.window), STALE);
        }
        let stamp = fingerprint(&self.gesture_observation().await?)?;
        ensure!(prior.as_ref().is_none_or(|m| m.fingerprint == stamp), STALE);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let f = self.gesture_observation().await?;
        ensure!(
            fingerprint(&f)? == stamp && guard::injection_region(&f).is_none(),
            STALE
        );
        let items = controls(&f, buttons)?;
        let count = items.len();
        let mut map = prior.unwrap_or_else(|| Map {
            count,
            buttons,
            fingerprint: stamp,
            window: (f.window.pid, f.window.id),
            deadline: Instant::now() + Duration::from_secs(30),
            active: None,
        });
        let active = match request {
            Request::Highlight(n) => Some(n),
            Request::Next => Some((map.active.unwrap_or(0) + 1).min(count)),
            Request::Previous => Some((map.active.unwrap_or(count + 1) - 1).max(1)),
            _ => None,
        };
        let answer = if let Some(n) = active {
            let (kind, area) =
                screen_map::layout::describe(items[n - 1], f.window.bounds, f.document)
                    .context(STALE)?;
            format!("Marker {n} of {count} is a {kind} in the {area}. Try Next marker or Previous marker. Nothing clicked.")
        } else {
            format!("Numbered {count} controls in reading order (up to eight). Try Highlight number 1, Next marker or Clear markers. Nothing clicked.")
        };
        let rects: Vec<_> = items.iter().map(|t| t.rect).collect();
        let dev = self.engine.device.clone();
        let targets: Vec<_> = items.into_iter().cloned().collect();
        tokio::task::spawn_blocking(move || -> Result<()> {
            dev.check_dialog(&f.window)?;
            for target in targets {
                dev.check_gesture_target(&f.window, &target)?;
            }
            ensure!(
                dev.observe_front_window() == Some((f.window.pid, f.window.id)),
                STALE
            );
            Ok(())
        })
        .await??;
        self.check_drive_mode()?;
        ensure!(
            self.engine.prefs.read().unwrap().screen,
            "Screen access disabled."
        );
        map.active = active;
        let remaining = map.remaining_ms(Instant::now())?;
        {
            let mut saved = self.engine.markers.lock().unwrap();
            ensure!(self.engine.lock.live(self.ticket), STALE);
            *saved = Some(map);
        }
        self.engine.event(
            "field_markers",
            json!({"rects":rects,"active":active,"remaining_ms":remaining}),
        );
        if !self.engine.lock.live(self.ticket) {
            self.engine.event("clear_markers", json!({}));
            bail!("Stopped");
        }
        Ok(
            json!({"verified":true,"executed":false,"markers":count,"active":active,"answer":answer}),
        )
    }
}

#[test]
fn phase49_followups_do_not_extend_the_original_deadline() {
    let start = Instant::now();
    let map = Map {
        fingerprint: [0; 32],
        count: 2,
        window: (1, 2),
        buttons: false,
        active: Some(2),
        deadline: start + Duration::from_secs(30),
    };
    assert_eq!(map.remaining_ms(start).unwrap(), 30_000);
    assert_eq!(
        map.remaining_ms(start + Duration::from_secs(29)).unwrap(),
        1_000
    );
    assert!(map.remaining_ms(map.deadline).is_err());
}
