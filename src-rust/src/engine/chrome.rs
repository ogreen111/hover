use super::*;
use std::{collections::BTreeSet, sync::LazyLock};

// This recognizes only single-tab requests. It never authorizes an input.
// Exact titles and batches retain their own stricter identity checks.
pub(super) fn current_tab_request(goal: &str) -> bool {
    static CURRENT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^(?:in (?:google )?chrome,? )?close ",
            r"(?:(?:this|that|the|my|a) )?(?:(?:current|active|selected) )?",
            r"(?:(?:(?:google )?chrome|browser) )?tab(?: (?:in|on) (?:google )?chrome)?$"
        ))
        .unwrap()
    });
    CURRENT.is_match(crate::utterance::core(goal))
}

// A disappearing button or a positive planner response is not proof that
// the intended tab disappeared. Preserve strip order and compare twice.
pub(super) fn one_tab_removed(before: &[u64], read: impl FnMut() -> Option<Vec<u64>>) -> bool {
    tabs::ordered_one_tab_removed(before, read)
}

// Accept only a literal title and an explicit browser. Never derive a close
// target from page text, a planner rewrite, or a saved workflow.
pub(super) fn named_tab(said: &str) -> Option<&str> {
    if !cfg!(target_os = "macos") || said.chars().any(char::is_control) {
        return None;
    }
    static REQUEST: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^(?:please |can you |could you |would you )?(?:please )?",
            r"(?:close (?:the )?(.{1,160}) tab (?:in|on) (?:google )?chrome|",
            r"in (?:google )?chrome,? close (?:the )?(.{1,160}) tab)(?: please)?[.!?]?$"
        ))
        .unwrap()
    });
    let caps = REQUEST.captures(said.trim())?;
    let title = caps.get(1).or_else(|| caps.get(2))?.as_str().trim();
    if title.is_empty()
        || matches!(
            title.to_ascii_lowercase().as_str(),
            "active"
                | "current"
                | "this"
                | "that"
                | "last"
                | "first"
                | "next"
                | "other"
                | "selected"
                | "pinned"
        )
    {
        return None;
    }
    Some(title)
}

impl Run<'_> {
    /// A literal scroll targets the window, never a page control. Even when
    /// Safety needs a card, never delegate a different gesture to a planner.
    pub(super) async fn chrome_scroll(
        &mut self,
        c: &Session<'_>,
        mut frame: Frame,
        goal: &str,
        gesture: Gesture,
        label: &str,
    ) -> Result<Value> {
        self.via = "Direct · Shortcut".into();
        self.step = 1;
        ensure!(
            !frame.restricted && !guard::private_frame(&frame),
            "Protected window excluded"
        );
        self.check_instructions(&frame, false)?;
        let step = Step::new(goal);
        let down = match gesture {
            Gesture::Scroll { lines } => lines < 0,
            #[cfg(target_os = "macos")]
            Gesture::ScrollPixels { pixels, .. } => pixels < 0,
            _ => bail!("Expected a scroll"),
        };
        let pick = agent::window_pick(if down { "scroll_down" } else { "scroll_up" });
        let mut verdict = guard::judge_direct_scroll(&frame, &step, &pick, self.mode, self.origin);
        // A page can change while Chrome supplies its controls. One fresh
        // local read may resolve a partial scan. Never retry a blocked action.
        if matches!(&verdict, Verdict::Confirm(why) if why == guard::PARTIAL_REVIEW)
            && !frame.targets.iter().any(|t| t.protected)
            && frame.field_digest.is_empty()
        {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let fresh = self
                .agent_observation(false, Some((frame.window.pid, frame.window.id)))
                .await?;
            ensure!(
                fresh.window == frame.window,
                "Front window changed before shortcut. No input sent."
            );
            ensure!(!guard::private_frame(&fresh), "Protected window excluded");
            frame = fresh;
            verdict = guard::judge_direct_scroll(&frame, &step, &pick, self.mode, self.origin);
        }
        let mut action = Action::resolve(&frame, &step, &pick)?;
        action.gesture = gesture;
        action.target.rect = frame.scroll_rect();
        action.target.label = action.description();
        match verdict {
            Verdict::Allow => {
                let (dev, lock, ticket) = (
                    self.engine.device.clone(),
                    self.engine.lock.clone(),
                    self.ticket,
                );
                platform::validate(&frame, &action, &lock, ticket)?;
                self.check_drive_mode()?;
                let win = frame.window;
                tokio::task::spawn_blocking(move || {
                    dev.focus(&win)?;
                    dev.dispatch(&win, &action, &lock, ticket)
                })
                .await??;
            }
            Verdict::Confirm(_) => {
                // The usual approval nonce, deadline, fresh observation, physical
                // takeover and identity checks apply to this exact scroll.
                if let Some(preview) = self
                    .execute_agent_action(c, &mut frame, &step, &pick, &action, Default::default())
                    .await?
                {
                    return Ok(preview);
                }
            }
            Verdict::Block(reason) => bail!("{reason}"),
            _ => bail!("No clear action was identified. No input sent."),
        }
        self.log("unverified", label, "Direct procedure", None, None, None)?;
        Ok(json!({"answer":label,"message":label,"verified":false}))
    }

    pub(super) async fn close_chrome_tab(&mut self, c: &Session<'_>, title: &str) -> Result<Value> {
        ensure!(
            self.origin != Origin::Mcp,
            "Use Hover directly to close a named Chrome tab."
        );
        ensure!(
            c.p.screen,
            "Turn on Read the active window to identify the tab"
        );
        ensure!(
            self.mode != Mode::Background,
            "Choose a desktop mode to close tabs"
        );
        ensure!(
            std::env::var_os("REFLEXDESK_TARGET_PID").is_none(),
            "This session is limited to the selected application"
        );
        ensure!(
            !guard::injected(title)
                && !guard::private_window(&WindowInfo {
                    title: title.into(),
                    ..Default::default()
                }),
            "Protected tab title"
        );
        self.via = "Direct · Chrome tab".into();
        self.step = 1;
        let proposal = c.k.redactor.display(&format!("Close Chrome tab “{title}”"));
        if !self.mode.drives_desktop() {
            return Ok(
                json!({"message":format!("Preview · {proposal}"),"proposed":proposal,"needs_drive":self.mode==Mode::DryRun}),
            );
        }
        let engine = self.engine;
        engine.device.require_control()?;
        engine.event(
            "desktop",
            json!({"req_id":self.id,"mode":self.mode,"activity":"Checking Chrome tabs"}),
        );
        self.log("routing", &proposal, "", None, None, None)?;
        let mut frame = self.agent_observation(false, None).await?;
        if frame.window.app != "Google Chrome" {
            let dev = engine.device.clone();
            let redactor = c.k.redactor.clone();
            let origin = self.origin;
            if let Ok(tabs::WindowTarget::Bound {
                window: chrome_win,
                needs_activation: true,
                ..
            }) = tokio::task::spawn_blocking(move || {
                tabs::resolve_browser_window(
                    dev.as_ref(),
                    Some("Google Chrome"),
                    None,
                    None,
                    None,
                    origin,
                    &redactor,
                )
            })
            .await?
            {
                let dev = engine.device.clone();
                let win = chrome_win.clone();
                if tokio::task::spawn_blocking(move || dev.activate_window(&win))
                    .await?
                    .unwrap_or(false)
                {
                    frame = self
                        .agent_observation(false, Some((chrome_win.pid, chrome_win.id)))
                        .await?;
                }
            }
        }
        let window = frame.window.clone();
        ensure!(
            window.app == "Google Chrome",
            "Bring the Chrome window with the named tab to the front."
        );
        let dev = engine.device.clone();
        let pinned = window.clone();
        let name = title.to_owned();
        let target =
            tokio::task::spawn_blocking(move || dev.chrome_close_target(&pinned, Some(&name)))
                .await??;
        let original_set: BTreeSet<_> = target.ids.iter().copied().collect();
        let original_ordered = target.ids.clone();
        let remaining_ordered: Vec<u64> = original_ordered
            .iter()
            .copied()
            .filter(|&id| id != target.tab)
            .collect();
        ensure!(
            original_set.len() > 1
                && original_set.len() == original_ordered.len()
                && !original_set.contains(&0)
                && remaining_ordered.len() + 1 == original_ordered.len()
                && target.rect.valid()
                && window.bounds.contains(target.rect.center()),
            "Could not verify the Chrome tab and its Close button."
        );
        let step = Step::new(format!("Close the {title} tab in Chrome"));
        let pick = agent::window_pick("chrome_close");
        frame.targets.push(Target {
            id: pick.choice.clone(),
            label: "Close".into(),
            context: title.into(),
            role: "AXButton".into(),
            rect: target.rect,
            ..Default::default()
        });
        let deadline = match guard::judge(&frame, &step, &pick, self.mode, self.origin, false) {
            Verdict::Allow => None,
            Verdict::Confirm(reason) => {
                self.log("review", &proposal, &reason, None, None, Some(target.rect))?;
                Some(
                    self.review(Review {
                        nonce: Uuid::new_v4().to_string(),
                        req_id: self.id.clone(),
                        label: proposal,
                        context: "Google Chrome".into(),
                        reason,
                        details: "Close one tab. Unsaved work may be lost.".into(),
                        probability: 0.,
                        rect: target.rect,
                        expires: review_expiry(),
                    })
                    .await?,
                )
            }
            Verdict::Block(reason) => bail!("{reason}"),
            _ => bail!("Could not validate the Chrome tab."),
        };
        let action = Action::resolve(&frame, &step, &pick)?;
        self.before_input(&window, &frame.page_digest, &action, deadline, false, |latest| {
            ensure!(
                latest.window == window,
                "Chrome window changed before closing. No input sent."
            );
            Ok(())
        })
        .await?;
        let (dev, lock, ticket) = (engine.device.clone(), engine.lock.clone(), self.ticket);
        let pinned = window.clone();
        let name = title.to_owned();
        tokio::task::spawn_blocking(move || {
            dev.press_chrome_close(&pinned, Some(&name), &target, &lock, ticket)
        })
        .await??;

        // Only observe after the single press. A dialog or delayed result must
        // never turn into another press, even for a second tab with this title.
        let start = Instant::now();
        let read_ids = || {
            let dev = engine.device.clone();
            let pinned = window.clone();
            tokio::task::spawn_blocking(move || post_tabs::tab_ids_ordered(dev.as_ref(), &pinned))
        };
        for at in [0, 30, 90, 200, 400, 700, 1100] {
            tokio::time::sleep(Duration::from_millis(at).saturating_sub(start.elapsed())).await;
            self.ready().await?;
            let now = read_ids().await??;
            if now == remaining_ordered {
                tokio::time::sleep(Duration::from_millis(tabs::SETTLE_DELAY_MS)).await;
                self.ready().await?;
                ensure!(
                    read_ids().await?? == remaining_ordered,
                    "Chrome tabs changed unexpectedly. Check the tab strip."
                );
                let answer = "Closed the named Chrome tab.";
                self.log(
                    "verified",
                    answer,
                    "Verified exact tab removal and remaining ordered tab identities",
                    None,
                    None,
                    None,
                )?;
                return Ok(json!({"answer":answer,"closed":1,"verified":true}));
            }
            ensure!(
                now == original_ordered,
                "Chrome tabs changed unexpectedly. Check the tab strip."
            );
        }
        bail!("Chrome did not verify the tab closure. Check for an unsaved-changes dialog.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_tab_requests_exclude_named_tabs_batches_and_compound_tasks() {
        for text in [
            "Can you close this tab?",
            "Close my current Chrome tab",
            "Close the active tab in Chrome",
            "In Google Chrome, close this tab",
        ] {
            assert!(current_tab_request(text), "{text}");
        }
        for text in [
            "Close the Example Domain tab in Chrome",
            "Close those tabs",
            "Close this tab and open Notes",
            "Do not close this tab",
            "How do I close this tab?",
            "Close this Terminal tab",
            "Close Chrome",
        ] {
            assert!(!current_tab_request(text), "{text}");
        }
    }
}
