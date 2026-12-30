// One typed gesture, tied to the active window. No planner or retry.
use super::*;

pub(in crate::engine) enum Request {
    Double(String),
    Drag(String, String),
    Key(&'static str),
}

fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.chars().all(|c| c.is_alphanumeric() || " '-_".contains(c))
        && !s
            .split_whitespace()
            .any(|w| matches!(w, "then" | "and" | "to"))
        && !guard::danger(s)
        && !guard::injected(s)
}

pub(super) fn parse(text: &str) -> Option<Task> {
    let core = crate::utterance::core(text);
    if !matches!(
        core.split_whitespace()
            .next()?
            .to_ascii_lowercase()
            .as_str(),
        "double" | "double-click" | "drag" | "press"
    ) {
        return None;
    }
    let normalized = core
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if normalized.starts_with("double ") && !normalized.starts_with("double click ") {
        return None;
    }
    if !normalized.contains(" in this window") {
        return None;
    }
    let invalid =
        Task::Invalid("Use one double click, drag or supported keyboard shortcut in this window.");
    let Some(goal) = normalized
        .strip_suffix(" in this window")
        .filter(|_| !text.contains(char::is_control))
    else {
        return Some(invalid);
    };
    let request = if let Some(name) = goal
        .strip_prefix("double click ")
        .or_else(|| goal.strip_prefix("double-click "))
    {
        if !label(name) {
            return Some(invalid);
        }
        Request::Double(name.into())
    } else if let Some(pair) = goal.strip_prefix("drag ") {
        let Some((a, b)) = pair.split_once(" to ") else {
            return Some(invalid);
        };
        if a == b || !label(a) || !label(b) {
            return Some(invalid);
        }
        Request::Drag(a.into(), b.into())
    } else if let Some(keys) = goal.strip_prefix("press ") {
        Request::Key(match keys {
            "command f" | "command+f" | "cmd+f" => "find",
            "command a" | "command+a" | "cmd+a" => "select_all",
            "tab" => "tab",
            "escape" => "escape",
            "left arrow" => "left",
            "right arrow" => "right",
            "up arrow" => "up",
            "down arrow" => "down",
            _ => {
                return Some(Task::Invalid(
                    "Choose Tab, Escape, an arrow key, Command F or Command A in this window.",
                ))
            }
        })
    } else {
        return Some(invalid);
    };
    Some(Task::Gesture(request))
}

fn target<'a>(f: &'a Frame, name: &str) -> Result<&'a Target> {
    let mut hits = f
        .targets
        .iter()
        .filter(|t| t.label.trim().to_lowercase() == name);
    let t = hits.next().context("No matching control in this window.")?;
    ensure!(
        hits.next().is_none(),
        "More than one control has that name."
    );
    ensure!(
        !t.editable
            && !t.protected
            && !guard::danger(&t.context)
            && screen_map::layout::describe(t, f.window.bounds, f.document).is_some()
            && matches!(
                t.role
                    .trim_start_matches("AX")
                    .to_ascii_lowercase()
                    .as_str(),
                "button" | "link" | "row" | "tablerow" | "listitem" | "cell" | "tab" | "tabbutton"
            ),
        "That control is unsafe, clipped or unsupported."
    );
    Ok(t)
}

impl Run<'_> {
    pub(in crate::engine) async fn gesture_observation(&mut self) -> Result<Frame> {
        self.ready().await?;
        ensure!(
            self.engine.prefs.read().unwrap().screen,
            "Screen access disabled."
        );
        let frame = self
            .engine
            .observe_with(|dev| dev.observe_accessibility())
            .await?;
        let f = self.check_agent_frame(frame)?;
        ensure!(
            f.source == "Accessibility"
                && f.window.pid != 0
                && f.window.id != 0
                && f.window.bounds.valid()
                && !f.browser_alert
                && !f.controls_capped
                && !guard::private_frame(&f)
                && !guard::sensitive_window(&f.window)
                && !f.targets.iter().any(|t| t.protected),
            "A complete, safe Accessibility view is required."
        );
        Ok(f)
    }

    pub(super) async fn direct_gesture(
        &mut self,
        c: &Session<'_>,
        request: Request,
    ) -> Result<Value> {
        ensure!(
            self.origin == Origin::Local,
            "Type this gesture directly in Hover."
        );
        let description = match &request {
            Request::Double(name) => format!("Double click {name}"),
            Request::Drag(a, b) => format!("Drag {a} to {b}"),
            Request::Key(key) => format!(
                "Press {}",
                match *key {
                    "find" => "Command F",
                    "select_all" => "Command A",
                    other => other,
                }
            ),
        };
        ensure!(
            !c.k.redactor.secret(&description),
            "Use plain control names."
        );
        if matches!(self.mode, Mode::DryRun | Mode::Guide) {
            let preview =
                format!("Review before sending one gesture in the active window. {description}.");
            return Ok(json!({"message":preview,"proposed":preview}));
        }
        ensure!(
            self.mode == Mode::Drive
                && c.p.screen
                && self.engine.device.supports().platform == "macos",
            "Use Safety mode with screen access on Mac."
        );
        self.check_drive_mode()?;
        self.engine.device.require_control()?;
        self.engine
            .event("desktop", json!({"req_id":self.id,"mode":self.mode}));
        self.via = "Direct · Reviewed gesture".into();
        self.sequence_started = true;
        self.step = 1;
        let mut f = self.gesture_observation().await?;
        let mut step = Step::new(description);
        let pick = match request {
            Request::Key(key) => {
                step.hotkey = Some(key.into());
                agent::window_pick("window")
            }
            Request::Double(name) => {
                let source = target(&f, &name)?;
                step.goal = format!("Double click {}", source.label.trim());
                step.double = true;
                agent::window_pick(&source.id)
            }
            Request::Drag(from, to) => {
                let a = target(&f, &from)?;
                let b = target(&f, &to)?;
                let (r, s) = (a.rect, b.rect);
                ensure!(
                    r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y,
                    "The drag endpoints overlap."
                );
                step.goal = format!("Drag {} to {}", a.label.trim(), b.label.trim());
                step.drag_to = Some(b.id.clone());
                agent::window_pick(&a.id)
            }
        };
        ensure!(!c.k.redactor.secret(&step.goal), "Use plain control names.");
        step.valid()?;
        let action = Action::resolve(&f, &step, &pick)?;
        let mut checks = agent::ActionChecks::default();
        checks.direct_gesture = true;
        if let Some(preview) = self
            .execute_agent_action(c, &mut f, &step, &pick, &action, checks)
            .await?
        {
            return Ok(preview);
        }
        self.log(
            "sent",
            "Reviewed gesture sent",
            "App effect unverified",
            None,
            None,
            None,
        )?;
        Ok(
            json!({"dispatched":true,"verified":false,"answer":"Gesture sent once. Check the app for the result."}),
        )
    }
}
