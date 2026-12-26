//! Read-only local control pointing. Resolves one exact visible button or link
//! in the active window without sending input or calling a model.
use super::*;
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
        let incomplete = f.source.contains("(partial)") && !f.controls_capped;
        ensure!(
            !incomplete,
            "I couldn’t find one visible button or link with that exact label. No input sent."
        );
        let target = if f.controls_capped {
            let needle = name.trim().to_ascii_lowercase();
            let matches: Vec<&Target> = f
                .targets
                .iter()
                .filter(|t| {
                    t.is_button_or_link()
                        && t.label.trim().to_ascii_lowercase() == needle
                        && (!button
                            || t.role.eq_ignore_ascii_case("button")
                            || t.role.eq_ignore_ascii_case("AXButton"))
                        && (!link
                            || t.role.eq_ignore_ascii_case("link")
                            || t.role.eq_ignore_ascii_case("AXLink"))
                })
                .collect();
            (matches.len() == 1).then(|| matches[0])
        } else {
            let candidates = step.click_candidates(&f).unwrap_or_default();
            candidates.first().copied().filter(|t| {
                candidates.len() == 1
                    && t.is_button_or_link()
                    && (!link
                        || t.role.eq_ignore_ascii_case("link")
                        || t.role.eq_ignore_ascii_case("AXLink"))
            })
        }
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
