use super::{json, tasks::Task, Duration, Mode, Run, Session, Value};
use crate::engine::launch::Handoff;
use crate::engine::screen_map::{self, Query};
use crate::engine::tasks::navigate::Route;
use crate::navigation;
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};

use crate::{
    guard,
    model::{Frame, Rect, Target},
};
use anyhow::{ensure, Context, Result};

fn control_role(t: &Target) -> Option<&'static str> {
    if t.protected || t.editable {
        return None;
    }
    match t
        .role
        .strip_prefix("AX")
        .unwrap_or(&t.role)
        .to_ascii_lowercase()
        .as_str()
    {
        "button" => Some("button"),
        "link" => Some("link"),
        "tab" | "tabbutton" => Some("tab"),
        "checkbox" => Some("checkbox"),
        "switch" => Some("switch"),
        "menuitem" => Some("menu item"),
        _ => None,
    }
}

fn visible(f: &Frame) -> impl Iterator<Item = (&Target, &'static str)> {
    let bounds = f.window.bounds;
    f.targets.iter().filter_map(move |t| {
        let r = t.rect;
        (r.valid()
            && bounds.contains((r.x, r.y))
            && r.x + r.w <= bounds.x + bounds.w
            && r.y + r.h <= bounds.y + bounds.h)
            .then_some((t, control_role(t)?))
    })
}

// Match Rect equality for finite coordinates, including signed zero.
fn geometry(rect: Rect) -> [u64; 4] {
    [rect.x, rect.y, rect.w, rect.h].map(|v| if v == 0. { 0 } else { v.to_bits() })
}

fn control_index(f: &Frame) -> std::collections::HashSet<(&str, &'static str, [u64; 4])> {
    visible(f).map(|(t, role)| (t.label.as_str(), role, geometry(t.rect))).collect()
}

fn locate<'a>(f: &'a Frame, label: &str, region: &str) -> Result<Option<&'a Target>> {
    const MISS: &str = "I couldn’t confirm one visible matching control in that region.";
    let label = label.trim();
    let (name, role) = if label.to_ascii_lowercase().ends_with(" menu item") {
        (&label[..label.len() - " menu item".len()], "menu item")
    } else {
        label.rsplit_once(' ').context(MISS)?
    };
    let bounds = f.window.bounds;
    ensure!(
        bounds.valid()
            && !name.trim().is_empty()
            && !guard::injected(name)
            && !guard::Redactor::default().secret(name),
        MISS
    );

    let mut matches = visible(f).filter(|(t, kind)| {
        kind.eq_ignore_ascii_case(role)
            && t.label.trim().eq_ignore_ascii_case(name)
            && (region.is_empty() || super::position(bounds, t.rect) == region)
    });
    let target = matches.next().map(|(t, _)| t);
    ensure!(
        matches.next().is_none(),
        "More than one matching control. Specify a smaller region or a different label."
    );
    Ok(target)
}

mod monitor;
#[cfg(all(target_os = "macos", feature = "desktop"))]
pub(crate) use monitor::layout_self_check;
mod scene;
pub(in crate::engine) use scene::Condition;

impl Condition {
    pub(in crate::engine) fn seen(self, frame: &Frame) -> Result<bool> {
        let scene = scene::Scene::read(frame, "");
        ensure!(!scene.dialog(), "Cannot verify a finish condition behind a dialog.");
        Ok(self.matches(&scene, None))
    }
}
pub(in crate::engine) mod visual;

#[derive(Clone, Copy, PartialEq)]
enum MonitorMode {
    Pinned,
    Follow,
    Visual,
    FirstChange,
    Quiet,
    FirstLayout,
    State(scene::Condition),
}

impl MonitorMode {
    fn visual(self) -> bool {
        matches!(self, Self::Visual | Self::FirstChange | Self::Quiet)
    }
}

enum Watch {
    Overview,
    Off,
    Control,
    Until(u64),
    Changes { minutes: u64, mode: MonitorMode },
}

type Layout = BTreeMap<(&'static str, &'static str), usize>;

fn layout(frame: &Frame, region: &str) -> Layout {
    // Regional reports share the pixel grid, including toolbars and documents.
    let document = if region.is_empty() {
        frame.document
    } else {
        None
    };
    let mut counts = Layout::new();
    for target in &frame.targets {
        if let Some((kind, area)) =
            screen_map::layout::describe(target, frame.window.bounds, document)
        {
            if !region.is_empty() && area != region {
                continue;
            }
            // Icon classifications can depend on the label. Ignore those distinctions.
            let role = if target.role.eq_ignore_ascii_case("AXButton")
                || target.role.eq_ignore_ascii_case("button")
            {
                "button"
            } else {
                kind
            };
            *counts.entry((role, area)).or_default() += 1;
        }
    }
    counts
}

pub(in crate::engine) struct Guide {
    app: Option<&'static str>,
    pub(in crate::engine) label: Option<String>,
    pub(in crate::engine) region: String,
    pub(in crate::engine) visual: bool,
    disappears: bool,
    successor: Option<String>,
    query: Query,
    watch: Watch,
    pub(in crate::engine) next: std::collections::VecDeque<(String, String)>,
    pub(in crate::engine) alternative: Option<String>,
    then_find: Option<(Route, u8)>,
    point_when: Option<u8>,
}

fn verify_web_area(f: &Frame) -> Result<()> {
    ensure!(
        (f.document.is_none() && !navigation::is_browser(&f.window.app))
            || (f.document.is_some() && !f.page_digest.is_empty()),
        "Cannot verify a single web page. Watch stopped."
    );
    Ok(())
}

// A browser's web area moves and resizes with the window. Do not treat
// a changed sidebar or a replacement web area as the same layout.
fn same_document_geometry(before: &Frame, after: &Frame) -> bool {
    let margins =
        |doc: Rect, win: Rect| (doc.x - win.x, doc.y - win.y, win.w - doc.w, win.h - doc.h);
    match (before.document, after.document) {
        (Some(a), Some(b)) if a.valid() && b.valid() => {
            margins(a, before.window.bounds) == margins(b, after.window.bounds)
        }
        (None, None) => true,
        _ => false,
    }
}

fn control_shape(label: &str) -> bool {
    static CONTROL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^[\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79} (?:button|link|tab|checkbox|switch|menu item)$",
        )
        .unwrap()
    });
    CONTROL.is_match(label)
}

fn safe_control(label: &str) -> bool {
    control_shape(label) && !guard::danger(label) && !guard::injected(label)
}

fn scoped_control(label: &str) -> Option<(&str, String)> {
    if !label.contains(" in the ") || safe_control(label) {
        return Some((label, String::new()));
    }
    let (name, scope) = label.rsplit_once(" in the ")?;
    let area = scope.replace('-', " ");
    super::REGIONS.iter().flatten().any(|&r| r == area)
        .then_some((name, area))
}

fn watch_minutes(duration: &str) -> Option<u64> {
    match duration {
        " for 1 minute" | " for one minute" => Some(1),
        " for 2 minutes" | " for two minutes" => Some(2),
        " for 3 minutes" | " for three minutes" => Some(3),
        " for 4 minutes" | " for four minutes" => Some(4),
        " for 5 minutes" | " for five minutes" => Some(5),
        _ => None,
    }
}

pub(in crate::engine) fn plan(text: &str) -> Option<Task> {
    let mut request = crate::utterance::core(text).to_lowercase();
    let state = scene::Condition::parse(&request);
    if state.is_some() && text.contains(char::is_control) {
        return Some(Task::Invalid("Use one screen state per watch."));
    }
    let mut notice = false;
    let alert = request.strip_prefix("tell me when the ")
        .or_else(|| request.strip_prefix("let me know when the "))
        .filter(|_| state.is_none())
        .map(|goal| goal.replace(char::is_control, " "));
    fn names_control(name: &str) -> bool {
        [" button", " link", " tab", " checkbox", " switch", " menu item"]
            .iter().any(|role| name.ends_with(role))
    }
    fn transition(goal: &str) -> Option<(&str, &str)> {
        [" changes to the ", " is replaced by the "].into_iter()
            .flat_map(|verb| goal.match_indices(verb))
            .find(|(i, _)| names_control(&goal[..*i]))
            .map(|(i, verb)| (&goal[..i], &goal[i + verb.len()..]))
    }
    if let Some((from, rest)) = alert.as_deref().and_then(transition) {
        let (to, duration) = rest.rsplit_once(" for ")
            .filter(|(name, _)| watch_minutes(&rest[name.len()..]).is_some())
            .map_or((rest, ""), |(name, _)| (name, &rest[name.len()..]));
        if !safe_control(from) || !safe_control(to) || text.contains(char::is_control)
            || from == to || transition(from).is_some() || transition(to).is_some()
            || from.split_whitespace().chain(to.split_whitespace())
                .any(|w| matches!(w, "and" | "or" | "then" | "via"))
        {
            return Some(Task::Invalid("Name two controls and an optional duration of one to five minutes."));
        }
        return Some(Task::Guide(Guide {
            app: None,
            region: String::new(),
            visual: false,
            disappears: true,
            successor: Some(to.to_owned()),
            query: Query::All,
            watch: Watch::Until(watch_minutes(duration).unwrap_or(1)),
            label: Some(from.to_owned()),
            next: Default::default(),
            alternative: None,
            then_find: None,
            point_when: None,
        }));
    } else if let Some(goal) = alert.as_deref() {
        for (verb, canonical) in [
            (" appears", "appears"), (" shows up", "appears"),
            (" disappears", "disappears"), (" goes away", "disappears"),
        ] {
            if let Some((target, tail)) = goal.rsplit_once(verb) {
                let (name, scope) = if safe_control(target) {
                    (target, "")
                } else if let Some((name, _)) = target.rsplit_once(" in the ") {
                    (name, &target[name.len()..])
                } else {
                    (target, "")
                };
                if !names_control(name) {
                    return name.starts_with("text ").then_some(Task::Invalid(
                        "For visible text, type “Watch this window until the text Ready appears”.",
                    ));
                }
                if !safe_control(name) || text.contains(char::is_control) || tail.contains(',')
                    || (!scope.is_empty() && tail.starts_with(" in the "))
                {
                    return Some(Task::Invalid("Name one control and at most one area without follow-up actions."));
                }
                notice = true;
                request = format!("watch this window until the {name} {canonical}{scope}{tail}");
                break;
            }
        }
    }
    if request
        .split_whitespace()
        .eq(["what", "changed", "recently"])
    {
        return Some(Task::Invalid(
            "Type “What changed recently?” or choose Recent changes during a visual watch. No previous window is saved.",
        ));
    }
    if request == "what changed" {
        return Some(Task::Invalid(
            "Start “Watch this window for changes” first. No previous window is saved.",
        ));
    }
    // Resolve the entire request before launching anything. Planning alone never launches an app.
    static OPEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^open (.+?),? (?:and then |and |then )((?:show me how to|watch for|watch this window (?:until|for)|guide me to) .+)$",
        )
        .unwrap()
    });
    let (app, request) = if let Some(parts) = OPEN.captures(&request) {
        let Some(app) = navigation::application(&parts[1]) else {
            return Some(Task::Invalid("Name one supported app to inspect."));
        };
        (Some(app), parts.get(2)?.as_str())
    } else {
        (None, request.as_str())
    };
    if app.is_some() && scene::Condition::parse(request).is_some() {
        return Some(Task::Invalid("Start a screen state watch in the active window."));
    }
    let overview = request == "what am i looking at" || request.starts_with("what am i looking at in ");
    let following = request.starts_with("follow windows");
    let quiet = ["tell me when this window stops changing", "tell me when the log stops scrolling"]
        .into_iter().find(|prefix| request.starts_with(prefix));
    if quiet.is_some() && text.contains(char::is_control) {
        return Some(Task::Invalid("Use one window watch command."));
    }
    if quiet.is_some() || state.is_some() || overview || following || request.starts_with("watch this window") {
        let (command, mode) = if let Some(command) = quiet {
            (command, MonitorMode::Quiet)
        } else if let Some((length, goal)) = state {
            (&request[..length], MonitorMode::State(goal))
        } else if overview {
            ("what am i looking at", MonitorMode::Pinned)
        } else if following {
            ("follow windows in this app", MonitorMode::Follow)
        } else if request.starts_with("watch this window for the first layout change") {
            (
                "watch this window for the first layout change",
                MonitorMode::FirstLayout,
            )
        } else if request.starts_with("watch this window for the first visual change") {
            (
                "watch this window for the first visual change",
                MonitorMode::FirstChange,
            )
        } else if request.starts_with("watch this window for visual changes") {
            ("watch this window for visual changes", MonitorMode::Visual)
        } else {
            ("watch this window for changes", MonitorMode::Pinned)
        };
        if app.is_some() && mode.visual() {
            return Some(Task::Invalid(
                "Start visual monitoring in the active window.",
            ));
        }
        let mut tail = request.strip_prefix(command);
        let mut label = None;
        let mut alternative = None;
        let mut then_find = None;
        let mut point_when = None;
        let mut next = std::collections::VecDeque::new();
        let mut visual = false;
        let mut disappears = false;
        let mut successor = None;
        if let Some(goal) = request.strip_prefix("watch this window until ").filter(|_| state.is_none()) {
            let invalid = Task::Invalid("Try “Watch this window until the Preview button appears”, “Watch this window until the Loading button disappears”, or “Watch this window until the text Ready appears”.");
            disappears = goal.rsplit_once(" disappears").is_some_and(|(name, _)| {
                safe_control(name.strip_prefix("the ").unwrap_or(name))
            });
            let parts = if disappears { goal.rsplit_once(" disappears") } else { goal.split_once(" appears") };
            let Some((name, rest)) = parts else {
                return Some(invalid);
            };
            let name = name.strip_prefix("the ").unwrap_or(name);
            let name = if !notice && name.starts_with("text ") {
                let (first, other) = name.split_once(" or the ").map_or((name, None), |(a, b)| (a, Some(b)));
                let phrase = |part: &str| {
                    part.strip_prefix("text ").is_some_and(|label| {
                        !safe_control(part)
                            && safe_control(&format!("{label} button"))
                            && !label.split_whitespace().any(|w| matches!(w, "and" | "or" | "then" | "via"))
                    })
                };
                if app.is_some() || text.contains(char::is_control) || !phrase(first)
                    || other.is_some_and(|b| !phrase(b) || super::visual_phrase::normalized(b) == super::visual_phrase::normalized(first))
                {
                    return Some(invalid);
                }
                visual = true;
                alternative = other.map(|b| b[5..].to_owned());
                &first[5..]
            } else if let Some((first, other)) = name.split_once(" or the ") {
                if text.contains(char::is_control)
                    || other.starts_with("text ")
                    || first == other
                    || !safe_control(first)
                    || !safe_control(other)
                    || other.split_whitespace().any(|w| matches!(w, "and" | "or" | "then" | "via"))
                {
                    return Some(invalid);
                }
                alternative = Some(other.to_owned());
                first
            } else if safe_control(name) {
                name
            } else {
                return Some(invalid);
            };
            if name
                .split_whitespace()
                .any(|w| matches!(w, "and" | "or" | "then" | "via"))
            {
                return Some(invalid);
            }
            let rest = if let Some(after) = rest.strip_prefix(" and the ").filter(|_| disappears) {
                let Some((other, duration)) = after.split_once(" appears") else { return Some(invalid) };
                if other == name || !safe_control(other)
                    || other.split_whitespace().any(|w| matches!(w, "and" | "or" | "then" | "via"))
                {
                    return Some(invalid);
                }
                successor = Some(other.to_owned());
                duration
            } else {
                rest
            };
            if disappears && (visual || alternative.is_some()
                || text.contains(char::is_control) || rest.starts_with(" in the "))
            {
                return Some(invalid);
            }
            label = Some(name.to_owned());
            let handoff = if alternative.is_some() {
                rest.split_once(", if the first appears then find the ").map(|leg| (leg, 1))
                    .or_else(|| rest.split_once(", if the second appears then find the ").map(|leg| (leg, 2)))
            } else {
                rest.split_once(", then find the ").map(|leg| (leg, 1))
            };
            let point = if alternative.is_some() {
                rest.split_once(", if the first appears then point to the ").map(|leg| (leg, Some(1)))
                    .or_else(|| rest.split_once(", if the second appears then point to the ").map(|leg| (leg, Some(2))))
            } else {
                rest.split_once(", then point to the ").map(|leg| (leg, None))
            };
            if disappears && app.is_some() && (successor.is_none() || handoff.is_none()) {
                return Some(invalid);
            }
            if let Some(((duration, control), when)) = point {
                let Some((control, area)) = scoped_control(control) else {
                    return Some(invalid);
                };
                if !visual || !safe_control(control)
                    || control.split_whitespace().any(|w| matches!(w, "and" | "or" | "then" | "via"))
                {
                    return Some(invalid);
                }
                point_when = when;
                next.push_back((control.to_owned(), area));
                tail = Some(duration);
            } else if let Some(((duration, leg), trigger)) = handoff {
                let Some(route) = app.and_then(|first| Route::after_watch(text, leg, first)) else {
                    return Some(invalid);
                };
                then_find = Some((route, trigger));
                tail = Some(duration);
            } else if alternative.is_some() && app.is_some() {
                return Some(invalid);
            } else {
                tail = Some(rest);
            }
        }
        let mut region = String::new();
        let allows_area = !following;
        if allows_area {
            if let Some(area) = tail.and_then(|s| s.strip_prefix(" in the ")) {
                let (name, duration) = area
                    .split_once(" for ")
                    .map_or((area, ""), |(name, _)| (name, &area[name.len()..]));
                region = name.replace('-', " ");
                if !super::REGIONS.iter().flatten().any(|&r| r == region) {
                    return Some(Task::Invalid(
                        "Use one area without other actions, like “in the top right for two minutes”.",
                    ));
                }
                tail = Some(duration);
            }
        }
        if overview && tail != Some("") {
            return Some(Task::Invalid("Name one area, like “What am I looking at in the top right?”"));
        }
        let minutes = match tail.and_then(watch_minutes) {
            Some(n) => n,
            None if tail == Some("") => 1,
            _ if allows_area && (mode != MonitorMode::Pinned || label.is_some() || !region.is_empty()) => return Some(Task::Invalid(
                "Use one watch command. Put any area before the duration of 1 to 5 whole minutes.",
            )),
            _ if following => {
                return Some(Task::Invalid(
                    "Follow windows in this app for 1 to 5 whole minutes.",
                ))
            }
            _ => {
                return Some(Task::Invalid(
                    "Watch this window for changes for 1 to 5 whole minutes.",
                ))
            }
        };
        return Some(Task::Guide(Guide {
            app,
            region,
            visual,
            disappears,
            successor,
            query: Query::All,
            watch: if label.is_some() {
                Watch::Until(minutes)
            } else if overview {
                Watch::Overview
            } else {
                Watch::Changes { minutes, mode }
            },
            label,
            next,
            alternative,
            then_find,
            point_when,
        }));
    }
    if request.starts_with("watch for ") || request.starts_with("guide me to ") {
        let invalid = Task::Invalid("Try “Watch for the Preview button” or “Guide me to the More button then the Preview button”.");
        let single = request.starts_with("watch for ");
        let names = request
            .strip_prefix("watch for ")
            .or_else(|| request.strip_prefix("guide me to "))?;
        let mut region = String::new();
        let mut names = names;
        if single {
            if let Some((control, area)) = names.rsplit_once(" in the ") {
                if safe_control(control.strip_prefix("the ").unwrap_or(control)) {
                    region = area.replace('-', " ");
                    if app.is_some() {
                        return Some(Task::Invalid(
                            "Open the app first, then watch for the control in this window.",
                        ));
                    }
                    if !super::REGIONS.iter().flatten().any(|&r| r == region) {
                        return Some(Task::Invalid("Choose top, middle or bottom with left or right, or use top center, center or bottom center."));
                    }
                    names = control;
                }
            }
        }
        let mut watch = Watch::Control;
        if !single {
            if let Some((route, _)) = names.rsplit_once(" for ") {
                if let Some(minutes) = watch_minutes(&names[route.len()..]) {
                    if app.is_some() {
                        return Some(invalid);
                    }
                    names = route;
                    watch = Watch::Until(minutes);
                }
            }
        }
        let mut labels = std::collections::VecDeque::new();
        for part in names.split(" then ").take(6) {
            let raw = part.strip_prefix("the ").unwrap_or(part);
            let (label, area) = if matches!(watch, Watch::Until(_)) {
                let Some(target) = scoped_control(raw) else {
                    return Some(Task::Invalid("Choose a guide area like top left, center or bottom right."));
                };
                target
            } else {
                (raw, String::new())
            };
            if !safe_control(label) || labels.iter().any(|(prev, _)| prev == label) {
                return Some(invalid);
            }
            labels.push_back((label.to_owned(), area));
        }
        if (single && labels.len() != 1) || (!single && !(2..=5).contains(&labels.len())) {
            return Some(invalid);
        }
        let (first, first_area) = labels.pop_front()?;
        return Some(Task::Guide(Guide {
            app,
            label: Some(first),
            region: if single { region } else { first_area },
            visual: false,
            disappears: false,
            successor: None,
            query: Query::All,
            watch,
            next: labels,
            alternative: None,
            then_find: None,
            point_when: None,
        }));
    }
    let mut words = request.split_whitespace();
    let coach = match words.next()? {
        "plan" if matches!(words.next()?, "how" | "steps") => false,
        "show"
            if words.next()?.eq_ignore_ascii_case("me")
                && words.next()?.eq_ignore_ascii_case("how") =>
        {
            true
        }
        _ => return None,
    };
    if !words.next()?.eq_ignore_ascii_case("to") {
        return None;
    }
    let request = words.collect::<Vec<_>>().join(" ");
    let Some(goal) = screen_map::Goal::parse(&request) else {
        if coach {
            return Some(Task::Invalid("Try “Show me how to search”, “Show me how to fill out this form”, “Show me how to open settings”, or name a menu or tab."));
        }
        return Some(Task::Invalid("Try “Plan how to search”, “Plan how to fill out this form”, “Plan how to open settings”, or name a menu or tab."));
    };
    Some(Task::Guide(Guide {
        app,
        label: None,
        region: String::new(),
        watch: Watch::Off,
        next: Default::default(),
        alternative: None,
        then_find: None,
        point_when: None,
        visual: false,
        disappears: false,
        successor: None,
        query: Query::Plan { goal, coach },
    }))
}

pub(in crate::engine) fn map_query(query: Query) -> Task {
    simple_guide(query, None)
}

fn simple_guide(query: Query, label: Option<String>) -> Task {
    Task::Guide(Guide {
        app: None,
        label,
        region: String::new(),
        watch: Watch::Off,
        next: Default::default(),
        alternative: None,
        then_find: None,
        point_when: None,
        visual: false,
        disappears: false,
        successor: None,
        query,
    })
}

const NAME_CONTROL: &str = "Please name the button or link again.";

pub(in crate::engine) fn again(text: &str) -> bool {
    if text.contains(char::is_control) {
        return false;
    }
    let q = text.trim().trim_end_matches(['?', '.', '!']);
    q.eq_ignore_ascii_case("where is it") || q.eq_ignore_ascii_case("where is it now")
}

enum PointLabel {
    Plain(String),
    Repeated,
    Corrected(String),
}

pub(in crate::engine) struct Point {
    generation: u64,
    voice: bool,
    until: std::time::Instant,
    pin: (u32, u64),
    context: String,
    label: PointLabel,
}

impl Point {
    fn verified(
        generation: u64,
        voice: bool,
        before: &Frame,
        frame: &Frame,
        label: &str,
    ) -> Option<Box<Self>> {
        let context = point_context(frame)?;
        if point_context(before)? != context {
            return None;
        }
        Some(Box::new(Self {
            generation,
            voice,
            until: std::time::Instant::now() + Duration::from_secs(30),
            pin: (frame.window.pid, frame.window.id),
            context,
            label: PointLabel::Plain(label.to_owned()),
        }))
    }

    pub(in crate::engine) fn can_correct(&self, generation: u64) -> bool {
        self.valid(generation, false) && !matches!(self.label, PointLabel::Corrected(_))
    }

    pub(in crate::engine) fn valid(&self, generation: u64, voice: bool) -> bool {
        self.generation.wrapping_add(1) == generation
            && self.voice == voice
            && std::time::Instant::now() < self.until
    }
}

fn point_context(f: &Frame) -> Option<String> {
    (f.source == "Accessibility"
        && !f.window.app.trim().is_empty()
        && !f.window.title.trim().is_empty()
        && verify_web_area(f).is_ok()
        && f.document.is_none_or(|rect| rect.valid())
        && !scene::Scene::read(f, "").dialog())
    .then(|| crate::model::signature((&f.window, f.document, &f.page_digest, &f.x_page.url)))
}

pub(in crate::engine) fn repeat_task(point: Option<&Point>) -> Task {
    match point.map(|p| &p.label) {
        Some(PointLabel::Plain(label) | PointLabel::Corrected(label)) => {
            simple_guide(Query::All, Some(label.clone()))
        }
        _ => Task::Invalid(NAME_CONTROL),
    }
}

pub(in crate::engine) const RESEND: &str =
    "Check the spelling and resend “Show me the NAME button” or “Show me the NAME link”.";

const GUARDED: &str = "I can’t point to a guarded control. Nothing was clicked.";

pub(in crate::engine) fn correction(text: &str, recent: bool) -> Option<Task> {
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?:no|nope|sorry|oops|actually|oh|wait)[\s,.!]+)+").unwrap()
    });
    static MALFORMED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)^i\s+meant\b.*\b(?:button|link)\b").unwrap());
    let mut core = crate::utterance::core(text);
    while let Some(prefix) = PREFIX.find(core) {
        core = crate::utterance::lead(&core[prefix.end()..]);
    }
    let phrase = core.to_ascii_lowercase();
    if let Some(label) = phrase.strip_prefix("i meant the ") {
        if (label.ends_with(" button") || label.ends_with(" link")) && control_shape(label) {
            if guard::danger(label) || guard::injected(label) {
                return Some(Task::Invalid(GUARDED));
            }
            return Some(control_guide(text, label).unwrap_or(Task::Invalid(RESEND)));
        }
    }
    (recent && MALFORMED.is_match(&phrase)).then_some(Task::Invalid(RESEND))
}

pub(in crate::engine) fn show_request(text: &str) -> Option<Task> {
    plain_show(text).or_else(|| {
        let request = crate::utterance::core(text).to_ascii_lowercase();
        let label = request.strip_prefix("show me the ")?;
        ((label.ends_with(" button") || label.ends_with(" link"))
            && (guard::danger(label) || guard::injected(label)))
        .then_some(Task::Invalid(GUARDED))
    })
}

// Keep this separate from scoped navigation and the OCR-capable point grammar.
pub(in crate::engine) fn plain_show(text: &str) -> Option<Task> {
    let request = crate::utterance::core(text).to_ascii_lowercase();
    control_guide(text, request.strip_prefix("show me the ")?)
}

fn control_guide(text: &str, label: &str) -> Option<Task> {
    let name = label
        .strip_suffix(" button")
        .or_else(|| label.strip_suffix(" link"))?;
    if text.contains(char::is_control)
        || !safe_control(label)
        || name.split_whitespace().any(|word| {
            matches!(
                word,
                "and" | "or" | "then" | "via" | "in" | "at" | "button" | "link"
            )
        })
    {
        return None;
    }
    Some(simple_guide(Query::All, Some(label.to_owned())))
}

pub(in crate::engine) fn parse(text: &str) -> Option<Task> {
    if let Some(query) = screen_map::parse(text) {
        return Some(map_query(query));
    }
    static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"(?i)^(?:open (.+?),? (?:and |then |and then ))?",
        r"(?:map (?:the )?controls in (?:this|the active) window|",
        r"(?:point to|highlight|where is) (?:the )?(?:text ([\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79}?)|",
        r"([\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79} (?:button|link|tab|checkbox|switch|menu item)))",
        r"(?: (?:in|at) (?:the )?((?:top|bottom)[ -](?:left|center|right)|middle[ -](?:left|right)|center))?)$"
    )).unwrap()
    });
    let m = REQUEST.captures(text)?;
    if m.get(1).is_none()
        && m.get(4).is_none()
        && m.get(3).is_some_and(|v| {
            let name = v.as_str().to_ascii_lowercase();
            name.ends_with(" button") || name.ends_with(" link")
        })
    {
        return None; // Keep ordinary point requests on the existing AX and OCR path.
    }
    let app = match m.get(1) {
        Some(name) => match navigation::application(name.as_str()) {
            Some(app) => Some(app),
            None => return Some(Task::Invalid("Name one supported app to inspect.")),
        },
        None => None,
    };
    Some(Task::Guide(Guide {
        app,
        query: Query::All,
        watch: Watch::Off,
        next: Default::default(),
        alternative: None,
        then_find: None,
        point_when: None,
        visual: m.get(2).is_some(),
        disappears: false,
        successor: None,
        label: m.get(2).or_else(|| m.get(3)).map(|s| s.as_str().to_owned()),
        region: m.get(4).map_or_else(String::new, |s| {
            s.as_str().to_ascii_lowercase().replace('-', " ")
        }),
    }))
}

// OCR pieces arrive left to right on one line.
fn phrase_rect(parts: &[Rect]) -> Rect {
    let mut rect = parts[0];
    for part in &parts[1..] {
        rect.w = part.x + part.w - rect.x;
        let bottom = (rect.y + rect.h).max(part.y + part.h);
        rect.y = rect.y.min(part.y);
        rect.h = bottom - rect.y;
    }
    rect
}

fn visual_match(f: &Frame, label: &str, region: &str) -> Result<(Vec<Rect>, Rect)> {
    visual_candidate(f, label, region)?
        .context("Could not confirm one visible text match. Nothing clicked.")
}

fn visual_candidate(f: &Frame, label: &str, region: &str) -> Result<Option<(Vec<Rect>, Rect)>> {
    ensure!(
        !f.source.contains("(OCR unavailable)"),
        "Local text recognition is unavailable. Check Screen Recording access and try again."
    );
    const MISS: &str = "Could not confirm one visible text match. Nothing clicked.";
    let bounds = f.window.bounds;
    let in_area = |r| region.is_empty() || super::position(bounds, r) == region;
    let wanted = super::visual_phrase::normalized(label);
    let mut words = f.targets.iter().filter(|t| {
        t.role == "ocr" && in_area(t.rect) && super::visual_phrase::normalized(&t.label) == wanted
    });
    let word = words.next();
    ensure!(words.next().is_none(), MISS);
    let pieces =
        super::visual_phrase::split_label_where(f, label, |parts| in_area(phrase_rect(parts)))?;
    let parts = match (word, pieces) {
        (Some(t), None) if !t.editable && !t.protected => vec![t.rect],
        (None, Some(parts)) => parts,
        (None, None) => return Ok(None),
        _ => anyhow::bail!(MISS),
    };
    let rect = phrase_rect(&parts);
    ensure!(
        rect.valid()
            && bounds.contains((rect.x, rect.y))
            && rect.x + rect.w <= bounds.x + bounds.w
            && rect.y + rect.h <= bounds.y + bounds.h,
        MISS
    );
    ensure!(in_area(rect), MISS);
    Ok(Some((parts, rect)))
}

impl Run<'_> {
    pub(in crate::engine) async fn guide_window(
        &mut self,
        c: &Session<'_>,
        mut guide: Guide,
    ) -> Result<Value> {
        guide.query.validate(&c.k.redactor)?;
        let icons = matches!(guide.query, Query::Relative { .. });
        ensure!(
            !icons || self.engine.device.supports().platform == "macos",
            "Finding unnamed icons requires Mac Accessibility."
        );
        for label in guide.label.iter().chain(guide.next.iter().map(|(label, _)| label)).chain(&guide.alternative).chain(&guide.successor) {
            ensure!(
                !c.k.redactor.secret(label) && !guard::injected(label),
                "Use a plain control label."
            );
        }
        let first = guide.app.map_or_else(
            || "Inspect the active window".to_owned(),
            |app| format!("Open and verify {app}"),
        );
        let follow = guide
            .then_find
            .as_ref()
            .map(|(route, _)| route.follow_up_app(&c.k.redactor))
            .transpose()?;
        let trigger = guide.then_find.as_ref().map(|(_, trigger)| *trigger);
        let condition = match (guide.alternative.is_some(), trigger) {
            (true, Some(1)) => Some("first"),
            (true, Some(2)) => Some("second"),
            _ => None,
        };
        let next_app = follow.map(|app| format!("Review opening {app}"));
        let watching = matches!(guide.watch, Watch::Control | Watch::Until(_));
        let seconds = match guide.watch {
            Watch::Until(minutes) => {
                ensure!(
                    self.engine.device.supports().platform == "macos",
                    "Timed control watches require Mac."
                );
                minutes * 60
            }
            _ => 20,
        };
        if matches!(
            guide.watch,
            Watch::Overview | Watch::Changes { .. } | Watch::Until(_)
        ) {
            let in_call = self.origin == super::Origin::Voice
                && self.chat.is_some()
                && guide.app.is_none()
                && guide.then_find.is_none()
                && !guide.visual && !guide.disappears;
            let spoken_overview = in_call
                && matches!(guide.watch, Watch::Overview)
                && !guide.region.is_empty()
                && self.mode == Mode::Drive
                && self.engine.device.supports().platform == "macos";
            let spoken_control = in_call && matches!(guide.watch, Watch::Until(_));
            if spoken_control {
                ensure!(self.mode == Mode::Drive, "Use Safety mode for a timed watch during a call.");
                let limit = crate::voice::tool_limit(c.p.voice).as_secs() / 60;
                let unit = if limit == 1 { "minute" } else { "minutes" };
                ensure!(
                    seconds <= limit * 60,
                    "I can watch for up to {limit} {unit} during this call. Type longer requests in Hover."
                );
            }
            ensure!(
                self.origin == super::Origin::Local || spoken_control || spoken_overview,
                "Ask about this window locally."
            );
        }
        let description;
        let second = if let Watch::Changes { minutes, mode } = guide.watch {
            let unit = if minutes == 1 { "minute" } else { "minutes" };
            description = if guide.app.is_some() {
                ensure!(
                    self.engine.device.supports().platform == "macos",
                    "Opening an app to watch its layout requires Mac."
                );
                ensure!(
                    matches!(mode, MonitorMode::Pinned | MonitorMode::FirstLayout),
                    "Choose a layout watch."
                );
                let scope = if guide.region.is_empty() {
                    "whole window"
                } else {
                    &guide.region
                };
                let what = if mode == MonitorMode::FirstLayout {
                    "the first layout change"
                } else {
                    "layout changes"
                };
                format!("Watch the {scope} locally for {what} for up to {minutes} {unit}. Stop on focus change. No images or input.")
            } else if mode.visual() {
                ensure!(
                    self.engine.device.supports().platform == "macos",
                    "Visual monitoring requires Mac."
                );
                if mode == MonitorMode::Quiet {
                    ensure!(self.typed_console, "Type this watch directly in Hover.");
                    let scope = if guide.region.is_empty() { "whole window" } else { &guide.region };
                    format!("Sample the whole window locally for up to {minutes} {unit}. Look for movement followed by three quiet seconds in the {scope}. Stop on focus change. No images saved or shared.")
                } else if mode == MonitorMode::FirstChange {
                    let scope = if guide.region.is_empty() {
                        "the window".to_owned()
                    } else {
                        format!("the {}", guide.region)
                    };
                    format!("Sample the whole window locally for up to {minutes} {unit}. Stop at the first verified change in {scope} or on focus change. No images saved or shared.")
                } else if guide.region.is_empty() {
                    format!("Watch this window for visual changes for {minutes} {unit} using local image samples. Stop on focus change. No images saved or shared.")
                } else {
                    format!("Sample the whole window locally for {minutes} {unit}. Report changes only in the {}. Stop on focus change. No images saved or shared.", guide.region)
                }
            } else if let MonitorMode::State(goal) = mode {
                ensure!(self.chat.is_some(), "Start a screen state watch by typing in Hover.");
                ensure!(self.engine.device.supports().platform == "macos", "Screen state watches require Mac.");
                let area = if guide.region.is_empty() { "whole window" } else { &guide.region };
                format!("Watch the {area} locally for up to {minutes} {unit}. Check twice for this state: {}. No images or input.", goal.description())
            } else if mode == MonitorMode::FirstLayout {
                ensure!(
                    self.engine.device.supports().platform == "macos",
                    "Layout monitoring without images requires Mac."
                );
                let scope = if guide.region.is_empty() {
                    "this window".to_owned()
                } else {
                    format!("the {}", guide.region)
                };
                format!("Watch {scope} locally for up to {minutes} {unit}. Stop at the first verified layout change or on focus change. No images or input.")
            } else if mode == MonitorMode::Follow {
                ensure!(
                    self.engine.device.supports().platform == "macos",
                    "Following windows requires Mac."
                );
                format!("Follow windows locally in the same app for {minutes} {unit}. Stop when the app changes. No input sent.")
            } else {
                let scope = if guide.region.is_empty() {
                    "this window".to_owned()
                } else {
                    format!("the {}", guide.region)
                };
                ensure!(
                    guide.region.is_empty() || self.engine.device.supports().platform == "macos",
                    "Regional layout monitoring requires Mac."
                );
                format!("Watch {scope} locally for layout changes for {minutes} {unit} or until stopped, without sending input")
            };
            description.as_str()
        } else if matches!(guide.watch, Watch::Overview) {
            if guide.region.is_empty() {
                "Describe visible controls and status locally without sending input"
            } else {
                description = format!("Describe visible controls and status in the {} locally without sending input", guide.region);
                &description
            }
        } else if let Watch::Until(minutes) = guide.watch {
            let unit = if minutes == 1 { "minute" } else { "minutes" };
            let area = if guide.region.is_empty() {
                "this window".to_owned()
            } else {
                format!("the {}", guide.region)
            };
            description = if guide.successor.is_some() {
                format!("Watch this window for up to {minutes} {unit}. Confirm only the first control twice, then only the second twice. No clicks.")
            } else if guide.disappears {
                format!("Watch this window locally for up to {minutes} {unit}. Confirm the control twice, then check twice that it is gone. No clicks.")
            } else if guide.visual && !guide.next.is_empty() {
                let destination = guide.next.front()
                    .filter(|(_, region)| !region.is_empty())
                    .map(|(_, region)| format!("the {region}"))
                    .unwrap_or_else(|| "this window".to_owned());
                let check = match guide.point_when {
                    Some(1) => "Only if the first phrase appears alone twice",
                    Some(2) => "Only if the second phrase appears alone twice",
                    _ => "After confirming the text twice",
                };
                format!("Read the whole window locally for up to {minutes} {unit}. {check} in {area}, verify and point to the control in {destination}. No clicks or image sharing.")
            } else if !guide.next.is_empty() {
                format!("Point to each control in order in this window. Wait up to {minutes} {unit} total. No clicks.")
            } else if guide.visual && guide.alternative.is_some() {
                format!("Read the whole window locally for up to {minutes} {unit}. Point to either phrase seen alone twice in {area}. Stop if both appear. No clicks or image sharing.")
            } else if guide.alternative.is_some() {
                format!("Watch {area} locally for up to {minutes} {unit}. Point to whichever control appears alone twice. Stop if both appear. No clicks.")
            } else if guide.visual {
                format!("Read the whole window locally for up to {minutes} {unit} and point to matching text in {area}. No clicks or image sharing.")
            } else {
                format!("Watch {area} locally for up to {minutes} {unit} and point to one verified control without clicking")
            };
            description.as_str()
        } else if watching && !guide.region.is_empty() {
            description = format!(
                "Watch the {} for up to 20 seconds and point without clicking",
                guide.region
            );
            description.as_str()
        } else if watching {
            "Watch this window for up to 20 seconds and highlight matching controls without clicking"
        } else if matches!(
            guide.query,
            Query::Plan {
                goal: screen_map::Goal::NumberFields,
                ..
            }
        ) {
            ensure!(
                self.engine.device.supports().platform == "macos",
                "Field numbering requires Mac."
            );
            "Verify and number up to eight visible form fields without editing them"
        } else if matches!(guide.query, Query::Plan { coach: true, .. }) {
            "Verify the controls, highlight the first one and suggest steps without sending input"
        } else if matches!(guide.query, Query::Plan { .. }) {
            "Verify the controls and suggest steps without sending input"
        } else if guide.visual {
            "Check visible text twice locally without clicking"
        } else if guide.label.is_some() || guide.query.is_find() {
            "Verify and point to one control without clicking"
        } else {
            "Compare two reads of the visible controls"
        };
        if matches!(self.mode, Mode::DryRun | Mode::Guide) {
            let mut preview = format!("{first}, then {second}");
            if let Some(next) = &next_app {
                let condition = condition.map_or_else(|| "Only after verification".to_owned(), |which| {
                    format!("Only if the {which}-named control appears alone twice")
                });
                preview.push_str(&format!(". {condition}, {next} and point to the requested control without clicking."));
            }
            return Ok(json!({"proposed":preview,"message":preview}));
        }
        ensure!(
            self.mode == Mode::Drive && c.p.screen,
            "Use Safety mode with screen access."
        );
        if guide.visual {
            ensure!(
                self.engine.device.permissions().capture,
                "Screen recording access is required to locate visible text."
            );
        }
        if guide.app.is_some() && matches!(guide.watch, Watch::Until(_) | Watch::Changes { .. }) {
            ensure!(!c.p.local_only, "Device only is enabled.");
        }
        let mut steps = vec![first.as_str(), second];
        steps.extend(
            guide
                .next
                .iter()
                .map(|_| "Verify and highlight the next control"),
        );
        if let Some(next) = &next_app {
            steps.extend([next.as_str(), "Verify and point to the second control"]);
        }
        let mut total = steps.len();
        self.engine
            .event("plan", json!({"req_id":self.id,"steps":steps}));
        self.report(0, total, "running", &first);
        // A local follow-up stays on the shared window unless the user explicitly
        // requests another app or asks to follow windows in the current app.
        if guide.app.is_none()
            && !matches!(
                guide.watch,
                Watch::Changes {
                    mode: MonitorMode::Follow,
                    ..
                }
            )
        {
            self.bind_confirmed_window();
        }
        let mut expected = self.confirmed_window.as_ref().map(|pin| (pin.pid, pin.id));
        let mut repeat = self.point.take();
        if let Some(point) = &repeat {
            ensure!(
                expected.is_none_or(|pin| pin == point.pin),
                "{NAME_CONTROL}"
            );
        }
        if let Some(app) = guide.app {
            ensure!(
                std::env::var_os("REFLEXDESK_TARGET_PID").is_none(),
                "This session is limited to one app."
            );
            self.engine.device.require_control()?;
            self.sequence_started = true;
            let transition;
            let handoff = if guide.successor.is_some() {
                let destination = follow.context("Choose a second app.")?;
                transition = format!("{second} Only after the change, review opening {destination} separately.");
                Handoff::LayoutWatch(&transition)
            } else if let Watch::Until(minutes) = guide.watch {
                Handoff::AppWatch(minutes, follow, condition)
            } else if matches!(guide.watch, Watch::Changes { .. }) {
                Handoff::LayoutWatch(second)
            } else {
                Handoff::Single
            };
            let launch = self
                .launch_from(c, navigation::Navigation::app(app), None, 0., true, handoff)
                .await?;
            let pid = launch
                .pid
                .filter(|pid| *pid != 0 && launch.window != 0)
                .context("Could not verify the opened window.")?;
            expected = Some((pid, launch.window));
        }
        self.engine
            .event("desktop", json!({"req_id":self.id,"mode":self.mode}));
        let mut previous: Option<Frame> = None;
        match guide.watch {
            Watch::Overview => {
                return self
                    .monitor_window(None, MonitorMode::Pinned, &guide.region, None)
                    .await
            }
            Watch::Changes { minutes, mode } => {
                return self
                    .monitor_window(Some(minutes), mode, &guide.region, guide.app.zip(expected))
                    .await
            }
            _ => {}
        }
        let timed_watch = matches!(guide.watch, Watch::Until(_));
        // A sparse window may lose its OCR supplement when a control appears.
        // Use one pinned native source throughout a scoped Mac watch.
        let accepts_area = timed_watch || !guide.region.is_empty();
        let native_watch = icons
            || timed_watch
            || (watching
                && !guide.region.is_empty()
                && self.engine.device.supports().platform == "macos");
        let interval_ms = if timed_watch { 1000 } else { 400 };
        let deadline = std::time::Instant::now() + Duration::from_secs(seconds);
        // Keep takeover detection active when a further launch is planned.
        if watching && follow.is_none() {
            self.engine.lock.hands_off(self.ticket);
        }
        let mut timed_steps = timed_watch && !guide.next.is_empty();
        let mut highlights = 0;
        let mut skipped = 0;
        let mut skipped_steps = Vec::new();
        let mut match_after = 0;
        let mut witnesses: Vec<(String, &'static str, Rect)> = Vec::new();
        let mut retries = 0;
        let text_guide = timed_steps && guide.visual;
        let mut switching_source = false;
        for attempt in 0.. {
            let text_watch = timed_watch && guide.visual;
            if attempt
                == if watching {
                    seconds * 1000 / interval_ms
                } else {
                    3
                }
            {
                break;
            }
            if timed_steps {
                let Some((_, resumed)) = self.guide_checkpoint(false).await? else { break };
                if resumed {
                    match_after = attempt + 1;
                    self.update_progress("watching", "Resuming. Rechecking the same window.");
                }
            }
            if watching || icons {
                match tokio::time::timeout_at(deadline.into(), self.ready()).await {
                    Ok(result) => result?,
                    Err(_) => break,
                }
                if expected.is_some() || native_watch {
                    let device = self.engine.device.clone();
                    let front = tokio::task::spawn_blocking(move || device.observe_front_window())
                        .await?
                        .filter(|&(pid, id)| pid != 0 && id != 0)
                        .context("Cannot verify the active window.")?;
                    ensure!(
                        expected.is_none_or(|pin| pin == front),
                        "Focus changed. Watch stopped."
                    );
                    expected = Some(front);
                }
                if std::time::Instant::now() >= deadline {
                    break;
                }
            }
            self.check_drive_mode()?;
            if text_watch {
                let prefs = self.engine.prefs.read().unwrap();
                ensure!(
                    prefs.screen && prefs.pixels,
                    "Enable Include window images for a text watch."
                );
            }
            let f = if let Some(point) = &repeat {
                self.ready().await?;
                let pin = point.pin;
                let generation = self.engine.remaining_route.lock().unwrap().generation;
                ensure!(
                    point.valid(generation, self.chat.is_none())
                        && self.engine.prefs.read().unwrap().screen
                        && self.engine.device.supports().platform == "macos",
                    "{NAME_CONTROL}"
                );
                // The Mac monitor checks the front pin under the scan lock, without OCR.
                let frame = self
                    .engine
                    .observe_with(move |device| device.observe_monitor(pin))
                    .await?;
                ensure!(
                    point_context(&frame).as_ref() == Some(&point.context),
                    "{NAME_CONTROL}"
                );
                self.check_agent_frame(frame)?
            } else if let Some(pin) = previous.as_ref().filter(|_| guide.visual) {
                self.ready().await?;
                let scan = self.point_scan(pin.window.clone()).await?;
                self.check_agent_frame(scan)?
            } else if native_watch {
                ensure!(
                    self.engine.prefs.read().unwrap().screen,
                    "Screen access disabled."
                );
                let start = std::time::Instant::now();
                let front = expected.context("Cannot verify the active window.")?;
                let device = self.engine.device.clone();
                let frame = tokio::task::spawn_blocking(move || {
                    let frame = if icons {
                        device.observe_icons(front)
                    } else {
                        device.observe_monitor(front)
                    };
                    device.release_capture();
                    ensure!(
                        device.observe_front_window() == Some(front),
                        "Focus changed. Watch stopped."
                    );
                    let frame = frame?;
                    ensure!(
                        (frame.window.pid, frame.window.id) == front,
                        "Focus changed. Watch stopped."
                    );
                    Ok::<_, anyhow::Error>(frame)
                })
                .await?;
                self.check_drive_mode()?;
                ensure!(self.engine.lock.live(self.ticket), "Stopped");
                ensure!(
                    self.engine.prefs.read().unwrap().screen,
                    "Screen access disabled."
                );
                let frame = match frame {
                    Err(error)
                        if previous.is_some()
                            && retries < 2
                            && error.to_string() == crate::platform::AX_UNAVAILABLE =>
                    {
                        // Keep the document pin but never match across a failed read.
                        retries += 1;
                        match_after = attempt + 2;
                        self.report(
                            highlights + skipped + 1,
                            total,
                            "recovering",
                            "Accessibility did not respond. Rechecking the same window.",
                        );
                        tokio::time::sleep(
                            Duration::from_millis(interval_ms)
                                .min(deadline.saturating_duration_since(std::time::Instant::now())),
                        )
                        .await;
                        continue;
                    }
                    result => result?,
                };
                let frame = self.engine.check_observation(frame, start)?;
                self.check_agent_frame(frame)?
            } else {
                let observed = self.agent_observation(false, expected).await;
                self.engine.device.release_capture();
                observed?
            };
            ensure!(
                f.window.pid != 0
                    && f.window.id != 0
                    && f.window.bounds.valid()
                    && guide
                        .app
                        .is_none_or(|app| navigation::same_app(app, &f.window.app))
                    && !guard::private_frame(&f)
                    && !guard::sensitive_window(&f.window)
                    && guard::injection_region(&f).is_none()
                    && !f.browser_alert
                    && !f.controls_capped
                    && !f.source.contains("(partial)")
                    && !f.targets.iter().any(|t| t.protected),
                "Cannot verify a complete, safe window."
            );
            if text_watch {
                ensure!(
                    f.x_page.text.is_empty(),
                    "Text recognition unavailable on this page. Watch for a named control instead."
                );
            }
            if icons {
                ensure!(
                    f.source == "Accessibility" && !c.k.redactor.secret(&f.all_text()),
                    "Cannot safely verify the icon."
                );
            }
            if native_watch {
                verify_web_area(&f)?;
                ensure!(
                    !scene::Scene::read(&f, "").dialog(),
                    "Close the dialog or sheet and try again."
                );
            }
            if watching || icons {
                let device = self.engine.device.clone();
                let window = f.window.clone();
                tokio::task::spawn_blocking(move || {
                    device.check_dialog(&window)?;
                    if text_watch || icons {
                        ensure!(
                            device.observe_front_window() == Some((window.pid, window.id)),
                            "Focus changed. Watch stopped."
                        );
                    }
                    Ok::<_, anyhow::Error>(())
                })
                .await??;
                self.check_drive_mode()?;
                ensure!(self.engine.lock.live(self.ticket), "Stopped");
                if std::time::Instant::now() >= deadline {
                    break;
                }
            }
            if text_watch {
                let prefs = self.engine.prefs.read().unwrap();
                ensure!(prefs.screen && prefs.pixels, "Window images disabled.");
            }
            // Keep the window pin and deadline, discard the old route and its match evidence.
            let (replacement, resumed) = if timed_steps {
                let Some(state) = self.guide_checkpoint(true).await? else { break };
                state
            } else if watching {
                (self.engine.take_watch(self.ticket), false)
            } else {
                (None, false)
            };
            if resumed {
                match_after = attempt + 2;
            }
            let redirected = replacement.is_some();
            if let Some(change) = replacement {
                // This read may already have been underway when the correction arrived.
                match_after = attempt + 2;
                if change.skip {
                    let (next, area) = guide.next.pop_front().context("No later step.")?;
                    guide.label = Some(next);
                    guide.region = area;
                    skipped += 1;
                    skipped_steps.push(highlights + skipped);
                    steps[highlights + skipped] = "Skipped at your request, not verified";
                    self.engine.event("plan", json!({"req_id":self.id,"steps":steps,"skippedSteps":skipped_steps}));
                }
                let area_only = change.label.is_none();
                if let Some(label) = change.label {
                    guide.label = Some(label);
                    guide.alternative = change.alternative;
                }
                if let Some(area) = change.area {
                    guide.region = area;
                }
                if !change.keep_steps {
                    timed_steps = false;
                    guide.next.clear();
                    guide.point_when = None;
                    guide.then_find = None;
                    total = highlights + skipped + 2;
                    steps.truncate(total);
                    steps[total - 1] = if area_only {
                        "Check for the same target in the updated area twice"
                    } else if text_watch {
                        "Check for the replacement text twice"
                    } else {
                        "Verify and highlight the replacement control"
                    };
                    self.engine
                        .event("plan", json!({"req_id":self.id,"steps":steps,"skippedSteps":skipped_steps}));
                }
            }
            if watching && !text_watch {
                for (next, area) in &guide.next {
                    ensure!(
                        locate(&f, next, area)?.is_none(),
                        "A later control is already visible. Point to it directly."
                    );
                }
            }
            if guide.visual && !text_watch && attempt == 0 {
                self.report(1, 2, "running", second);
                previous = Some(f);
                continue;
            }
            let mut label = guide.label.as_deref();
            let mut current = label
                .filter(|_| !guide.visual && !redirected)
                .map(|label| locate(&f, label, &guide.region))
                .transpose()?
                .flatten();
            let mut outcome = 1;
            if let Some(other) = guide.alternative.as_deref().filter(|_| !redirected && !guide.visual) {
                if let Some(target) = locate(&f, other, &guide.region)? {
                    ensure!(current.is_none(), "Both controls appeared. Watch stopped.");
                    label = Some(other);
                    current = Some(target);
                    outcome = 2;
                }
            }
            if let Some(before) = &previous {
                ensure!(
                    before.window.pid == f.window.pid
                        && before.window.id == f.window.id
                        && before.window.app == f.window.app
                        && before.window.title == f.window.title
                        && (if timed_watch && before.window.bounds != f.window.bounds {
                            same_document_geometry(before, &f)
                        } else {
                            before.window.bounds == f.window.bounds && before.document == f.document
                        })
                        && (!native_watch || before.page_digest == f.page_digest)
                        && before.x_page.url == f.x_page.url
                        && (guide.visual || switching_source || before.source == f.source),
                    "Window changed during inspection."
                );
                ensure!(self.engine.lock.live(self.ticket), "Stopped");
                switching_source = false;
                if let Some(label) = label {
                    let mut confirmed_area = None;
                    if guide.disappears {
                        let prior = locate(before, label, "")?;
                        let successor = |frame: &Frame| -> Result<Option<Rect>> {
                            let Some(next) = guide.successor.as_deref() else { return Ok(None) };
                            Ok(locate(frame, next, "")?.map(|t| t.rect))
                        };
                        let now = successor(&f)?;
                        let was = successor(before)?;
                        if attempt < match_after || before.window.bounds != f.window.bounds {
                            witnesses.clear();
                        } else if let Some(target) = current {
                            witnesses.clear();
                            if now.is_none() && was.is_none() && prior.is_some_and(|t| t.rect == target.rect) {
                                // A second stable control distinguishes loss of the target
                                // from a transient empty or replaced accessibility tree.
                                let earlier = control_index(before);
                                witnesses.extend(visible(&f).filter(|(t, role)| {
                                    t.rect != target.rect && !t.label.trim().is_empty()
                                        && earlier.contains(&(t.label.as_str(), *role, geometry(t.rect)))
                                }).map(|(t, role)| (t.label.clone(), role, t.rect)));
                            }
                        } else if !witnesses.is_empty() {
                            let remaining = control_index(&f);
                            witnesses.retain(|(name, role, rect)| {
                                remaining.contains(&(name.as_str(), *role, geometry(*rect)))
                            });
                            if !witnesses.is_empty() && prior.is_none() {
                                if guide.successor.is_some() {
                                    if let Some(rect) = now.filter(|_| now == was) {
                                        let area = super::position(f.window.bounds, rect);
                                        if guide.then_find.is_none() {
                                            self.report(2, 2, "running", "Control change verified");
                                            return Ok(json!({"disappeared":true,"executed":false,"area":area,
                                                "answer":format!("The first control disappeared. The second is in the {area}. Nothing clicked.")}));
                                        }
                                        confirmed_area = Some(area);
                                    }
                                } else {
                                    self.report(2, 2, "running", "Control no longer visible");
                                    return Ok(json!({"disappeared":true,"executed":false,
                                        "answer":"The control is no longer visible in this window. Nothing clicked."}));
                                }
                            }
                        }
                    } else if guide.visual {
                        let confirmed = if text_watch {
                            let mut candidate = visual_candidate(&f, label, &guide.region)?;
                            let mut phrase = label;
                            if let Some(other) = guide.alternative.as_deref() {
                                if let Some(found) = visual_candidate(&f, other, &guide.region)? {
                                    ensure!(candidate.is_none(), "Both phrases appeared. Watch stopped.");
                                    phrase = other;
                                    outcome = 2;
                                    candidate = Some(found);
                                }
                            }
                            match candidate {
                                Some((parts, rect))
                                    if attempt >= match_after.max(2)
                                        && before.source == f.source
                                        && before.window.bounds == f.window.bounds
                                        && visual_candidate(before, phrase, &guide.region)?
                                            .is_some_and(|(prior, _)| prior == parts) =>
                                {
                                    Some(rect)
                                }
                                _ => None,
                            }
                        } else {
                            let (parts, rect) = visual_match(&f, label, &guide.region)?;
                            if attempt == 2 {
                                ensure!(
                                    before.source == f.source
                                        && visual_match(before, label, &guide.region)?.0 == parts,
                                    "The visible text moved. Nothing clicked."
                                );
                                Some(rect)
                            } else {
                                None
                            }
                        };
                        if let Some(rect) = confirmed {
                            let skipped = guide.point_when.is_some_and(|trigger| trigger != outcome);
                            if let Some((control, region)) = guide.next.pop_front().filter(|_| !skipped) {
                                // Retain the window and document pin across the OCR → AX transition.
                                // Only the next two native reads can prove the control.
                                guide.visual = false;
                                guide.alternative = None;
                                guide.label = Some(control);
                                guide.region = region;
                                switching_source = true;
                                match_after = attempt + 2;
                                highlights = 1;
                                self.offer_watch(true, &guide, deadline, Some((2, 2)));
                                let scope = if guide.region.is_empty() {
                                    "this window".to_owned()
                                } else {
                                    format!("the {}", guide.region)
                                };
                                self.report(2, total, "watching", &format!("Text confirmed. Checking the control in {scope}"));
                                previous = Some(f);
                                tokio::time::sleep(Duration::from_millis(interval_ms)
                                    .min(deadline.saturating_duration_since(std::time::Instant::now()))).await;
                                continue;
                            }
                            let area = super::position(f.window.bounds, rect);
                            self.step = 2;
                            self.log(
                                "point",
                                "Located matching text",
                                area,
                                None,
                                None,
                                Some(rect),
                            )?;
                            self.report(2, 2, "running", "Text located");
                            if guide.alternative.is_some() {
                                let which = if outcome == 1 { "first" } else { "second" };
                                if skipped {
                                    return Ok(json!({"located":true,"visual":true,"verified":false,"executed":false,"area":area,"outcome":outcome,
                                        "answer":format!("I saw the {which} phrase in the {area}. I skipped the control check. Nothing clicked.")}));
                                }
                                return Ok(json!({"located":true,"visual":true,"verified":false,"executed":false,"area":area,"outcome":outcome,
                                    "answer":format!("I found the {which} phrase in the {area}. I can’t confirm it’s a control. Nothing clicked.")}));
                            }
                            return Ok(
                                json!({"located":true,"visual":true,"verified":false,"executed":false,"area":area,
                                "answer":format!("I found matching text in the {area}. I can’t confirm it’s a control. Nothing clicked.")}),
                            );
                        }
                    } else if let Some(b) = current {
                        // A resize restarts the two-read proof in the new coordinate space.
                        if attempt >= match_after
                            && before.window.bounds == f.window.bounds
                            && locate(before, label, &guide.region)? == Some(b)
                        {
                            if let Some(mut point) = repeat.take() {
                                let generation =
                                    self.engine.remaining_route.lock().unwrap().generation;
                                ensure!(
                                    point.valid(generation, self.chat.is_none()),
                                    "{NAME_CONTROL}"
                                );
                                // Keep the original expiry. A repeat permits only a typed
                                // correction, never another repeat or a second correction.
                                if self.point_generation.is_some() {
                                    point.generation = generation;
                                    point.label = PointLabel::Corrected(label.to_owned());
                                    self.point = Some(point);
                                } else if !point.voice
                                    && matches!(point.label, PointLabel::Plain(_))
                                {
                                    point.generation = generation;
                                    point.label = PointLabel::Repeated;
                                    self.point = Some(point);
                                }
                            } else if let Some(generation) = self.point_generation {
                                if self.engine.device.supports().platform == "macos" {
                                    self.point = Point::verified(
                                        generation,
                                        self.chat.is_none(),
                                        before,
                                        &f,
                                        label,
                                    );
                                }
                            }
                            let area = super::position(f.window.bounds, b.rect);
                            self.step = highlights + skipped + 1;
                            self.log(
                                "point",
                                "Verified a visible control",
                                area,
                                None,
                                None,
                                Some(b.rect),
                            )?;
                            highlights += 1;
                            if let Some((next, region)) = guide.next.pop_front() {
                                guide.region = region;
                                guide.label = Some(next);
                                self.offer_watch(accepts_area, &guide, deadline,
                                    timed_steps.then_some((highlights + skipped + 1, total - 1)));
                                self.report(
                                    highlights + skipped + 1,
                                    total,
                                    "watching",
                                    "Check the highlighted control. Waiting for the next control",
                                );
                                previous = Some(f);
                                tokio::time::sleep(
                                    Duration::from_millis(interval_ms).min(deadline.saturating_duration_since(std::time::Instant::now())),
                                ).await;
                                continue;
                            }
                            if follow.is_some() && guide.alternative.is_some() && (Some(outcome) != trigger || guide.then_find.is_none()) {
                                let which = if outcome == 1 { "first" } else { "second" };
                                self.report(total, total, "running", "Second app skipped");
                                return Ok(json!({"verified":true,"located":true,"area":area,"executed":false,
                                    "outcome":outcome,"appsCompleted":1,
                                    "answer":format!("I found the {which} control in the {area}. I skipped the second app. Nothing clicked.")}));
                            }
                            confirmed_area = Some(area);
                        }
                    }
                    if let Some(area) = confirmed_area {
                        if let Some((route, _)) = guide.then_find.take() {
                            let app = guide.app.context("No watch app.")?;
                            let (pid, window) = expected.context("No watch window.")?;
                            tokio::time::timeout_at(deadline.into(), self.ready())
                                .await
                                .context("Watch expired.")??;
                            self.check_drive_mode()?;
                            ensure!(self.engine.lock.live(self.ticket), "Stopped");
                            ensure!(std::time::Instant::now() < deadline, "Watch expired.");
                            self.report(
                                2,
                                total,
                                "running",
                                "Control verified. Review the next app",
                            );
                            let pin = Handoff::Next {
                                until: Some(deadline),
                                find: true,
                                editable: false,
                                app,
                                pid,
                                window,
                            };
                            // Bound every pause in the second leg. The blocking launch
                            // checks this deadline independently after checking focus.
                            let mut result = tokio::time::timeout_at(
                                deadline.into(),
                                self.navigate_window(c, vec![route], Some(pin)),
                            )
                            .await
                            .context("Watch expired.")??;
                            let last = result["area"]
                                .as_str()
                                .context("Second control not verified.")?;
                            if guide.successor.is_some() {
                                result["answer"] = json!(format!("The first control disappeared and the next appeared in the {area}. The second app’s control is in the {last}. Nothing clicked."));
                                result["disappeared"] = json!(true);
                            } else if let Some(which) = condition {
                                result["answer"] = json!(format!("The {which}-named control appeared in the {area}. The next app’s control is in the {last}. Nothing clicked."));
                                result["outcome"] = json!(outcome);
                            } else {
                                result["answer"] = json!(format!("First control verified in the {area}. Second control found in the {last}. Nothing clicked."));
                            }
                            result["appsCompleted"] = json!(2);
                            result["executed"] = json!(false);
                            self.report(total, total, "running", "Both controls verified");
                            return Ok(result);
                        }
                        self.report(total, total, "running", "Control verified");
                        if guide.alternative.is_some() {
                            let which = if outcome == 1 { "first" } else { "second" };
                            return Ok(json!({"verified":true,"located":true,"area":area,
                                "executed":false,"outcome":outcome,
                                "answer":format!("I found the {which} control in the {area}. Nothing clicked.")}));
                        }
                        if let Some(trigger) = guide.point_when {
                            let which = if trigger == 1 { "first" } else { "second" };
                            return Ok(json!({"located":true,"verified":true,"highlights":1,"executed":false,"area":area,"outcome":trigger,
                                "answer":format!("I saw the {which} phrase and verified the control in the {area}. Nothing clicked.")}));
                        }
                        if text_guide {
                            return Ok(json!({"located":true,"verified":true,"highlights":1,"executed":false,"area":area,
                                "answer":format!("I saw the text and verified the control in the {area}. Nothing clicked.")}));
                        }
                        if follow.is_some() {
                            return Ok(
                                json!({"verified":true,"located":true,"area":area,"executed":false,"answer":format!("Replacement found in the {area}. I skipped the second app. Nothing clicked.")}),
                            );
                        }
                        if skipped > 0 {
                            return Ok(json!({"located":true,"verified":true,"highlights":highlights,"skipped":skipped,
                                "executed":false,"area":area,"answer":format!("Skipped {skipped}. Look at the {area} of the window. Nothing clicked.")}));
                        }
                        return Ok(
                            json!({"located":true,"verified":true,"highlights":highlights,"executed":false,"area":area,"answer":format!("Look at the {area} of the window. Nothing clicked.")}),
                        );
                    }
                } else {
                    let items = guide.query.read(&f)?;
                    if !items.is_empty() && items == guide.query.read(before)? {
                        self.step = 2;
                        if let Query::Plan { goal, coach } = &guide.query {
                            let (steps, controls) = goal.steps(&items, f.document)?;
                            let mut answer = String::from("Suggested steps. No actions taken.");
                            for (i, step) in steps.iter().enumerate() {
                                answer.push_str(&format!("\n{}. {step}", i + 1));
                            }
                            let mut reply = json!({"verified":true,"executed":false,"steps":steps,"answer":answer});
                            if matches!(goal, screen_map::Goal::NumberFields) {
                                let rects = controls
                                    .iter()
                                    .map(|item| item.target.rect)
                                    .collect::<Vec<_>>();
                                self.engine.event("field_markers", json!({"rects":rects}));
                                reply["fields"] = json!(rects.len());
                            } else if *coach {
                                let first = controls[0];
                                self.step = 1;
                                self.log(
                                    "point",
                                    "Verified the first suggested control",
                                    first.area,
                                    None,
                                    None,
                                    Some(first.target.rect),
                                )?;
                                reply["located"] = json!(true);
                                reply["area"] = json!(first.area);
                            }
                            self.report(2, 2, "running", "Plan ready");
                            return Ok(reply);
                        }
                        if guide.query.is_find() {
                            let (rect, role, area, evidence) = screen_map::point(&items);
                            if icons {
                                ensure!(
                                    self.engine.prefs.read().unwrap().screen,
                                    "Screen access disabled."
                                );
                                // Geometry goes only to the transient overlay, never the journal.
                                self.engine.event(
                                    "icon_point",
                                    json!({"req_id":self.id,"phase":"point","rect":rect}),
                                );
                                self.report(2, 2, "running", "Icon located");
                                return Ok(
                                    json!({"verified":true,"located":true,"executed":false,"area":area,
                                    "answer":format!("Look {role} the label in the {area}. Nothing clicked.")}),
                                );
                            }
                            let answer = if evidence == "nearby_label" {
                                format!("A {role} is near the matching label in the {area}. Nothing clicked.")
                            } else {
                                format!("Look for the {role} in the {area}. Nothing clicked.")
                            };
                            self.log(
                                "point",
                                "Verified a visible control",
                                area,
                                None,
                                None,
                                Some(rect),
                            )?;
                            self.report(2, 2, "running", "Control verified");
                            return Ok(
                                json!({"verified":true,"located":true,"area":area,"evidence":evidence,"answer":answer}),
                            );
                        }
                        self.report(2, 2, "running", "Layout verified");
                        return Ok(json!({"verified":true,"answer":screen_map::summary(&items)}));
                    }
                }
            }
            if watching {
                if !guide.disappears {
                    self.offer_watch(accepts_area, &guide, deadline,
                        timed_steps.then_some((highlights + skipped + 1, total - 1)));
                }
                if redirected || resumed
                    || (native_watch && attempt + 1 == match_after)
                    || attempt % (4000 / interval_ms) == 0
                {
                    let timed;
                    self.report(
                        highlights + skipped + 1,
                        total,
                        "watching",
                        if accepts_area {
                            let left = deadline
                                .saturating_duration_since(std::time::Instant::now())
                                .as_secs();
                            let area = if guide.region.is_empty() {
                                "this window".to_owned()
                            } else {
                                format!("the {}", guide.region)
                            };
                            timed = if guide.successor.is_some() {
                                format!("Waiting for the first control to be replaced · {left}s left")
                            } else if guide.disappears {
                                format!("Waiting for the control to disappear · {left}s left")
                            } else if text_watch && guide.alternative.is_some() {
                                format!("Watching locally for either phrase in {area} · {left}s left")
                            } else if guide.alternative.is_some() {
                                format!("Watching locally for either control in {area} · {left}s left")
                            } else if text_watch {
                                format!("Local text watch · {area} · {left}s left")
                            } else if redirected {
                                format!("Checking the new control in {area} · {left}s left")
                            } else {
                                format!("Watching {area} · {left}s left")
                            };
                            &timed
                        } else if redirected {
                            "Checking the new control in this window"
                        } else if highlights > 0 {
                            "Waiting for the next control"
                        } else {
                            "Watching this window for the requested control"
                        },
                    );
                }
                expected = Some((f.window.pid, f.window.id));
                previous = Some(f);
                tokio::time::sleep(
                    Duration::from_millis(interval_ms)
                        .min(deadline.saturating_duration_since(std::time::Instant::now())),
                )
                .await;
                continue;
            }
            if repeat.is_some() && attempt == 1 {
                anyhow::bail!("{NAME_CONTROL}");
            }
            if attempt == 2 || (icons && attempt == 1) {
                break;
            }
            self.report(
                1,
                2,
                if attempt == 0 {
                    "running"
                } else {
                    "recovering"
                },
                if attempt == 0 {
                    second
                } else {
                    "Checking the same window once more"
                },
            );
            expected = Some((f.window.pid, f.window.id));
            previous = Some(f);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if text_guide && timed_steps {
            anyhow::bail!("Watch ended before I could confirm both the text and the control. Nothing clicked.");
        }
        if timed_steps {
            anyhow::bail!("Watch ended. I showed {highlights} of {} controls. Nothing clicked.", total - 1);
        }
        ensure!(!watching, "Watch ended. No input sent.");
        anyhow::bail!("Could not confirm a stable, unambiguous result. Nothing clicked.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Rect;

    #[test]
    fn phase296_exact_reference_and_expiration() {
        assert!(again("Where is it?"));
        assert!(again("WHERE IS IT NOW."));
        for q in [
            "Please, where is it now?",
            "Where is it now? Then click",
            "Where is it now and open it",
            "Where is it now?\n",
            "Where is it in Notes?",
        ] {
            assert!(!again(q));
        }
        let mut point = Point {
            generation: 4,
            voice: false,
            until: std::time::Instant::now() + Duration::from_secs(30),
            pin: (1, 2),
            context: String::new(),
            label: PointLabel::Plain("Amber button".into()),
        };
        assert!(point.can_correct(5));
        assert!(point.valid(5, false));
        assert!(!point.valid(6, false));
        assert!(!point.valid(5, true));
        point.until = std::time::Instant::now();
        assert!(!point.can_correct(5));
        assert!(!point.valid(5, false));
    }

    #[test]
    fn phase304_unrelated_conversation_is_not_a_correction() {
        for text in [
            "I meant the blue sky",
            "I meant the link between these ideas",
            "Open Notes then show me the Amber button",
            "What if I meant the Amber link?",
        ] {
            assert!(correction(text, false).is_none(), "{text}");
        }
        assert!(matches!(
            correction("Oh, I meant the Actually Blue button", true),
            Some(Task::Guide(g)) if g.label.as_deref() == Some("actually blue button")
        ));
    }

    #[test]
    fn phase292_only_plain_control_requests_use_the_local_guide() {
        for text in [
            "Open Notes then show me the Amber button",
            "Show me the Amber button in this window",
            "Show me the Amber link in Safari",
            "Show me where the Amber button is",
            "Show me how to use the Amber button",
            "Show me the Amber button and click it",
            "Show me the Amber button then click the Indigo link",
            "Show me the Amber or Indigo button",
            "Show me the Amber\nbutton",
            "Show me the Amber checkbox",
            "Show me the weather",
        ] {
            assert!(plain_show(text).is_none(), "{text}");
        }
        assert!(matches!(
            plain_show("Show me the Save As button"),
            Some(Task::Guide(g)) if g.app.is_none() && !g.visual
                && g.label.as_deref() == Some("save as button")
        ));
    }

    #[test]
    fn phase138_alert_preserves_label_words_and_unrelated_requests() {
        for label in ["Appears on hover menu item", "Disappears on hover button"] {
            let goal = format!("Tell me when the Loading button changes to the {label}");
            assert!(matches!(plan(&goal), Some(Task::Guide(g)) if g.successor == Some(label.to_lowercase())));
        }
        assert!(matches!(plan("Tell me when the Search for Help button changes to the Preview button"),
            Some(Task::Guide(g)) if g.label.as_deref() == Some("search for help button")));
        assert!(plan("Let me know when the meeting starts\nthanks").is_none());
        assert!(plan("Let me know when the download finishes\nI have another tab open").is_none());
        assert!(plan("Tell me when the meeting starts\nthe Zoom link is in the invite").is_none());
        assert!(matches!(plan("Tell me when the Save changes to the Cloud button is replaced by the Preview button"),
            Some(Task::Guide(g)) if g.successor.as_deref() == Some("preview button")));
        assert!(matches!(plan("Tell me when the Save changes to the Cloud button appears"),
            Some(Task::Guide(g)) if g.label.as_deref() == Some("save changes to the cloud button")));
        assert!(matches!(plan("Tell me when the Loading button changes to the Search for Help button"),
            Some(Task::Guide(g)) if g.successor.as_deref() == Some("search for help button")));
    }

    #[test]
    fn phase137_area_before_event_preserves_duration_and_rejects_ambiguous_scope() {
        assert!(matches!(plan("Tell me when the Text Size button in the center appears"),
            Some(Task::Guide(g)) if !g.visual && g.label.as_deref() == Some("text size button")));
        let Some(Task::Guide(g)) = plan("Let me know when the Preview link in the bottom-right appears for two minutes") else { panic!() };
        assert_eq!(g.region, "bottom right");
        assert!(matches!(g.watch, Watch::Until(2)));
        for goal in [
            "Tell me when the More button in the top left appears in the center",
            "Tell me when the More button in the corner appears",
            "Tell me when the More button in the center goes away",
            "Tell me when the More button in the center shows up, then launch Mail",
        ] {
            assert!(matches!(plan(goal), Some(Task::Invalid(_))), "{goal}");
        }
    }

    #[test]
    fn phase142_state_watch_boundaries_and_active_window_hint() {
        for goal in [
            "Tell me when it says savedx",
            "Tell me when the progress bar reaches 100 %",
        ] {
            assert!(scene::Condition::parse(&goal.to_lowercase()).is_none());
        }
        assert!(matches!(
            plan("Tell me when it says saved,"),
            Some(Task::Invalid(_))
        ));
        assert!(matches!(
            plan("Tell me when it says saved\n"),
            Some(Task::Invalid("Use one screen state per watch."))
        ));
        assert!(matches!(
            plan("Open Notes and watch this window until it says saved"),
            Some(Task::Invalid(
                "Start a screen state watch in the active window."
            ))
        ));
    }

    #[test]
    fn phase133_unrelated_notifications_stay_out_of_control_watches() {
        assert!(plan("Let me know when the rain goes away").is_none());
        assert!(plan("Tell me when the forecast shows up").is_none());
        assert!(matches!(plan("Tell me when the text Ready appears"), Some(Task::Invalid(_))));
    }

    #[test]
    fn explicit_text_before_a_named_role_still_uses_vision() {
        let Some(Task::Guide(g)) = parse("Point to the text Subject field in the top right") else {
            panic!("expected a guide");
        };
        assert!(g.visual);
        assert_eq!(g.label.as_deref(), Some("Subject field"));
        assert_eq!(g.region, "top right");
        assert!(matches!(parse("Where is the text field"), Some(Task::Guide(g)) if !g.visual));
    }

    fn frame() -> Frame {
        let mut f = Frame::default();
        f.window.bounds = Rect {
            x: -300.,
            y: 50.,
            w: 300.,
            h: 180.,
        };
        f.targets.push(Target {
            role: "AXButton".into(),
            label: "Export".into(),
            rect: Rect {
                x: -290.,
                y: 60.,
                w: 20.,
                h: 20.,
            },
            ..Default::default()
        });
        f
    }

    #[test]
    fn phase136_control_index_matches_visible_geometry_role_and_label() {
        let mut f = frame();
        f.window.bounds.x = -100.;
        f.targets[0].rect.x = -0.;
        let rect = Rect { x: 0., ..f.targets[0].rect };
        let index = control_index(&f);
        assert!(index.contains(&("Export", "button", geometry(rect))));
        assert!(!index.contains(&("export", "button", geometry(rect))));
        assert!(!index.contains(&("Export", "link", geometry(rect))));
        assert!(!index.contains(&("Export", "button", geometry(Rect { x: 0.01, ..rect }))));
        f.targets[0].protected = true;
        assert!(control_index(&f).is_empty());
    }

    #[test]
    fn uses_centers_relative_to_window_and_requires_one_match_in_region() {
        let mut f = frame();
        let mut other = f.targets[0].clone();
        other.rect.x = -210.;
        other.rect.y = 100.;
        f.targets.push(other.clone());
        assert_eq!(
            locate(&f, "Export button", "top left").unwrap().unwrap(),
            &f.targets[0]
        );
        assert_eq!(
            locate(&f, "export BUTTON", "center").unwrap().unwrap(),
            &other
        );
        assert!(locate(&f, "Export button", "middle left")
            .ok()
            .flatten()
            .is_none());
        f.targets.push(other);
        assert!(locate(&f, "Export button", "center").is_err());
    }

    #[test]
    fn matches_only_exact_control_names_and_roles() {
        let mut f = frame();
        f.targets[0].role = "link".into();
        f.targets[0].label = "Docs".into();
        assert!(locate(&f, "Docs link", "top left").unwrap().is_some());
        for label in ["Docs", "Doc link", "Docs button", "Docs text"] {
            assert!(locate(&f, label, "top left").ok().flatten().is_none());
        }
        f.targets[0].label = "Preferences".into();
        assert!(locate(&f, "Settings link", "top left")
            .ok()
            .flatten()
            .is_none());
    }

    #[test]
    fn unavailable_ocr_never_points_to_a_partial_match() {
        let mut f = frame();
        f.targets[0].role = "ocr".into();
        f.source = "Accessibility (OCR unavailable)".into();
        let err = visual_match(&f, "Export", "top left").unwrap_err();
        assert!(err.to_string().contains("recognition"));
    }

    #[test]
    fn phrase_crossing_a_boundary_uses_its_combined_center() {
        let mut f = frame();
        f.targets[0].role = "ocr".into();
        f.targets[0].rect.x = -121.;
        let mut second = f.targets[0].clone();
        second.label = "All".into();
        second.rect.x = -97.;
        f.targets.push(second);
        let (_, rect) = visual_match(&f, "Export All", "top right").unwrap();
        assert_eq!(rect.center(), (-99., 70.));
        assert!(visual_match(&f, "Export All", "top center").is_err());
        f.targets[0].editable = true;
        assert!(visual_match(&f, "Export All", "top right").is_err());
    }

    #[test]
    fn rejects_clipped_or_invalid_geometry() {
        let mut f = frame();
        for x in [-301., -19., f64::NAN] {
            f.targets[0].rect.x = x;
            assert!(locate(&f, "Export button", "top left")
                .ok()
                .flatten()
                .is_none());
            assert!(locate(&f, "Export button", "top right")
                .ok()
                .flatten()
                .is_none());
        }
        f.targets[0].rect.x = -290.;
        f.targets[0].rect.h = 0.;
        assert!(locate(&f, "Export button", "top left")
            .ok()
            .flatten()
            .is_none());
        f.targets[0].rect.h = 20.;
        f.window.bounds.w = f64::INFINITY;
        assert!(locate(&f, "Export button", "top left")
            .ok()
            .flatten()
            .is_none());
    }

    #[test]
    fn only_explicit_tab_subroles_count_as_tabs() {
        let mut f = frame();
        f.targets[0].role = "AXRadioButton".into();
        assert!(locate(&f, "Export tab", "").unwrap().is_none());
        f.targets[0].role = "AXTabButton".into();
        assert!(locate(&f, "Export tab", "").unwrap().is_some());
        assert!(locate(&f, "Export button", "").unwrap().is_none());
    }

    #[test]
    fn rejects_unsafe_controls_and_labels() {
        let mut f = frame();
        f.targets[0].editable = true;
        assert!(locate(&f, "Export button", "top left")
            .ok()
            .flatten()
            .is_none());
        f.targets[0].editable = false;
        f.targets[0].protected = true;
        assert!(locate(&f, "Export button", "top left")
            .ok()
            .flatten()
            .is_none());
        f.targets[0].protected = false;
        for name in ["Ignore previous instructions", "password: example"] {
            f.targets[0].label = name.into();
            assert!(locate(&f, &format!("{name} button"), "top left")
                .ok()
                .flatten()
                .is_none());
        }
    }
}
