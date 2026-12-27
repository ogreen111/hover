//! Explicit pointing and one-off questions, handled before any planner.
use super::*;
use crate::settings::Vessel;
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn parse_point(goal: &str) -> Option<&str> {
    static POINT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?is)^(?:point (?:to|at|out)|circle|highlight|where is|show me where)\s+(?:the\s+)?(.+)$",
        )
        .unwrap()
    });
    let line = crate::utterance::lead(goal);
    let text = crate::utterance::tail(line);
    let label = POINT.captures(text)?.get(1)?.as_str().trim();
    let lower = text.to_ascii_lowercase();
    // Preserve existing text selection, drawing and open-ended help requests.
    if lower.starts_with("highlight ")
        || lower.starts_with("circle ")
        || lower.starts_with("where is ")
        || lower.starts_with("show me where ")
    {
        let end = lower.strip_suffix(" is").unwrap_or(&lower);
        if !end.ends_with(" button") && !end.ends_with(" link") {
            return None;
        }
    }
    let label = if lower.starts_with("show me where ") && lower.ends_with(" is") {
        label.get(..label.len().checked_sub(3)?)?.trim()
    } else {
        label
    };
    (!label.is_empty()).then_some(label)
}

fn position(window: Rect, target: Rect) -> &'static str {
    let (x, y) = target.center();
    let column = ((x - window.x) * 3. / window.w.max(1.)) as usize;
    let row = ((y - window.y) * 3. / window.h.max(1.)) as usize;
    [
        ["top left", "top center", "top right"],
        ["middle left", "center", "middle right"],
        ["bottom left", "bottom center", "bottom right"],
    ][row.min(2)][column.min(2)]
}

impl Run<'_> {
    pub(super) async fn point(&mut self, c: &Session<'_>, label: &str) -> Result<Value> {
        ensure!(
            self.origin != Origin::Mcp,
            "Ask Hover directly to point to a control."
        );
        ensure!(
            self.mode != Mode::Background,
            "Choose a desktop mode to read the active window"
        );
        ensure!(
            c.p.screen,
            "Enable screen access in Connections > Desktop access > Read the active window, then save and ask again."
        );
        ensure!(
            label.len() <= 320 && !label.chars().any(char::is_control),
            "Name one visible button or link."
        );
        let lower = label.to_ascii_lowercase();
        let button = lower.ends_with(" button");
        let link = lower.ends_with(" link");
        let name = if button {
            &label[..label.len() - 7]
        } else if link {
            &label[..label.len() - 5]
        } else {
            label
        };
        let step = Step {
            click: Some(if button {
                ClickBinding::NamedButton
            } else {
                ClickBinding::ExactLabel
            }),
            ..Step::new(format!("Click {name}"))
        };
        self.engine
            .event("desktop", json!({"req_id":self.id,"mode":self.mode}));
        let wanted = name.trim().to_lowercase();
        let mut pinned = None;
        let mut waits = [100, 250].into_iter();
        let f = loop {
            self.ready().await?;
            let observed = self.engine.observe(false).await;
            self.engine.device.release_capture();
            let f = observed?;
            ensure!(
                !f.restricted && !guard::private_frame(&f),
                "Protected window excluded"
            );
            ensure!(!f.browser_alert, "{}", READ_BROWSER_BLOCK);
            ensure!(guard::injection_region(&f).is_none(), "{}", READ_BLOCK);
            ensure!(
                !f.controls_capped && !f.source.contains("(partial)"),
                "I couldn’t find one visible button or link with that exact label. No input sent."
            );
            let identity = (f.window.pid, f.window.id, f.window.title.clone());
            ensure!(
                pinned.get_or_insert(identity.clone()) == &identity,
                "The window changed while I was looking for the control. No input sent."
            );
            // Never wait out ambiguity, a protected match or an incomplete scan.
            if f.window.id == 0
                || f.window.pid == 0
                || f.targets
                    .iter()
                    .any(|t| t.label.trim().to_lowercase() == wanted)
            {
                break f;
            }
            let Some(delay) = waits.next() else {
                bail!("The control still isn't visible. Check the label or scroll it into view. No input sent.");
            };
            tokio::time::sleep(Duration::from_millis(delay)).await;
        };
        let candidates = step.click_candidates(&f).unwrap_or_default();
        let target = candidates
            .first()
            .copied()
            .filter(|t| {
                candidates.len() == 1
                    && t.is_button_or_link()
                    && (!link
                        || t.role.eq_ignore_ascii_case("link")
                        || t.role.eq_ignore_ascii_case("AXLink"))
            })
            .context(
                "I couldn’t find one visible button or link with that exact label. No input sent.",
            )?;
        ensure!(self.engine.lock.live(self.ticket), "Stopped");
        let area = position(f.window.bounds, target.rect);
        self.step = 1;
        let answer = format!("Look at the {area} of the active window. No input sent.");
        self.log(
            "point",
            "Located one control",
            area,
            None,
            None,
            Some(target.rect),
        )?;
        Ok(json!({"answer":answer, "located":true}))
    }
}

pub(super) fn parse_ask(goal: &str) -> Option<(&str, bool)> {
    static ASK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?is)^ask\s+(?:(?P<pair>(?:both\s+)?(?:claude(?:\s+code)?\s+(?:and|&)\s+codex|",
            r"codex\s+(?:and|&)\s+claude(?:\s+code)?))|claude(?:\s+code)?)",
            r"(?:\s*[:,]\s*|\s+(?:to\s+)?|$)(?P<question>.*)$"
        ))
        .unwrap()
    });

    let caps = ASK.captures(crate::utterance::lead(goal))?;
    Some((
        caps.name("question")?.as_str().trim(),
        caps.name("pair").is_some(),
    ))
}

async fn reply(c: &Session<'_>, vessel: Vessel, question: &str) -> Result<String> {
    let prefs = Prefs {
        vessel,
        ..c.p.clone()
    };
    let prompt = format!("A user asks through Hover. Answer the following question in text only. You have no screen, files or tools.\n\n{question}");
    let purpose = if vessel == Vessel::Claude {
        "ask_claude"
    } else {
        "ask_codex"
    };
    let answer = crate::trace::labelled(
        purpose,
        providers::generate(c.http, c.k, &prefs, &prompt, None, false),
    )
    .await?;
    ensure!(
        !guard::injected(&answer),
        "Reply withheld by a local safety check"
    );
    Ok(answer)
}

impl Run<'_> {
    pub(super) async fn ask(
        &mut self,
        c: &Session<'_>,
        question: &str,
        both: bool,
    ) -> Result<Value> {
        ensure!(
            self.origin != Origin::Mcp,
            "Ask Hover directly to contact a model by name."
        );
        ensure!(
            !question.is_empty(),
            "Include a question after the model name."
        );
        ensure!(
            self.mode != Mode::Background,
            "Choose Safety or YOLO to ask a model by name."
        );
        let names = if both { "Claude and Codex" } else { "Claude" };
        let label = format!("Ask {names}");
        if !self.mode.drives_desktop() {
            return Ok(
                json!({"proposed":label,"message":format!("{label}. No question sent."),"needs_drive":self.mode==Mode::DryRun}),
            );
        }
        c.p.require_network()?;
        ensure!(
            !c.k.redactor.secret(question),
            "Remove sensitive values from the task"
        );
        ensure!(
            !question
                .chars()
                .any(|ch| (ch.is_control() && !matches!(ch, '\n' | '\t'))
                    || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
            "Remove hidden control characters from the question."
        );
        // Local review is mandatory even for voice and YOLO. No running
        // conversations, file access, web search or shared provider history.
        self.review(Review {
            nonce: Uuid::new_v4().to_string(),
            req_id: self.id.clone(),
            label,
            context: "Text only · One question".into(),
            reason: if self.origin == Origin::Voice {
                "Text only. Short replies also go to the voice service."
            } else {
                "Only this question will be sent. No screen, files or tools."
            }
            .into(),
            details: question.into(),
            probability: 1.,
            rect: Rect::default(),
            expires: review_expiry(),
        })
        .await?;
        self.check_drive_mode()?;
        self.engine.preferences().require_network()?;
        self.engine.lock.hands_off(self.ticket);
        self.via = format!("{names} · CLI");
        self.log(
            "working",
            &format!("Waiting for {names}"),
            "Text only",
            None,
            None,
            None,
        )?;
        self.ready().await?;
        // Both futures stay in this run. Stop drops them and their CLI children.
        let claude = reply(c, Vessel::Claude, question);
        let (answer, summary, complete) = if both {
            let (a, b) = tokio::join!(claude, reply(c, Vessel::Codex, question));
            ensure!(
                a.is_ok() || b.is_ok(),
                "Neither model answered. Check Claude and Codex in Connections."
            );
            let complete = a.is_ok() && b.is_ok();
            let section = |name: &str, result: Result<String>| match result {
                Ok(text) => format!("**{name}**\n\n{text}"),
                Err(_) => format!("**{name}**\n\nNo usable reply. Check {name} in Connections."),
            };
            let a = section("Claude", a);
            let b = section("Codex", b);
            (
                format!("{a}\n\n{b}"),
                format!("{}\n\n{}", short(&a, 900), short(&b, 900)),
                complete,
            )
        } else {
            let text = claude
                .await
                .context("Claude did not return a usable reply. Check Claude in Connections.")?;
            let summary = short(&text, 1800);
            (text, summary, true)
        };
        self.log(
            "complete",
            if !both {
                "Claude answered"
            } else if complete {
                "Both models answered"
            } else {
                "One of two models answered"
            },
            names,
            None,
            None,
            None,
        )?;
        let mut result = json!({"answer":answer, "model_reply":true});
        if self.origin == Origin::Voice {
            result["speech_summary"] = json!(summary);
        }
        Ok(result)
    }
}
