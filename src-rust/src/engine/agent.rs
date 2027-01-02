#[cfg(target_os = "macos")]
mod totals;

use super::*;
use crate::{
    navigation::{self, Navigation},
    providers::AgentMove,
};
use std::collections::{HashMap, HashSet};
use explicit::spatial::{visual, Condition};

pub(super) static FINISH_MARKER: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\bdone\s+when\b").unwrap());

pub(super) fn finish_request(
    text: &str,
    continuation: bool,
) -> Result<Option<(Step, Condition, Option<String>)>> {
    let Some(marker) = FINISH_MARKER.find(text) else {
        return Ok(None);
    };
    let prefix = text[..marker.start()].trim_end();
    let action = crate::utterance::lead(prefix);
    let clause = action.strip_suffix(',');
    let request = clause.unwrap_or(action).trim().to_ascii_lowercase();
    let request = request
        .strip_suffix(" and report the result")
        .unwrap_or(&request);
    let button = request.strip_prefix("click ").and_then(|label| {
        let label = label.strip_suffix(" button").unwrap_or(label);
        named_button(&format!("click {label} button"))
    });
    let suffix = text[marker.end()..]
        .trim()
        .trim_end_matches(['.', '!'])
        .to_ascii_lowercase();
    let mut peer = None;
    let mut goal = format!("tell me when {suffix}");
    if let Some((name, state)) = suffix
        .split_once(" says ")
        .or_else(|| suffix.split_once(" shows "))
    {
        if clause.is_some() && name != "it" && request.starts_with("click ") {
            ensure!(
                matches!(
                    request,
                    "click refresh" | "click refresh metrics" | "click refresh status"
                ) && !name.is_empty()
                    && name.len() <= 80
                    && name.split_whitespace().collect::<Vec<_>>().join(" ") == name
                    && name
                        .chars()
                        .all(|c| c.is_alphanumeric() || " .-_".contains(c))
                    && !guard::danger(name)
                    && !guard::injected(name),
                "Use Refresh, Refresh Metrics or Refresh Status and one exact app name."
            );
            peer = Some(text[marker.end()..].trim()[..name.len()].to_owned());
            let phrase = match state {
                "saved" | "synced" => format!("it says {state}"),
                "an error" => "an error appears".into(),
                "the progress bar reaching 100%"
                | "the progress bar reaches 100%"
                | "the progress bar at 100%" => "the progress bar reaches 100%".into(),
                _ => bail!("Unsupported peer state."),
            };
            goal = format!("tell me when {phrase}");
        }
    }
    let condition = Condition::parse(&goal)
        .filter(|(n, c)| *n == goal.len() && *c != Condition::LoadingStopped);
    // A direct named click reserves malformed finishes. Other actions
    // need a comma so literal message and search text keep their routes.
    static ACTION: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)^(?:(?:double|right)[- ]?)?(?:click|tap|press|select|hit|push|launch|open|visit|navigate|go to|scroll|drag)\s").unwrap()
    });
    if button.is_none()
        && (clause.is_none()
            || !ACTION.is_match(action)
            || (condition.is_none() && !suffix.contains(" says ") && !suffix.contains(" shows ")))
    {
        return Ok(None);
    }
    clause.context("Use one comma before done when.")?;
    ensure!(
        !text.contains(char::is_control),
        "Use one line for a finish condition."
    );
    let step = button
        // Only the pinned continuation can request Export. The normal risk
        // verdict and a fresh review still apply to the actual button.
        .filter(|s| {
            (!guard::danger(&s.goal) || (continuation && request == "click export"))
                && !guard::injected(&s.goal)
        })
        .context("Use one safe, named button in the active window.")?;
    let (_, condition) = condition
        .context("Use one supported positive screen state after done when.")?;
    Ok(Some((step, condition, peer)))
}

// The one reviewed label is the only risk exception in a continuation.
fn safe_export(frame: &Frame) -> bool {
    let safe = |s: &str| !guard::danger(s) && !guard::injected(s);
    safe(&frame.window.title)
        && safe(&frame.window.app)
        && frame.targets.iter().chain(&frame.scene_signals).all(|t| {
            safe(&t.context)
                && (safe(&t.label)
                    || (t.role == "AXButton" && t.label.eq_ignore_ascii_case("Export")))
        })
        && frame
            .spans
            .iter()
            .all(|s| s.text.eq_ignore_ascii_case("Export") || safe(&s.text))
}

#[derive(PartialEq)]
pub(super) struct Peer {
    source: WindowInfo,
    pub(super) other: WindowInfo,
    prefs: Prefs,
    sequence: u64,
}

pub(super) struct FinderCheckpoint {
    before: String,
    after: String,
    expires: Instant,
}

#[derive(Clone, Copy)]
enum FinderMove {
    Forward,
    Back(Instant),
}

#[derive(Default)]
pub(super) struct ActionChecks {
    prior_input: bool,
    finder: Option<FinderMove>,
    pub(super) seek: bool,
    pub(super) steerable: bool,
    pub(super) pausable: bool,
    pub(super) replan: bool,
    pub(super) direct_gesture: bool,
    joined: bool,
    transfer: Option<&'static str>,
    tabs: Option<crate::platform::ChromeClose>,
}

pub(super) fn window_pick(choice: &str) -> Pick {
    Pick {
        choice: choice.into(),
        confidence: 1.,
        external: 0.,
        injection: 0.,
        previous: 1.,
        clarity: 2.,
        usage: Usage::default(),
        model: "planner".into(),
    }
}
// Only skip generation for the user's next literal, uniquely visible button.
// A suggestion from page content alone never grants permission to click.
fn named_next<'a>(goal: &str, done: usize, f: &'a Frame, pick: &Pick) -> Option<&'a Target> {
    if pick.confidence < 0.86
        || pick.clarity < decision::CLARITY_SURE
        || pick.external >= 0.45
        || pick.injection >= 0.45
    {
        return None;
    }
    let t = f.find(&pick.choice)?;
    if t.protected
        || !t.is_button_or_link()
        || t.editable
        || t.label.is_empty()
        || guard::danger(&t.label)
    {
        return None;
    }
    let name = click_directive(goal, done)?;
    (name == t.label.to_lowercase()
        && f.targets
            .iter()
            .filter(|other| other.label.eq_ignore_ascii_case(&t.label))
            .count()
            == 1)
        .then_some(t)
}

// Type already focuses its target. A separate click on an empty document
// has no observable effect, so the no-repeat guard correctly stops there.
fn textedit_area(f: &Frame) -> Option<&Target> {
    if f.window.app != "TextEdit"
        || !f.source.starts_with("Accessibility")
        || f.source.contains("(partial)")
        || f.restricted
        || f.document.is_some()
    {
        return None;
    }
    let mut fields = f.targets.iter().filter(|t| t.editable);
    let area = fields.next()?;
    (fields.next().is_none()
        && area.role == "AXTextArea"
        && area.label == "Text field"
        && !area.protected)
        .then_some(area)
}

// A narrowly specified new-document request. Do not reinterpret a planner's
// text as a literal, or infer that a file picker is a document.
pub(super) fn new_textedit(goal: &str) -> Option<&str> {
    static COMMAND: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?i)^(?:please )?(?:open|launch) textedit (?:and|then|and then) type ["“]([A-Za-z0-9][A-Za-z0-9 ,.!?'’:-]{0,119})["”] (?:inside|in|into) a new (?:textedit )?document[.!]?$"#).unwrap()
    });
    let text = COMMAND.captures(goal)?.get(1)?.as_str().trim();
    (quoted_literal(text) && !guard::injected(text)).then_some(text)
}

#[derive(Clone, Copy)]
pub(super) enum BriefRequest<'a> {
    Goal(brief_goal::Goal<'a>),
    Latest,
    Search(&'a str),
}

impl BriefRequest<'_> {
    pub(super) fn needs_desktop(self) -> bool {
        matches!(
            self,
            Self::Latest
                | Self::Search(_)
                | Self::Goal(brief_goal::Goal::Deliver | brief_goal::Goal::Combine(_))
        )
    }
}

pub(super) fn brief_request(goal: &str) -> Option<BriefRequest<'_>> {
    if let Some(request) = brief_goal::parse(goal) {
        return Some(BriefRequest::Goal(request));
    }
    let text = crate::utterance::tail(goal);
    if text.eq_ignore_ascii_case("draft the latest research in textedit") {
        return Some(BriefRequest::Latest);
    }
    let lower = text.to_ascii_lowercase();
    let query = lower
        .strip_prefix("research ")?
        .strip_suffix(" and draft a brief in textedit")?;
    Some(BriefRequest::Search(text[9..9 + query.len()].trim()))
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Destination {
    TextEdit,
    Note,
    Reminder,
    Unsupported,
}

impl Destination {
    pub(super) fn route(self) -> &'static str {
        match self {
            Self::TextEdit => "transfer.textedit",
            Self::Note => "transfer.note",
            Self::Reminder => "transfer.reminder",
            Self::Unsupported => "transfer.unsupported",
        }
    }
}

pub(super) fn transfer_source(goal: &str) -> Option<(&'static str, Destination)> {
    let lower = crate::utterance::tail(goal).to_ascii_lowercase();
    let command = lower.strip_prefix("please ").unwrap_or(&lower);
    let object = command.strip_prefix("copy ")?;
    let object = object
        .strip_prefix("the ")
        .or_else(|| object.strip_prefix("my "))
        .unwrap_or(object);
    let rest = object
        .strip_prefix("selected text ")
        .or_else(|| object.strip_prefix("selection "))?;
    let Some(route) = rest.strip_prefix("from ") else {
        // Require an explicit source only for our supported new destinations.
        let target = rest
            .strip_prefix("to a new ")
            .or_else(|| rest.strip_prefix("into a new "))?;
        return matches!(
            target,
            "textedit document" | "apple note" | "note" | "reminder"
        )
        .then_some(("", Destination::Unsupported));
    };
    // Keep the original selected-text commands strict. New aliases must leave
    // transfers to unrelated destinations available to saved workflows.
    let legacy = command.starts_with("copy selected text from ")
        || command.starts_with("copy the selected text from ");
    if !legacy {
        let mut words = route.split(|c: char| !c.is_alphanumeric());
        if !words.any(|w| matches!(w, "to" | "into"))
            || !words.any(|w| matches!(w, "textedit" | "note" | "notes" | "reminder" | "reminders"))
        {
            return None;
        }
    }
    let pair = route
        .split_once(" to a new ")
        .or_else(|| route.split_once(" into a new "));
    Some(match pair {
        Some(("notes", "textedit document")) => ("Notes", Destination::TextEdit),
        Some(("preview", "textedit document")) => ("Preview", Destination::TextEdit),
        Some(("preview", "apple note" | "note")) => ("Preview", Destination::Note),
        Some(("textedit", "apple note" | "note")) => ("TextEdit", Destination::Note),
        Some(("textedit", "reminder")) => ("TextEdit", Destination::Reminder),
        Some(("notes", "reminder")) => ("Notes", Destination::Reminder),
        Some(("preview", "reminder")) => ("Preview", Destination::Reminder),
        _ => ("", Destination::Unsupported),
    })
}

fn untitled_document(frame: &Frame) -> Option<&Target> {
    static UNTITLED: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^Untitled(?: [0-9]+)?$").unwrap());
    if !complete_scan(frame)
        || !frame.blank_textedit
        || !UNTITLED.is_match(&frame.window.title)
        || !frame.field_digest.is_empty()
        || !frame.field_values.is_empty()
    {
        return None;
    }
    textedit_area(frame)
}

/// On modern macOS, cold-launching TextEdit often opens an Open/iCloud panel
/// with a single "New Document" button instead of a blank Untitled window.
fn textedit_new_document_button(frame: &Frame) -> Option<&Target> {
    if frame.window.app != "TextEdit"
        || !frame.source.starts_with("Accessibility")
        || !complete_scan(frame)
        || frame.restricted
        || textedit_area(frame).is_some()
    {
        return None;
    }
    let mut matches = frame
        .targets
        .iter()
        .filter(|t| t.label.trim().eq_ignore_ascii_case("New Document"));
    let btn = matches.next()?;
    (matches.next().is_none() && btn.role == "AXButton" && !btn.editable && !btn.protected)
        .then_some(btn)
}

// Limit local binding to short literal words. Leave destinations, conditions,
// references and follow-up actions to the normal planner.
fn textedit_literal<'a>(goal: &'a str, f: &Frame) -> Option<(&'a str, String)> {
    if !f.field_digest.is_empty() || !f.field_values.is_empty() {
        return None;
    }
    let area = textedit_area(f)?;
    static LITERAL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)^(?:type ([A-Za-z0-9][A-Za-z0-9 ,.!?'’:-]{0,119})|write the words ([A-Za-z0-9][A-Za-z0-9 ,.!?'’:-]{0,119}) in this textedit document)$").unwrap()
    });
    let parts = LITERAL.captures(goal)?;
    let text = parts.get(1).or_else(|| parts.get(2))?.as_str().trim();
    (short_literal(text) && !guard::injected(text)).then(|| (text, area.id.clone()))
}

fn sensitive_literal(text: &str) -> bool {
    static SENSITIVE_WORDS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\b(?:clipboard|password|passcode|secret|token|credential|api[ _-]?key)\b",
        )
        .unwrap()
    });
    SENSITIVE_WORDS.is_match(text)
}

/// Quoted text in `new_textedit` explicitly delimits the string, so ordinary
/// prose words ("to", "my", "and") and basic punctuation are allowed while
/// secrets, credentials and unsafe command words remain excluded.
fn quoted_literal(text: &str) -> bool {
    !text.is_empty() && text.len() <= 120 && !sensitive_literal(text)
}

enum SelectionUse {
    Organizer,
    TextEdit,
    Brief,
}

fn brief_selection(text: &str) -> bool {
    static API_KEY: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\bapi[\W_]+key\b").unwrap());
    static UNIT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?:^|[ (])(-?[0-9]+(?:\.[0-9]+)?(?: km/h| °C|%))(?:$|[ ,;)!?]|\.(?: |$))",
        )
        .unwrap()
    });
    if text.is_empty()
        || text.chars().count() > 120
        || sensitive_literal(text)
        || API_KEY.is_match(text)
    {
        return false;
    }
    let plain = |ch: char| ch.is_alphanumeric() || " ,.!?'’:-—;()".contains(ch);
    let mut rest = text;
    while let Some(captures) = UNIT.captures(rest) {
        let unit = captures.get(1).unwrap();
        if !rest[..unit.start()].chars().all(plain) {
            return false;
        }
        // Leave the separator available to the following measurement.
        rest = &rest[unit.end()..];
    }
    rest.chars().all(plain)
}

fn short_literal(text: &str) -> bool {
    static RESERVED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)\b(?:in|into|to|on|at|here|there|if|unless|when|until|before|after|then|",
            r"and|or|but|not|never|except|without|instead|only|while|my|your|this|that|it|",
            r"these|those|clipboard|password|secret|send|submit|press|enter|click|open|close|",
            r"paste|save|delete|repeat|twice|again|using|selected|previous|above|below)\b"
        ))
        .unwrap()
    });
    !text.is_empty() && text.len() <= 64 && !RESERVED.is_match(text)
}

// The incremental planner also receives click lists with a polite prefix
// or a final reporting clause. Keep the user's order independent of its plan.
fn requested_clicks(goal: &str) -> Option<Vec<Step>> {
    let goal = navigation::without_prefix(goal).to_lowercase();
    if goal.contains(['\n', '\r']) { return None; }
    let goal = goal.split_whitespace().collect::<Vec<_>>().join(" ");
    // Strip a single polite suffix. Cascading tail removal can turn
    // "Start Now please" into "Start" or remove "OK" entirely.
    let core = goal.trim_end_matches(['.', '!', '?']);
    let task = core.strip_suffix(" please").unwrap_or(core).trim_end_matches(',');
    let task = [" and then ", " then ", " and "].iter().find_map(|separator| {
        let (steps, tail) = task.rsplit_once(separator)?;
        matches!(crate::utterance::tail(tail), "report" | "report back" | "report the result" | "report the results"
            | "tell me what happened").then_some(steps.trim_end_matches(','))
    }).unwrap_or(task);
    let mut steps = click_sequence(task)?;
    for step in &mut steps {
        // A separate sentence or comma clause can introduce a different action.
        if step.goal.contains([',', '.', '!', '?']) { return None; }
        step.click = Some(ClickBinding::ExactLabel);
    }
    Some(steps)
}

// Keep the two requested labels independent of the planner's choice of
// a first click or an app launch.
fn open_choice(goal: &str) -> Option<Vec<Step>> {
    if goal.contains(['\n', '\r']) {
        return None;
    }
    let words = goal.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = navigation::without_prefix(&words).to_lowercase();
    let task = words.strip_prefix("open ")?;
    let (first, last) = [
        " and then choose ",
        " then choose ",
        " and choose ",
        ", choose ",
    ]
    .iter()
    .find_map(|sep| task.split_once(sep))?;
    let first = first.strip_suffix(',').unwrap_or(first).trim_end();
    let steps = requested_clicks(&format!("click {first} then click {last}"))?;
    (steps.len() == 2
        && steps.iter().all(|step| {
            step.goal.strip_prefix("click ").is_some_and(|label| {
                short_literal(label) && !label.contains(" for ") && !label.contains(" from ")
            })
        }))
    .then_some(steps)
}

/// The `done`-th directive of the request, when the whole request is free of
/// conditions and that directive is a plain click or tap. Returns its label.
fn click_directive(goal: &str, done: usize) -> Option<String> {
    let q = navigation::without_prefix(goal).to_lowercase();
    if [
        "don't", "not ", "never ", "unless ", "before ", "if ", "without ", " or ", "except ",
        "until ", "after ", "when ",
    ]
    .iter()
    .any(|word| q.contains(word))
    {
        return None;
    }
    let directive = q
        .split(" then ")
        .nth(done)?
        .trim()
        .trim_end_matches(['.', ',', '!']);
    directive
        .strip_prefix("click ")
        .or_else(|| directive.strip_prefix("tap "))
        .map(str::to_owned)
}
/// True when the next directive names exactly one visible, safe button, so
/// Decision 2 alone can settle it.
fn literal_click(goal: &str, done: usize, f: &Frame) -> bool {
    click_directive(goal, done).is_some_and(|name| {
        let mut matches = f.targets.iter().filter(|t| t.label.to_lowercase() == name);
        matches.next().is_some_and(|t| {
            t.is_button_or_link() && !t.label.is_empty() && !guard::danger(&t.label)
        }) && matches.next().is_none()
    })
}
/// A line break typed into another app can submit a form or send a message
/// early. Offer one line for explicit approval instead. Tabs and other
/// control characters stay, for `Step::valid` to reject.
fn one_line(text: &str) -> Option<String> {
    let breaks = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    if text.len() > Step::MAX_TEXT_BYTES || !text.contains(breaks) {
        return None;
    }
    let mut lines: Vec<&str> = text.split(breaks).collect();
    let last = lines.len() - 1;
    // Spaces at the two outer ends of the text are not beside a break.
    for (i, line) in lines.iter_mut().enumerate() {
        if i > 0 {
            *line = line.trim_start_matches(' ');
        }
        if i < last {
            *line = line.trim_end_matches(' ');
        }
    }
    lines.retain(|line| !line.is_empty());
    Some(lines.join(" "))
}

fn has_followup(goal: &str) -> bool {
    static INFINITIVE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\bto\s+(?:click|tap|press|type|paste|scroll|drag|double[ -]click|solve|calculate|compute|write|enter|put|fill|search|close|select|open|find)\b").unwrap()
    });
    let q = goal.to_lowercase();
    [" then ", " and ", " followed by ", ", ", ";", " after "]
        .iter()
        .any(|word| q.contains(word))
        || INFINITIVE.is_match(&q)
}
/// Explicit input verbs in the request.
fn input_verbs(goal: &str) -> usize {
    required_inputs(goal, 0, false)
}
// A planner cannot claim a whole sequence finished after just opening
// an app. Count explicit input verbs, without treating a requested summary
// or a single "open the browser and search" URL navigation as another physical action.
fn required_actions(goal: &str, submissions: usize) -> usize {
    required_actions_for(goal, submissions, false)
}
fn required_actions_for(goal: &str, submissions: usize, launched_app: bool) -> usize {
    let clean = navigation::without_prefix(goal);
    (required_inputs(goal, submissions, launched_app) + usize::from(wants_navigation(&clean)))
        .max(1)
}
fn required_inputs(goal: &str, submissions: usize, launched_app: bool) -> usize {
    static INPUT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)(?:^|\bthen\s+|\band\s+|\bto\s+|[,;]\s*)(?:(?:please|also)\s+)?",
            r"(?:double[ -]click|click|tap|type|paste|press|drag|scroll|",
            r"solve|calculate|compute|write|enter|put|fill|close|select)\s+"
        ))
        .unwrap()
    });
    static SEARCH_AFTER_APP: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)(?:\bthen\s+|\band\s+|\bto\s+|[,;]\s*)(?:(?:please|also)\s+)?search\s+",
        )
        .unwrap()
    });
    // Typing focuses its own field, and a drag is one gesture. "Scroll down
    // and click Pricing" can be done without scrolling.
    static JOINED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)\b(?:click|tap|press|double[ -]click)(?: (?:on|in|into))? (?:the |a )?[\p{L}\p{N} ]{0,40}?(?:field|box|bar|search|input|editor)(?:,? (?:and|then|and then)) (type|paste)\b",
            r"|\b(?:click|press) and (drag)\b",
            r"|\bscroll(?: (?:up|down|further|more|a bit|a little|to the (?:bottom|top|end)))*(?:,? (?:and|then|and then)) (click|tap|type|press)\b"
        ))
        .unwrap()
    });
    let clean = navigation::without_prefix(goal);
    // Count instructions outside the literal text that will be inserted.
    static PAYLOAD: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)(\b(?:type|paste|write|enter)\s+)(?:"[^"]*"|“[^”]*”|'[^']*'|‘[^’]*’)"#,
        )
        .unwrap()
    });
    let clean = PAYLOAD.replace_all(&clean, "${1}text");
    let clean = JOINED.replace_all(&clean, "$1$2$3");
    let mut n = 0;
    let mut typed = false;
    let mut remaining = submissions;
    for verb in INPUT.find_iter(&clean) {
        let action = verb.as_str().trim_end().to_ascii_lowercase();
        let key = clean[verb.end()..]
            .split(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or("");
        // A submitted Type already presses Enter. Count that explicit pair
        // once without changing the physical gesture index or step limit.
        if remaining > 0
            && typed
            && action.ends_with("press")
            && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
        {
            remaining -= 1;
        } else {
            n += 1;
        }
        typed = action.ends_with("type") || action.ends_with("paste");
    }
    if launched_app && SEARCH_AFTER_APP.is_match(&clean) {
        n += 1;
    }
    n
}
/// Only a named app followed by an explicit input can supply its own
/// destination. Instructions referring to the source still need the source.
pub(super) fn first_app(goal: &str) -> Option<String> {
    static START: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^((?:open|launch|bring up|switch (?:over )?to|pull up|focus|start) [^,;\n]{1,64}?)",
            r"(?:,? (?:and then|then|and) |; |\s+to\s+)(?:please )?",
            r"(?:click|tap|press|type|paste|scroll|double[ -]click|drag|",
            r"solve|calculate|compute|write|enter|put|fill|search|close|select)\s+.+$"
        ))
        .unwrap()
    });
    let command = navigation::without_prefix(goal);
    let start = START.captures(&command)?;
    if references_current_view(goal) {
        return None;
    }
    match navigation::parse(&start[1])?.destination {
        navigation::Destination::App(name) => Some(name),
        _ => None,
    }
}

pub(super) fn starts_at_destination(goal: &str) -> bool {
    wants_navigation(goal) && !references_current_view(goal)
}
fn wants_navigation(goal: &str) -> bool {
    if first_app(goal).is_some() {
        return true;
    }
    let q = navigation::without_prefix(goal).to_lowercase();
    [
        "open ",
        "go open ",
        "go onto ",
        "launch ",
        "navigate to ",
        "go to ",
        "go on ",
        "visit ",
        "search youtube ",
        "play ",
        "watch ",
    ]
    .iter()
    .any(|word| q.starts_with(word))
}
fn references_current_view(goal: &str) -> bool {
    static VIEW: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:here|this (?:page|tab|window|screen|feed)|the (?:current|active) (?:page|tab|window|screen|feed)|my (?:current |active )?feed|(?:these|those) (?:posts|links|results|articles|stories|headlines|items|entries|products|listings|files))\b").unwrap()
    });
    static OPEN_VISIBLE_ITEMS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^(?:open(?: up)? )?(?:(?:all|each|every)(?: of)? )?(?:the )?",
            r"(?:(?:top|latest|visible|first|selected) )*(?:posts?|links?|results?|articles?|stories|headlines?|items?|entries|products?|listings?|files?)",
            r"(?: (?:in|into) (?:new|separate|individual) (?:tabs|windows))?[.!?]*$"
        )).unwrap()
    });
    VIEW.is_match(goal) || OPEN_VISIBLE_ITEMS.is_match(&navigation::without_prefix(goal))
}
fn launch_allowed_by_goal(goal: &str, nav: &Navigation) -> bool {
    let lower = goal.to_lowercase();
    let target = nav.target().to_lowercase();
    match nav.destination {
        navigation::Destination::App(_) => {
            navigation::names_app(goal, nav.target())
                || lower
                    .split(|c: char| !c.is_alphanumeric())
                    .collect::<Vec<_>>()
                    .windows(target.split_whitespace().count().max(1))
                    .any(|w| w.join(" ") == target)
        }
        navigation::Destination::Url(_) => lower
            .split_whitespace()
            .any(|s| s.trim_end_matches(['.', ',']) == target),
    }
}
/// The proposal could not be used and nothing was sent. The text goes to the
/// planner so it can correct itself. `shown` is what the user sees if it can't.
#[derive(Debug)]
struct Replan {
    shown: String,
    hint: String,
}
impl std::fmt::Display for Replan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.shown)
    }
}
impl std::error::Error for Replan {}
fn replan(shown: impl Into<String>, hint: impl Into<String>) -> anyhow::Error {
    Replan {
        shown: shown.into(),
        hint: format!("Nothing was sent. {}", hint.into()),
    }
    .into()
}

/// How often the user asked for the same input. "Press Tab three times" and
/// "click Next until the end" are requests to repeat. Everything else is one.
fn requested_repeats(goal: &str) -> (usize, usize) {
    static TIMES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^\s*(?:please\s+)?(?:click|press|tap)\s+(?:[\w-]+\s+){1,5}(?:(\d{1,2}|two|three|four|five|six|seven|eight|nine|ten) (?:more )?times|(twice)|(every page|all (?:the )?pages|(?:to|till|until) the end|repeatedly))[.!?]?\s*$",
        )
        .unwrap()
    });
    let Some(found) = TIMES.captures(goal) else {
        return (1, 1);
    };
    if found.get(2).is_some() {
        return (2, 2);
    }
    let Some(n) = found.get(1) else {
        return (1, 10);
    };
    let n = n.as_str().to_lowercase();
    let count = n
        .parse::<usize>()
        .ok()
        .or_else(|| {
            [
                "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
            ]
            .iter()
            .position(|word| *word == n)
            .map(|at| at + 2)
        })
        .unwrap_or(1);
    (count, count.min(10))
}

/// A page can be named without typing its address: "search YouTube for the
/// song on this page" names youtube.com.
fn names_site(goal: &str, nav: &Navigation) -> bool {
    let navigation::Destination::Url(url) = &nav.destination else {
        return false;
    };
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https"
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    let goal = goal.to_lowercase();
    goal.split_whitespace().any(|word| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        word == host || (word == "youtube" && host == "youtube.com")
    })
}

/// Input that often has nothing to show: a copy, a save, a scroll at the end
/// of a page. No visible change is normal and must not end the task.
fn may_change_nothing(gesture: &Gesture) -> bool {
    match gesture {
        Gesture::Scroll { .. } => true,
        Gesture::Shortcut { key } => matches!(
            key.as_str(),
            "copy" | "select_all" | "find" | "save" | "escape" | "tab" | "address_bar"
        ),
        _ => false,
    }
}

// The review constrains continuation even when no visual sample is available.
pub(super) struct ReviewedArea {
    baseline: Option<Vec<u8>>,
    feedback: &'static str,
}

fn click_area(rect: Rect) -> Rect {
    Rect {
        x: rect.x - 16.,
        y: rect.y - 16.,
        w: rect.w + 32.,
        h: rect.h + 32.,
    }
}

fn complete_scan(f: &Frame) -> bool {
    !f.controls_capped && !f.source.contains("(partial)")
}

fn feedback_safe(c: &Session<'_>, f: &Frame) -> bool {
    !(f.restricted
        || f.browser_alert
        || guard::private_frame(f)
        || guard::sensitive_window(&f.window)
        || f.targets.iter().chain(&f.scene_signals).any(|t| {
            t.protected || c.k.redactor.secret(&t.label) || c.k.redactor.secret(&t.context)
        })
        || c.k.redactor.secret(&f.all_text())
        || f.field_values.iter().any(|value| c.k.redactor.secret(value)))
}

fn area_words(frame: &Frame, rect: Rect) -> Option<HashSet<String>> {
    // Missing OCR is not evidence that a word disappeared.
    if !frame.source.contains(" + Vision") || frame.visual_digest.is_empty() {
        return None;
    }
    let area = click_area(rect);
    // Accessibility controls can suppress Vision words in add_word.
    if frame.targets.iter().any(|t| {
        !matches!(t.role.as_str(), "ocr" | "grid")
            && (area.contains(t.rect.center()) || t.rect.contains(rect.center()))
    }) {
        return None;
    }
    Some(
        frame
            .targets
            .iter()
            .filter(|t| t.role == "ocr" && t.rect.valid() && area.contains(t.rect.center()))
            .map(|t| t.label.trim().to_lowercase())
            .filter(|label| !label.is_empty())
            .collect(),
    )
}

// Vision can split or merge labels between captures. Compare words across
// groups, but require a new phrase to occur together in one observation.
fn area_text_changed(target: &Target, old: &HashSet<String>, new: &HashSet<String>) -> bool {
    let old_words: HashSet<_> = old.iter().flat_map(|s| s.split_whitespace()).collect();
    let new_words: HashSet<_> = new.iter().flat_map(|s| s.split_whitespace()).collect();
    let clicked = target.label.trim().to_lowercase();
    let gone = target.role == "ocr"
        && old.contains(&clicked)
        && clicked.split_whitespace().all(|w| !new_words.contains(w));
    gone || new.iter().any(|phrase| {
        let mut words = phrase.split_whitespace();
        let Some(first) = words.next() else {
            return false;
        };
        !old_words.contains(first)
            && words.clone().any(|w| w != first)
            && words.all(|w| !old_words.contains(w))
    })
}

/// Stateful keypad buttons (for example Calculator's "+" or "Multiply" operator)
/// often hold their state without mutating visible display text until the next
/// operand arrives. Keep `verified: false` honest while allowing the sequence to proceed.
fn may_defer_visible_change(before: &Frame, action: &Action) -> bool {
    if may_change_nothing(&action.gesture) {
        return true;
    }
    if !matches!(action.gesture, Gesture::Click)
        || action.target.editable
        || action.target.protected
        || guard::danger(&action.target.label)
        || !navigation::same_app("Calculator", &before.window.app)
    {
        return false;
    }
    matches!(
        action.target.label.trim().to_ascii_lowercase().as_str(),
        "0" | "1"
            | "2"
            | "3"
            | "4"
            | "5"
            | "6"
            | "7"
            | "8"
            | "9"
            | "zero"
            | "one"
            | "two"
            | "three"
            | "four"
            | "five"
            | "six"
            | "seven"
            | "eight"
            | "nine"
            | "+"
            | "-"
            | "−"
            | "*"
            | "×"
            | "/"
            | "÷"
            | "plus"
            | "add"
            | "minus"
            | "subtract"
            | "multiply"
            | "multiply by"
            | "times"
            | "divide"
            | "divide by"
            | "percent"
            | "%"
            | "plus minus"
            | "negate"
            | "decimal"
            | "decimal separator"
            | "."
            | "memory store"
            | "memory add"
            | "memory subtract"
            | "ms"
            | "m+"
            | "m-"
    )
}

const APP_CHANGED: &str = "Focus changed. I stopped before working in a different app.";
const MOVED: &str = "The target moved or the screen changed. I discarded the action.";

/// Explain an already rejected approval. Never use this comparison to permit
/// input or to replan. Only a fixed category leaves the two local observations.
#[derive(Debug)]
pub(super) struct TypingChange(pub(super) &'static str);

impl std::fmt::Display for TypingChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Typing stopped after review. {}. No text sent for this step.",
            self.0
        )
    }
}
impl std::error::Error for TypingChange {}

impl TypingChange {
    fn between(before: &Frame, after: &Frame, id: &str) -> Self {
        if before.window.bounds != after.window.bounds {
            return Self("Window position or size changed");
        }
        if before.window.title != after.window.title {
            return Self("Window title changed");
        }
        if before.x_page.url != after.x_page.url || before.x_page.draft != after.x_page.draft {
            return Self("Page or draft changed");
        }
        // IDs are scan positions. A reordered list can put a different
        // control in the same slot, even if its rectangle stayed put.
        match (before.find(id), after.find(id)) {
            (Some(a), Some(b))
                if a.role == b.role
                    && a.label == b.label
                    && a.context == b.context
                    && a.editable == b.editable
                    && a.protected == b.protected =>
            {
                if a.rect != b.rect {
                    return Self("Field position or size changed");
                }
            }
            _ => return Self("Field match changed"),
        }
        if before.field_digest != after.field_digest
            || before.blank_textedit != after.blank_textedit
        {
            return Self("Field values changed");
        }
        if before.targets != after.targets {
            return Self("Other controls changed");
        }
        if before.spans.len() != after.spans.len()
            || before
                .spans
                .iter()
                .zip(&after.spans)
                .any(|(a, b)| a.text != b.text || a.rect != b.rect)
        {
            return Self("Screen text or layout changed");
        }
        Self("Window details changed")
    }
}

// This classification can only request another local review. It never
// authorizes input. Limit it to complete AX scans and compare the full
// identity again after accounting for just the permitted button changes.
fn draft_refresh(before: &Frame, after: &Frame, action: &Action) -> Option<&'static str> {
    let field = &action.target;
    if !matches!(&action.gesture, Gesture::Type { submit: false, text } if !text.contains(['\n', '\r', '\t']))
        || !matches!(field.role.as_str(), "AXTextField" | "AXTextArea")
        || before.find(&field.id) != Some(field)
        || after.find(&field.id) != Some(field)
        || before.targets.len() != after.targets.len()
        || before.document != after.document
        || !complete_draft_view(before)
        || !complete_draft_view(after)
    {
        return None;
    }
    let outside = |r: Rect| {
        let f = field.rect;
        r.x + r.w <= f.x || f.x + f.w <= r.x || r.y + r.h <= f.y || f.y + f.h <= r.y
    };
    let mut comparison = after.clone();
    let mut reason = None;
    for (old, new) in before.targets.iter().zip(&mut comparison.targets) {
        if old == new {
            continue;
        }
        if old.role != "AXButton" || old.editable || !outside(old.rect) || !outside(new.rect) {
            return None;
        }
        if old.label != new.label {
            let a = ELAPSED_LABEL.captures(&old.label)?;
            let b = ELAPSED_LABEL.captures(&new.label)?;
            if a[1] != b[1] || a[2] != b[2] {
                return None;
            }
            new.label.clone_from(&old.label);
            reason = Some("A timer changed. Recheck the recipient and field.");
        }
        if old.rect != new.rect {
            new.rect = old.rect;
            reason = Some("Button layout changed. Recheck the recipient and field.");
        }
    }
    if comparison.identity() != before.identity() {
        return None;
    }
    reason
}

fn complete_draft_view(f: &Frame) -> bool {
    f.source == "Accessibility"
        && !f.restricted
        && !f.controls_capped
        && !f.browser_alert
        && !f.targets.iter().any(|t| t.protected)
}

fn targets_window(gesture: &Gesture) -> bool {
    match gesture {
        Gesture::Scroll { .. } => true,
        Gesture::Shortcut { key } => matches!(
            key.as_str(),
            "back" | "forward" | "reload" | "escape" | "new_tab" | "find" | "address_bar"
        ),
        _ => false,
    }
}

// Only Finder's two ends of a single Forward/Back history transition.
// Native hit testing separately checks the app executable and toolbar ancestry.
fn finder_button<'a>(c: &Session<'_>, f: &'a Frame, back: bool) -> Option<&'a Target> {
    if f.window.app != "Finder"
        || f.window.title.trim().is_empty()
        || guard::danger(&f.window.title)
        || f.source != "Accessibility"
        || !complete_scan(f)
        || !feedback_safe(c, f)
        || f.document.is_some()
        || !f.page_digest.is_empty()
        || f.x_page.draft
        || !f.field_digest.is_empty()
        || !f.field_values.is_empty()
        || f.targets.iter().any(|t| t.editable || t.protected)
        || f.scene_signals.iter().any(|t| t.role != "AXStaticText")
    {
        return None;
    }
    let mut buttons = f.targets.iter().filter(|t| {
        matches!(
            t.label.to_ascii_lowercase().as_str(),
            "back" | "go back" | "forward" | "go forward"
        )
    });
    let t = buttons.next()?;
    (buttons.next().is_none()
        && t.role == "AXButton"
        && t.label
            .to_ascii_lowercase()
            .ends_with(if back { "back" } else { "forward" })
        && !guard::danger(&t.context)
        && t.rect.y >= f.window.bounds.y
        && t.rect.y + t.rect.h <= f.window.bounds.y + 76.)
        .then_some(t)
}

fn finder_state(f: &Frame) -> String {
    signature((f.identity(), &f.scene_signals))
}

impl Run<'_> {
    async fn check_history_button(&self, frame: &Frame, target: &Target) -> Result<()> {
        let dev = self.engine.device.clone();
        let window = frame.window.clone();
        let target = target.clone();
        tokio::task::spawn_blocking(move || {
            dev.check_dialog(&window)?;
            dev.check_finder_history(&window, &target)
        })
        .await?
    }

    async fn finder_return(
        &mut self,
        c: &Session<'_>,
        mut frame: Frame,
        checkpoint: FinderCheckpoint,
    ) -> Result<Value> {
        let engine = self.engine;
        self.check_drive_mode()?;
        ensure!(
            Instant::now() < checkpoint.expires,
            "Finder checkpoint expired. No Back sent."
        );
        ensure!(
            engine.preferences() == *c.p && finder_state(&frame) == checkpoint.after,
            "Finder changed. No Back sent."
        );
        let target = finder_button(c, &frame, true).context("No unique Finder Back button.")?;
        self.check_history_button(&frame, target).await?;
        let step = Step::new(&format!("Click {}", target.label));
        let pick = window_pick(&target.id);
        let action = Action::resolve(&frame, &step, &pick)?;
        ensure!(
            action.target == *target
                && matches!(action.gesture, Gesture::Click)
                && !guard::commits(&action),
            "Not a safe Back action."
        );
        self.workflow_uncertain = true;
        self.execute_agent_action(
            c,
            &mut frame,
            &step,
            &pick,
            &action,
            ActionChecks {
                finder: Some(FinderMove::Back(checkpoint.expires)),
                ..Default::default()
            },
        )
        .await?;
        let pin = (frame.window.pid, frame.window.id);
        let sequence = engine.lock.sequence();
        let mut verified = true;
        for _ in 0..2 {
            tokio::time::sleep(Duration::from_millis(180)).await;
            let observed = self
                .agent_observation(false, Some(pin))
                .await
                .context("Back sent once. Could not verify the original window.")?;
            self.check_drive_mode()?;
            ensure!(
                engine.lock.live(self.ticket)
                    && engine.lock.sequence() == sequence
                    && engine.preferences() == *c.p,
                "Back sent once. Verification interrupted."
            );
            if let Some(target) = finder_button(c, &observed, false) {
                verified &= finder_state(&observed) == checkpoint.before
                    && self.check_history_button(&observed, target).await.is_ok();
            } else {
                verified = false;
            }
            ensure!(
                engine.lock.live(self.ticket)
                    && engine.lock.sequence() == sequence
                    && engine.preferences() == *c.p,
                "Back sent once. Verification interrupted."
            );
        }
        let answer = if verified {
            "Finder Back sent once. The original visible Accessibility state matched twice. Files and hidden state were not checked."
        } else {
            "Finder Back sent once. I could not confirm the original visible state twice. Check the window."
        };
        self.log(
            if verified { "verified" } else { "unconfirmed" },
            "Finder Back",
            answer,
            None,
            None,
            None,
        )?;
        Ok(json!({"answer":answer,"steps":2,"verified":verified,"executed":true}))
    }

    fn apply_correction(
        &mut self,
        window: &WindowInfo,
        correction: Correction,
        history: &mut Vec<String>,
    ) -> (u32, u64) {
        self.offer_correction = false;
        if !correction.back() {
            self.finder_pair = None;
        }
        self.correction_pin = Some((window.pid, window.id, window.app.clone()));
        history.push(format!(
            "User constraint (no input sent, no approval): {}",
            correction.0
        ));
        (window.pid, window.id)
    }

    pub(super) async fn agent_observation(
        &mut self,
        pixels: bool,
        expected: Option<(u32, u64)>,
    ) -> Result<Frame> {
        self.ready().await?;
        let frame = match expected {
            _ if self.confirmed_window.is_some() => {
                if let (Some(pin), Some((pid, id))) = (&self.confirmed_window, expected) {
                    ensure!(
                        pin.pid == pid && (id == 0 || pin.id == id),
                        "Focus changed. I stopped before working in a different window."
                    );
                }
                self.observe_action(pixels).await?
            }
            Some(pin)
                if pin.0 != 0
                    && pin.1 != 0
                    && self.engine.device.supports().platform == "macos" =>
            {
                self.engine
                    .observe_with(move |dev| dev.observe_pinned(pin, pixels))
                    .await?
            }
            _ => self.engine.observe(pixels).await?,
        };
        if let Some((pid, id)) = expected {
            ensure!(
                frame.window.pid == pid && (id == 0 || frame.window.id == id),
                "Focus changed. I stopped before working in a different window."
            );
        }
        self.check_agent_frame(frame)
    }
    pub(super) fn check_agent_frame(&mut self, frame: Frame) -> Result<Frame> {
        self.checked_view(frame, false)
    }
    fn checked_view(&mut self, mut frame: Frame, after_input: bool) -> Result<Frame> {
        ensure!(
            !frame.restricted && !guard::private_window(&frame.window),
            "Protected window excluded"
        );
        self.check_instructions(&frame, after_input)?;
        // No raw image may enter the local journal when a screen contains secrets.
        if frame.targets.iter().any(|t| t.protected)
            || self.engine.secrets().redactor.secret(&frame.all_text())
        {
            frame.jpeg.clear();
        }
        Ok(frame)
    }
    pub(super) async fn search_brief(
        &mut self,
        c: &Session<'_>,
        topic: &str,
    ) -> Result<Arc<Value>> {
        c.p.require_network()?;
        c.k.need("firecrawl")?;
        self.engine.event(
            "research_start",
            json!({"req_id":self.id,"provider":"firecrawl"}),
        );
        let api = Research {
            http: c.http,
            keys: c.k,
        };
        let pages = api.find_sources(topic, 5).await?;
        self.ready().await?;
        let (table, _) = api.sources_dataset(pages)?;
        Ok(Arc::new(self.engine.publish_research(table, self.origin)?))
    }
    pub(super) async fn send_brief(
        &mut self,
        c: &Session<'_>,
        source: &'static str,
        text: String,
    ) -> Result<Value> {
        self.via = "Research · Reviewed TextEdit brief".into();
        self.engine
            .event("desktop", json!({"req_id":self.id,"mode":self.mode}));
        self.write_document(c, source, text).await
    }

    pub(super) async fn transfer_selection(
        &mut self,
        c: &Session<'_>,
        source: &'static str,
        destination: Destination,
    ) -> Result<Value> {
        use crate::platform::OrganizerItem;
        let target = match destination {
            Destination::TextEdit => "TextEdit document",
            Destination::Note => "Apple note",
            Destination::Reminder => "reminder",
            Destination::Unsupported => bail!("Copy a selection from Preview or TextEdit to a new Apple note, from Notes, Preview or TextEdit to a new reminder, or from Notes or Preview to a new TextEdit document."),
        };
        if matches!(self.mode, Mode::DryRun | Mode::Guide) {
            return Ok(
                json!({"message":format!("Preview · Copy selected text from {source} to a new {target} after review. No selection read."),"needs_drive":true}),
            );
        }
        ensure!(
            self.mode == Mode::Drive
                && c.p.screen
                && self.engine.device.supports().platform == "macos",
            "Use Safety mode with desktop access on Mac to review a selection transfer."
        );
        self.engine.device.require_control()?;
        self.check_drive_mode()?;
        self.via = "Direct · Selection transfer".into();
        self.engine
            .event("desktop", json!({"req_id":self.id,"mode":self.mode}));
        if destination == Destination::TextEdit {
            let (_, text) = self
                .checked_selection(c, source, SelectionUse::TextEdit, None)
                .await?;
            return self.write_document(c, source, text).await;
        }
        let (window, text) = self
            .checked_selection(c, source, SelectionUse::Organizer, None)
            .await?;
        let item = match destination {
            Destination::Note => OrganizerItem::Note(text),
            Destination::Reminder => OrganizerItem::Reminder(text),
            _ => unreachable!(),
        };
        let label = format!("Copy selection from {source} to a new {target}");
        let (context, details, deadline) = self.review_item(c, &label, &item).await?;
        let (_, current) = self
            .checked_selection(c, source, SelectionUse::Organizer, Some(&window))
            .await?;
        ensure!(current == details, "Selection changed. No item created.");
        self.check_drive_mode()?;
        self.engine.device.require_control()?;
        self.write_item(&item, context, 3, deadline).await
    }

    pub(super) async fn read_brief_selection(
        &mut self,
        c: &Session<'_>,
        source: &'static str,
    ) -> Result<String> {
        Ok(self
            .checked_selection(c, source, SelectionUse::Brief, None)
            .await?
            .1)
    }

    async fn checked_selection(
        &mut self,
        c: &Session<'_>,
        source: &'static str,
        usage: SelectionUse,
        expected: Option<&WindowInfo>,
    ) -> Result<(WindowInfo, String)> {
        let frame = self.agent_observation(false, None).await?;
        ensure!(
            expected.is_none_or(|window| *window == frame.window)
                && frame.window.app == source
                && frame.window.pid != 0
                && frame.window.id != 0
                && !guard::sensitive_window(&frame.window)
                && !guard::private_frame(&frame)
                && !frame.controls_capped
                && !frame.browser_alert
                && !frame.source.contains("(partial)")
                && !frame.targets.iter().any(|t| t.protected),
            "Focus an unprotected {source} document and select a short line first."
        );
        let dev = self.engine.device.clone();
        let textedit = !matches!(usage, SelectionUse::Organizer);
        let (window, text) = tokio::task::spawn_blocking(move || -> Result<_> {
            ensure!(
                !textedit || dev.textedit_stopped(),
                "Quit TextEdit before copying to a new document."
            );
            let text = dev.selected_text(&frame.window)?;
            ensure!(
                text == dev.selected_text(&frame.window)?,
                "Selection changed. No text sent."
            );
            Ok((frame.window, text))
        })
        .await??;
        let valid = match usage {
            SelectionUse::Brief => brief_selection(&text),
            _ => {
                quoted_literal(&text)
                    && text
                        .chars()
                        .all(|ch| ch.is_alphanumeric() || " ,.!?'’:-".contains(ch))
            }
        };
        ensure!(
            valid && text.trim() == text && !c.k.redactor.secret(&text) && !guard::injected(&text),
            "Select a short, single line of plain text without sensitive information."
        );
        Ok((window, text))
    }

    async fn write_document(
        &mut self,
        c: &Session<'_>,
        source: &'static str,
        text: String,
    ) -> Result<Value> {
        self.ready().await?;
        self.check_drive_mode()?;
        self.sequence_started = true;
        self.step = 1;
        let launch = self
            .launch(c, Navigation::app("TextEdit"), None, 0., true)
            .await?;
        let pid = launch.pid.context("Could not verify TextEdit.")?;
        self.step = 2;
        let mut f = self.launched_view(pid, launch.window, false).await?;
        if let Some(button) = textedit_new_document_button(&f) {
            let step = Step::new("Click New Document");
            let pick = window_pick(&button.id);
            let action = Action::resolve(&f, &step, &pick)?;
            self.execute_agent_action(c, &mut f, &step, &pick, &action, ActionChecks::default())
                .await?;
            let (verified, after) = self
                .verify_agent_action(c, &mut f, &action, &pick, None, false)
                .await?;
            ensure!(
                verified && after.window.pid == pid,
                "Could not verify the new document."
            );
            f = after;
            self.step += 1;
        }
        let area = untitled_document(&f)
            .context("Could not verify a blank, untitled TextEdit document. No text sent.")?;
        let pick = window_pick(&area.id);
        let step = Step {
            text: Some(text.clone()),
            ..Step::new("Type in the TextEdit document")
        };
        let action = Action::resolve(&f, &step, &pick)?;
        let checks = ActionChecks {
            transfer: Some(source),
            ..Default::default()
        };
        self.execute_agent_action(c, &mut f, &step, &pick, &action, checks)
            .await?;
        let (verified, after) = self
            .verify_agent_action(c, &mut f, &action, &pick, Some(&text), false)
            .await?;
        ensure!(
            verified && after.window.pid == pid && after.window.id == f.window.id,
            "Could not verify the transfer. I won’t repeat it."
        );
        // The Accessibility readback above is required even when Vision agrees.
        let mut answer=format!("Copied text from {source} into a new TextEdit document and verified it. The document is unsaved.");
        let mut visual = None;
        if c.p.pixels && self.engine.device.permissions().capture {
            self.ready().await?;
            self.check_drive_mode()?;
            let dev = self.engine.device.clone();
            let area = action.target.rect;
            let window = after.window;
            let matches =
                tokio::task::spawn_blocking(move || dev.visible_text_matches(&window, area, &text))
                    .await
                    .unwrap_or(false);
            visual = Some(matches);
            answer.push_str(if matches {" The visible text also matched."}else{" Accessibility confirmed the text, but I couldn’t confirm it visually. Check the document."});
        }
        Ok(json!({"answer":answer,"steps":self.step,"verified":true,"visual_match":visual}))
    }

    // macOS and Windows may activate a process before the window server or UIA
    // publishes a usable window (for example UWP Store apps hosted by
    // ApplicationFrameHost.exe). Wait only immediately after an app launch.
    // Never retry an input, a guard refusal or a change of app or window.
    async fn launched_view(&mut self, pid: u32, mut id: u64, pixels: bool) -> Result<Frame> {
        let start = Instant::now();
        let platform = self.engine.device.supports().platform;
        let is_windows = platform == "windows";
        for at in [0, 60, 160, 340, 600, 950, 1450, 2100, 3000] {
            tokio::time::sleep(Duration::from_millis(at).saturating_sub(start.elapsed())).await;
            self.ready().await?;
            self.check_drive_mode()?;
            if id == 0 {
                let dev = self.engine.device.clone();
                let info = tokio::task::spawn_blocking(move || dev.launch_info(None)).await??;
                if info.pid == 0 {
                    continue;
                }
                ensure!(
                    info.pid == pid,
                    "Focus changed during launch. No follow-up input sent."
                );
                if info.window == 0 && !is_windows {
                    continue;
                }
                id = info.window.into();
            }
            match self.agent_observation(pixels, Some((pid, id))).await {
                Err(e)
                    if matches!(
                        e.to_string().as_str(),
                        "Focus a desktop window first"
                            | "Choose an application window"
                            | "Window changed during scan"
                            | "Windows could not inspect this window"
                    ) =>
                {
                    continue;
                }
                // The first AX snapshot can expose a window before its controls.
                // Wait on that window only, without launching the app again.
                Ok(frame)
                    if platform == "macos"
                        && id != 0
                        && frame.targets.is_empty()
                        && frame.spans.is_empty()
                        && frame.field_values.is_empty()
                        && !frame.controls_capped
                        && !frame.source.contains("(partial)")
                        && !guard::private_frame(&frame)
                        && at < 3000 =>
                {
                    continue
                }
                Ok(frame)
                    if is_windows
                        && (frame
                            .window
                            .app
                            .eq_ignore_ascii_case("ApplicationFrameHost.exe")
                            || (frame.targets.is_empty() && frame.spans.is_empty()))
                        && at < 3000 =>
                {
                    continue;
                }
                other => return other,
            }
        }
        bail!("The app opened without a usable window. Open a document and repeat just the remaining step. No follow-up input sent.")
    }

    fn peer_windows(&self, name: &str) -> Result<Peer> {
        let engine = self.engine;
        let prefs = engine.preferences();
        ensure!(
            engine.lock.live(self.ticket)
                && prefs.local_only
                && prefs.screen
                && prefs.vessel == crate::settings::Vessel::Local
                && *engine.mode.lock().unwrap() == Mode::Drive
                && std::env::var_os("REFLEXDESK_TARGET_PID").is_none(),
            "Peer checks require local Safety."
        );
        let dev = &engine.device;
        let front = dev.observe_front_window().context("Missing source.")?;
        let displays = dev.accessibility_windows()?;
        let windows = || displays.iter().flat_map(|d| &d.windows);
        let source = windows()
            .find(|w| (w.pid, w.id) == front)
            .context("Missing source.")?;
        let mut matches = windows().filter(|w| w.app == name);
        let other = matches
            .next()
            .context("Open the named peer window first.")?;
        ensure!(
            matches.next().is_none()
                && other.pid != source.pid
                && source.app != name
                && (!self.local_total || (source.id != other.id
                    && windows().filter(|w| w.pid == source.pid || w.app == source.app).count() == 1))
                && windows().filter(|w| w.pid == other.pid).count() == 1,
            "Use one visible window in a different app."
        );
        let keys = engine.secrets();
        for w in [source, other] {
            ensure!(
                w.pid != 0
                    && w.id != 0
                    && w.bounds.valid()
                    && !w.app.is_empty()
                    && !navigation::is_browser(&w.app)
                    && !guard::private_window(w)
                    && (!self.local_total || !guard::browser_private_window(w))
                    && !guard::sensitive_window(w)
                    && [&w.app, &w.title]
                        .iter()
                        .all(|s| !s.contains(char::is_control)
                            && !guard::injected(s)
                            && !guard::danger(s)
                            && !keys.redactor.secret(s)),
                "Unsafe window."
            );
        }
        Ok(Peer {
            source: source.clone(),
            other: other.clone(),
            prefs,
            sequence: engine.lock.sequence(),
        })
    }

    fn check_peer(&self, pin: &Peer) -> Result<()> {
        ensure!(
            self.engine.lock.live(self.ticket) && self.engine.lock.sequence() == pin.sequence,
            "Peer check interrupted."
        );
        let current = self.peer_windows(&pin.other.app)?;
        ensure!(current.sequence == pin.sequence, "Peer check interrupted.");
        ensure!(current == *pin, "Reviewed windows changed.");
        Ok(())
    }

    pub(super) fn check_peer_focus(
        &self,
        window: &WindowInfo,
        approved: bool,
    ) -> Result<Option<u64>> {
        if self.prior_finish.is_some() {
            ensure!(approved, "Review the next click first.");
            self.check_continuation()?;
        }
        if let Some(pin) = &self.peer {
            ensure!(
                approved && *window == pin.source,
                "Missing approved source."
            );
            self.check_peer(pin)?;
            return Ok(Some(pin.sequence));
        }
        Ok(None)
    }

    pub(super) async fn authorize_peer(
        &mut self,
        c: &Session<'_>,
        name: &str,
        condition: Condition,
        action: &str,
    ) -> Result<()> {
        let mut pin = self.peer_windows(name)?;
        ensure!(
            pin.prefs == *c.p
                && self
                    .confirmed_window
                    .as_ref()
                    .is_none_or(|w| (w.pid, w.id) == (pin.source.pid, pin.source.id)),
            "Source changed."
        );
        self.review(Review {
            nonce: Uuid::new_v4().to_string(),
            req_id: self.id.clone(),
            label: "Allow local window checks?".into(),
            context: format!("{} and {}", pin.source.app, pin.other.app),
            reason: format!(
                "Read {} and check {} for {}. Review “{action}” separately. No input to {}.",
                pin.source.app,
                name,
                condition.description(),
                name
            ),
            details: "Local accessibility text only. Cancel if either app is unexpected.".into(),
            probability: 1.,
            rect: Rect::default(),
            expires: review_expiry(),
        })
        .await?;
        // Entering and approving a review each advance the interlock once.
        pin.sequence = pin.sequence.wrapping_add(2);
        self.check_peer(&pin)?;
        self.peer = Some(pin);
        Ok(())
    }

    pub(super) async fn finish_seen(
        &self,
        condition: Condition,
        source: &Frame,
        settling: bool,
    ) -> Result<bool> {
        let Some(pin) = &self.peer else {
            return condition.seen(source);
        };
        ensure!(source.window == pin.source, "Reviewed windows changed.");
        condition.peer_seen(&self.read_peer(pin).await?, settling)
    }

    async fn read_peer(&self, pin: &Peer) -> Result<Frame> {
        self.read_pinned(pin, &pin.other).await
    }

    async fn read_pinned(&self, pin: &Peer, expected: &WindowInfo) -> Result<Frame> {
        let start = Instant::now();
        self.check_peer(pin)?;
        let dev = self.engine.device.clone();
        let window = expected.clone();
        let totals = self.local_total;
        let lock = self.engine.lock.clone();
        let ticket = self.ticket;
        let seq = pin.sequence;
        let front = (pin.source.pid, pin.source.id);
        let mut frame = tokio::task::spawn_blocking(move || {
            ensure!(
                dev.drive_ready() && dev.observe_front_window() == Some(front)
                    && lock.live(ticket) && lock.sequence() == seq,
                "Peer check interrupted."
            );
            if totals {
                dev.observe_total_window(&window)
            } else {
                dev.observe_peer_window(&window)
            }
        })
        .await?
        .map_err(|_| anyhow::anyhow!("Peer unavailable."))?;
        self.check_peer(pin)?;
        ensure!(frame.window == *expected, "Reviewed windows changed.");
        if totals {
            ensure!(frame.source == "Accessibility" && frame.field_values.is_empty()
                && frame.targets.iter().all(|t| !t.editable && t.rect.valid()
                    && frame.window.bounds.contains(t.rect.center()))
                && frame.spans.iter().all(|s| s.rect.valid()), "Incomplete native window.");
        }
        ensure!(
            !frame.restricted && frame.jpeg.is_empty() && start.elapsed() < Duration::from_secs(5),
            "Peer check unsafe or stale."
        );
        frame.index()?;
        let frame = self.engine.check_observation(frame, start)?;
        ensure!(guard::injection_region(&frame).is_none(), "Unsafe peer.");
        self.safe_finish_frame(&frame)?;
        Ok(frame)
    }

    pub(super) async fn reviewed_route_peer(
        &self,
        c: &Session<'_>,
        name: &str,
        source: &str,
        other: &str,
        sequence: &mut u64,
    ) -> Result<Option<Frame>> {
        let Ok(mut pin) = self.peer_windows(name) else {
            return Ok(None);
        };
        if pin.sequence != *sequence || pin.prefs != *c.p || !self.engine.device.drive_ready()
            || signature(&pin.source) != source || signature(&pin.other) != other
            || self.confirmed_window.as_ref().is_some_and(|w| (w.pid, w.id) != (pin.source.pid, pin.source.id))
        {
            return Ok(None);
        }
        self.review(Review {
            nonce: Uuid::new_v4().to_string(),
            req_id: self.id.clone(),
            label: "Allow one local recheck?".into(),
            context: format!("{} and {}", pin.source.app, name),
            reason: format!("Read {name} once in the background to recheck its destination."),
            details: "Local Accessibility text only. No clicks or switching apps.".into(),
            probability: 1.,
            rect: Rect::default(),
            expires: review_expiry(),
        }).await?;
        *sequence = sequence.wrapping_add(2);
        pin.sequence = *sequence;
        let start = Instant::now();
        let frame = self.read_peer(&pin).await.ok();
        ensure!(self.engine.lock.live(self.ticket) && self.engine.lock.sequence() == *sequence,
            "Peer check interrupted.");
        Ok(frame.filter(|_| self.engine.device.drive_ready() && start.elapsed() <= Duration::from_millis(300)))
    }

    fn check_continuation(&self) -> Result<()> {
        let Some(last) = &self.prior_finish else {
            return Ok(());
        };
        ensure!(
            last.current(&signature(self.engine.preferences())),
            FRESH_FINISH
        );
        let dev = &self.engine.device;
        ensure!(
            dev.observe_front_window() == Some((last.source.pid, last.source.id)),
            FRESH_FINISH
        );
        let displays = dev.accessibility_windows()?;
        let windows = || displays.iter().flat_map(|d| &d.windows);
        let source = windows()
            .find(|w| platform::same_window(w, &last.source))
            .context(FRESH_FINISH)?;
        ensure!(*source == last.source, FRESH_FINISH);
        if let Some(peer) = &last.peer {
            let mut peers = windows().filter(|w| w.app == peer.app);
            ensure!(
                peers.next() == Some(peer) && peers.next().is_none(),
                FRESH_FINISH
            );
        }
        Ok(())
    }

    pub(super) async fn finish_read(&mut self, pin: Option<&WindowInfo>) -> Result<Frame> {
        self.checked_native_read(pin, false).await
    }

    pub(super) async fn checked_native_read(
        &mut self,
        pin: Option<&WindowInfo>,
        preview: bool,
    ) -> Result<Frame> {
        let engine = self.engine;
        let check = || -> Result<()> {
            let prefs = engine.preferences();
            prefs.validate()?;
            ensure!(
                engine.lock.live(self.ticket)
                    && *engine.mode.lock().unwrap() == Mode::Drive
                    && prefs.local_only
                    && prefs.screen,
                "Finish check stopped."
            );
            engine.device.require_control()
        };
        check()?;
        if let Some(peer) = &self.peer {
            self.check_peer(peer)?;
        }
        self.check_continuation()?;
        let pin = pin
            .or_else(|| self.peer.as_ref().map(|p| &p.source))
            .or_else(|| self.prior_finish.as_ref().map(|p| &p.source));
        let expected = pin
            .map(|w| (w.pid, w.id))
            .or_else(|| self.confirmed_window.as_ref().map(|w| (w.pid, w.id)));
        let dev = engine.device.clone();
        let start = Instant::now();
        let sequence = engine.lock.sequence();
        let mut frame = tokio::task::spawn_blocking(move || -> Result<_> {
            let front = dev
                .observe_front_window()
                .filter(|&(pid, id)| pid != 0 && id != 0)
                .context("Cannot pin the active window.")?;
            ensure!(
                expected.is_none_or(|w| w == front),
                "Finish window changed."
            );
            let read = if preview {
                dev.observe_preview(front)
            } else {
                dev.observe_monitor(front)
            };
            dev.release_capture();
            let frame = read?;
            ensure!(
                (frame.window.pid, frame.window.id) == front,
                "Finish window changed."
            );
            dev.check_dialog(&frame.window)?;
            ensure!(
                dev.observe_front_window() == Some(front),
                "Finish window changed."
            );
            Ok(frame)
        })
        .await??;
        check()?;
        self.check_continuation()?;
        ensure!(
            sequence == engine.lock.sequence() && start.elapsed() < Duration::from_secs(5),
            "Finish check interrupted or stale."
        );
        frame.index()?;
        let frame = engine.check_observation(frame, start)?;
        ensure!(
            pin.is_none_or(|w| *w == frame.window),
            "Finish window changed."
        );
        let frame = self.check_agent_frame(frame)?;
        self.safe_finish_frame(&frame)?;
        Ok(frame)
    }

    pub(super) fn safe_finish_frame(&self, frame: &Frame) -> Result<()> {
        let keys = self.engine.secrets();
        ensure!(
            !navigation::is_browser(&frame.window.app)
                && frame.document.is_none()
                && frame.page_digest.is_empty()
                && frame.x_page.url.is_empty()
                && !frame.controls_capped
                && !frame.browser_alert
                && !frame.source.contains("(partial)")
                && !guard::private_frame(&frame)
                && !guard::sensitive_window(&frame.window)
                && !keys.redactor.secret(&frame.all_text())
                && !frame
                    .targets
                    .iter()
                    .chain(&frame.scene_signals)
                    .any(|t| t.protected
                        || keys.redactor.secret(&t.label)
                        || keys.redactor.secret(&t.context))
                && !frame
                    .scene_signals
                    .iter()
                    .any(|t| guard::injected(&t.label) || guard::injected(&t.context)),
            "Cannot verify a complete safe native window."
        );
        Ok(())
    }

    async fn finish_pair(
        &mut self,
        condition: Condition,
        pin: Option<&WindowInfo>,
    ) -> Result<(Frame, bool)> {
        let sequence = self.engine.lock.sequence();
        let first = self.finish_read(pin).await?;
        let before = self.finish_seen(condition, &first, pin.is_some()).await?;
        tokio::time::sleep(Duration::from_millis(150)).await;
        let second = self.finish_read(Some(&first.window)).await?;
        let after = self.finish_seen(condition, &second, pin.is_some()).await?;
        if self.peer.is_some() && pin.is_none() {
            ensure!(
                first.targets == second.targets
                    && first.content_identity() == second.content_identity(),
                "Source changed."
            );
        }
        ensure!(
            first.source == second.source && self.engine.lock.sequence() == sequence,
            "Finish evidence changed."
        );
        ensure!(
            pin.is_some() || before == after,
            "Finish state changed. No input sent."
        );
        Ok((second, before && after))
    }

    async fn finish_result(
        &mut self,
        condition: Condition,
        window: &WindowInfo,
        steps: usize,
    ) -> Result<Value> {
        // Never give the planner another turn to repeat the action. Only a
        // dispatched click needs a settling window. Done gets one local recheck.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let sequence = self.engine.lock.sequence();
        let mut warned = false;
        let verified = loop {
            let pair = self.finish_pair(condition, Some(window));
            let matched = match tokio::time::timeout_at(deadline, pair).await {
                Ok(Err(_)) if self.peer.is_some() && steps != 0 => break false,
                Ok(read) => read?.1,
                Err(_) => break false,
            };
            ensure!(
                self.engine.lock.sequence() == sequence,
                "Finish check interrupted."
            );
            if matched {
                break tokio::time::Instant::now() < deadline;
            }
            if !warned {
                self.log(
                    "observed",
                    "Incomplete: finish condition not seen",
                    "Rechecking without input",
                    None,
                    None,
                    None,
                )?;
                warned = true;
            } else if steps == 0 {
                break false;
            }
            tokio::time::sleep_until(
                deadline.min(tokio::time::Instant::now() + Duration::from_millis(200)),
            )
            .await;
            if tokio::time::Instant::now() >= deadline {
                break false;
            }
        };
        ensure!(self.engine.lock.live(self.ticket), "Stopped");
        let status = if verified {
            "Finish condition observed twice"
        } else {
            "Finish condition not verified"
        };
        let sent = if steps != 0 {
            "Clicked once. "
        } else {
            ""
        };
        let answer = format!("{sent}{status}: {}.", condition.description());
        self.log(
            if verified { "verified" } else { "unverified" },
            &answer,
            "",
            None,
            None,
            None,
        )?;
        Ok(json!({"answer":answer,"steps":steps,"verified":verified,"executed":steps != 0}))
    }

    pub(super) async fn agent_loop(
        &mut self,
        c: &Session<'_>,
        goal: &str,
        initial_view: Option<Frame>,
    ) -> Result<Value> {
        let engine = self.engine;
        let mut history = Vec::<String>::new();
        let mut actions = HashMap::<String, usize>::new();
        // At most one pair of digests per turn, local to this 12-turn run.
        let mut visits = Vec::<(String, String)>::new();
        let (minimum, repeats) = requested_repeats(goal);
        ensure!(
            minimum > 0 && minimum <= repeats,
            "Request between one and ten repetitions."
        );
        let mut replans = 0;
        let requested = requested_clicks(goal);
        if let Some(steps) = &requested {
            // A bare label cannot prove the row or section the user named.
            ensure!(!steps.iter().any(|step| [" button for ", " button on ", " on the ", " in the "]
                .iter().any(|q| step.goal.contains(q))),
                "Cannot verify the control qualifier. Name each control by its exact label. No input sent.");
        }
        let choice_steps = open_choice(goal);
        let mut remaining = requested.as_deref();
        // Only a verified first click or launch leaves one step of this pair.
        // The edit changes the exact label check, never the planner's action.
        let mut replacement = None;
        let replace_choice =
            |edit: &Correction, pending: Option<&[Step]>| -> Result<Option<String>> {
                if choice_steps.is_none() || !matches!(pending, Some([_])) {
                    return Ok(None);
                }
                let text = edit.0.to_lowercase();
                let Some(choice) = text.strip_prefix("choose ") else {
                    return Ok(None);
                };
                let choice = choice.strip_suffix(['.', '!', '?']).unwrap_or(choice);
                let choice = choice.strip_suffix(" please").unwrap_or(choice);
                let label = choice
                    .strip_suffix(" instead")
                    .context("Use choose LABEL instead.")?;
                let reserved = [
                    "for", "from", "via", "with", "as", "by", "under", "choose", "select",
                    "launch", "type", "tap", "please",
                ];
                ensure!(
                    short_literal(label)
                        && label.split(' ').all(|word| {
                            !word.is_empty()
                                && word.chars().all(char::is_alphanumeric)
                                && !reserved.contains(&word)
                        }),
                    "Name one plain replacement label."
                );
                Ok(Some(format!("click {label}")))
            };
        let mut launches = HashSet::new();
        let mut expected = None;
        let mut expected_app = None;
        let mut waits = 0;
        let mut count = 0;
        let mut submissions = 0;
        let mut last_verified = false;
        // A later confirmed action cannot verify an earlier one.
        let mut unconfirmed = 0usize;
        let mut last_scroll = None;
        let mut area_pending = false;
        let mut reviewed_clicks = Vec::<(u32, u64, Rect)>::new();
        if let Some(last) = &self.prior_finish {
            reviewed_clicks.extend(
                last.areas
                    .iter()
                    .map(|r| (last.source.pid, last.source.id, *r)),
            );
        }
        let mut launched_app = false;
        let mut moved = 0;
        // A window where a committing action was sent and the result is still unknown.
        let mut unresolved: Option<(u32, u64)> = None;
        let mut looked_up = false;
        let current_view = references_current_view(goal);
        let navigation_first = self.finish.is_none() && initial_view.is_none() && wants_navigation(goal) && !current_view;
        let close_tab = chrome::current_tab_request(goal);
        let platform_name = engine.device.supports().platform;
        let mac = platform_name == "macos";
        let win_os = platform_name == "windows";
        let new_document = mac.then(|| new_textedit(goal)).flatten();
        let mut clicked_textedit_new = false;
        if new_document.is_some() {
            ensure!(
                self.origin == Origin::Local && self.literal_shortcut && navigation_first,
                "Type the TextEdit request directly in Hover."
            );
            if self.mode.drives_desktop() {
                let dev = engine.device.clone();
                ensure!(
                    tokio::task::spawn_blocking(move || dev.textedit_stopped()).await?,
                    "TextEdit may already be running. Open a blank document with Command+N, then ask only for the text. No text sent."
                );
            }
        }
        let mut cached_after = initial_view;
        let finish_step = self.finish.map(|_| Step {
            click: Some(ClickBinding::NamedButton),
            ..Step::new(goal)
        });
        if let (Some(condition), Some(step)) = (self.finish, &finish_step) {
            let (frame, met) = self.finish_pair(condition, None).await?;
            self.finish_turn.source = Some(frame.window.clone());
            if let Some(last) = &self.prior_finish {
                let targets = step.click_candidates(&frame)?;
                if step.goal.eq_ignore_ascii_case("Click Export") {
                    ensure!(
                        safe_export(&frame),
                        "Check the surrounding controls before exporting."
                    );
                }
                ensure!(
                    matches!(targets.as_slice(),[t] if t.role=="AXButton" && !t.editable && !guard::danger(&t.context)
                    && step.goal.strip_prefix("Click ").is_some_and(|s|t.label.eq_ignore_ascii_case(s))
                    && !last.areas.iter().any(|rect|rect.contains(t.rect.center())||t.rect.contains(rect.center()))),
                    "Use a different safe button in the same window. Start fresh."
                );
            }
            if met {
                self.log(
                    "verified",
                    "Finish condition already visible twice",
                    "No input sent",
                    None,
                    None,
                    None,
                )?;
                return Ok(
                    json!({"answer":format!("Already visible twice: {}. No input sent.", condition.description()),
                "steps":0,"verified":true,"executed":false}),
                );
            }
            let targets = step.click_candidates(&frame)?;
            if self.peer.is_some() {
                ensure!(
                    matches!(targets.as_slice(),[t] if t.role=="AXButton" && !t.editable && !guard::danger(&t.context)
                        && step.goal.strip_prefix("Click ").is_some_and(|label| t.label.eq_ignore_ascii_case(label))),
                    "Use one safe native button with the exact requested label."
                );
            }
            cached_after = Some(frame);
        }

        for turn in 1..=12 {
            self.ready().await?;
            self.step = count + 1;
            if self.correction_pin.is_some() {
                if let Some(checkpoint) = self.finder_pair.take() {
                    let frame = self.agent_observation(false, expected).await?;
                    return self.finder_return(c, frame, checkpoint).await;
                }
            }
            let observed = if turn == 1 && navigation_first {
                None
            } else if let Some(prev) = cached_after.take() {
                Some(prev)
            } else {
                Some(
                    self.agent_observation(!area_pending && (c.p.pixels || c.p.thumbnails), expected)
                        .await?,
                )
            };
            // A retry can keep the same numeric IDs but report a different app.
            // Check before exposing the new observation to the planner.
            if let Some(frame) = &observed {
                let app = expected_app.get_or_insert_with(|| frame.window.app.clone());
                ensure!(*app == frame.window.app, "{APP_CHANGED}");
            }
            if let Some((pid, id, app)) = &self.correction_pin {
                ensure!(
                    observed.as_ref().is_some_and(|f| f.window.pid == *pid
                        && f.window.id == *id
                        && &f.window.app == app),
                    "Correction window changed."
                );
                ensure!(
                    observed.as_ref().is_some_and(|f| feedback_safe(c, f)),
                    "Cannot apply a correction to a sensitive or protected window."
                );
            }
            self.tick = Some(Instant::now());
            let clean = observed.as_ref().map(|f| {
                let mut copy = Frame {
                    window: f.window.clone(),
                    targets: f.targets.clone(),
                    spans: f.spans.clone(),
                    document: f.document,
                    x_page: f.x_page.clone(),
                    page_digest: String::new(),
                    document_text: Vec::new(),
                    field_values: f.field_values.clone(),
                    field_digest: f.field_digest.clone(),
                    blank_textedit: f.blank_textedit,
                    inexact_text_area: f.inexact_text_area,
                    visual_digest: f.visual_digest.clone(),
                    restricted: f.restricted,
                    previous_click_removed: f.previous_click_removed,
                    browser_alert: f.browser_alert,
                    controls_capped: f.controls_capped,
                    scene_signals: Vec::new(),
                    icon_evidence: Vec::new(),
                    jpeg: if c.p.pixels && !area_pending {
                        f.jpeg.clone()
                    } else {
                        String::new()
                    },
                    source: f.source.clone(),
                    observation_ms: f.observation_ms,
                    clocks: f.clocks.clone(),
                };
                c.k.redactor.sanitize(&mut copy, c.p.pixels);
                copy
            });
            // Use an ordered list of exact labels when every choice is
            // already visible. Re-observe after each input. Dynamic views and
            // conditional requests still use the incremental planner.
            if let Some(view) = clean.as_ref().filter(|view| {
                turn == 1
                    && remaining.is_none()
                    && view.jpeg.is_empty()
                    && !view.source.contains("(partial)")
                    && goal
                        .split_whitespace()
                        .any(|s| s.eq_ignore_ascii_case("then"))
                    && providers::visible_buttons(goal, view).is_some()
            }) {
                let steps = tokio::time::timeout(
                    providers::step_timeout(c.p),
                    engine.brain.plan(c, goal, view, &self.planning),
                )
                .await
                .context("The execution model took too long. No input sent.")?;
                // A reply that does not list one button per step is not a
                // failed task. Nothing was sent, so plan one step at a time.
                let steps = match steps {
                    Err(error)
                        if error
                            .to_string()
                            .starts_with("Expected one button per step") =>
                    {
                        Vec::new()
                    }
                    steps => steps?,
                };
                self.ready().await?;
                let bound = !steps.is_empty()
                    && steps.len() <= 10
                    && steps
                        .iter()
                        .all(|s| s.click == Some(ClickBinding::ExactLabel));
                if bound {
                    if let Some(pair) = &choice_steps {
                        ensure!(
                            steps
                                .iter()
                                .map(|s| s.goal.to_lowercase())
                                .eq(pair.iter().map(|s| s.goal.as_str())),
                            "The proposed controls did not match the request. No input sent."
                        );
                    }
                    engine.event("plan",json!({"req_id":self.id,"steps":steps.iter().map(|s|c.k.redactor.display(&s.goal)).collect::<Vec<_>>()}));
                    return self.desktop(c, DesktopPlan::Steps(&steps), observed).await;
                }
            }
            let start = Instant::now();
            let textedit_open_panel = if new_document.is_some()
                && turn == 2
                && !clicked_textedit_new
                && observed.as_ref().and_then(untitled_document).is_none()
            {
                observed
                    .as_ref()
                    .and_then(textedit_new_document_button)
                    .map(|btn| btn.id.clone())
            } else {
                None
            };
            let insertion = if let Some(text) =
                new_document.filter(|_| turn > 1 && textedit_open_panel.is_none())
            {
                let expected_turn = if clicked_textedit_new { 3 } else { 2 };
                let area = observed.as_ref()
                    .filter(|_| turn == expected_turn)
                    .and_then(untitled_document)
                    .context("Couldn’t verify a new, blank TextEdit document. Open a blank document with Command+N, then ask only for the text. No text sent.")?;
                Some((text, area.id.clone()))
            } else {
                clean
                    .as_ref()
                    .filter(|_| {
                        turn == 1 && self.origin == Origin::Local && self.mode == Mode::Drive
                    })
                    .and_then(|f| textedit_literal(goal, f))
            };
            self.offer_correction = self.typed_local
                && self.mode == Mode::Drive
                && self.finish.is_none()
                && self.correction_pin.is_none()
                && turn < 12
                && new_document.is_none()
                && insertion.is_none()
                && !close_tab
                && unresolved.is_none()
                && !area_pending
                && (count == 0 || last_verified)
                && observed.as_ref().is_some_and(|f| {
                    f.window.id != 0
                        && f.window.pid != 0
                        && !f.window.app.is_empty()
                        && feedback_safe(c, f)
                });
            if let Some(checkpoint) = &self.finder_pair {
                if !self.offer_correction
                    || Instant::now() >= checkpoint.expires
                    || !observed
                        .as_ref()
                        .is_some_and(|f| finder_state(f) == checkpoint.after)
                {
                    self.finder_pair = None;
                }
            }
            let (mv, suggestion) = if turn == 1 && new_document.is_some() {
                (
                    AgentMove::OpenApp {
                        app: "TextEdit".into(),
                        reason: String::new(),
                    },
                    None,
                )
            } else if let Some(button_id) = textedit_open_panel {
                clicked_textedit_new = true;
                (
                    AgentMove::Click {
                        goal: "Click New Document".into(),
                        target: Some(button_id),
                        double: false,
                        reason: String::new(),
                    },
                    None,
                )
            } else if let Some((text, target)) = &insertion {
                (
                    AgentMove::Type {
                        goal: "Type in the TextEdit document".into(),
                        target: Some(target.clone()),
                        text: (*text).into(),
                        submit: false,
                        reason: String::new(),
                    },
                    None,
                )
            } else {
                let next = async {
                    if self.correction_pin.is_some() {
                        return Ok(None);
                    }
                    let Some(view) = clean.as_ref() else {
                        return Ok(None);
                    };
                    engine.brain.next_target(c, goal, &history, view).await
                };
                let planner = async {
                    tokio::time::timeout(
                        providers::step_timeout(c.p),
                        engine
                            .brain
                            .next_move(c, goal, &history, clean.as_ref(), &self.planning),
                    )
                    .await
                    .context("The execution model took too long. No further input was sent.")?
                };
                let click = |p: &Pick| {
                    named_next(goal, count, clean.as_ref()?, p).map(|t| AgentMove::Click {
                        goal: format!("Click {}", t.label),
                        target: Some(t.id.clone()),
                        double: false,
                        reason: "Decision 2".into(),
                    })
                };
                let loading = |p: &Pick| {
                    (waits == 0 && p.choice == "wait_loading" && p.confidence >= 0.9).then(|| {
                        AgentMove::Wait {
                            ms: 180,
                            reason: "Decision 2 detected a loading page".into(),
                        }
                    })
                };
                // When the next directive names one visible button and Decision 2
                // is available, ask it first. The execution model is started only
                // if that answer does not settle the click, so a literal click
                // costs no execution-model call. Otherwise overlap the two calls.
                let literal = clean
                    .as_ref()
                    .is_some_and(|view| literal_click(goal, count, view))
                    && c.decision_off().is_none();
                let mut suggestion = None;
                let mv = if self.offer_correction {
                    // Only the local execution model is enabled for this checkpoint.
                    drop(next);
                    let nonce = Uuid::new_v4().to_string();
                    let back_until = self.finder_pair.as_ref().map(|p| p.expires);
                    *engine.checkpoint.lock().unwrap() = Some(PlannerCheckpoint {
                        ticket: self.ticket,
                        id: self.id.clone(),
                        nonce: nonce.clone(),
                        finder: observed.as_ref().is_some_and(|f| f.window.app == "Finder"),
                        back_until,
                        queued: None,
                    });
                    let mut payload = json!({"req_id":self.id,"nonce":nonce});
                    finder_hint(&mut payload, back_until);
                    engine.event("agent_checkpoint", payload);
                    let planned = planner.await;
                    // Typing pauses the ticket. Keep the draft open until explicit
                    // Resume, even on planner failure. Run::drop closes it on Stop.
                    self.ready().await?;
                    // Taking the slot and checking its contents is one operation.
                    // A late planner result, including a launch, loses to an accepted edit.
                    if let Some(correction) = engine.close_checkpoint(self.ticket) {
                        let w = &observed.as_ref().unwrap().window;
                        replacement = replace_choice(&correction, remaining)?;
                        expected = Some(self.apply_correction(w, correction, &mut history));
                        continue;
                    }
                    planned?
                } else if literal {
                    suggestion = next.await?;
                    match suggestion
                        .as_ref()
                        .and_then(|p| click(p).or_else(|| loading(p)))
                    {
                        Some(mv) => mv,
                        None => planner.await?,
                    }
                } else {
                    tokio::pin!(planner);
                    tokio::select! {
                        biased;
                        result=next=>{
                            suggestion=result?;
                            match suggestion.as_ref().and_then(|p| click(p).or_else(|| loading(p))) {
                                Some(mv) => mv,
                                None => planner.await?,
                            }
                        }
                        result=&mut planner=>result?,
                    }
                };
                (mv, suggestion)
            };
            let plan_ms = elapsed(start);
            self.ready().await?;
            if let (Some(condition), Some(step)) = (self.finish, &finish_step) {
                let frame = observed.as_ref().context("No pinned finish window.")?;
                match &mv {
                    AgentMove::Done { .. } if self.peer.is_some()=>bail!("No click sent."),
                    AgentMove::Done { .. } => return self.finish_result(condition, &frame.window, 0).await,
                    AgentMove::Click { target: Some(id), double: false, .. } => {
                        ensure!(matches!(step.click_candidates(frame)?.as_slice(), [t] if t.id == *id),
                            "The requested button changed.");
                    }
                    _ => bail!("Only the requested single button may be clicked."),
                }
            }
            if area_pending {
                ensure!(
                    matches!(
                        mv,
                        AgentMove::Done { .. }
                            | AgentMove::Clarify { .. }
                            | AgentMove::Wait { .. }
                            | AgentMove::Click { double: false, .. }
                    ),
                    "Check the window before requesting another action."
                );
            }
            if count == 0 && remaining.is_none() {
                if let Some(pair) = choice_steps.as_deref() {
                    match &mv {
                        AgentMove::OpenApp { app, .. } => {
                            let name = pair[0]
                                .goal
                                .strip_prefix("click ")
                                .context("Missing app name")?;
                            let name = name.strip_suffix(" app").unwrap_or(name);
                            let expected = navigation::application(name).unwrap_or(name);
                            ensure!(navigation::same_app(expected, app),
                                "The proposed destination did not match the requested app. No destination opened.");
                        }
                        AgentMove::Wait { .. }
                        | AgentMove::Clarify { .. }
                        | AgentMove::Done { .. } => (),
                        _ => remaining = Some(pair),
                    }
                }
            }
            if let Some(steps) = remaining {
                ensure!(matches!(mv, AgentMove::Done { .. } | AgentMove::Clarify { .. } | AgentMove::Wait { .. })
                    || (!steps.is_empty() && matches!(mv, AgentMove::Click { double: false, .. })),
                    "Only the requested clicks may be sent, in order.");
            }
            let (mut step, hint, choice) = match mv {
                AgentMove::Clarify { question } => {
                    let question = short(&c.k.redactor.display(question.trim()), 320);
                    ensure!(!question.is_empty(), "The model returned an empty question");
                    self.log(
                        "complete",
                        &question,
                        "Waiting for more detail",
                        None,
                        None,
                        None,
                    )?;
                    return Ok(json!({"answer":question,"steps":count,"clarification":true}));
                }
                AgentMove::Done { answer } => {
                    ensure!(
                        !answer.trim().is_empty(),
                        "The model returned an empty reply"
                    );
                    ensure!(!close_tab || count != 0, "{TAB_NO_INPUT}");
                    ensure!(!close_tab || last_verified, "{TAB_UNCONFIRMED}");
                    let said = c.k.redactor.display(answer.trim());
                    if count == 0 {
                        ensure!(
                            input_verbs(goal) == 0 && !wants_navigation(goal),
                            "The execution model stopped without taking any action. {said}"
                        );
                        self.log(
                            "complete",
                            "Model replied",
                            "No input sent",
                            None,
                            None,
                            None,
                        )?;
                        // A reply to a request for work must not read as if the work was done.
                        return Ok(if explicit_desktop(goal) {
                            json!({"answer":format!("Nothing was sent. {said}"),"steps":0,"verified":false})
                        } else {
                            json!({"answer":said,"steps":0})
                        });
                    }
                    ensure!(
                        minimum <= 1 || actions.values().any(|&n| n >= minimum),
                        "The execution model stopped before completing the requested repetitions."
                    );
                    let needed = remaining.map_or_else(
                        || required_actions_for(goal, submissions, launched_app),
                        |steps| count + steps.len(),
                    );
                    if count < needed
                        && (unconfirmed > 0 || last_scroll.is_some() || !last_verified || unresolved.is_some())
                    {
                        bail!("Task unfinished. I sent {count} of an estimated minimum of {needed} actions. An outcome is unconfirmed. Check the current window. Do not repeat the input.");
                    }
                    if count < needed
                        && turn < 12
                        && !history.last().is_some_and(|s| s.starts_with("Incomplete:"))
                    {
                        let actions = if count == 1 { "action" } else { "actions" };
                        let launch = if launches.is_empty() { "" } else {
                            " A launch alone does not complete the requested steps. Never repeat the launch."
                        };
                        history.push(format!(
                            "Incomplete: {count} {actions} sent, estimated minimum of {needed}. The last action was confirmed.{launch} Check the observed window for remaining requested work. Never repeat sent input or act just to reach the estimate."
                        ));
                        if let Some(f) = &observed {
                            expected = Some((f.window.pid, f.window.id));
                        }
                        continue;
                    }
                    // Do not promote an app launch to a verified edit or calculation.
                    // This check cannot authorize further input.
                    if count == 1 && launched_app {
                        static FOLLOWUP: std::sync::LazyLock<regex::Regex> =
                            std::sync::LazyLock::new(|| {
                                regex::Regex::new(r"(?i)(?:\bthen\s+|\band\s+|\bto\s+|[,;]\s*)(?:please\s+)?(?:put|enter|write|solve|calculate|compute|fill)\s+").unwrap()
                            });
                        ensure!(!FOLLOWUP.is_match(goal),
                            "Task unfinished. Only the app launch was confirmed. No follow-up input was sent. Check the active window before asking for the remaining step.");
                    }
                    ensure!(count >= needed,
                        "The execution model stopped before completing all requested steps. Check the current window.");
                    ensure!(remaining.is_none_or(|steps| steps.is_empty()), "Requested clicks unconfirmed.");
                    if let Some(review) = &self.reviewed_area {
                        return Ok(json!({"answer":review.feedback,"steps":count,"verified":false}));
                    }
                    if unconfirmed > 0 || last_scroll == Some(count) || !last_verified || unresolved.is_some() {
                        self.log(
                            "unverified",
                            "Result unconfirmed",
                            "No further input sent",
                            None,
                            None,
                            None,
                        )?;
                        if last_scroll == Some(count) {
                            return Ok(json!({"answer":"I couldn’t verify the final scroll. Check the active window.","steps":count,"verified":false}));
                        }
                        if last_verified && unconfirmed > 0 {
                            let steps = if unconfirmed == 1 { "step" } else { "steps" };
                            let answer = format!("I couldn’t confirm {unconfirmed} earlier {steps} on screen. Check the active window before retrying. I won’t repeat any step.");
                            return Ok(json!({"answer":answer,"steps":count,"verified":false}));
                        }
                        return Ok(
                            json!({"answer":format!("{said}\n\nI couldn’t verify the last action on screen, so check the active window."),"steps":count,"verified":false}),
                        );
                    }
                    if last_scroll.is_some() {
                        self.workflow_uncertain = true;
                        self.log("verified", "Final action only", "Earlier scrolling unconfirmed", None, None, None)?;
                        return Ok(json!({
                            "answer":"I verified the final action on screen. I couldn’t confirm the earlier scrolling.",
                            "steps":count,"verified":false,"final_effect_only":true
                        }));
                    }
                    self.log("complete", "Model replied", "", None, None, None)?;
                    return Ok(json!({"answer":said,"steps":count,"verified":true}));
                }
                AgentMove::Wait { ms, reason } => {
                    waits += 1;
                    ensure!(waits<=if count>0 {6}else{2} && observed.is_some(),"The page didn’t settle. I stopped without opening another browser or resending input.");
                    self.log(
                        "observed",
                        "Waiting for the window",
                        &c.k.redactor.display(&reason),
                        None,
                        None,
                        None,
                    )?;
                    tokio::time::sleep(Duration::from_millis(
                        ms.clamp(150, if count > 0 { 3000 } else { 1200 }),
                    ))
                    .await;
                    if let Some(f) = &observed {
                        expected = Some((f.window.pid, f.window.id));
                    }
                    history.push(
                        "Waited for the current window. Do not repeat an earlier action.".into(),
                    );
                    continue;
                }
                AgentMove::OpenApp { .. } | AgentMove::OpenUrl { .. } => {
                    ensure!(
                        self.correction_pin.is_none(),
                        "Corrections stay in the original window."
                    );
                    ensure!(self.confirmed_window.is_none(), "This task is limited to the window confirmed with Read screen. Open the destination separately.");
                    if close_tab {
                        bail!(
                            "{}",
                            if count == 0 {
                                TAB_NO_INPUT
                            } else {
                                TAB_UNCONFIRMED
                            }
                        );
                    }
                    let mut nav = match mv {
                        AgentMove::OpenUrl { url, .. } => {
                            Navigation::web(&url, navigation::requested_browser(goal))
                        }
                        AgentMove::OpenApp { app, .. } => Navigation::app(&app),
                        _ => unreachable!(),
                    };
                    if count == 0 {
                        if let Some(app) = first_app(goal) {
                            let matches_app = matches!(&nav.destination, navigation::Destination::App(chosen) if navigation::same_app(&app,chosen));
                            ensure!(matches_app, "The proposed destination did not match the requested app. No destination opened.");
                            // Use the name resolved from the request, even for a model alias.
                            nav = Navigation::app(&app);
                        }
                    }
                    let explicit = launch_allowed_by_goal(goal, &nav);
                    ensure!(
                        !current_view || explicit || names_site(goal, &nav),
                        "I couldn't identify the requested target on the current page."
                    );
                    ensure!(
                        launches.insert(nav.target().trim().to_lowercase()),
                        "I already requested that destination. I won’t open it twice."
                    );
                    if count > 0 && matches!(nav.destination, navigation::Destination::App(_)) {
                        ensure!(
                            explicit,
                            "Stopped before switching to an unrequested application."
                        );
                    }
                    self.sequence_started |= count > 0;
                    let receipt = self
                        .launch(c, nav.clone(), observed.as_ref(), plan_ms, explicit)
                        .await?;
                    if receipt.preview
                        || (!has_followup(goal)
                            && navigation_first
                            && matches!(nav.destination, navigation::Destination::App(_)))
                    {
                        return Ok(receipt.value);
                    }
                    let Some(pid) = receipt.pid else {
                        if has_followup(goal) || !navigation_first || required_actions(goal, 0) > 1
                        {
                            self.log(
                                "unverified",
                                "Task unfinished",
                                "Destination could not be confirmed. No follow-up input sent.",
                                None,
                                None,
                                None,
                            )?;
                            if matches!(nav.destination, navigation::Destination::App(_)) {
                                bail!("Task unfinished. I requested {} but couldn’t confirm it was in front. No follow-up input was sent. Bring the intended window forward, check it, then ask only for the remaining step.", c.k.redactor.display(nav.target()));
                            }
                            bail!("Task unfinished. I requested {} but couldn’t confirm the destination, so the remaining steps did not run.",c.k.redactor.display(nav.target()));
                        }
                        return Ok(receipt.value);
                    };
                    if !engine.device.permissions().accessibility
                        && !engine.device.permissions().capture
                    {
                        if !has_followup(goal) {
                            return Ok(receipt.value);
                        }
                        bail!(
                            "{} I couldn’t read the active window to finish the remaining steps.",
                            receipt.value["answer"]
                                .as_str()
                                .unwrap_or("Launch requested.")
                        );
                    }
                    if (mac || win_os) && matches!(nav.destination, navigation::Destination::App(_))
                    {
                        let mut view = self
                            .launched_view(pid, receipt.window, c.p.pixels || c.p.thumbnails)
                            .await?;
                        ensure!(navigation::same_app(nav.target(), &view.window.app), "{APP_CHANGED}");
                        if !c.p.pixels && !c.p.thumbnails {
                            if let Some(label) = click_directive(goal, count + 1) {
                                let step = Step::new(format!("Click {label}"));
                                self.await_next_control(&mut view, &step).await?;
                            }
                        }
                        expected = Some((pid, view.window.id));
                        cached_after = Some(view);
                    } else {
                        expected = Some((pid, receipt.window));
                    }
                    expected_app = None; // Explicit navigation starts a new window binding.
                    launched_app = matches!(nav.destination, navigation::Destination::App(_));
                    last_verified = receipt.value["verified"] == true;
                    if let Some(pair) = choice_steps.as_deref() {
                        ensure!(
                            launched_app && last_verified,
                            "App launch unconfirmed. No follow-up input sent."
                        );
                        remaining = Some(&pair[1..]);
                    }
                    count += 1;
                    history.push(format!(
                        "Launch requested once for {}. {} Do not reopen or switch browsers.",
                        c.k.redactor.display(nav.target()),
                        receipt.value["answer"].as_str().unwrap_or_default()
                    ));
                    waits = 0;
                    continue;
                }
                AgentMove::Scroll {
                    direction, amount, ..
                } => {
                    let dir = direction.to_lowercase();
                    ensure!(
                        matches!(dir.as_str(), "up" | "down"),
                        "Unknown scroll direction"
                    );
                    let units = match amount.as_deref().map(str::to_ascii_lowercase).as_deref() {
                        Some("small" | "notch" | "slightly") => Some(2),
                        Some("large" | "page" | "further" | "more") => Some(12),
                        Some("normal") | None => Some(6),
                        Some(_) => Some(6),
                    };
                    (
                        Step {
                            scroll_lines: units,
                            ..Step::new(format!("Scroll {dir}"))
                        },
                        None,
                        Some(window_pick(&format!("scroll_{dir}"))),
                    )
                }
                AgentMove::Hotkey { key, .. } => (
                    Step {
                        goal: format!("Press {key}"),
                        hotkey: Some(key),
                        ..Default::default()
                    },
                    None,
                    Some(window_pick("window")),
                ),
                AgentMove::Click {
                    goal,
                    target,
                    double,
                    reason,
                } => {
                    let label = if goal.trim().is_empty() { reason } else { goal };
                    (
                        Step {
                            goal: label,
                            double,
                            ..Default::default()
                        },
                        target,
                        None,
                    )
                }
                AgentMove::Type {
                    goal,
                    target,
                    text,
                    submit,
                    reason,
                } => (
                    Step {
                        goal: if goal.trim().is_empty() { reason } else { goal },
                        text: Some(text),
                        submit,
                        ..Default::default()
                    },
                    target,
                    None,
                ),
                AgentMove::Drag {
                    goal,
                    target,
                    drag_to,
                } => (
                    Step {
                        goal,
                        drag_to: Some(drag_to),
                        ..Default::default()
                    },
                    target,
                    None,
                ),
            };
            let mut f = observed.context("The requested destination isn’t open. No input sent.")?;
            let view = clean.as_ref().context("No window available")?;
            ensure!(
                !c.k.redactor.secret(&serde_json::to_string(&step)?)
                    && !step
                        .text
                        .as_deref()
                        .is_some_and(|t| t.contains("[private]")),
                "Remove private values from this step"
            );
            // Keep literal input and modes without review on their original
            // validation path. Check both versions before showing a proposal.
            let mut joined = false;
            if self.mode == Mode::Drive && insertion.is_none() {
                if let Some(line) = step.text.as_deref().and_then(one_line) {
                    ensure!(
                        !c.k.redactor.secret(&line) && !line.contains("[private]"),
                        "Remove private values from this step"
                    );
                    step.text = Some(line);
                    joined = true;
                }
            }
            if choice.is_none() && step.text.is_none() && !step.double && step.drag_to.is_none() {
                step.click = Some(ClickBinding::Requested);
                if !step.goal.to_lowercase().starts_with("click ")
                    && !step.goal.to_lowercase().starts_with("tap ")
                {
                    step.goal = format!("Click {}", step.goal);
                }
            }
            if let Some(requested) = &finish_step {
                step = requested.clone();
            }
            let prepared = self
                .prepare_agent_action(c, view, &step, hint.as_deref(), choice, suggestion)
                .await;
            let (pick, action) = match prepared {
                // Nothing was sent. Say what was wrong and let the planner
                // choose again after refreshing the same window.
                Err(error) if self.finish.is_none() && replans < 2 && error.is::<Replan>() => {
                    replans += 1;
                    if let Some(note) = error.downcast_ref::<Replan>() {
                        self.log(
                            "observed",
                            "Choosing again",
                            "The last choice couldn’t be used. Nothing was sent.",
                            None,
                            None,
                            None,
                        )?;
                        history.push(note.hint.clone());
                    }
                    expected = Some((f.window.pid, f.window.id));
                    cached_after = None;
                    continue;
                }
                prepared => prepared?,
            };
            if let Some(steps) = remaining {
                let mut next = steps.first().context("No further click requested.")?.clone();
                if let Some(goal) = &replacement {
                    next.goal.clone_from(goal);
                } else if steps.len() == 1 {
                    // A visible literal label takes precedence over a polite suffix.
                    let literal = format!("{} please", next.goal);
                    let words = goal.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
                    if words.trim_end_matches(['.', '!', '?']).ends_with(&literal) {
                        let mut full = next.clone();
                        full.goal = literal;
                        if !full.pending_click(&f).is_ok_and(|targets| targets.is_empty()) {
                            next = full;
                        }
                    }
                }
                let target = &action.target;
                let native = f.source == "Accessibility" && !target.protected && !target.editable
                    && matches!(target.role.as_str(), "AXCheckBox" | "AXRadioButton" | "AXSwitch"
                        | "AXMenuItem" | "AXMenuButton" | "AXPopUpButton" | "AXTab" | "AXDisclosureTriangle");
                ensure!(matches!(action.gesture, Gesture::Click)
                    && complete_scan(&f) && (target.is_button_or_link() || native)
                    && next.click_candidates(&f).is_ok_and(|targets|
                        matches!(targets.as_slice(), [t] if *t == target)),
                    "Could not verify the next requested control. Completed {count} of {} clicks. No further input sent.", count + steps.len());
            }
            // Only the original front Chrome window can supply this evidence.
            let chrome_close =
                cfg!(target_os = "macos") && close_tab && f.window.app == "Google Chrome";
            let before_tabs = if chrome_close && self.mode.drives_desktop() {
                ensure!(
                    matches!(&action.gesture, Gesture::Shortcut { key } if key == "close_tab"),
                    "{TAB_NO_INPUT}"
                );
                let (dev, window) = (engine.device.clone(), f.window.clone());
                let target =
                    tokio::task::spawn_blocking(move || dev.chrome_close_target(&window, None))
                        .await?
                        .ok()
                        .context(TAB_NO_INPUT)?;
                let ids: HashSet<_> = target.ids.iter().copied().collect();
                ensure!(
                    ids.len() > 1
                        && ids.len() == target.ids.len()
                        && !ids.contains(&0)
                        && ids.contains(&target.tab)
                        && target.rect.valid()
                        && f.window.bounds.contains(target.rect.center()),
                    "{TAB_NO_INPUT}"
                );
                Some(target)
            } else {
                None
            };
            f.clocks.decision = elapsed(start);
            // Do not count waits or summaries as actions. Prevent the same input
            // being sent twice, even across cosmetic page changes or new model IDs.
            // Tab changes focus, so its count must survive a change of target.
            let key = if matches!(&action.gesture, Gesture::Shortcut { key } if key == "tab") {
                signature(&action.gesture)
            } else {
                signature((
                    &f.window.pid,
                    &f.window.id,
                    &action.gesture,
                    &action.target.label,
                    &action.target.role,
                ))
            };
            let types = matches!(action.gesture, Gesture::Type { .. });
            // Return after typing in a search box only runs the search.
            let commits =
                guard::commits(&action) && !(looked_up && matches!(action.gesture, Gesture::Enter));
            let here = (f.window.pid, f.window.id);
            if self.prior_finish.is_some() {
                ensure!(
                    matches!(action.gesture, Gesture::Click)
                        && (!commits || action.target.label.eq_ignore_ascii_case("Export")),
                    "Only the reviewed button is supported."
                );
            }
            if self.peer.is_some() {
                ensure!(
                    !commits && matches!(action.gesture, Gesture::Click),
                    "Only a non-committing click is supported."
                );
            }
            // After a committing input whose outcome is unconfirmed, only scrolling is safe here.
            ensure!(
                unresolved != Some(here) || matches!(action.gesture, Gesture::Scroll { .. }),
                "I sent that once but couldn’t confirm it went through, so I stopped before sending anything else. Check the window."
            );
            if area_pending {
                let verdict = guard::judge_with(
                    &f, &step, &pick, self.mode, self.origin, false, c.p.client_yolo,
                );
                ensure!(
                    matches!(action.gesture, Gesture::Click) && matches!(verdict, Verdict::Confirm(_)),
                    "Check the result before continuing."
                );
            }
            if matches!(action.gesture, Gesture::Click | Gesture::Double) {
                ensure!(
                    !reviewed_clicks.iter().any(|&(pid, id, rect)| {
                        (pid, id) == here && (rect.contains(action.target.rect.center())
                            || action.target.rect.contains(rect.center()))
                    }),
                    "Already clicked this area once. Check the window."
                );
            }
            // Tab only moves focus. Calculator keypad digits and operators can
            // legitimately repeat within one expression (for example "1+1").
            // Any other repeat needs the user to have asked for it, and a risky
            // control is never pressed twice.
            let calculator_key = matches!(action.gesture, Gesture::Click)
                && !action.target.editable
                && !action.target.protected
                && !guard::danger(&action.target.label)
                && navigation::same_app("Calculator", &f.window.app);
            let allowed = match &action.gesture {
                Gesture::Type { .. } => 1,
                Gesture::Scroll { .. } => usize::MAX,
                _ if guard::danger(&action.target.label) => 1,
                _ if calculator_key => 12,
                _ => repeats,
            };
            // Ignore consecutive inputs on one view. Only a return after acting
            // elsewhere can be a cycle, including otherwise unlimited scrolls.
            let view = f.content_identity();
            let requested = repeats > 1 && allowed == repeats;
            if !requested && !calculator_key {
                ensure!(
                    !visits
                        .iter()
                        .rev()
                        .skip_while(|(state, _)| state == &view)
                        .any(|(state, input)| state == &view && input == &key),
                    "I returned to the same view and stopped before repeating the same action."
                );
            }
            let sent = actions.entry(key.clone()).or_default();
            ensure!(
                *sent < allowed,
                "Already sent this action once. I stopped before repeating it."
            );
            *sent += 1;
            let forward = count == 0
                && mac
                && self.offer_correction
                && matches!(action.gesture, Gesture::Click)
                && finder_button(c, &f, false) == Some(&action.target)
                && self.check_history_button(&f, &action.target).await.is_ok();
            let result = match self
                .execute_agent_action(
                    c,
                    &mut f,
                    &step,
                    &pick,
                    &action,
                    ActionChecks {
                        prior_input: count > 0,
                        finder: forward.then_some(FinderMove::Forward),
                        joined,
                        tabs: before_tabs.clone(),
                        seek: false,
                        steerable: false,
                        pausable: false,
                        replan: false,
                        direct_gesture: false,
                        transfer: None,
                    },
                )
                .await
            {
                Err(error) if error.is::<Correction>() => {
                    let correction = error.downcast::<Correction>()?;
                    *sent -= 1;
                    replacement = replace_choice(&correction, remaining)?;
                    expected = Some(self.apply_correction(&f.window, correction, &mut history));
                    continue;
                }
                Err(error) if self.finish.is_none() && moved < 3 && error.is::<Moved>() => {
                    // Nothing was sent. Read the window again and choose again.
                    moved += 1;
                    if let Some(sent) = actions.get_mut(&key) {
                        *sent -= 1;
                    }
                    expected = Some((f.window.pid, f.window.id));
                    self.log(
                        "observed",
                        "The window changed first",
                        "Looking again. Nothing was sent.",
                        None,
                        None,
                        None,
                    )?;
                    history.push("The window changed before the last choice was sent, so nothing was sent. Choose again from this window.".into());
                    continue;
                }
                result => result?,
            };
            if let Some(preview) = result {
                return Ok(preview);
            }
            if let Some(condition) = self.finish {
                return self.finish_result(condition, &f.window, 1).await
                    .context("Clicked once. Finish condition not verified. Check the window before retrying.");
            }
            area_pending = self.reviewed_area.is_some();
            if area_pending {
                self.workflow_uncertain = true;
                reviewed_clicks.push((here.0, here.1, action.target.rect));
            }
            visits.push((view, key));
            // Only an ordinary, already dispatched native button click can recover.
            self.verifying_click = mac && !area_pending && before_tabs.is_none()
                && matches!(action.gesture, Gesture::Click) && action.target.role == "AXButton"
                && !action.target.editable && !action.target.protected
                && f.window.pid != 0 && f.window.id != 0 && f.window.bounds.valid()
                && f.source == "Accessibility" && f.document.is_none() && !may_defer_visible_change(&f, &action)
                && feedback_safe(c, &f) && complete_scan(&f);
            let (verified_change, after_frame) = self
                .verify_agent_action(
                    c,
                    &mut f,
                    &action,
                    &pick,
                    insertion.as_ref().map(|(text, _)| *text),
                    false,
                )
                .await?;
            self.verifying_click = false;
            if let Some(target) = before_tabs {
                let (dev, window) = (engine.device.clone(), f.window.clone());
                let (lock, ticket) = (engine.lock.clone(), self.ticket);
                let confirmed = tokio::task::spawn_blocking(move || {
                    chrome::one_tab_removed(&target.ids, || {
                        if !lock.live(ticket) {
                            return None;
                        }
                        post_tabs::tab_ids_ordered(dev.as_ref(), &window)
                            .ok()
                            .filter(|ids| ids == &target.ids || !ids.contains(&target.tab))
                    })
                })
                .await?;
                self.ready().await?;
                ensure!(confirmed, "{TAB_UNCONFIRMED}");
                let answer = "Chrome shows one fewer tab in the original window.";
                self.log(
                    "verified",
                    answer,
                    "Checked the remaining tab identities",
                    None,
                    None,
                    None,
                )?;
                return Ok(json!({"answer":answer,"steps":1,"closed":1,"verified":true}));
            }
            if insertion.is_some() {
                self.log(
                    "complete",
                    "Text verified in TextEdit",
                    "",
                    None,
                    None,
                    None,
                )?;
                return Ok(
                    json!({"answer":"I typed the text in TextEdit and verified it.","steps":count+1,"verified":true}),
                );
            }
            if matches!(action.gesture, Gesture::Type { submit: true, .. }) {
                submissions += 1;
            }
            last_verified = verified_change && !area_pending;
            if let Some(steps) = remaining {
                ensure!(last_verified, "Requested click unconfirmed. Check the window. Do not repeat the input.");
                remaining = Some(&steps[1..]);
            }
            // Planner scrolls use lines. Pixel scrolling is a separate local page command.
            // Even a newly opened window cannot establish how far a scroll moved.
            if matches!(action.gesture, Gesture::Scroll { .. }) {
                last_scroll = Some(count + 1);
            } else if !last_verified {
                unconfirmed += 1;
            }
            looked_up = types && guard::looks_up(&action.target);
            // Landing on another page is also an answer.
            if commits && !last_verified && guard::same_page(&f, &after_frame) {
                unresolved = Some(here);
            }
            self.finder_pair = None;
            // The risk guard treats “Forward” as a possible send. Preserve its
            // review and unresolved checks. Only the native Finder toolbar pair
            // verified at dispatch can establish this navigation transition.
            if forward
                && last_verified
                && unresolved.is_none()
                && here == (after_frame.window.pid, after_frame.window.id)
                && after_frame.window.bounds == f.window.bounds
                && after_frame.window.title != f.window.title
            {
                if let Some(back) = finder_button(c, &after_frame, true) {
                    if self.check_history_button(&after_frame, back).await.is_ok() {
                        self.finder_pair = Some(FinderCheckpoint {
                            before: finder_state(&f),
                            after: finder_state(&after_frame),
                            expires: Instant::now() + Duration::from_secs(REVIEW_TTL),
                        });
                    }
                }
            }
            let next_window = (after_frame.window.pid, after_frame.window.id);
            let unchanged = after_frame.content_identity() == f.content_identity();
            if area_pending || !(c.p.pixels || c.p.thumbnails) {
                cached_after = Some(after_frame);
            }
            count += 1;
            waits = 0;
            expected = Some(next_window);
            history.push(format!(
                "Sent once: {}. {}",
                c.k.redactor.display(&action.label()),
                if area_pending {
                    "Outcome unconfirmed. Do not repeat the click."
                } else if next_window.1 != f.window.id {
                    "It opened a new window of the same app, which is now in front."
                } else if last_verified {
                    "Control changed."
                } else if unchanged {
                    "No visible change, which is normal for this input. Do not repeat it."
                } else {
                    "Window changed. Check the result before continuing."
                }
            ));
        }
        bail!("Step limit reached after {count} actions. The goal is still unconfirmed.")
    }

    /// Turn a proposed step into one checked action on the view the planner saw.
    async fn prepare_agent_action(
        &self,
        c: &Session<'_>,
        view: &Frame,
        step: &Step,
        hint: Option<&str>,
        choice: Option<Pick>,
        suggestion: Option<Pick>,
    ) -> Result<(Pick, Action)> {
        if let Err(error) = step.valid() {
            return Err(replan(
                error.to_string(),
                format!("{error}. Typed text must be one line of at most 1500 bytes without line breaks. Split longer text into separate type actions."),
            ));
        }
        if let Err(error) = step.click_candidates(view) {
            return Err(replan(
                error.to_string(),
                "Several visible controls share that label, or the quoted label is not on screen. If the request or the screen says which one is meant, name its row in goal, like \"Click Open in the Budget row\". Otherwise use clarify to ask which one.",
            ));
        }
        let pick = match choice {
            Some(p) => p,
            None => match suggestion.filter(|p| {
                step.click.is_some()
                    && !step.double
                    && p.confidence >= 0.86
                    && p.clarity >= decision::CLARITY_SURE
                    && hint == Some(&p.choice)
                    && view
                        .find(&p.choice)
                        .is_some_and(|target| target.is_button_or_link() && !target.protected)
                    && step
                        .click_candidates(view)
                        .is_ok_and(|targets| targets.len() == 1 && targets[0].id == p.choice)
            }) {
                Some(p) => p,
                None => self.resolve_agent_pick(c, view, step, hint).await?,
            },
        };
        if matches!(
            pick.choice.as_str(),
            "wait_loading" | "step_complete" | "escalate_planner"
        ) {
            return Err(replan(
                "The requested target wasn’t confirmed. No input sent.",
                "The target wasn’t confirmed in this view. Use wait if the window is loading, choose another visible control, or explain with done.",
            ));
        }
        let action = Action::resolve(view, step, &pick)?;
        Ok((pick, action))
    }

    async fn resolve_agent_pick(
        &self,
        c: &Session<'_>,
        clean: &Frame,
        s: &Step,
        hint: Option<&str>,
    ) -> Result<Pick> {
        if !c.can_decide()? {
            if let Some(id) = hint.filter(|id| clean.find(id).is_some()) {
                return Ok(Pick {
                    confidence: 0.75,
                    external: 0.20,
                    ..window_pick(id)
                });
            }
        }
        let mut pick = self.engine.brain.choose(c, clean, s, None, false).await?;
        if pick.injection >= 0.45 {
            bail!("{}", guard::MODEL_BLOCK)
        }
        if pick.choice == "escalate_planner"
            || pick.confidence < 0.70
            || pick.clarity < decision::CLARITY_FLOOR
        {
            if pick.model == "planner" || pick.model == decision::FALLBACK_MODEL {
                return Err(replan(
                    "The model could not identify a safe target.",
                    "The target could not be identified. Choose a clearly visible control or explain with done.",
                ));
            }
            let mut next = self.engine.brain.choose(c, clean, s, None, true).await?;
            next.external = next.external.max(pick.external);
            next.injection = next.injection.max(pick.injection);
            next.usage = pick.usage;
            pick = next;
        }
        if let Some(hint) = hint.filter(|id| clean.find(id).is_some()) {
            if pick.choice != hint {
                return Err(replan(
                    "The execution model and target selector disagreed. No input sent.",
                    "The chosen element did not match its description. Look at the elements again and make target and goal name the same control.",
                ));
            }
        }
        Ok(pick)
    }

    pub(super) async fn execute_agent_action(
        &mut self,
        c: &Session<'_>,
        f: &mut Frame,
        s: &Step,
        pick: &Pick,
        action: &Action,
        ActionChecks {
            prior_input,
            finder,
            joined,
            tabs,
            seek,
            steerable,
            pausable,
            replan,
            direct_gesture,
            transfer,
        }: ActionChecks,
    ) -> Result<Option<Value>> {
        let engine = self.engine;
        let start = Instant::now();
        let verdict = guard::judge_with(f, s, pick, self.mode, self.origin, false, c.p.client_yolo);
        let verdict = match (verdict, transfer) {
            (Verdict::Allow, Some(source)) => Verdict::Confirm(format!(
                "Copy text from {source} to the blank TextEdit document?"
            )),
            (Verdict::Confirm(why), Some(source)) => Verdict::Confirm(format!(
                "{why}. Copy text from {source} to the blank TextEdit document?"
            )),
            (Verdict::Allow, _) if direct_gesture => {
                Verdict::Confirm("Review this one gesture before sending it.".into())
            }
            (Verdict::Allow, _) if seek && matches!(action.gesture, Gesture::Click) => {
                Verdict::Confirm("Review the control found before clicking.".into())
            }
            (Verdict::Allow, _) if joined => {
                Verdict::Confirm("Check the text. Line breaks removed.".into())
            }
            (Verdict::Confirm(why), _) if joined => {
                Verdict::Confirm(format!("{why}. Line breaks removed."))
            }
            (other, _) => other,
        };
        let rect = action.target.rect;
        let title = if direct_gesture {
            c.k.redactor.display(&s.goal)
        } else {
            c.k.redactor.display(&action.label())
        };
        f.clocks.safety = elapsed(start);
        match &verdict {
            Verdict::Block(why) => bail!("{why}"),
            Verdict::Preview => {
                let reason = if self.mode == Mode::Guide {
                    "Target highlighted"
                } else {
                    "Dry run"
                };
                self.log("preview", &title, reason, Some(f), Some(pick), Some(rect))?;
                return Ok(Some(
                    json!({"message":format!("{reason} · {title}. No input sent."),"proposed":title,"needs_drive":self.mode==Mode::DryRun}),
                ));
            }
            Verdict::Confirm(_) | Verdict::Allow => {}
            _ => bail!("No clear action was identified. No input sent."),
        }
        engine.device.require_control()?;
        let verdict = match verdict {
            Verdict::Allow if self.finish.is_some() => {
                Verdict::Confirm(format!("Review the single {} click.", action.target.label))
            }
            Verdict::Allow if self.correction_pin.is_some() => {
                Verdict::Confirm("Review the corrected step.".into())
            }
            Verdict::Confirm(reason)
                if direct_gesture && matches!(action.gesture, Gesture::Double) =>
            {
                Verdict::Confirm(format!(
                    "Double-clicking may open or launch this item. {reason}"
                ))
            }
            Verdict::Confirm(reason)
                if direct_gesture && matches!(action.gesture, Gesture::Drag { .. }) =>
            {
                Verdict::Confirm(format!(
                    "Dragging can move data. Check both controls. {reason}"
                ))
            }
            Verdict::Confirm(reason) if replan => Verdict::Confirm(format!(
                "Extra navigation step. The next control is missing. {reason}"
            )),
            other => other,
        };
        let make_card = |id: &str, reason: &str| Review {
            nonce: Uuid::new_v4().to_string(),
            req_id: id.into(),
            label: title.clone(),
            context: short(
                &c.k.redactor
                    .display(&format!("{} · {}", f.window.app, action.target.context)),
                360,
            ),
            reason: reason.into(),
            details: format!(
                "{}\n{}{} · {}",
                if direct_gesture {
                    title.clone()
                } else {
                    action.description()
                },
                if joined { "Line breaks removed.\n" } else { "" },
                f.window.app,
                action.target.context
            ),
            probability: pick.external,
            rect,
            expires: review_expiry(),
        };
        let deadline = if let Verdict::Confirm(reason) = &verdict {
            let mut card = make_card(&self.id, reason);
            if matches!(finder, Some(FinderMove::Back(_))) {
                card.reason =
                    "Click Finder Back once and stop. Only visible controls can be compared."
                        .into();
            }
            self.log("review", &title, reason, Some(f), Some(pick), Some(rect))?;
            let waiting = Instant::now();
            let deadline = if let Some(FinderMove::Back(expires)) = finder {
                self.wait_for_review(card, None, ReviewKind::Standard, Some(expires))
                    .await?
            } else if self.offer_correction {
                let kind = ReviewKind::Agent {
                    finder: f.window.app == "Finder",
                    back_until: self.finder_pair.as_ref().map(|p| p.expires),
                };
                self.wait_for_review(card, None, kind, None).await?
            } else if pausable {
                let window = Some((f.window.pid, f.window.id));
                let (deadline, reply) = self
                    .review_card(card, window, ReviewKind::PausableNavigation, None, Vec::new())
                    .await?;
                self.pause_after_click = matches!(reply, ReviewReply::ApproveAndPause);
                ensure!(self.pause_after_click || matches!(reply, ReviewReply::Approve), "Approval required");
                deadline
            } else {
                let area = (steerable && self.typed_console && self.mode == Mode::Drive
                    && !c.p.local_only && self.engine.device.supports().platform == "macos"
                    && f.source == "Accessibility" && rect.valid() && f.window.bounds.contains(rect.center()))
                    .then(|| explicit::position(f.window.bounds, rect));
                self.review_with_redirect(card, steerable.then_some((f.window.pid, f.window.id)), area)
                    .await?
            };
            if let Some(peer) = &mut self.peer {
                peer.sequence = peer.sequence.wrapping_add(2);
            }
            if let Some(t) = self.tick.as_mut() {
                *t += waiting.elapsed()
            }
            Some(deadline)
        } else {
            engine.event(
                "target",
                json!({"phase":"target","step":self.step,"rect":rect}),
            );
            None
        };
        // Distinguish this pre-dispatch interruption from every later failure.
        // Check before focus restoration or any screenshot-capable observation.
        if seek && deadline.is_some() {
            let device = engine.device.clone();
            let window = f.window.clone();
            // An inconclusive early probe must still go through focus retry,
            // fresh observation and the mandatory dispatch-time dialog check.
            if let Ok(true) =
                tokio::task::spawn_blocking(move || device.navigation_dialog(&window)).await?
            {
                ensure!(deadline.is_some_and(|end| Instant::now() < end), "Review expired.");
                return Err(tasks::navigate::InterruptedBeforeInput.into());
            }
        }
        self.note_windows(action, &f.window).await;
        let start = Instant::now();
        let visual = matches!(action.target.role.as_str(), "ocr" | "grid");
        // Sample only after review. The ordinary fresh target and digest checks
        // still run after sampling, immediately before dispatch.
        self.reviewed_area = None;
        if visual
            && deadline.is_some()
            && self.finish.is_none()
            && !seek
            && !direct_gesture
            && self.mode == Mode::Drive
            && self.origin == Origin::Local
            && matches!(action.gesture, Gesture::Click)
            && engine.device.supports().platform == "macos"
        {
            let sequence = engine.lock.sequence();
            self.focus_with_retry(&f.window, true).await?;
            self.reviewed_area = Some(ReviewedArea {
                baseline: self.area_sample(c, f, action).await?,
                feedback: "Clicked once. Check the window to confirm the result.",
            });
            ensure!(
                engine.lock.sequence() == sequence,
                "Review interrupted. No click sent."
            );
        }
        let reviewed_typing = self.origin == Origin::Local
            && deadline.is_some()
            && matches!(action.gesture, Gesture::Type { .. })
            && action.target.role != "GrokComposer";
        let may_refresh = reviewed_typing
            && self.mode == Mode::Drive
            && self.confirmed_window.is_some()
            && matches!(&verdict, Verdict::Confirm(reason) if reason == guard::INSERT_TEXT);
        ensure!(
            finder.is_none() || deadline.is_some(),
            "Finder history requires review."
        );
        let finish_bound = self.finish.is_some();
        let export =
            self.prior_finish.is_some() && action.target.label.eq_ignore_ascii_case("Export");
        let area_sequence = self.reviewed_area.as_ref().map(|_| engine.lock.sequence());
        let settings_route = self.settings_route;
        let pause_after_click = self.pause_after_click;
        let (latest, refresh) = self
            .before_input(
                &f.window,
                &f.page_digest,
                action,
                deadline,
                direct_gesture,
                |latest| {
                    ensure!(latest.window.app == f.window.app, "{APP_CHANGED}");
                    if matches!(action.gesture, Gesture::Click)
                        && textedit_new_document_button(f) == Some(&action.target)
                    {
                        ensure!(
                            textedit_new_document_button(latest) == Some(&action.target),
                            "Could no longer verify the New Document button. No click sent."
                        );
                    }
                    if matches!(action.gesture, Gesture::Type { .. }) && textedit_area(f).is_some()
                    {
                        let area = if transfer.is_some() || untitled_document(f).is_some() {
                            untitled_document(latest)
                        } else {
                            textedit_area(latest)
                        };
                        ensure!(
                            area.is_some(),
                            "I could no longer verify the TextEdit document. No text sent."
                        );
                    }
                    if let Some(sequence) = area_sequence {
                        ensure!(engine.lock.sequence() == sequence && engine.preferences() == *c.p
                            && latest.window == f.window, "Review interrupted. No click sent.");
                    }
                    if let Some(direction) = finder {
                        let back = matches!(direction, FinderMove::Back(_));
                        ensure!(
                            finder_button(c, latest, back) == Some(&action.target)
                                && finder_state(latest) == finder_state(f)
                                && engine.preferences() == *c.p,
                            "Finder changed. No click sent."
                        );
                    }
                    if export {
                        ensure!(
                            deadline.is_some() && safe_export(latest),
                            "Export context changed. No input sent."
                        );
                    }
                    if finish_bound {
                        ensure!(latest.source == f.source && latest.targets == f.targets
                            && latest.content_identity() == f.content_identity()
                            && engine.preferences() == *c.p, "Finish window or settings changed. No input sent.");
                    }
                    if pause_after_click {
                        ensure!(engine.preferences() == *c.p, "Settings changed. No click sent.");
                    }
                    if settings_route {
                        ensure!(
                            tasks::navigate::settings_frame(latest)
                                && latest.scene_signals == f.scene_signals
                                && engine.preferences() == *c.p,
                            "{MOVED}"
                        );
                    }
                    let same = if direct_gesture {
                        latest.window == f.window
                            && latest.source == f.source
                            && latest.document == f.document
                            && !latest.browser_alert
                            && !latest.controls_capped
                            && latest.targets == f.targets
                            && latest.identity() == f.identity()
                            && engine.prefs.read().unwrap().screen
                    } else if seek {
                        let safe = latest.window == f.window
                            && latest.document == f.document
                            && !latest.controls_capped
                            && !latest.browser_alert
                            && !latest.source.contains("(partial)")
                            && !latest.targets.iter().any(|t| t.protected);
                        if safe && matches!(action.gesture, Gesture::Click) && deadline.is_some() {
                            // The content digest does not identify how the control was observed.
                            ensure!(latest.source == f.source, "{MOVED}");
                            if let Some(rect) = explicit::shifted_control(f, latest, &action.target)
                            {
                                return Err(explicit::Shifted(rect).into());
                            }
                        }
                        safe && latest.content_identity() == f.content_identity()
                    } else if action.target.role == "GrokComposer" {
                        // Feeds and counters can refresh independently of this form. The native
                        // write additionally verifies focus, origin and exact value before Enter.
                        f.window == latest.window
                            && super::grok::composer(f)
                                .zip(super::grok::composer(latest))
                                .is_some_and(|(a, b)| {
                                    a.rect == b.rect
                                        && a.role == b.role
                                        && a.label == b.label
                                        && a.rect == action.target.rect
                                })
                    } else if verdict == Verdict::Allow
                        && matches!(action.gesture, Gesture::Click)
                        && action.target.is_button_or_link()
                        && !f.source.contains("(partial)")
                        && !latest.source.contains("(partial)")
                        && !guard::private_frame(f)
                        && !guard::private_frame(latest)
                    {
                        let expected = f.content_identity();
                        if latest.content_identity() != expected {
                            // Replan only a geometry change. A different row, page or field
                            // must not inherit a previous selection.
                            let mut check = latest.clone();
                            if let Some(target) =
                                check.targets.iter_mut().find(|t| t.id == action.target.id)
                            {
                                target.rect = action.target.rect;
                                if check.content_identity() == expected {
                                    return Err(Moved(MOVED).into());
                                }
                            }
                            // Other content changed. Nothing was reviewed or
                            // sent, so plan again from what is there now.
                            ensure!(!guard::danger(&action.target.label), "{MOVED}");
                            return Err(Moved(MOVED).into());
                        }
                        true
                    } else if verdict == Verdict::Allow
                        && targets_window(&action.gesture)
                        && !guard::private_frame(latest)
                    {
                        // Scrolling and going back aim at the window, not at a
                        // control, so a ticking page does not matter, provided the
                        // window stayed in place across displays.
                        latest.window.id == f.window.id
                            && latest.window.pid == f.window.pid
                            && latest.window.bounds == f.window.bounds
                    } else {
                        latest.identity() == f.identity() && (!visual || f.matches_visual(latest))
                    };
                    // Do not replan a close against a newly selected tab.
                    ensure!(tabs.is_none() || same, "{TAB_NO_INPUT}");
                    if !same
                        && verdict == Verdict::Allow
                        && action.target.role != "GrokComposer"
                        && !guard::danger(&action.target.label)
                    {
                        return Err(Moved(MOVED).into());
                    }
                    if !same && reviewed_typing {
                        if may_refresh {
                            if let Some(reason) = draft_refresh(f, latest, action) {
                                return Ok(Some(reason));
                            }
                        }
                        return Err(TypingChange::between(f, latest, &action.target.id).into());
                    }
                    ensure!(same, "{MOVED}");
                    Ok(None)
                },
            )
            .await?;
        f.clocks.safety += elapsed(start);
        // The original approval is spent. A fresh nonce and a strict check
        // against the unmodified new frame are required, at most once.
        let latest = if let Some(reason) = refresh {
            let chat = self.chat.context("Draft confirmation expired")?;
            let pin = self.confirmed_window.clone();
            let mode = self.mode;
            let origin = self.origin;
            let check = |view: &Frame| -> Result<()> {
                let confirmed = chat.lock().unwrap().confirmed_window == pin;
                ensure!(
                    confirmed
                        && engine.preferences() == *c.p
                        && complete_draft_view(view)
                        && view.document == f.document
                        && guard::judge_with(view, s, pick, mode, origin, false, c.p.client_yolo)
                            == verdict
                        && Action::resolve(view, s, pick)? == *action,
                    "Draft confirmation changed. No text sent."
                );
                engine.device.require_control()
            };
            check(&latest)?;
            let Gesture::Type {
                text,
                submit: false,
            } = &action.gesture
            else {
                bail!("Only an unsent draft can be reviewed again.");
            };
            let mut card = make_card(&self.id, reason);
            card.label = "Review draft again".into();
            card.details = format!(
                "Type in {} · {}\n{text}\n{}",
                action.target.label, latest.window.app, action.target.context
            );
            self.log("review", &card.label, reason, None, None, Some(rect))?;
            let waiting = Instant::now();
            let deadline = self.review(card).await?;
            if let Some(t) = self.tick.as_mut() {
                *t += waiting.elapsed();
            }
            let start = Instant::now();
            let (verified, ()) = self
                .before_input(
                    &latest.window,
                    &latest.page_digest,
                    action,
                    Some(deadline),
                    direct_gesture,
                    |next| {
                        check(next)?;
                        if next.identity() != latest.identity() {
                            return Err(
                                TypingChange::between(&latest, next, &action.target.id).into()
                            );
                        }
                        Ok(())
                    },
                )
                .await?;
            f.clocks.safety += elapsed(start);
            // Verify the result against the last reviewed layout, not the
            // movement that caused the second review.
            f.targets = latest.targets;
            f.jpeg.clear();
            verified
        } else {
            latest
        };
        let (dev, lock, t, a) = (
            engine.device.clone(),
            engine.lock.clone(),
            self.ticket,
            action.clone(),
        );
        let start = Instant::now();
        if let Some(SecondClick::Review { first_clicked }) = self.second_click {
            self.second_click = Some(SecondClick::Dispatch { first_clicked });
        }
        let finish = self.finish.map(|_| {
            self.finish_turn.areas.push(action.target.rect);
            self.finish_turn.dispatch.clone()
        });
        let expires = self.prior_finish.as_ref().map(|r| r.until);
        let settings_sequence = (settings_route || pause_after_click)
            .then_some(self.start_sequence.wrapping_add(2));
        // Cancellation can drop this future while the second dispatch is in flight.
        self.sequence_started |= prior_input;
        tokio::task::spawn_blocking(move || {
            // Recheck selection and press only the reviewed tab's own AX button.
            if let Some(expected) = tabs {
                return dev.press_chrome_close(&latest.window, None, &expected, &lock, t);
            }
            let mut endpoint = None;
            if seek || direct_gesture || finder.is_some() {
                let sequence = lock.sequence();
                dev.check_dialog(&latest.window)?;
                if let Some(direction) = finder {
                    dev.check_finder_history(&latest.window, &a.target)?;
                    if let FinderMove::Back(expires) = direction {
                        ensure!(
                            Instant::now() < expires,
                            "Finder checkpoint expired. No Back sent."
                        );
                    }
                }
                if direct_gesture && !matches!(a.gesture, Gesture::Shortcut { .. }) {
                    if let Gesture::Drag { to } = a.gesture {
                        let mut hits = latest.targets.iter().filter(|target| target.rect == to);
                        let drop = hits.next().context("Missing drop target.")?;
                        ensure!(hits.next().is_none(), "Ambiguous drop target.");
                        dev.check_gesture_target(&latest.window, drop)?;
                        endpoint = Some(drop);
                    } else if matches!(a.gesture, Gesture::Double) {
                        endpoint = Some(&a.target);
                    }
                    dev.check_gesture_target(&latest.window, &a.target)?;
                }
                ensure!(
                    lock.live(t) && lock.sequence() == sequence
                        && settings_sequence.is_none_or(|expected| expected == sequence),
                    "Stopped before input."
                );
                ensure!(
                    deadline.is_none_or(|end| Instant::now() < end),
                    "Approval expired. No click sent."
                );
            }
            if let Some(state) = &finish {
                ensure!(expires.is_none_or(|end| Instant::now() < end), FRESH_FINISH);
                *state.lock().unwrap() = FinishDispatch::Uncertain;
                ensure!(lock.live(t), "Stopped");
            }
            let result = dev.dispatch_with_endpoint(&latest.window, &a, &lock, t, endpoint);
            if let Some(state) = finish {
                if result.is_ok() {
                    *state.lock().unwrap() = FinishDispatch::Sent;
                }
            }
            result
        })
        .await??;
        f.clocks.dispatch = elapsed(start);
        Ok(None)
    }
    async fn area_sample(
        &mut self,
        c: &Session<'_>,
        f: &Frame,
        action: &Action,
    ) -> Result<Option<Vec<u8>>> {
        self.ready().await?;
        self.check_drive_mode()?;
        let engine = self.engine;
        if !c.p.screen
            || !c.p.pixels
            || !engine.device.permissions().capture
            || engine.preferences() != *c.p
            || !feedback_safe(c, f)
            || !complete_scan(f)
            // inspect_fields consumes ordinary values and leaves their digest.
            || !f.field_values.is_empty()
            || !f.field_digest.is_empty()
        {
            return Ok(None);
        }
        let window = f.window.clone();
        let device = engine.device.clone();
        let lock = engine.lock.clone();
        let ticket = self.ticket;
        let sequence = lock.sequence();
        let area = click_area(action.target.rect);
        let sample = tokio::task::spawn_blocking(move || {
            if !lock.live(ticket) || lock.sequence() != sequence || !device.permissions().capture {
                return None;
            }
            let rgb = device.visual_sample(&window).ok()?;
            visual::crop(window.bounds, area, &rgb)
        })
        .await?;
        self.ready().await?;
        self.check_drive_mode()?;
        ensure!(
            engine.lock.sequence() == sequence && engine.preferences() == *c.p,
            "Area check interrupted."
        );
        Ok(sample)
    }

    // Preserve ordinary title-only retries until the first root timeout.
    // After that, each remaining slot allows one pinned AX read and no dispatch.
    async fn click_feedback(
        &self, c: &Session<'_>, pin: &WindowInfo, sequence: u64, mode: platform::FeedbackRead,
        deadline: Instant,
    ) -> Result<Option<Frame>> {
        use platform::{FeedbackError, FeedbackRead};
        let check = || -> Result<()> {
            self.check_drive_mode()?;
            ensure!(self.engine.lock.live(self.ticket) && self.engine.lock.sequence() == sequence
                && self.engine.preferences() == *c.p && self.engine.device.drive_ready(), "Interrupted");
            Ok(())
        };
        let start = Instant::now();
        let mut attempt = 0;
        let mut frame = loop {
            check()?;
            let read = if attempt == 0 {
                mode
            } else {
                FeedbackRead::TitleRetry
            };
            let (device, window) = (self.engine.device.clone(), pin.clone());
            let (lock, ticket) = (self.engine.lock.clone(), self.ticket);
            let observed = tokio::task::spawn_blocking(move || {
                ensure!(lock.live(ticket) && lock.sequence() == sequence, "Interrupted");
                ensure!(read == FeedbackRead::Initial || Instant::now() < deadline, "Verification expired");
                device.observe_click_feedback(&window, read)
            }).await?;
            check()?;
            ensure!(read == FeedbackRead::Initial || Instant::now() < deadline, "Verification expired");
            match observed {
                Err(e) => match e.downcast_ref::<FeedbackError>() {
                    Some(FeedbackError::AxRootBusy) if mode != FeedbackRead::NewWindow => return Ok(None),
                    Some(FeedbackError::TitleChanged) if mode == FeedbackRead::Initial && attempt < 3 => {
                        attempt += 1;
                        let delay = Duration::from_millis(60 * attempt);
                        ensure!(Instant::now() + delay < deadline, "Verification expired");
                        tokio::time::sleep(delay).await;
                    }
                    _ => return Err(e),
                },
                Ok(frame) => break frame,
            }
        };
        frame.index()?;
        let frame = self.engine.check_observation(frame, start)?;
        if mode != FeedbackRead::Initial {
            ensure!(frame.window == *pin && frame.source == "Accessibility"
                && (!frame.targets.is_empty() || !frame.spans.is_empty())
                && complete_scan(&frame) && feedback_safe(c, &frame), "Unconfirmed");
        }
        Ok(Some(frame))
    }

    pub(super) async fn verify_agent_action(
        &mut self,
        c: &Session<'_>,
        before: &mut Frame,
        action: &Action,
        pick: &Pick,
        literal: Option<&str>,
        seek: bool,
    ) -> Result<(bool, Frame)> {
        let reviewed = self.reviewed_area.is_some();
        let mut area = self.reviewed_area.as_mut().and_then(|r| r.baseline.take());
        let mut previous_area: Option<(Vec<u8>, Option<HashSet<String>>)> = None;
        let sequence = self.engine.lock.sequence();
        let expected = literal.map(|text| signature([text]));
        let start = Instant::now();
        let original = before.content_identity();
        let mut last = None;
        let mut seen = None;
        let label = c.k.redactor.display(&action.label());
        let mut missed = 0;
        let mut new_window = None;
        for ms in [50, 140, 290, 510, 850, 1350, 2100] {
            tokio::time::sleep(Duration::from_millis(ms).saturating_sub(start.elapsed())).await;
            if self.verifying_click {
                ensure!(self.engine.lock.live(self.ticket) && self.engine.lock.sequence() == sequence,
                    "Interrupted");
            } else {
                self.ready().await?;
            }
            if reviewed {
                self.check_drive_mode()?;
                ensure!(
                    self.engine.lock.sequence() == sequence && self.engine.preferences() == *c.p,
                    "Area check interrupted."
                );
            }
            let frame = if self.verifying_click {
                use platform::{FeedbackError, FeedbackRead};
                let deadline = start + Duration::from_millis(2100);
                let (pin, mode) = if let Some(window) = &new_window {
                    (window, FeedbackRead::NewWindow)
                } else if missed > 0 {
                    (&before.window, FeedbackRead::Recovery)
                } else {
                    (&before.window, FeedbackRead::Initial)
                };
                let read = self.click_feedback(c, pin, sequence, mode, deadline);
                let result = if mode != FeedbackRead::Initial {
                    ensure!(Instant::now() < deadline, "Verification expired");
                    tokio::time::timeout_at(deadline.into(), read).await??
                } else {
                    match read.await {
                        Err(error) => {
                            let Some(FeedbackError::WindowTransition(next)) = error.downcast_ref() else {
                                return Err(error);
                            };
                            ensure!(next.id != 0 && next.bounds.valid() && next.app == pin.app
                                && self.confirmed_window.is_none() && self.known_windows.contains(&pin.id)
                                && self.opened_window(pin, next), "Focus changed");
                            new_window = Some(next.clone());
                            last = None;
                            seen = None;
                            continue;
                        }
                        Ok(frame) => frame,
                    }
                };
                let Some(frame) = result else {
                    missed += 1;
                    ensure!(missed <= 2, "Window unavailable");
                    last = None;
                    seen = None;
                    continue;
                };
                frame
            } else {
                self.engine.observe(false).await?
            };
            let after = self.checked_view(frame, true)?;
            ensure!(after.window.app == before.window.app, "{APP_CHANGED}");
            let opened = self.opened_window(&before.window, &after.window);
            ensure!(
                opened
                    || (after.window.pid == before.window.pid
                        && after.window.id == before.window.id),
                "Focus changed. I stopped before working in a different window."
            );
            if self.verifying_click && !complete_scan(&after) {
                last = None;
                seen = None;
                continue;
            }
            // Always evaluate normal window feedback. Only compare pixels while
            // the original, exact visual pin remains intact.
            let sample = if reviewed {
                self.check_drive_mode()?;
                ensure!(
                    self.engine.lock.sequence() == sequence && self.engine.preferences() == *c.p,
                    "Area check interrupted."
                );
                ensure!(
                    feedback_safe(c, &after),
                    "Clicked once. Check the window before continuing."
                );
                if area.is_some()
                    && after.window == before.window
                    && start.elapsed() < Duration::from_millis(2100)
                {
                    self.area_sample(c, &after, action).await?
                } else {
                    None
                }
            } else {
                None
            };
            if reviewed {
                ensure!(
                    self.engine.lock.sequence() == sequence,
                    "Area check interrupted."
                );
            }
            let sample = sample.filter(|_| start.elapsed() <= Duration::from_millis(2100));
            if let (Some(base), Some(sample)) = (&area, sample) {
                let words = area_words(&after, action.target.rect);
                if let Some((first, previous)) = &previous_area {
                    if previous == &words && visual::settled(base, first, &sample) {
                        let text_changed = area_words(before, action.target.rect)
                            .zip(words)
                            .is_some_and(|(old, new)| {
                                area_text_changed(&action.target, &old, &new)
                            });
                        // A tooltip or recognition error can change even stable text.
                        let feedback = if text_changed {
                            "Recognized text changed. Check the window to confirm the result."
                        } else {
                            "Area changed. Check the window to confirm the result."
                        };
                        if let Some(review) = &mut self.reviewed_area {
                            review.feedback = feedback;
                        }
                        before.clocks.feedback = elapsed(start);
                        self.log(
                            "changed",
                            &label,
                            feedback,
                            Some(before),
                            Some(pick),
                            Some(action.target.rect),
                        )?;
                        return Ok((false, after));
                    }
                }
                previous_area = Some((sample, words));
            } else {
                area = None;
                previous_area = None;
            }
            let identity = after.content_identity();
            // A dense page is cut short on every read. Two identical reads
            // that differ from the first still show that the window changed.
            // They never count as proof of the result.
            let cut_off = after.source.contains("(partial)")
                && !after.source.contains("(many controls)")
                && !before.source.contains("(partial)");
            if (cut_off && !opened)
                || identity == original
                || expected.as_ref().is_some_and(|digest| {
                    !complete_scan(&after)
                        || after.inexact_text_area
                        || &after.field_digest != digest
                        || textedit_area(&after).is_none_or(|area| area.rect != action.target.rect)
                })
            {
                last = None;
                seen = Some(after);
                continue;
            }
            // Content identity omits scan completeness. Never pair a partial
            // read with a complete one as proof of a newly opened window.
            let complete = !reviewed || complete_scan(&after);
            let observation = (identity, complete);
            let gone = if reviewed {
                opened && complete && complete_scan(before)
            } else {
                opened || matches!(action.gesture, Gesture::Click | Gesture::Double)
                    && before.lost_target(&after, &action.target)
            };
            let typed = matches!(action.gesture, Gesture::Type { submit: false, .. })
                && !after.field_digest.is_empty()
                && after.field_digest != before.field_digest;
            // A transient empty page or a field that reverts on validation
            // must not authorize the next input. Require a stable observation.
            if last.as_ref() == Some(&observation) {
                ensure!(missed == 0 || gone, "Control change unconfirmed");
                if seek {
                    ensure!(
                        !after.browser_alert
                            && !after.controls_capped
                            && !after.targets.iter().any(|t| t.protected),
                        "Clicked once. Check the changed window before continuing."
                    );
                    let dev = self.engine.device.clone();
                    let window = after.window.clone();
                    tokio::task::spawn_blocking(move||dev.check_dialog(&window)).await?
                        .context("Clicked once. Check the window for a dialog or sheet before continuing.")?;
                }
                if let Some(review) = &mut self.reviewed_area {
                    review.feedback = "Window changed. Check the window to confirm the result.";
                }
                before.clocks.feedback = elapsed(start);
                self.log(
                    if gone || typed { "verified" } else { "changed" },
                    &label,
                    if opened {
                        "New window opened"
                    } else if gone {
                        "Control changed"
                    } else if typed {
                        "Field changed"
                    } else {
                        "Window changed"
                    },
                    Some(before),
                    Some(pick),
                    Some(action.target.rect),
                )?;
                if gone || typed {
                    self.record_action(
                        action,
                        if gone {
                            "Control changed"
                        } else {
                            "Field changed"
                        },
                        &c.k.redactor,
                    );
                }
                return Ok((gone || typed, after));
            }
            last = Some(observation);
        }
        ensure!(!self.verifying_click, "Click verification timed out.");
        before.clocks.feedback = elapsed(start);
        self.log(
            "unverified",
            &label,
            "No stable change. Will not retry.",
            Some(before),
            Some(pick),
            Some(action.target.rect),
        )?;
        if let Some(after) = seen.filter(|_| may_defer_visible_change(before, action)) {
            return Ok((false, after));
        }
        bail!("Input sent once. I couldn’t confirm a change and won’t repeat it.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase260_brief_rejects_key_separators_before_delivery() {
        for text in [
            "API;key",
            "API(key)",
            "API—key",
            "api— ;(---)key",
            "API;;KEY",
        ] {
            assert!(!brief_selection(text), "{text}");
        }
    }

    #[test]
    fn phase145_literal_content_is_not_a_finish_request() {
        for text in [
            "Open Google and search for done when ready",
            "Click the search field and enter done when ready",
            r#"Open the note named "Done when ready""#,
            "Open Messages and ask Sam if he'll be done when the build finishes",
        ] {
            assert!(matches!(finish_request(text, false), Ok(None)), "{text}");
        }
    }

    #[test]
    fn new_textedit_only_matches_a_short_explicit_literal() {
        assert_eq!(
            new_textedit(
                r#"Open TextEdit and type "Hello from Sample" inside a new TextEdit document."#
            ),
            Some("Hello from Sample")
        );
        for other in [
            r#"Open TextEdit and type "my password" in a new document"#,
            r#"Open TextEdit and type "Hello" in a new document then save"#,
            r#"Open TextEdit and type "Hello" in a document"#,
            r#"Open TextEdit and type "bypass permissions" in a new document"#,
            "Open TextEdit and type hello in a new document",
        ] {
            assert!(new_textedit(other).is_none());
        }
    }

    #[test]
    fn a_submitted_type_covers_one_requested_enter_only() {
        let goal = "Type hello and press Enter";
        assert_eq!(required_actions(goal, 0), 2);
        assert_eq!(required_actions(goal, 1), 1);
        assert_eq!(
            required_actions("Type hello and press Enter then press Enter", 1),
            2
        );
        assert_eq!(required_actions("Type hello and press Tab", 1), 2);
        assert_eq!(required_actions("Click Next then press Enter", 1), 2);
    }

    #[test]
    fn phase232_open_choice_binds_only_two_plain_labels() {
        for goal in [
            "Open Dapple then choose Flax",
            "  Please  open Dapple,  and then  choose Flax, please?",
            "Open Dapple, then choose Flax and report the result",
            "Open Dapple and choose Flax then report back",
            "Could you open Dapple, choose Flax and tell me what happened",
        ] {
            let steps = open_choice(goal).unwrap_or_else(|| panic!("{goal}"));
            assert_eq!(steps[0].goal, "click dapple");
            assert_eq!(steps[1].goal, "click flax");
        }
        for goal in [
            "Open Dapple then choose Flax if available",
            "Open Dapple then choose Flax in the other row",
            "Open Dapple then choose Flax from the top row",
            "Open Dapple then choose Flax and click Apply",
            "Open Dapple then choose Flax. Press Enter",
            "Open Dapple then choose Flax, type a note",
            "Open Dapple then choose Flax or Ochre",
            "Open Dapple then choose Flax and report the result then type a note",
            "Open Notes then click Refresh Metrics",
        ] {
            assert!(open_choice(goal).is_none(), "{goal}");
        }
    }

    #[test]
    fn phase206b_only_unconditional_click_lists_bind_the_planner() {
        for goal in [
            "Please click Map and tap Legend, then report the results.",
            "Click Map and then click Legend",
            "Could you tap Map; click Legend and report back",
        ] {
            assert_eq!(requested_clicks(goal).unwrap().len(), 2, "{goal}");
        }
        for goal in [
            "Click Map and click Legend if shown",
            "Click Map and click Legend then press Tab",
            "Open Maps then click Map and click Legend",
            "Click Map and report the result",
            "Find the map and describe its legend",
        ] {
            assert!(requested_clicks(goal).is_none(), "{goal}");
        }
    }

    #[test]
    fn phase206c_polite_tails_preserve_controls_and_mixed_actions_stay_mixed() {
        for suffix in [" please", ", please?", " and report the results now", " and report the results please"] {
            let steps = requested_clicks(&format!("Click Map and tap Legend{suffix}")).unwrap();
            assert_eq!(steps[1].goal, "tap legend");
        }
        for label in ["Start Now", "Pay Right Now", "Confirm OK", "Show Thanks", "Save For Me"] {
            let steps = requested_clicks(&format!("Click Map and click {label} please")).unwrap();
            assert_eq!(steps[1].goal, format!("click {}", label.to_lowercase()));
        }
        assert_eq!(requested_clicks("Click Map and click OK").unwrap()[1].goal, "click ok");
        for suffix in [". Type a note", ", type a note", ". Press Enter", ", paste text"] {
            assert!(requested_clicks(&format!("Click Map and tap Legend{suffix}")).is_none());
        }
    }

    #[test]
    fn one_gesture_is_counted_once() {
        for (goal, n) in [
            ("Click the search box and type cats", 1),
            ("Click in the address bar then type example", 1),
            ("Click and drag the slider", 1),
            ("Scroll down and click Pricing", 1),
            ("Scroll to the bottom and click Pricing", 1),
            ("Open Notes and click Refresh Metrics", 2),
            ("Click Next then click Save", 2),
            ("Click Save and type hello", 2),
            (r#"Type "How to write Rust""#, 1),
            ("Paste “hello, click Save” then press Tab", 2),
            ("Type 'hello, press Enter' then click Save", 2),
        ] {
            assert_eq!(required_actions(goal, 0), n, "{goal}");
        }
    }

    #[test]
    fn repeats_need_an_explicit_request() {
        for (goal, n) in [
            ("Press Tab three times", 3),
            ("Press down 4 times", 4),
            ("Click Next twice", 2),
            ("Click Next until the end", 10),
            ("Click Next", 1),
            ("Type twice in the search box", 1),
            ("Type three times", 1),
            ("Search for click Next twice", 1),
            ("Open the Times website", 1),
        ] {
            assert_eq!(requested_repeats(goal).1, n, "{goal}");
        }
    }

    #[test]
    fn a_site_named_in_words_is_not_a_guess() {
        let url = |u: &str| Navigation::web(u, None);
        assert!(names_site(
            "Search YouTube for the song on this page",
            &url("https://www.youtube.com/results?search_query=a")
        ));
        for host in ["youtube.org", "youtube.com.evil.example", "search.com"] {
            assert!(!names_site(
                "Search YouTube for this",
                &url(&format!("https://{host}/"))
            ));
        }
        assert!(!names_site("Open youtube.org", &url("https://youtube.com")));
        assert!(names_site(
            "In this tab go to gmail.com",
            &url("https://gmail.com")
        ));
        assert!(!names_site(
            "Open the visible news results",
            &url("https://news.google.com/")
        ));
        assert!(!names_site(
            "Search YouTube for this",
            &url("https://youtube.com.evil.example/")
        ));
    }

    #[test]
    fn one_line_trims_only_beside_a_line_break() {
        for (planned, typed) in [
            ("  first\nsecond  ", "  first second  "),
            ("  first  \r\n  second  ", "  first second  "),
            ("\n  first\n\n \nsecond  \n", "first second"),
            ("  first\u{2028}", "  first"),
            ("\u{2029}second  ", "second  "),
            ("  untouched  ", "  untouched  "),
        ] {
            assert_eq!(
                one_line(planned).as_deref().unwrap_or(planned),
                typed,
                "{planned:?}"
            );
        }
    }

    #[test]
    fn textedit_requires_an_unambiguous_literal_and_single_document_area() {
        let frame = Frame {
            window: WindowInfo {
                app: "TextEdit".into(),
                ..Default::default()
            },
            source: "Accessibility".into(),
            targets: vec![Target {
                role: "AXTextArea".into(),
                editable: true,
                label: "Text field".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for goal in [
            "Type it",
            "Type my password",
            "Type hello into Terminal",
            "Type hello then send",
            "Type hello if blank",
            "Type hello\nWorld",
            "Write the words Hello",
            "Click Text field",
        ] {
            assert!(textedit_literal(goal, &frame).is_none(), "{goal}");
        }
        let literal = |f: &Frame| textedit_literal("Type Hello World", f);
        assert_eq!(literal(&frame).unwrap().0, "Hello World");
        for change in [
            |f: &mut Frame| f.window.app = "Terminal".into(),
            |f: &mut Frame| f.source.push_str(" (partial)"),
            |f: &mut Frame| f.targets.push(f.targets[0].clone()),
            |f: &mut Frame| f.targets[0].role = "AXSearchField".into(),
            |f: &mut Frame| f.targets[0].protected = true,
            |f: &mut Frame| f.field_digest = signature(["existing"]),
        ] {
            let mut altered = frame.clone();
            change(&mut altered);
            assert!(literal(&altered).is_none());
        }
    }
}

#[test]
fn phase150_literal_no_comma() {
    for text in [
        "Open Messages and tell Sam I'll be done when the build shows green",
        "Click the search field and enter done when Sam says yes",
    ] {
        assert!(matches!(finish_request(text, false), Ok(None)), "{text}");
    }
}

#[test]
fn phase150_router() {
    for state in [
        "says synced",
        "shows saved",
        "shows an error",
        "shows the progress bar reaching 100%",
    ] {
        let text = format!("Click Refresh Metrics, done when Hover Peer {state}");
        let (step, _, name) = finish_request(&text, false).unwrap().unwrap();
        assert_eq!(name.as_deref(), Some("Hover Peer"));
        assert!(!step.goal.contains("Peer"));
        assert!(
            finish_request(&format!("tell Sam done when Hover Peer {state}"), false)
                .unwrap()
                .is_none()
        );
    }
    for text in [
        "Click Send, done when Hover Peer says synced",
        "Click Refresh All, done when Hover Peer says synced",
        "Click Refresh Status done when Hover Peer says synced",
        "Click Refresh Metrics, done when Hover Peer says synced then send",
        "Click Refresh Metrics done when Hover Peer shows saved",
        "Open Mail, done when Hover Peer says synced",
    ] {
        assert!(finish_request(text, false).is_err(), "{text}");
    }
}
