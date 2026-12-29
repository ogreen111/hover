use super::*;
use crate::{navigation, platform::Display};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetDisplay {
    Widget,
    Main,
    Secondary,
    Other,
    Left,
    Right,
    Middle,
    Top,
    Bottom,
    Index(usize),
    Exact(u32),
}

fn qualifier(input: &str) -> Option<(TargetDisplay, std::ops::Range<usize>)> {
    static NUMBERED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:(?:on|to|onto|from) )?(?:the )?(?:screen|display|monitor) (?<num>[1-9])\b",
        )
        .unwrap()
    });
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:(?:on|to|onto|from) )?(?<which>your|hover'?s|(?:the |my )?(?:main|primary|other|secondary|side|first|second|third|fourth|left(?:most)?|right(?:most)?|middle|center|centre|top|upper|bottom|lower)) (?:screen|display|monitor)\b").unwrap()
    });
    if let Some(captures) = NUMBERED.captures(input) {
        let idx = captures.name("num")?.as_str().parse::<usize>().ok()?;
        return Some((TargetDisplay::Index(idx), captures.get(0)?.range()));
    }
    let captures = WORDS.captures(input)?;
    let normalized = captures
        .name("which")?
        .as_str()
        .to_ascii_lowercase()
        .replace("my ", "the ");
    let clean = normalized.strip_prefix("the ").unwrap_or(&normalized);
    let target = match clean {
        "your" | "hovers" | "hover's" => TargetDisplay::Widget,
        "main" | "primary" => TargetDisplay::Main,
        "first" => TargetDisplay::Index(1),
        "secondary" | "second" => TargetDisplay::Secondary,
        "third" => TargetDisplay::Index(3),
        "fourth" => TargetDisplay::Index(4),
        "left" | "leftmost" => TargetDisplay::Left,
        "right" | "rightmost" => TargetDisplay::Right,
        "middle" | "center" | "centre" => TargetDisplay::Middle,
        "top" | "upper" => TargetDisplay::Top,
        "bottom" | "lower" => TargetDisplay::Bottom,
        _ => TargetDisplay::Other,
    };
    Some((target, captures.get(0)?.range()))
}

fn starts_question(input: &str) -> bool {
    let q = navigation::without_prefix(input).to_ascii_lowercase();
    [
        "what",
        "where",
        "which",
        "how many",
        "read",
        "describe",
        "summarize",
        "summarise",
        "tell me",
        "show me what",
    ]
    .into_iter()
    .any(|prefix| q.starts_with(prefix))
        && ![" and click ", " and open ", " then ", " and type "]
            .into_iter()
            .any(|s| q.contains(s))
}

pub(super) fn inventory_question(input: &str) -> bool {
    let q = input.to_ascii_lowercase();
    starts_question(&q)
        && [
            "each screen",
            "each display",
            "each monitor",
            "both screens",
            "both displays",
            "which screen are you on",
            "which display are you on",
            "which monitor are you on",
            "how many screens",
            "how many displays",
        ]
        .into_iter()
        .any(|s| q.contains(s))
}

pub(super) fn screen_question(input: &str) -> bool {
    inventory_question(input) || starts_question(input) && qualifier(input).is_some()
}

pub(super) fn read_target(input: &str) -> Option<TargetDisplay> {
    qualifier(input).map(|(target, _)| target)
}

pub(super) fn extract_source(input: &str) -> (String, Option<TargetDisplay>) {
    if let Some((target, range)) = qualifier(input) {
        let suffix = input[range.end..].trim_start();
        // Transcripts sometimes repeat the noun as in "the other screen display".
        let suffix = suffix
            .strip_prefix("display")
            .filter(|rest| rest.is_empty() || rest.starts_with(|c: char| !c.is_alphanumeric()))
            .unwrap_or(suffix);
        return (
            format!("{} {suffix}", input[..range.start].trim_end()),
            Some(target),
        );
    }
    (input.to_owned(), None)
}

pub(super) fn source_correction(input: &str) -> Option<TargetDisplay> {
    let input = input.trim();
    let last = input
        .rsplit_once(',')
        .filter(|(fillers, _)| {
            fillers.split(',').all(|f| {
                matches!(
                    f.trim().to_ascii_lowercase().as_str(),
                    "no" | "dude"
                        | "like"
                        | "please"
                        | "it's"
                        | "it's on the"
                        | "it’s"
                        | "it’s on the"
                )
            })
        })
        .map_or(input, |(_, last)| last.trim());
    // A bare "the other one" answers "which display?" when one was asked.
    if matches!(
        last.trim_end_matches(['.', '!', '?'])
            .to_ascii_lowercase()
            .as_str(),
        "the other one" | "other one" | "the other" | "not this one" | "not that one"
    ) {
        return Some(TargetDisplay::Other);
    }
    let (remaining, target) = extract_source(last);
    let remaining = remaining
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .trim()
        .to_ascii_lowercase();
    matches!(
        remaining.as_str(),
        "" | "it's" | "it’s" | "it is" | "look" | "use" | "check" | "try" | "i meant" | "no,"
    )
    .then_some(target)
    .flatten()
}

pub(super) fn open_target(input: &str) -> Result<Option<(TargetDisplay, navigation::Navigation)>> {
    let Some((target, range)) = qualifier(input) else {
        return Ok(None);
    };
    let before = input[..range.start].trim_matches(|c: char| c.is_whitespace() || c == ',');
    let after = input[range.end..].trim_matches(|c: char| c.is_whitespace() || c == ',');
    let words = format!("{before} {after}");
    let words = navigation::without_prefix(words.trim());
    let lower = words.to_ascii_lowercase();
    let open = if lower.starts_with("pull up ") {
        format!("Open {}", &words[8..])
    } else if lower.starts_with("pull ") && lower.trim_end_matches(['.', '!']).ends_with(" up") {
        format!(
            "Open {}",
            words.trim_end_matches(['.', '!'])[5..].trim_end_matches(" up")
        )
    } else {
        words.into_owned()
    };
    // Only an open request is placed on a display here. "Click Save on the
    // other screen" names a display but is ordinary work for the planner.
    // "Move this file to the other screen" is planner work too.
    let wants_open = ["open ", "launch ", "go to ", "visit "]
        .iter()
        .any(|verb| open.to_ascii_lowercase().starts_with(verb));
    let destination =
        navigation::parse(&open).filter(|nav| nav.compare.is_none() && nav.video.is_none());
    match destination {
        Some(destination) => Ok(Some((target, destination))),
        None if wants_open => {
            anyhow::bail!("Name the app or page you want opened on that display")
        }
        None => Ok(None),
    }
}

pub fn select(displays: &[Display], target: TargetDisplay) -> Result<&Display> {
    select_relative(displays, target, None)
}

/// Deterministic display ordering: primary display is Display 1, followed by
/// secondary displays sorted left-to-right, then top-to-bottom, then by ID.
pub fn ordered_displays(displays: &[Display]) -> Vec<&Display> {
    let mut list: Vec<&Display> = displays.iter().collect();
    list.sort_by(|a, b| {
        b.primary
            .cmp(&a.primary)
            .then_with(|| a.bounds.x.total_cmp(&b.bounds.x))
            .then_with(|| a.bounds.y.total_cmp(&b.bounds.y))
            .then_with(|| a.id.cmp(&b.id))
    });
    list
}

/// Short human-readable spatial label for a display (safe local metadata only).
pub fn display_label(displays: &[Display], display_id: u32) -> String {
    let ordered = ordered_displays(displays);
    let Some(pos) = ordered.iter().position(|d| d.id == display_id) else {
        return "Display".into();
    };
    let d = ordered[pos];
    let mut tags = Vec::new();
    if d.primary {
        tags.push("Main");
    }
    if displays.len() >= 2 && displays.iter().all(|s| s.bounds.valid()) {
        if select(displays, TargetDisplay::Left)
            .ok()
            .is_some_and(|s| s.id == d.id)
        {
            tags.push("Left");
        } else if select(displays, TargetDisplay::Right)
            .ok()
            .is_some_and(|s| s.id == d.id)
        {
            tags.push("Right");
        } else if select(displays, TargetDisplay::Middle)
            .ok()
            .is_some_and(|s| s.id == d.id)
        {
            tags.push("Middle");
        }
    }
    if tags.is_empty() {
        format!("Display {}", pos + 1)
    } else {
        format!("Display {} ({})", pos + 1, tags.join(" · "))
    }
}

pub fn select_relative(
    displays: &[Display],
    target: TargetDisplay,
    reference: Option<u32>,
) -> Result<&Display> {
    const ALIGN_TOLERANCE: f64 = 64.0;
    let has_geometry = !displays.is_empty() && displays.iter().all(|d| d.bounds.valid());
    match target {
        TargetDisplay::Exact(id) => displays
            .iter()
            .find(|d| d.id == id)
            .context("The selected display is no longer available"),
        TargetDisplay::Main => displays
            .iter()
            .find(|d| d.primary)
            .context("The main display is unavailable"),
        TargetDisplay::Widget => displays
            .iter()
            .find(|d| d.widget)
            .context("Show Hover’s widget to choose its display"),
        TargetDisplay::Secondary => {
            let mut secondary = displays.iter().filter(|d| !d.primary);
            let display = secondary
                .next()
                .context("The secondary display is unavailable")?;
            ensure!(
                secondary.next().is_none(),
                "Choose which secondary display to use (for example, left, right, or display 2)"
            );
            Ok(display)
        }
        TargetDisplay::Other => {
            ensure!(
                displays.len() == 2,
                "The other screen requires exactly two active displays. With {} active displays, specify left, right, main, or a display number.",
                displays.len()
            );
            let reference = match reference {
                Some(id) if displays.iter().any(|d| d.id == id) => id,
                Some(_) => bail!("The display Hover was using has disconnected"),
                None => select(displays, TargetDisplay::Widget)?.id,
            };
            displays
                .iter()
                .find(|d| d.id != reference)
                .context("The other display is unavailable")
        }
        TargetDisplay::Left => {
            ensure!(
                displays.len() >= 2 && has_geometry,
                "The left display could not be determined from the active display layout"
            );
            let min_x = displays
                .iter()
                .map(|d| d.bounds.x)
                .fold(f64::INFINITY, f64::min);
            let max_x = displays
                .iter()
                .map(|d| d.bounds.x)
                .fold(f64::NEG_INFINITY, f64::max);
            ensure!(
                (max_x - min_x) > ALIGN_TOLERANCE,
                "The displays are stacked vertically. Specify top, bottom, or a display number."
            );
            let leftmost: Vec<_> = displays
                .iter()
                .filter(|d| (d.bounds.x - min_x).abs() <= ALIGN_TOLERANCE)
                .collect();
            ensure!(
                leftmost.len() == 1,
                "Multiple displays share the left side. Specify top, bottom, or a display number."
            );
            Ok(leftmost[0])
        }
        TargetDisplay::Right => {
            ensure!(
                displays.len() >= 2 && has_geometry,
                "The right display could not be determined from the active display layout"
            );
            let min_x = displays
                .iter()
                .map(|d| d.bounds.x)
                .fold(f64::INFINITY, f64::min);
            let max_right = displays
                .iter()
                .map(|d| d.bounds.x + d.bounds.w)
                .fold(f64::NEG_INFINITY, f64::max);
            let max_x = displays
                .iter()
                .map(|d| d.bounds.x)
                .fold(f64::NEG_INFINITY, f64::max);
            ensure!(
                (max_x - min_x) > ALIGN_TOLERANCE,
                "The displays are stacked vertically. Specify top, bottom, or a display number."
            );
            let rightmost: Vec<_> = displays
                .iter()
                .filter(|d| ((d.bounds.x + d.bounds.w) - max_right).abs() <= ALIGN_TOLERANCE)
                .collect();
            ensure!(
                rightmost.len() == 1,
                "Multiple displays share the right side. Specify top, bottom, or a display number."
            );
            Ok(rightmost[0])
        }
        TargetDisplay::Middle => {
            ensure!(
                displays.len() >= 3 && displays.len() % 2 == 1 && has_geometry,
                "The middle display requires an odd number of horizontally arranged displays"
            );
            let mut by_x: Vec<&Display> = displays.iter().collect();
            by_x.sort_by(|a, b| a.bounds.center().0.total_cmp(&b.bounds.center().0));
            let mid = by_x.len() / 2;
            ensure!(
                (by_x[mid].bounds.center().0 - by_x[mid - 1].bounds.center().0).abs()
                    > ALIGN_TOLERANCE
                    && (by_x[mid + 1].bounds.center().0 - by_x[mid].bounds.center().0).abs()
                        > ALIGN_TOLERANCE,
                "No single display sits in the middle. Specify a display number."
            );
            Ok(by_x[mid])
        }
        TargetDisplay::Top => {
            ensure!(
                displays.len() >= 2 && has_geometry,
                "The top display could not be determined from the active display layout"
            );
            let min_y = displays
                .iter()
                .map(|d| d.bounds.y)
                .fold(f64::INFINITY, f64::min);
            let max_y = displays
                .iter()
                .map(|d| d.bounds.y)
                .fold(f64::NEG_INFINITY, f64::max);
            ensure!(
                (max_y - min_y) > ALIGN_TOLERANCE,
                "The displays are arranged side by side. Specify left, right, or a display number."
            );
            let topmost: Vec<_> = displays
                .iter()
                .filter(|d| (d.bounds.y - min_y).abs() <= ALIGN_TOLERANCE)
                .collect();
            ensure!(
                topmost.len() == 1,
                "Multiple displays share the top row. Specify left, right, or a display number."
            );
            Ok(topmost[0])
        }
        TargetDisplay::Bottom => {
            ensure!(
                displays.len() >= 2 && has_geometry,
                "The bottom display could not be determined from the active display layout"
            );
            let min_y = displays
                .iter()
                .map(|d| d.bounds.y)
                .fold(f64::INFINITY, f64::min);
            let max_bottom = displays
                .iter()
                .map(|d| d.bounds.y + d.bounds.h)
                .fold(f64::NEG_INFINITY, f64::max);
            let max_y = displays
                .iter()
                .map(|d| d.bounds.y)
                .fold(f64::NEG_INFINITY, f64::max);
            ensure!(
                (max_y - min_y) > ALIGN_TOLERANCE,
                "The displays are arranged side by side. Specify left, right, or a display number."
            );
            let bottommost: Vec<_> = displays
                .iter()
                .filter(|d| ((d.bounds.y + d.bounds.h) - max_bottom).abs() <= ALIGN_TOLERANCE)
                .collect();
            ensure!(
                bottommost.len() == 1,
                "Multiple displays share the bottom row. Specify left, right, or a display number."
            );
            Ok(bottommost[0])
        }
        TargetDisplay::Index(index) => {
            let ordered = ordered_displays(displays);
            ensure!(
                index >= 1 && index <= ordered.len(),
                "Display {index} is unavailable. Active displays: 1 to {}.",
                ordered.len()
            );
            Ok(ordered[index - 1])
        }
    }
}

pub(super) fn describe(displays: &[Display], redactor: &guard::Redactor) -> String {
    let mut lines = Vec::new();
    for display in displays {
        let role = match (display.primary, display.widget) {
            (true, true) => "main display and Hover’s screen",
            (true, false) => "main display",
            (false, true) => "Hover’s screen",
            (false, false) => "secondary display",
        };
        let mut apps = Vec::new();
        for win in display.windows.iter().filter(|w| !guard::private_window(w)) {
            let app = redactor.display(&short(&win.app, 48));
            if !app.is_empty() && !apps.contains(&app) {
                apps.push(app);
            }
            if apps.len() == 3 {
                break;
            }
        }
        let visible = if apps.is_empty() {
            "no readable app window".into()
        } else {
            apps.join(", ")
        };
        lines.push(format!(
            "{} ({role}): {visible}.",
            redactor.display(&short(&display.name, 60))
        ));
    }
    lines.join("\n")
}

enum WindowProcedure {
    Tile(&'static str, Option<TargetDisplay>),
    Hide(String),
}

pub(super) fn is_window_procedure(input: &str) -> bool {
    parse_window_procedure(input).is_some()
}
fn parse_window_procedure(input: &str) -> Option<WindowProcedure> {
    let q = crate::controls::command(input).to_ascii_lowercase();
    if let Some(rest) = q.strip_prefix("hide ") {
        let app = navigation::installed_application(rest.trim())?;
        return Some(WindowProcedure::Hide(app));
    }
    static MAXIMIZE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:(?:maximize|expand) (?:this |the |my )?window|(?:make|get) (?:this |the |my )?window (?:as big as (?:it (?:goes|gets|can get)|possible)(?:,? like fill the whole screen)?|fill (?:the )?(?:whole |entire )?(?:screen|display)))$").unwrap()
    });
    if MAXIMIZE.is_match(crate::utterance::tail(&q)) {
        return Some(WindowProcedure::Tile("maximize", None));
    }
    // "Snap this window to the left", "put the window on the right side".
    static SIDE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:tile|snap|dock|put|move) (?:this |the |my )?(?:window )?(?:to |on |onto )?(?:the )?(left|right)(?: (?:half|side))?(?: of (?:the |my )?(?:screen|display))?$").unwrap()
    });
    if let Some(side) = SIDE.captures(crate::utterance::tail(&q)) {
        return Some(WindowProcedure::Tile(
            if &side[1] == "left" { "left" } else { "right" },
            None,
        ));
    }
    if matches!(
        q.as_str(),
        "tile left"
            | "snap left"
            | "tile window left"
            | "snap window left"
            | "snap this window left"
            | "tile this window left"
            | "move window to the left half"
            | "move window left"
            | "left half"
    ) {
        return Some(WindowProcedure::Tile("left", None));
    }
    if matches!(
        q.as_str(),
        "tile right"
            | "snap right"
            | "tile window right"
            | "snap window right"
            | "snap this window right"
            | "tile this window right"
            | "move window to the right half"
            | "move window right"
            | "right half"
    ) {
        return Some(WindowProcedure::Tile("right", None));
    }
    if matches!(
        q.as_str(),
        "maximize"
            | "maximize window"
            | "maximize this window"
            | "fill screen"
            | "fill the screen"
            | "expand window"
    ) {
        return Some(WindowProcedure::Tile("maximize", None));
    }
    if matches!(
        q.as_str(),
        "center window" | "center this window" | "center the window"
    ) {
        return Some(WindowProcedure::Tile("center", None));
    }
    if matches!(
        q.as_str(),
        "minimize" | "minimize window" | "minimize this window" | "minimize the window"
    ) {
        return Some(WindowProcedure::Tile("minimize", None));
    }
    if let Some((target, range)) = qualifier(&q) {
        let before = q[..range.start].trim();
        let after = q[range.end..].trim();
        if after.is_empty()
            && matches!(
                before,
                "move window"
                    | "move this window"
                    | "move the window"
                    | "send window"
                    | "send this window"
                    | "put this window"
                    | "put the window"
                    | "move this"
                    | "move it"
                    | "send this"
                    | "send it"
                    | "put this"
            )
        {
            return Some(WindowProcedure::Tile("move_display", Some(target)));
        }
    }
    None
}

impl Run<'_> {
    async fn checked_tile_target(&mut self) -> Result<Frame> {
        self.ready().await?;
        self.check_drive_mode()?;
        ensure!(
            self.engine.preferences().screen,
            "Enable Read the active window before tiling."
        );
        let dev = self.engine.device.clone();
        let start = Instant::now();
        let mut frame = tokio::task::spawn_blocking(move || {
            dev.require_control()?;
            dev.tile_target()
        })
        .await??;
        frame.index()?;
        let frame = self.engine.check_observation(frame, start)?;
        ensure!(
            !frame.restricted && !guard::private_frame(&frame) && !frame.browser_alert,
            "Protected window excluded. Nothing moved."
        );
        self.check_instructions(&frame, false)?;
        Ok(frame)
    }

    async fn tile_windows_app(&mut self, c: &Session<'_>, side: &'static str) -> Result<Value> {
        ensure!(c.p.screen, "Enable Read the active window before tiling.");
        let frame = self.checked_tile_target().await?;
        let win = frame.window;
        ensure!(
            win.id != 0 && win.pid != 0 && win.bounds.valid(),
            "Choose a resizable application window."
        );
        let app = guard::safe_app_name(&win, &c.k.redactor);
        ensure!(
            !app.is_empty(),
            "Could not identify this application. Nothing moved."
        );
        let reason = if guard::sensitive_window(&win) {
            Some("Sensitive application")
        } else if frame.source.contains("(partial)") {
            Some("Only part of this window could be checked")
        } else {
            None
        };
        let deadline =
            if let Some(reason) = reason.filter(|_| !self.mode.bypasses_review(self.origin)) {
                let expires = self
                    .review(Review {
                        nonce: Uuid::new_v4().to_string(),
                        req_id: self.id.clone(),
                        label: format!("Tile window {side}"),
                        context: app.clone(),
                        reason: reason.into(),
                        details: format!("Move {app} to the {side} half of its current monitor."),
                        probability: 1.,
                        rect: win.bounds,
                        expires: review_expiry(),
                    })
                    .await?;
                ensure!(
                    self.checked_tile_target().await?.window == win,
                    "Window changed during approval. Nothing moved."
                );
                Some(expires)
            } else {
                None
            };
        self.check_drive_mode()?;
        ensure!(
            self.engine.preferences().screen,
            "Window access changed. Nothing moved."
        );
        let dev = self.engine.device.clone();
        let lock = self.engine.lock.clone();
        let ticket = self.ticket;
        tokio::task::spawn_blocking(move || {
            dev.require_control()?;
            ensure!(lock.live(ticket), "Window action stopped");
            ensure!(
                deadline.is_none_or(|expiry| Instant::now() < expiry),
                "Approval expired. Nothing moved."
            );
            dev.tile_window(&win, side, &lock, ticket)
        })
        .await??;
        let done = format!("Tiled {app} to the {side} half.");
        self.log("verified", &done, "Window bounds checked", None, None, None)?;
        Ok(json!({"answer":done,"message":done,"verified":true}))
    }

    pub(super) async fn window_procedure(
        &mut self,
        c: &Session<'_>,
        goal: &str,
    ) -> Result<Option<Value>> {
        let Some(proc) = parse_window_procedure(goal) else {
            return Ok(None);
        };
        ensure!(
            self.mode != Mode::Background,
            "Window controls are unavailable in Background mode"
        );
        if !self.mode.drives_desktop() {
            let label = c.k.redactor.display(goal);
            self.log("preview", &label, "Window unchanged", None, None, None)?;
            return Ok(Some(
                json!({"message":format!("Preview · {label}. Window unchanged."),"proposed":label,"needs_drive":self.mode==Mode::DryRun}),
            ));
        }
        self.ready().await?;
        self.bind_confirmed_window();
        self.via = "Direct · Window".into();
        self.step = 1;
        self.engine.event(
            "desktop",
            json!({"req_id":self.id,"mode":self.mode,"activity":"Arranging window"}),
        );
        if self.engine.device.supports().platform == "windows" {
            if let WindowProcedure::Tile(side @ ("left" | "right"), None) = proc {
                return self.tile_windows_app(c, side).await.map(Some);
            }
            bail!("On Windows, try Tile this window left or Tile this window right.");
        }
        let done = match proc {
            WindowProcedure::Hide(app) => {
                let dev = self.engine.device.clone();
                let lock = self.engine.lock.clone();
                let t = self.ticket;
                let name = app.clone();
                let ok = tokio::task::spawn_blocking(move || {
                    ensure!(lock.live(t), "Window action stopped");
                    dev.hide_app(&name)
                })
                .await??;
                ensure!(ok, "{app} is not currently running.");
                format!("Hid {app}.")
            }
            WindowProcedure::Tile(action, target_disp) => {
                let display_id = if let Some(target) = target_disp {
                    Some(self.engine.display(target).await?.id)
                } else {
                    None
                };
                let expected = if self.confirmed_window.is_some() {
                    let window = self.checked_tile_target().await?.window;
                    Some((window.pid, window.id))
                } else {
                    None
                };
                let dev = self.engine.device.clone();
                let lock = self.engine.lock.clone();
                let t = self.ticket;
                tokio::task::spawn_blocking(move || {
                    ensure!(lock.live(t), "Window action stopped");
                    dev.window_action(action, display_id, expected, &lock, t)
                })
                .await??
            }
        };
        self.log(
            "complete",
            &done,
            "Direct window procedure",
            None,
            None,
            None,
        )?;
        Ok(Some(json!({"answer":done,"message":done})))
    }
    pub(super) async fn open_on_display(
        &mut self,
        c: &Session<'_>,
        goal: &str,
    ) -> Result<Option<Value>> {
        let Some((target, mut destination)) = open_target(goal)? else {
            return Ok(None);
        };
        let display = self.engine.display(target).await?;
        if matches!(destination.destination, navigation::Destination::Url(_)) {
            // Only these browsers can open a separate window for one page.
            let installed = ["Google Chrome", "Microsoft Edge", "Brave Browser"]
                .into_iter()
                .find(|name| navigation::installed_application(name).is_some());
            destination
                .browser
                .get_or_insert(installed.unwrap_or("Google Chrome"));
        }
        self.log(
            "routing",
            &c.k.redactor.display(goal),
            "Requested display",
            None,
            None,
            None,
        )?;
        self.via = "Direct · Display".into();
        self.step = 1;
        self.display = Some(display);
        self.engine.event(
            "desktop",
            json!({"req_id":self.id,"mode":self.mode,"activity":destination.activity()}),
        );
        Ok(Some(
            self.launch(c, destination, None, 0., true).await?.value,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screen_names_refer_to_hover_and_the_system_primary_independently() {
        let screens = [
            Display {
                id: 9,
                name: "External".into(),
                primary: true,
                widget: false,
                bounds: Rect {
                    x: 0.,
                    y: 0.,
                    w: 1920.,
                    h: 1080.,
                },
                windows: vec![],
            },
            Display {
                id: 5,
                name: "Built-in".into(),
                primary: false,
                widget: true,
                bounds: Rect {
                    x: 1920.,
                    y: 0.,
                    w: 1512.,
                    h: 982.,
                },
                windows: vec![],
            },
        ];
        assert_eq!(select(&screens, TargetDisplay::Widget).unwrap().id, 5);
        assert_eq!(select(&screens, TargetDisplay::Main).unwrap().id, 9);
        assert_eq!(select(&screens, TargetDisplay::Other).unwrap().id, 9);
        assert_eq!(
            select_relative(&screens, TargetDisplay::Other, Some(9))
                .unwrap()
                .id,
            5
        );
        assert_eq!(
            source_correction("It's on the, it's on the other screen display."),
            Some(TargetDisplay::Other)
        );
        assert_eq!(
            source_correction("No, use the side screen"),
            Some(TargetDisplay::Other)
        );
        assert!(source_correction("Delete the notes, use the other screen").is_none());
        assert!(select(&screens[..1], TargetDisplay::Other).is_err());
        assert!(screen_question("What's on your screen?"));
        assert!(inventory_question("What apps are on each display?"));
        for goal in [
            "On your screen, pull up Calculator",
            "Pull Calculator up on your display",
        ] {
            let (display, nav) = open_target(goal).unwrap().unwrap();
            assert_eq!(display, TargetDisplay::Widget);
            assert_eq!(nav.target(), "Calculator");
        }
        assert!(open_target("On your screen, open Calculator and click History").is_err());
    }
}
