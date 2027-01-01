//! Explicit pointing and one-off questions, handled before any planner.
pub(super) mod spatial;
use super::*;
use crate::settings::Vessel;
use regex::Regex;
use std::sync::LazyLock;

const EARLY_VISION: i64 = 2;

pub(super) fn recovery_command(text: &str) -> bool {
    text.split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("/recovery"))
}

fn recovery_app(words: &[&str]) -> Result<&'static str> {
    let requested = words.join(" ");
    crate::store::RECOVERY_APPS
        .iter()
        .copied()
        .find(|app| app.eq_ignore_ascii_case(&requested))
        .context("Use a supported app name such as Notes or Google Chrome.")
}

fn early_vision(score: i64, preference: Option<&str>) -> bool {
    match preference {
        Some("early") => true,
        Some("standard") => false,
        _ => score >= EARLY_VISION,
    }
}

pub(super) fn recovery_status(store: &Store, text: &str) -> Result<Value> {
    match text
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .as_slice()
    {
        [_] | [_, "status"] => {}
        [_, "on"] => store.set_recovery_enabled(true)?,
        [_, "off"] => store.set_recovery_enabled(false)?,
        [_, "prefer", timing, app @ ..] => {
            ensure!(store.recovery_enabled()?, "Type /recovery on first.");
            store.set_point_preference(recovery_app(app)?, timing)?;
        }
        [_, "forget", app @ ..] => store.forget_point_app(recovery_app(app)?)?,
        _ => bail!("Try /recovery on, off, status, prefer early Notes, or forget Notes."),
    }
    let enabled = store.recovery_enabled()?;
    let scores = store.recovery_scores()?;
    let preferences = store.point_preferences()?;
    let workflows = store.workflow_outcomes()?;
    let mut answer = if enabled {
        "Recovery memory is on. Use /recovery prefer early Notes, replacing early with standard or auto as needed. Type /recovery forget Notes to reset one app or /recovery off to erase all recovery memory.".to_owned()
    } else {
        "Recovery memory is off. Type /recovery on to learn local pointing and saved workflow outcomes.".to_owned()
    };
    for &app in crate::store::RECOVERY_APPS {
        let score = scores.iter().find(|(a, _)| a == app).map(|x| x.1);
        let preference = preferences
            .iter()
            .find(|(a, _)| a == app)
            .map(|x| x.1.as_str());
        if score.is_none() && preference.is_none() {
            continue;
        }
        let score = score.unwrap_or_default();
        let strategy = if early_vision(score, preference) {
            "earlier text recognition"
        } else {
            "standard timing"
        };
        answer.push_str(&format!(
            "\n{app} ({score:+}) · {strategy} ({})",
            preference.unwrap_or("auto")
        ));
    }
    for (name, verified, misses) in &workflows {
        answer.push_str(&format!(
            "\n{name} · {verified} verified · {misses} consecutive unverified"
        ));
        if *misses >= workflow::PAUSE_AFTER {
            answer.push_str(" · automatic matching paused. Run by name to verify again.");
        }
    }
    Ok(
        json!({"answer":answer, "enabled":enabled, "scores":scores,"preferences":preferences,"workflows":workflows}),
    )
}

const POINT_BLOCK: &str = "Could not verify one safe, visible button. No input sent.";

pub(super) fn visual_request(goal: &str) -> Result<Option<&str>> {
    // Reserve the attempt before parsing the label. Any suffix can be a second command.
    static CLAUSE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?is)(?:^|[^\w\s]\s*|[\r\n]\s*|\b(?:and|then|also|plus)\s+)point\s+(?:to|at)\b",
            r".*?\bvisually\b"
        ))
        .unwrap()
    });
    // In "resources for visually impaired users", visually modifies impaired.
    static MODIFIER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\bfor\s+(?:the\s+)?visually\s+impaired\b").unwrap()
    });
    static LABEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^point to (?:the )?([a-z0-9][a-z0-9 _'-]{0,47}?) visually$").unwrap()
    });
    let lead = crate::utterance::lead(goal);
    if !CLAUSE.is_match(&MODIFIER.replace_all(lead, "for users")) {
        return Ok(None);
    }
    let label = LABEL
        .captures(crate::utterance::core(goal))
        .and_then(|c| c.get(1))
        .context("Type Point to Refresh visually, using one button label.")?
        .as_str();
    ensure!(
        !goal.contains(char::is_control)
            && !guard::danger(label)
            && !guard::injected(label)
            && !label.split_whitespace().any(|s| matches!(
                s.to_ascii_lowercase().as_str(),
                "click"
                    | "press"
                    | "type"
                    | "tap"
                    | "then"
                    | "and"
                    | "visually"
                    | "drag"
                    | "scroll"
            )),
        POINT_BLOCK
    );
    Ok(Some(label))
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.valid()
        && outer.valid()
        && inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.w <= outer.x + outer.w
        && inner.y + inner.h <= outer.y + outer.h
}

const PLUS_BLOCK: &str = "Could not confirm one circled plus beside that text. Nothing clicked.";
const SQUARE_BLOCK: &str = "Could not confirm a single solid square beside that text. Nothing clicked.";

#[cfg(all(target_os = "macos", feature = "desktop"))]
pub(crate) fn square_match(
    frame: &Frame,
    words: &[(Target, Option<Rect>)],
    label: &str,
    redactor: &guard::Redactor,
) -> Result<(Rect, Rect, Rect)> {
    let (anchor, pair, mark, _) = shape_match(frame, words, label, redactor, None)?;
    Ok((anchor, pair, mark))
}

// Vision sometimes reports the ink of the independently detected ring as
// a separate "+" word. Allow only conversion noise at the ring boundary.
fn plus_glyph_fits(glyph: Rect, mark: Rect) -> bool {
    const EPS: f64 = 0.00001;
    let (x, y) = glyph.center();
    let (mx, my) = mark.center();
    glyph.w.min(glyph.h) >= mark.w * 0.75
        && (glyph.w - glyph.h).abs() <= 2. + EPS
        && (x - mx).abs() <= 1. + EPS && (y - my).abs() <= 1. + EPS
        && glyph.x >= mark.x - EPS && glyph.y >= mark.y - EPS
        && glyph.x + glyph.w <= mark.x + mark.w + EPS
        && glyph.y + glyph.h <= mark.y + mark.h + EPS
}

fn shape_match(
    frame: &Frame,
    words: &[(Target, Option<Rect>)],
    label: &str,
    redactor: &guard::Redactor,
    plus: Option<&str>,
) -> Result<(Rect, Rect, Rect, Option<(String, Rect)>)> {
    let blocked = if plus.is_some() { PLUS_BLOCK } else { SQUARE_BLOCK };
    let bounds = frame.window.bounds;
    let wanted = visual_phrase::normalized(label);
    ensure!(!wanted.is_empty() && words.len() <= 64, blocked);
    let mentions = |s: &str| visual_phrase::normalized(s).contains(&wanted);
    let mut matches = words.iter().filter(|(t, _)| mentions(&t.label));
    let (word, mark) = matches.next().context(blocked)?;
    let mark = mark.context(blocked)?;
    let anchor = word.rect;
    let side = plus.unwrap_or("right of");
    let gap = match side {
        "left of" => anchor.x - (mark.x + mark.w),
        "above" => anchor.y - (mark.y + mark.h),
        "below" => mark.y - (anchor.y + anchor.h),
        _ => mark.x - (anchor.x + anchor.w),
    };
    let x = anchor.x.min(mark.x);
    let y = anchor.y.min(mark.y);
    let pair = Rect {
        x, y, w: (anchor.x + anchor.w).max(mark.x + mark.w) - x,
        h: (anchor.y + anchor.h).max(mark.y + mark.h) - y,
    };
    let sizes = if plus.is_some() { 24.0..=36.0 } else { 20.0..=40.0 };
    ensure!(
        matches.next().is_none() && word.context.is_empty()
            && visual_phrase::normalized(&word.label) == wanted
            && mark.valid() && mark.w == mark.h && sizes.contains(&mark.w)
            && gap >= 6. && screen_map::adjacent(anchor, mark, side)
            && inside(pair, bounds) && pair.x > bounds.x && pair.y > bounds.y
            && pair.x + pair.w < bounds.x + bounds.w && pair.y + pair.h < bounds.y + bounds.h,
        blocked
    );
    let overlaps = |r| platform::covers(r, pair, true, false, false);
    let mut text = String::new();
    let mut glyph = None;
    for (t, other) in words {
        ensure!(t.role == "ocr" && !t.editable && !t.protected && inside(t.rect, bounds)
            && !t.label.trim().is_empty(), blocked);
        if plus.is_some() && t.label == "+" {
            ensure!(words.len() == 2 && other.is_none() && t.context.is_empty()
                && plus_glyph_fits(t.rect, mark), blocked);
            glyph = Some((word.label.clone(), t.rect));
        } else if !std::ptr::eq(t, word) {
            ensure!(!overlaps(t.rect) && !other.is_some_and(overlaps), blocked);
        }
        text.push_str(&t.label);
        text.push(' ');
    }
    ensure!(!guard::danger(&text) && !guard::injected(&text) && !redactor.secret(&text)
        && guard::injection_region(frame).is_none(), blocked);
    for t in frame.targets.iter().chain(&frame.scene_signals).chain(&frame.icon_evidence) {
        ensure!(!mentions(&t.label) && !overlaps(t.rect), blocked);
    }
    for span in &frame.spans {
        // The AX window title itself spans the entire window.
        ensure!(!mentions(&span.text) && (!overlaps(span.rect)
            || (span.rect == bounds && span.text == frame.window.title)), blocked);
    }
    Ok((anchor, pair, mark, glyph))
}

fn button_match(
    frame: &Frame,
    words: &[(Target, Option<Rect>)],
    label: &str,
    redactor: &guard::Redactor,
) -> Result<(Rect, Option<Rect>, Target)> {
    let wanted = visual_phrase::normalized(label);
    let exact = |s: &str| visual_phrase::normalized(s) == wanted;
    // Decorations and longer captions can create ambiguity. Only the
    // original exact label can ever supply the point.
    let tokens = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|part| !part.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    let needle = tokens(&wanted);
    ensure!(!needle.is_empty(), POINT_BLOCK);
    let contains_label = |s: &str| tokens(s).windows(needle.len()).any(|w| w == needle);
    let mut matches = words.iter().filter(|(t, _)| contains_label(&t.label));
    let (word, detected) = matches.next().context(POINT_BLOCK)?;
    // OCR can locate a label, but cannot establish that a badge is a button.
    // Always hit-test the actual indexed AX frame, never an inferred border.
    let button = frame
        .targets
        .iter()
        .find(|t| exact(&t.label))
        .context(POINT_BLOCK)?;
    ensure!(
        word.context.is_empty()
            && exact(&word.label)
            && matches.next().is_none()
            && !button.id.is_empty()
            && button.role == "AXButton"
            && button.is_button_or_link()
            && inside(word.rect, button.rect)
            && inside(button.rect, frame.window.bounds)
            && (44.0..=320.0).contains(&button.rect.w)
            && (22.0..=72.0).contains(&button.rect.h),
        POINT_BLOCK
    );
    if let Some(border) = *detected {
        ensure!(
            inside(word.rect, border)
                && inside(border, frame.window.bounds)
                && (44.0..=320.0).contains(&border.w)
                && (22.0..=72.0).contains(&border.h)
                && (button.rect.x - border.x).abs() <= 3.
                && (button.rect.y - border.y).abs() <= 3.
                && (button.rect.w - border.w).abs() <= 6.
                && (button.rect.h - border.h).abs() <= 6.,
            POINT_BLOCK
        );
    } else {
        // Standard native bezels often lack a solid border.
        let (x, y) = button.rect.center();
        let (tx, ty) = word.rect.center();
        ensure!((x - tx).abs() <= 6. && (y - ty).abs() <= 5., POINT_BLOCK);
    }
    let overlaps = |r| {
        platform::covers(r, button.rect, true, false, false)
            || detected.is_some_and(|border| platform::covers(r, border, true, false, false))
    };
    let mut text = String::new();
    for (t, _) in words {
        ensure!(
            t.role == "ocr"
                && t.rect.valid()
                && !t.protected
                && !t.editable
                && (std::ptr::eq(t, word) || !overlaps(t.rect)),
            POINT_BLOCK
        );
        text.push_str(&t.label);
        text.push(' ');
    }
    ensure!(
        !guard::danger(&text) && !guard::injected(&text) && !redactor.secret(&text),
        POINT_BLOCK
    );
    if wanted.contains(' ') {
        let ocr = Frame {
            window: frame.window.clone(),
            targets: words.iter().map(|(t, _)| t.clone()).collect(),
            ..Default::default()
        };
        ensure!(
            visual_phrase::split_label(&ocr, label)?.is_none(),
            POINT_BLOCK
        );
    }
    for t in &frame.targets {
        ensure!(
            std::ptr::eq(t, button) || (!contains_label(&t.label) && !overlaps(t.rect)),
            POINT_BLOCK
        );
    }
    // A monitor scan can report the same button caption as a span and as
    // static text. Neither representation can supply the button itself.
    let caption = |text: &str, rect: Rect| {
        exact(text)
            && inside(rect, button.rect)
            && detected.is_none_or(|border| inside(rect, border))
    };
    for signal in &frame.scene_signals {
        if contains_label(&signal.label) || overlaps(signal.rect) {
            ensure!(
                signal.role == "AXStaticText"
                    && !signal.editable
                    && !signal.protected
                    && caption(&signal.label, signal.rect),
                POINT_BLOCK
            );
        }
    }
    for span in &frame.spans {
        if contains_label(&span.text) || overlaps(span.rect) {
            ensure!(caption(&span.text, span.rect), POINT_BLOCK);
        }
    }
    Ok((word.rect, *detected, button.clone()))
}

#[test]
fn phase153_decorated_duplicates_block_but_never_select() {
    let rect = Rect {
        x: 10.,
        y: 10.,
        w: 100.,
        h: 36.,
    };
    let mut f = Frame::default();
    f.window.id = 1;
    f.window.bounds = Rect {
        x: 0.,
        y: 0.,
        w: 500.,
        h: 400.,
    };
    let word = Target {
        role: "ocr".into(),
        label: "Refresh".into(),
        rect: Rect {
            x: 30.,
            y: 18.,
            w: 60.,
            h: 20.,
        },
        ..Default::default()
    };
    let good = (word.clone(), Some(rect));
    let check = |f: &Frame, words: &[_]| {
        button_match(f, words, "Refresh", &guard::Redactor::default()).is_ok()
    };
    assert!(!check(&f, std::slice::from_ref(&good)));
    f.targets.push(Target {
        role: "AXButton".into(),
        label: "Refresh".into(),
        rect,
        ..Default::default()
    });
    f.index().unwrap();
    assert!(check(&f, std::slice::from_ref(&good)));
    for label in [
        "Refresh…",
        "Refresh ›",
        "Refresh v",
        "C Refresh",
        "⟳ Refresh ›",
        "Refresh feed",
    ] {
        let mut other = word.clone();
        other.label = label.into();
        assert!(!check(&f, &[(other.clone(), Some(rect))]), "{label}");
        other.rect.x += 200.;
        assert!(
            !check(&f, &[good.clone(), (other.clone(), None)]),
            "{label}"
        );
        other.role = "AXButton".into();
        f.targets.push(other);
        assert!(!check(&f, std::slice::from_ref(&good)), "{label}");
        f.targets.pop();
    }
}

impl Runtime {
    // Only explicit settings changes and interactive reveals can get a head
    // start. A synchronous caller without a runtime leaves this to the request.
    pub fn prime_button_vision(&self) {
        if self.button_vision.get().is_none()
            && tokio::runtime::Handle::try_current().is_ok()
            && self.lock.state() == "idle"
            && self.button_vision_allowed(&self.preferences())
        {
            self.button_vision_ready();
        }
    }

    pub(crate) fn button_vision_preferences(p: &Prefs) -> bool {
        p.local_only && p.vessel == Vessel::Local && p.screen && p.pixels
    }

    fn button_vision_allowed(&self, p: &Prefs) -> bool {
        Self::button_vision_preferences(p)
            && *self.mode.lock().unwrap() == Mode::Drive
            && self.device.supports().platform == "macos"
            && self.device.permissions().capture
    }

    // Keep the original receiver unread. Each waiter sees the single completion,
    // even if Stop detached an earlier waiter while Vision compiled its model.
    fn button_vision_ready(&self) -> tokio::sync::watch::Receiver<()> {
        self.button_vision
            .get_or_init(|| {
                let device = self.device.clone();
                let (done, ready) = tokio::sync::watch::channel(());
                tokio::task::spawn_blocking(move || {
                    device.prepare_button_vision();
                    done.send_replace(());
                });
                ready
            })
            .clone()
    }
}

impl Run<'_> {
    pub(super) async fn visual_point(&mut self, label: &str, prefs: &Prefs) -> Result<Value> {
        let engine = self.engine;
        let seq = engine.lock.sequence();
        let ticket = self.ticket;
        let mode = self.mode;
        let check = || -> Result<()> {
            ensure!(
                engine.lock.live(ticket) && engine.lock.sequence() == seq,
                "Stopped"
            );
            ensure!(
                mode == Mode::Drive
                    && signature(engine.preferences()) == signature(prefs)
                    && engine.button_vision_allowed(prefs),
                "Use Device only and Safety with window images enabled on Mac."
            );
            Ok(())
        };
        check()?;
        let keys = engine.secrets();
        ensure!(!keys.redactor.secret(label), POINT_BLOCK);
        let lower = label.to_ascii_lowercase();
        let (plus, anchor) = if let Some(rest) = lower.strip_prefix("circled plus ") {
            let rest = rest.strip_prefix("to the ").filter(|s| s.starts_with("right of ") || s.starts_with("left of ")).unwrap_or(rest);
            let (side, anchor) = ["right of", "left of", "above", "below"].into_iter()
                .find_map(|side| Some((side, rest.strip_prefix(side)?.strip_prefix(' ')?)))
                .context(PLUS_BLOCK)?;
            (Some(side), Some(anchor))
        } else {
            (None, lower.strip_prefix("solid square right of "))
        };
        let shape = anchor.is_some();
        let (blocked, goal, progress) = if plus.is_some() {
            (PLUS_BLOCK, "Point to a circled plus", "Checking the same circled plus again")
        } else if shape {
            (SQUARE_BLOCK, "Point to a visible square", "Checking the same square again")
        } else {
            (POINT_BLOCK, "Point to a visible button", "Checking the same button again")
        };
        let label = if let Some(anchor) = anchor {
            ensure!(anchor.len() >= 3 && anchor.bytes().all(|b| b.is_ascii_alphanumeric())
                && !keys.redactor.secret(anchor) && !guard::danger(anchor), blocked);
            anchor
        } else {
            label
        };
        engine.event("request", json!({"req_id":self.id,"controlTicket":self.ticket.to_string(),"goal":goal,"pointOnly":true,"desktop":true,"widget":false}));
        engine.event("desktop", json!({"req_id":self.id,"mode":self.mode}));
        // Pin before the cold start. Return command-bar activation once and
        // revalidate the window after warming Vision on synthetic pixels.
        let pin = self.finish_read(None).await?.window;
        check()?;
        self.report(0, 2, "running", "Preparing local text recognition");
        let device = engine.device.clone();
        let target = pin.clone();
        let lock = engine.lock.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            ensure!(lock.live(ticket) && lock.sequence() == seq, "Stopped");
            device.focus(&target)?;
            ensure!(lock.live(ticket) && lock.sequence() == seq, "Stopped");
            Ok(())
        })
        .await??;
        engine
            .interruptible(async {
                check()?;
                engine
                    .button_vision_ready()
                    .changed()
                    .await
                    .context(blocked)
            })
            .await?;
        let mut first = None;
        let started = Instant::now();
        for pass in 0..2 {
            if pass == 1 {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            check()?;
            let start = if plus.is_some() { started } else { Instant::now() };
            ensure!(start.elapsed() <= Duration::from_secs(5), blocked);
            let frame = self.finish_read(Some(&pin)).await?;
            check()?;
            ensure!(
                frame.source == "Accessibility"
                    && !guard::danger(&frame.all_text())
                    && !frame.scene_signals.iter().any(|t| guard::danger(&t.label)
                        || guard::danger(&t.context)
                        || matches!(t.role.as_str(), "AXSheet" | "AXDialog" | "AXMenu")),
                blocked
            );
            let window = pin.clone();
            let device = engine.device.clone();
            let lock = engine.lock.clone();
            let words = tokio::task::spawn_blocking(move || {
                ensure!(lock.live(ticket) && lock.sequence() == seq, "Stopped");
                if let Some(side) = plus { device.circled_plus_words(&window, side) }
                else if shape { device.square_words(&window) }
                else { device.button_words(&window) }
            })
            .await??;
            check()?;
            let (evidence, visible, rect) = if shape {
                let (anchor, pair, rect, glyph) = shape_match(&frame, &words, label, &keys.redactor, plus)?;
                ((anchor, Some(rect), None, glyph), pair, rect)
            } else {
                let (word, border, button) = button_match(&frame, &words, label, &keys.redactor)?;
                let rect = button.rect;
                ((word, border, Some(button), None), rect, rect)
            };
            let device = engine.device.clone();
            let window = frame.window.clone();
            let target = evidence.2.clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                device.check_dialog(&window)?;
                if let Some(target) = target {
                    device.check_gesture_target(&window, &target)
                        .map_err(|_| anyhow::anyhow!(blocked))?;
                }
                ensure!(
                    device.observe_front_window() == Some((window.pid, window.id))
                        && device.point_visible(&window, visible),
                    blocked
                );
                Ok(())
            })
            .await??;
            check()?;
            ensure!(start.elapsed() <= Duration::from_secs(5), blocked);
            if let Some(before) = &first {
                ensure!(before == &evidence, blocked);
                let area = position(frame.window.bounds, rect);
                engine.event(
                    "icon_point",
                    json!({"req_id":self.id,"phase":"point","rect":rect}),
                );
                if shape {
                    let description = match plus {
                        Some("right of") => "circled plus to the right of",
                        Some("left of") => "circled plus to the left of",
                        Some("above") => "circled plus above",
                        Some("below") => "circled plus below",
                        _ => "solid square to the right of",
                    };
                    return Ok(json!({"located":true,"executed":false,"verified":false,"pointOnly":true,
                        "visual":true,"evidence":"visual","area":area,
                        "answer":format!("I see a {description} the text in the {area}. Nothing clicked.")}));
                }
                return Ok(
                    json!({"located":true,"executed":false,"pointOnly":true,"visual":false,
                    "area":area,"answer":format!("Look in the {area} of the window. No input sent.")}),
                );
            }
            self.report(1, 2, "running", progress);
            first = Some(evidence);
        }
        bail!(blocked)
    }
}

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

pub(super) fn parse_seek(goal: &str) -> Option<(&str, bool, bool)> {
    static SEEK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^scroll (down|up) to find (and click )?(?:the )?",
            r"([\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79} (?:button|link))$"
        ))
        .unwrap()
    });
    let text = crate::utterance::tail(crate::utterance::lead(goal));
    let m = SEEK.captures(text)?;
    Some((
        m.get(3)?.as_str(),
        m[1].eq_ignore_ascii_case("down"),
        m.get(2).is_some(),
    ))
}

// Only consulted after exact control and visual reads have been exhausted.
fn point_synonym<'a>(
    f: &'a Frame,
    wanted: &str,
    button: bool,
    link: bool,
) -> Result<Option<&'a Target>> {
    let aliases: &[&str] = match wanted {
        "back" => &["go back", "←", "‹"],
        "forward" => &["go forward", "→", "›"],
        "close" => &["close window", "×", "✕", "✖"],
        "settings" => &["preferences", "open settings", "⚙", "⚙️"],
        "preferences" => &["settings"],
        "refresh" => &["reload", "reload page", "↻", "⟳"],
        "reload" => &["refresh", "reload page", "↻", "⟳"],
        "search" => &["find", "🔍", "🔎"],
        "find" => &["search"],
        _ => return Ok(None),
    };
    let mut matches = f.targets.iter().filter(|t| {
        aliases
            .iter()
            .any(|alias| t.label.trim().eq_ignore_ascii_case(alias))
    });
    let Some(target) = matches.next() else {
        return Ok(None);
    };
    let is_link =
        target.role.eq_ignore_ascii_case("link") || target.role.eq_ignore_ascii_case("AXLink");
    let bounds = f.window.bounds;
    ensure!(
        matches.next().is_none()
            && !guard::sensitive_window(&f.window)
            && !f.targets.iter().any(|t| t.protected)
            && target.is_button_or_link()
            && (!button || !is_link)
            && (!link || is_link)
            && target.rect.valid()
            && bounds.contains((target.rect.x, target.rect.y))
            && target.rect.x + target.rect.w <= bounds.x + bounds.w
            && target.rect.y + target.rect.h <= bounds.y + bounds.h,
        "I couldn’t confirm one visible matching control. Nothing clicked."
    );
    Ok(Some(target))
}

pub(super) const REGIONS: [[&str; 3]; 3] = [
    ["top left", "top center", "top right"],
    ["middle left", "center", "middle right"],
    ["bottom left", "bottom center", "bottom right"],
];

pub(super) fn position(window: Rect, target: Rect) -> &'static str {
    let (x, y) = target.center();
    let column = ((x - window.x) * 3. / window.w.max(1.)) as usize;
    let row = ((y - window.y) * 3. / window.h.max(1.)) as usize;
    REGIONS[row.min(2)][column.min(2)]
}

// This signal can only be raised before dispatch. Never infer a retry
// from a general driver failure, which could follow a successful click.
#[derive(Debug)]
pub(super) struct Shifted(pub(super) Rect);
impl std::fmt::Display for Shifted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The control moved. No click sent.")
    }
}
impl std::error::Error for Shifted {}

pub(super) fn shifted_control(before: &Frame, after: &Frame, original: &Target) -> Option<Rect> {
    if before.window != after.window
        || before.document != after.document
        || after.controls_capped
        || after.browser_alert
        || after.source != before.source
        || after.targets.iter().any(|t| t.protected)
    {
        return None;
    }
    let mut restored = after.clone();
    let target = restored.targets.iter_mut().find(|t| t.id == original.id)?;
    let rect = target.rect;
    if rect == original.rect || !rect.valid() || !after.window.bounds.contains(rect.center()) {
        return None;
    }
    target.rect = original.rect;
    (restored.identity() == before.identity()).then_some(rect)
}

impl Run<'_> {
    async fn point_scan(&self, window: WindowInfo) -> Result<Frame> {
        let start = Instant::now();
        let dev = self.engine.device.clone();
        let lock = self.engine.lock.clone();
        let ticket = self.ticket;
        let mut frame = tokio::task::spawn_blocking(move || {
            ensure!(lock.live(ticket), "Stopped");
            let result = dev.observe_for_point(&window);
            dev.release_capture();
            result
        })
        .await??;
        frame.index()?;
        self.engine.check_observation(frame, start)
    }

    pub(super) async fn point(
        &mut self,
        c: &Session<'_>,
        label: &str,
        direction: Option<bool>,
        click: bool,
    ) -> Result<Value> {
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
        if click {
            ensure!(
                self.origin == Origin::Local && self.mode == Mode::Drive && direction.is_some(),
                "Type the find-and-click request directly in Safety mode."
            );
            self.engine.device.require_control()?;
        }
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
        let mut pinned: Option<WindowInfo> = None;
        let mut visual = None;
        let mut learn = c.store.recovery_enabled().unwrap_or(false);
        let mut early = false;
        let mut extra_scan = false;
        let mut seen = Vec::new();
        let mut before_scroll = None;
        let mut pane = None;
        let mut confirming = None;
        let mut synonym: Option<(Target, Option<Rect>, String)> = None;
        let mut repositioned = false;
        if direction.is_some() {
            self.check_drive_mode()?;
        }
        let mut waits = [100, 250].into_iter();
        let mut f = loop {
            self.ready().await?;
            let extra = std::mem::take(&mut extra_scan);
            let f = match &pinned {
                Some(window)
                    if (extra
                        || visual.is_some()
                        || waits.len() == 0
                        || (early && direction.is_none() && waits.len() == 1))
                        && self.engine.device.permissions().capture =>
                {
                    self.point_scan(window.clone()).await?
                }
                _ => {
                    let observed = self.engine.observe(false).await;
                    self.engine.device.release_capture();
                    observed?
                }
            };
            ensure!(
                !f.restricted && !guard::private_frame(&f),
                "Protected window excluded"
            );
            ensure!(!f.browser_alert, "{}", READ_BROWSER_BLOCK);
            ensure!(guard::injection_region(&f).is_none(), "{}", READ_BLOCK);
            ensure!(
                !f.controls_capped && !f.source.contains("(partial)"),
                "I couldn’t find one visible button or link with that exact label. Nothing clicked."
            );
            learn &= !guard::sensitive_window(&f.window)
                && !f.targets.iter().any(|t| t.protected)
                && crate::store::RECOVERY_APPS.contains(&f.window.app.as_str());
            // A shortcut changes only the timing of a local read. Scroll searches
            // still need the ordinary second observation for pre-input checks.
            if learn && pinned.is_none() {
                let score = c
                    .store
                    .recovery_scores()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|(app, _)| app == &f.window.app)
                    .map_or(0, |x| x.1);
                let preference = c
                    .store
                    .point_preferences()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|(app, _)| app == &f.window.app)
                    .map(|x| x.1);
                early = early_vision(score, preference.as_deref());
            }
            ensure!(
                pinned.get_or_insert_with(|| f.window.clone()) == &f.window,
                "The window changed while I was looking for the control. Nothing clicked."
            );
            if click {
                ensure!(
                    f.window.id != 0 && !guard::sensitive_window(&f.window),
                    "Cannot verify this window for a click."
                );
            }
            if direction.is_some() {
                ensure!(
                    f.window.pid != 0 && !f.targets.iter().any(|t| t.protected),
                    "Couldn't verify the active window for scrolling."
                );
                ensure!(
                    pane.get_or_insert(f.document) == &f.document,
                    "The document pane changed. Stopped scrolling."
                );
                if waits.len() == 1 {
                    before_scroll = Some(f.clone());
                }
            }
            let mut matches = f
                .targets
                .iter()
                .filter(|t| t.label.trim().to_lowercase() == wanted);
            let first = matches.next();
            let word = first.filter(|t| {
                t.role == "ocr"
                    && !t.protected
                    && !t.editable
                    && matches.next().is_none()
                    && f.window.pid != 0
            });
            let split = if f.window.pid != 0 && wanted.contains(char::is_whitespace) {
                visual_phrase::split_label(&f, &wanted)?
            } else {
                None
            };
            ensure!(
                first.is_none() || split.is_none(),
                "The label is ambiguous. Nothing clicked."
            );
            let pieces = split.or_else(|| word.map(|t| vec![t.rect]));
            ensure!(
                synonym.is_none() || (first.is_none() && pieces.is_none()),
                "The matching control changed. Nothing clicked."
            );
            if let Some((rect, role, source, document)) = &mut confirming {
                let candidates = step.click_candidates(&f)?;
                let [target] = candidates.as_slice() else {
                    bail!("The control changed during verification. Nothing clicked.");
                };
                ensure!(
                    target.role == *role
                        && target.is_button_or_link()
                        && (direction.is_some() || (f.source == *source && f.document == *document)),
                    "The control changed during verification. Nothing clicked."
                );
                if target.rect == *rect {
                    break f;
                }
                ensure!(
                    !repositioned,
                    "The control is still moving. Nothing clicked."
                );
                repositioned = true;
                *rect = target.rect;
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
            if let Some(ref previous) = visual {
                ensure!(
                    pieces.as_ref() == Some(previous),
                    "The visual match changed. Nothing clicked."
                );
                ensure!(self.engine.lock.live(self.ticket), "Stopped");
                let mut rect = previous[0];
                for part in &previous[1..] {
                    rect.w = part.x + part.w - rect.x;
                    let bottom = (rect.y + rect.h).max(part.y + part.h);
                    rect.y = rect.y.min(part.y);
                    rect.h = bottom - rect.y;
                }
                let area = position(f.window.bounds, rect);
                self.step = seen.len() + 1;
                self.log(
                    "point",
                    "Located matching text",
                    area,
                    None,
                    None,
                    Some(rect),
                )?;
                if learn {
                    let _ = c.store.record_recovery(&f.window.app, true);
                }
                let status = if seen.is_empty() {
                    "No input sent."
                } else {
                    "Nothing clicked."
                };
                return Ok(
                    json!({"located":true, "visual":true,"verified":false,"scrolls":seen.len(),
                    "answer":format!("I found matching text at the {area} of the active window. I couldn’t confirm it’s a control. {status}")}),
                );
            }
            if pieces.is_some() {
                visual = pieces;
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
            // An existing label always goes through the ordinary control checks.
            if first.is_some() || f.window.pid == 0 {
                if f.window.pid != 0 {
                    let candidates = step.click_candidates(&f)?;
                    let [target] = candidates.as_slice() else {
                        bail!("The label is ambiguous. Nothing clicked.")
                    };
                    ensure!(
                        target.is_button_or_link(),
                        "The label isn't a control. Nothing clicked."
                    );
                    confirming = Some((
                        target.rect, target.role.clone(), f.source.clone(), f.document,
                    ));
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
                break f;
            }
            // Give visual-first apps one extra local look, without replacing
            // either ordinary read before a scroll or authorizing a click.
            if early
                && learn
                && direction.is_some()
                && !extra
                && waits.len() == 2
                && self.engine.device.permissions().capture
            {
                extra_scan = true;
                continue;
            }
            if let Some(delay) = waits.next() {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                continue;
            }
            // Keep aliases out of the click binding and all action resolution.
            if !click {
                let candidate = point_synonym(&f, &wanted, button, link)?;
                if let Some((previous, document, source)) = &synonym {
                    ensure!(
                        candidate == Some(previous)
                            && f.document == *document
                            && f.source == *source,
                        "The matching control changed. Nothing clicked."
                    );
                    ensure!(self.engine.lock.live(self.ticket), "Stopped");
                    let area = position(f.window.bounds, previous.rect);
                    self.step = seen.len() + 1;
                    self.log(
                        "point",
                        "Located a related control",
                        area,
                        None,
                        None,
                        Some(previous.rect),
                    )?;
                    let status = if seen.is_empty() {
                        "No input sent."
                    } else {
                        "Nothing clicked."
                    };
                    let answer = format!(
                        "I found “{}” at the {area} of the active window. {status}",
                        previous.label.trim()
                    );
                    return Ok(json!({"answer":answer,"located":true,"verified":true,
                        "visual":false,"scrolls":seen.len(),"repositioned":false}));
                }
                if let Some(target) = candidate {
                    synonym = Some((target.clone(), f.document, f.source.clone()));
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            }
            let Some(down) = direction else {
                if learn && f.source.contains(" + Vision") {
                    let _ = c.store.record_recovery(&f.window.app, false);
                }
                bail!("The control still isn't visible. Check the label or scroll it into view. No input sent.");
            };
            let view = (f.content_identity(), f.visual_digest.clone());
            if seen.contains(&view) || seen.len() == 3 {
                let (stop, reason) = if seen.contains(&view) {
                    (
                        "repeated_view",
                        "Scrolling stopped because the view repeated.",
                    )
                } else {
                    ("scroll_limit", "I reached the three-scroll limit.")
                };
                self.log("unverified", "Control not found", reason, None, None, None)?;
                return Ok(
                    json!({"answer":format!("{reason} I couldn't locate the control. Nothing clicked."),
                    "verified":false,"located":false,"scrolls":seen.len(),"stop_reason":stop}),
                );
            }
            let mut frame = before_scroll.take().context("Missing scroll observation")?;
            let scroll = Step::new(if down { "Scroll down" } else { "Scroll up" });
            let pick = agent::window_pick(if down { "scroll_down" } else { "scroll_up" });
            let action = Action::resolve(&frame, &scroll, &pick)?;
            self.step = seen.len() + 1;
            if click {
                self.sequence_started = true;
            }
            let mut checks = agent::ActionChecks::default();
            checks.seek = true;
            if let Some(preview) = self
                .execute_agent_action(c, &mut frame, &scroll, &pick, &action, checks)
                .await?
            {
                return Ok(preview);
            }
            seen.push(view);
            self.log(
                "observed",
                "Scrolled to find a control",
                "Checking the same window",
                None,
                None,
                None,
            )?;
            waits = [100, 250].into_iter();
            tokio::time::sleep(Duration::from_millis(180)).await;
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
                "I couldn’t find one visible button or link with that exact label. Nothing clicked.",
            )?;
        ensure!(self.engine.lock.live(self.ticket), "Stopped");
        let area = position(f.window.bounds, target.rect);
        self.step = seen.len() + 1;
        if click {
            ensure!(
                target.rect.valid() && f.window.bounds.contains(target.rect.center()),
                "The control is outside the active window."
            );
            let pick = agent::window_pick(&target.id);
            let mut corrected = false;
            let action = loop {
                let action = Action::resolve(&f, &step, &pick)?;
                ensure!(
                    matches!(action.gesture, Gesture::Click) && action.target.is_button_or_link(),
                    "Only one button or link can be clicked."
                );
                self.sequence_started = true;
                let mut checks = agent::ActionChecks::default();
                checks.seek = true;
                match self
                    .execute_agent_action(c, &mut f, &step, &pick, &action, checks)
                    .await
                {
                    Ok(Some(preview)) => return Ok(preview),
                    Ok(None) => break action,
                    Err(err) => {
                        let Some(Shifted(rect)) = err.downcast_ref::<Shifted>() else {
                            return Err(err);
                        };
                        ensure!(!corrected, "The control moved again. Nothing clicked.");
                        self.ready().await?;
                        self.check_drive_mode()?;
                        let latest = self
                            .agent_observation(false, Some((f.window.pid, f.window.id)))
                            .await?;
                        ensure!(
                            shifted_control(&f, &latest, &action.target) == Some(*rect),
                            "The view changed while checking the new position. Nothing clicked."
                        );
                        self.engine.event("notice",json!({"message":"The control moved. Review its new position before clicking."}));
                        f = latest;
                        corrected = true;
                    }
                }
            };
            let (verified, _) = self
                .verify_agent_action(c, &mut f, &action, &pick, None, true)
                .await?;
            ensure!(
                verified,
                "Clicked once. I couldn’t confirm a change and won’t repeat it."
            );
            if learn {
                let _ = c.store.record_recovery(&f.window.app, false);
            }
            return Ok(
                json!({"answer":"Clicked the reviewed control once and confirmed a change.","verified":true,"clicked":true,"repositioned":corrected || repositioned,"scrolls":seen.len()}),
            );
        }
        let answer = if repositioned {
            format!("The control moved. I confirmed it at the {area} of the active window. Nothing clicked.")
        } else if seen.is_empty() {
            format!("Look at the {area} of the active window. No input sent.")
        } else {
            format!("I found the control at the {area} of the active window. Nothing clicked.")
        };
        self.log(
            "point",
            "Located one control",
            area,
            None,
            None,
            Some(target.rect),
        )?;
        if learn {
            let _ = c.store.record_recovery(&f.window.app, false);
        }
        Ok(
            json!({"answer":answer, "located":true,"verified":true,"visual":false,"scrolls":seen.len(),"repositioned":repositioned}),
        )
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

#[cfg(test)]
mod point_synonym_tests {
    use super::*;

    #[test]
    fn only_whole_allowlisted_labels_with_the_requested_role_match() {
        let mut f = Frame::default();
        f.window.bounds = Rect {
            w: 100.,
            h: 100.,
            ..Rect::default()
        };
        f.targets.push(Target {
            label: "Preferences".into(),
            role: "AXLink".into(),
            rect: f.window.bounds,
            ..Target::default()
        });
        assert_eq!(
            point_synonym(&f, "settings", false, true).unwrap(),
            Some(&f.targets[0])
        );
        assert!(point_synonym(&f, "settings", true, false).is_err());
        assert!(point_synonym(&f, "delete", false, false).unwrap().is_none());
        f.targets[0].label = "Preferences and privacy".into();
        assert!(point_synonym(&f, "settings", false, false)
            .unwrap()
            .is_none());
    }

    #[test]
    fn icon_aliases_require_one_whole_visible_control_in_a_safe_window() {
        let mut f = Frame::default();
        f.window.bounds = Rect {
            w: 100.,
            h: 100.,
            ..Rect::default()
        };
        f.targets.push(Target {
            role: "AXButton".into(),
            rect: f.window.bounds,
            ..Target::default()
        });
        for (wanted, label) in [
            ("back", " Go Back "),
            ("forward", "→"),
            ("close", "×"),
            ("settings", "⚙️"),
            ("refresh", "↻"),
            ("search", "🔍"),
        ] {
            f.targets[0].label = label.into();
            assert_eq!(
                point_synonym(&f, wanted, true, false).unwrap(),
                Some(&f.targets[0])
            );
        }
        for label in ["X", "Close account", "× Delete"] {
            f.targets[0].label = label.into();
            assert!(point_synonym(&f, "close", true, false).unwrap().is_none());
        }
        f.targets[0].label = "←".into();
        f.targets.push(Target {
            label: "Go back".into(),
            ..f.targets[0].clone()
        });
        assert!(point_synonym(&f, "back", true, false).is_err());
        f.targets[1].label = "Password".into();
        f.targets[1].protected = true;
        assert!(point_synonym(&f, "back", true, false).is_err());
        f.targets.pop();
        for x in [-1., 1.] {
            f.targets[0].rect.x = x;
            assert!(point_synonym(&f, "back", true, false).is_err());
        }
        f.targets[0].rect.x = 0.;
        f.window.app = "Terminal".into();
        assert!(point_synonym(&f, "back", true, false).is_err());
    }

    #[test]
    fn ambiguous_or_unsafe_aliases_stop_the_search() {
        let mut f = Frame::default();
        f.window.bounds = Rect {
            w: 100.,
            h: 100.,
            ..Rect::default()
        };
        let target = Target {
            label: "Reload".into(),
            role: "button".into(),
            rect: f.window.bounds,
            ..Target::default()
        };
        f.targets = vec![target.clone(), target.clone()];
        assert!(point_synonym(&f, "refresh", true, false).is_err());
        for unsafe_target in [
            Target {
                protected: true,
                ..target.clone()
            },
            Target {
                editable: true,
                ..target.clone()
            },
            Target {
                role: "ocr".into(),
                ..target.clone()
            },
            Target {
                rect: Rect::default(),
                ..target
            },
        ] {
            f.targets = vec![unsafe_target];
            assert!(point_synonym(&f, "refresh", true, false).is_err());
        }
    }
}
