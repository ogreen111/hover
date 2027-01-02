//! Find a destination without activating it. Only reviewed navigation buttons
//! can be pressed, with a fresh observation between steps.
use super::*;
use crate::engine::launch::Handoff;

#[derive(PartialEq)]
enum Verb {
    Navigate,
    Find,
    Take,
    Locate,
    Expect,
    Discover,
    Settings,
}

pub(in crate::engine) struct Route {
    app: Option<&'static str>,
    verb: Verb,
    window_question: bool,
    natural_across: bool,
    pub(super) adaptive: bool,
    recheck: bool,
    destination: String,
    via: Vec<String>,
    region: Option<String>,
    role: Option<String>,
    after_expect: Option<String>,
    click_expected: bool,
    follow_up: Option<(Box<FindProof>, Choice)>,
}

const LIMIT: usize = 5;
const REPLAN_LIMIT: usize = 2;

fn command(label: &str) -> bool {
    label != "open menu"
        && [
            "open ",
            "launch ",
            "click ",
            "type ",
            "find ",
            "take me to ",
            "navigate ",
        ]
        .iter()
        .any(|prefix| label.starts_with(prefix))
}

fn invalid_route_label(label: &str) -> bool {
    label.contains("in this window")
        || label
            .split_whitespace()
            .any(|w| matches!(w, "and" | "then" | "via"))
        || command(label)
}

// A replacement consumes the pending review without granting a click.
// Do not include user text in error messages or debug output.
pub(in crate::engine) struct Redirect(Route);
impl Redirect {
    pub(in crate::engine) fn typed_find(text: &str, redactor: &guard::Redactor) -> Result<Self> {
        const INVALID: &str = "Use one short control name, for example “Actually, find Search instead”.";
        ensure!(text.len() <= 128 && text.is_ascii() && !text.contains(char::is_control), "{INVALID}");
        let lower = text.trim().to_ascii_lowercase();
        let rest = lower.strip_prefix("actually,").context(INVALID)?.trim_start();
        let label = rest.strip_prefix("find ").or_else(|| rest.strip_prefix("look for "))
            .and_then(|s| s.strip_suffix(['.', '!']).unwrap_or(s).strip_suffix(" instead"))
            .context(INVALID)?;
        Self::checked_label(label, text, redactor, INVALID)
    }

    pub(in crate::engine) fn manual_find(text: &str, redactor: &guard::Redactor) -> Result<Self> {
        const INVALID: &str = "Use one short visible control name.";
        ensure!(
            text.len() <= 80 && text.is_ascii() && !text.contains(char::is_control),
            "{INVALID}"
        );
        let mut target =
            Self::checked_label(&text.trim().to_ascii_lowercase(), text, redactor, INVALID)?;
        target.0.verb = Verb::Locate;
        Ok(target)
    }

    fn checked_label(
        label: &str,
        text: &str,
        redactor: &guard::Redactor,
        invalid: &'static str,
    ) -> Result<Self> {
        ensure!(
            label.len() <= 80 && label.split(' ').all(|word| {
                word.starts_with(|c: char| c.is_ascii_alphanumeric())
                    && word.chars().all(|c| c.is_ascii_alphanumeric() || "-'_".contains(c))
            }) && !guard::danger(label) && !guard::injected(label) && !redactor.secret(text),
            "{invalid}"
        );
        let target = Self::parse(label, redactor)?;
        ensure!(
            target.plain_find_label() && target.0.destination == label,
            "{invalid}"
        );
        Ok(target)
    }

    pub(in crate::engine) fn plain_find_label(&self) -> bool {
        let name = &self.0.destination;
        self.0.region.is_none()
            && self.0.role.is_none()
            && !invalid_route_label(name)
            && !guard::danger(name)
            && !name.contains(" or ")
            && !name.contains(" as a ")
            && !name.ends_with(" instead")
            && !name
                .rsplit_once(" in ")
                .is_some_and(|(_, app)| navigation::application(app).is_some())
    }

    pub(in crate::engine) fn parse(text: &str, redactor: &guard::Redactor) -> Result<Self> {
        ensure!(
            text.len() <= 128 && !text.contains(char::is_control) && !redactor.secret(text),
            "Use a short plain control name."
        );
        let Some(Task::Navigate(mut routes)) =
            single(&format!("Navigate in this window to {text}"))
        else {
            bail!("Name one visible control.");
        };
        let route = routes.pop().context("Name one visible control.")?;
        ensure!(
            route.app.is_none() && route.via.is_empty() && !command(&route.destination),
            "Name only the destination."
        );
        Ok(Self(route))
    }
}
impl std::fmt::Debug for Redirect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Redirect")
    }
}
impl std::fmt::Display for Redirect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Navigation target changed.")
    }
}
impl std::error::Error for Redirect {}

// Like a redirect, this exits the action before it can reach dispatch.
#[derive(Clone, Copy, Debug)]
pub(in crate::engine) struct ManualStep(pub(in crate::engine) Instant);

impl ManualStep {
    const EXPIRED: &str = "Manual step timed out. Check the window and repeat the task.";

    pub(in crate::engine) fn check(self) -> Result<()> {
        ensure!(tokio::time::Instant::now() < self.0.into(), Self::EXPIRED);
        Ok(())
    }
}

async fn during_verification<T>(
    step: Option<ManualStep>,
    task: impl std::future::Future<Output = T>,
) -> Result<T> {
    let Some(step) = step else { return Ok(task.await) };
    step.check()?;
    let value = tokio::time::timeout_at(step.0.into(), task).await.context(ManualStep::EXPIRED)?;
    // A ready future can win even when the timer is also ready.
    step.check()?;
    Ok(value)
}

#[derive(Debug)]
pub(in crate::engine) struct ManualResume(
    pub(in crate::engine) ManualStep,
    pub(in crate::engine) Option<Redirect>,
);

impl std::fmt::Display for ManualResume {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Navigation step handed to the user.")
    }
}
impl std::error::Error for ManualResume {}

impl Route {
    pub(in crate::engine) fn after_watch(
        text: &str,
        leg: &str,
        first: &'static str,
    ) -> Option<Self> {
        let Task::Navigate(mut routes) = control_question(text, &format!("show me {leg}"))? else {
            return None;
        };
        let route = routes.pop()?;
        (route.app? != first && !guard::danger(&route.destination) && route.via.is_empty())
            .then_some(route)
    }

    pub(in crate::engine) fn follow_up_app(
        &self,
        redactor: &guard::Redactor,
    ) -> Result<&'static str> {
        ensure!(
            !redactor.secret(&self.destination),
            "Use a plain control label."
        );
        self.app.context("Name a second app.")
    }

    fn voice_locator(&self) -> bool {
        !self.adaptive
            && self.via.is_empty()
            && (self.verb == Verb::Find
                || (self.app.is_none() && self.verb == Verb::Navigate && self.role.is_some()))
    }

    fn allows_voice(&self, mode: Mode) -> bool {
        if self.verb == Verb::Discover {
            return mode == Mode::Drive && self.app.is_none() && self.via.is_empty() && self.adaptive;
        }
        if self.verb == Verb::Expect {
            return mode == Mode::Drive
                && self.app.is_none()
                && !self.adaptive
                && self.via.len() == 1
                && !self.click_expected;
        }
        if self.voice_locator() {
            // The parsed label is literal here, even for controls like “Open File”.
            return mode == Mode::Drive;
        }
        self.app.is_none()
            && !self.adaptive
            && self.verb == Verb::Navigate
            && self.role.is_none()
            && !self.via.is_empty()
    }
}

fn voice_app_pair(routes: &[Route]) -> bool {
    matches!(routes, [first, second] if first.app != second.app)
        && routes.iter().all(|route| {
            route.app.is_some()
                && route.verb == Verb::Find
                && route.voice_locator()
                && matches!(route.role.as_deref(), Some("button" | "link"))
                && !guard::danger(&route.destination)
        })
}

pub(crate) fn is_voice_locator(goal: &str) -> bool {
    bare_choice(goal)
        || matches!(parse(goal), Some(Task::Navigate(routes))
        if matches!(routes.as_slice(), [route] if route.voice_locator()) || voice_app_pair(&routes))
}

// Reserve scoped control questions before a browser can interpret them as searches.
fn control_question(text: &str, core: &str) -> Option<Task> {
    static QUESTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:find the |(?:show me|where is|where['’]s) (?:the )?)(.+?) (button|link|checkbox) in (.+)$",
        )
        .unwrap()
    });
    let normalized = core
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if normalized.starts_with("show me how to ") {
        return None;
    }
    let parts = QUESTION.captures(&normalized)?;
    // Existing regional questions use the spatial path and its stability checks.
    if normalized.starts_with("where is ") && explicit::spatial::parse(core).is_some() {
        return None;
    }
    let invalid = Task::Invalid("Name one button or link in this window or a supported app.");
    let label = &parts[1];
    let role = &parts[2];
    let scope = &parts[3];
    if normalized.starts_with("find the ") {
        // Leave literal labels, explicit paths and site research to their existing routes.
        if role == "checkbox"
            || normalized.contains(" as a ")
            || label.contains(" on this site ")
            || scope.starts_with("this window via ")
        {
            return None;
        }
        let mut target = scope;
        for separator in [" in ", " and ", " then ", " via "] {
            if let Some((head, _)) = target.split_once(separator) {
                target = head;
            }
        }
        let area = target
            .strip_prefix("the ")
            .unwrap_or(target)
            .replace('-', " ");
        if target != "this window"
            && navigation::application(target).is_none()
            && !explicit::REGIONS.iter().flatten().any(|&r| r == area)
        {
            return None;
        }
    }
    if text.contains(char::is_control)
        || role == "checkbox"
        || invalid_route_label(label)
        || label.split_whitespace().any(|word| word == "or")
        || label.contains(" as a ")
        || label.contains(" in the ")
    {
        return Some(invalid);
    }
    // A region alone refers to the current window. Never guess an app.
    let (position, scope) = match scope.split_once(" in ") {
        Some((app, area)) if navigation::application(app).is_some() || app == "this window" => {
            let area = area.strip_prefix("the ").unwrap_or(area).replace('-', " ");
            if !explicit::REGIONS.iter().flatten().any(|&r| r == area) {
                return Some(invalid);
            }
            (format!(" in the {area}"), app)
        }
        Some((area, rest)) if area.starts_with("the ") => (format!(" in {area}"), rest),
        Some(_) => return Some(invalid),
        None => {
            let area = scope
                .strip_prefix("the ")
                .unwrap_or(scope)
                .replace('-', " ");
            if explicit::REGIONS.iter().flatten().any(|&r| r == area) {
                (format!(" in the {area}"), "this window")
            } else {
                (String::new(), scope)
            }
        }
    };
    let prefix = if scope == "this window" {
        String::new()
    } else if let Some(app) = navigation::application(scope) {
        format!("Open {app} and ")
    } else {
        return Some(invalid);
    };
    let Some(Task::Navigate(mut routes)) =
        single(&format!("{prefix}Find {label}{position} in this window"))
    else {
        return Some(invalid);
    };
    routes[0].role = Some(role.to_owned());
    Some(Task::Navigate(routes))
}

// Normalize only role-qualified questions. The ordinary Find parser still
// validates the label and area and owns the launch approval.
fn scope_first(text: &str, core: &str) -> Option<Task> {
    static FIRST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^in ([\p{L}0-9 ]+?),? (?:find|show me|where is|where['’]s) (?:the )?(.+ (?:button|link))\b(.*)$"
    ).unwrap()
    });
    static OWNER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^(?:find|show me|where is|where['’]s) ([\p{L}0-9 ]+?)['’]s (.+ (?:button|link))\b(.*)$"
    ).unwrap()
    });
    let normalized = core
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let parts = FIRST
        .captures(&normalized)
        .or_else(|| OWNER.captures(&normalized))?;
    let (scope, target, area) = (&parts[1], &parts[2], &parts[3]);
    let invalid = Task::Invalid("Name one button or link in this window or a supported app.");
    if scope != "this window" && navigation::application(scope).is_none() {
        return None;
    }
    if (!area.is_empty() && !area.starts_with(" in the ")) || target.contains(" on this site ") {
        return Some(invalid);
    }
    Some(
        control_question(text, &format!("show me the {target} in {scope}{area}"))
            .unwrap_or(invalid),
    )
}

// Preserve ordinary browser and tab commands. Only an explicit window
// scope reserves these starts, including malformed requests and corrections.
fn window_alias(text: &str, core: &str) -> Option<Task> {
    let first = core.split_whitespace().next()?.trim_end_matches(',').to_ascii_lowercase();
    if !matches!(first.as_str(), "go" | "get" | "bring" | "head" | "jump" | "no" | "actually" | "i") {
        return None;
    }
    let request = core.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let correction = ["no,", "actually,", "actually ", "i meant ", "i meant,"]
        .iter().find_map(|prefix| request.strip_prefix(prefix));
    let start = correction.unwrap_or(&request).trim_start();
    let rest = ["go to ", "get me to ", "bring me to ", "head to ", "jump to "]
        .iter().find_map(|prefix| start.strip_prefix(prefix))?;
    let (before, after) = rest.split_once("in this window")?;
    if (!before.is_empty() && !before.ends_with(' ')) || after.starts_with(char::is_alphanumeric) {
        return None;
    }
    let invalid = Task::Invalid("Say Find X in this window, or during a route, Find X instead.");
    if correction.is_some() || before.is_empty() || text.contains(char::is_control)
        || guard::Redactor::default().secret(text) || rest.contains(" or ")
        || rest.split_whitespace().any(|word| word == "instead") {
        return Some(invalid);
    }
    // The existing parser takes a role before the window qualifier.
    let command = match after {
        " as a link" | " as a button" => format!("Take me to {}{after} in this window", before.trim_end()),
        _ => format!("Take me to {rest}"),
    };
    let Some(Task::Navigate(routes)) = single(&command) else { return Some(invalid) };
    let label = &routes[0].destination;
    if invalid_route_label(label) || guard::danger(label) || label.contains(" as a ")
        || routes[0].via.iter().any(|step| invalid_route_label(step) || step.contains(" as a "))
        || label.rsplit_once(" in ").is_some_and(|(_, app)| navigation::application(app).is_some()) {
        return Some(invalid);
    }
    Some(Task::Navigate(routes))
}

fn location_question(text: &str, core: &str) -> Option<Task> {
    let first = core.split_whitespace().next()?.to_ascii_lowercase();
    if !matches!(first.as_str(), "show" | "where" | "i") {
        return None;
    }
    let request = core.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let rest = ["show me where ", "where do i find ", "where would i find ",
        "i can't find ", "i can’t find ", "i cannot find "]
        .iter().find_map(|prefix| request.strip_prefix(prefix))?;
    let (head, tail) = rest.split_once("in this window")?;
    if (!head.is_empty() && !head.ends_with(' ')) || tail.starts_with(char::is_alphanumeric) {
        return None;
    }
    let invalid = Task::Invalid("Ask where one visible control is in this window.");
    let (name, area) = match (head.trim_end().rsplit_once(" in the "), tail) {
        (Some((name, area)), "") => (name, Some(area)),
        (None, "") => (head.trim_end(), None),
        (None, suffix) if suffix.starts_with(" in the ") => (head.trim_end(), suffix.strip_prefix(" in the ")),
        _ => return Some(invalid),
    };
    let name = if request.starts_with("show me where ") {
        let Some(label) = name.strip_suffix(" is") else { return Some(invalid) };
        label
    } else { name };
    let name = name.strip_prefix("the ").unwrap_or(name);
    let (label, role) = match name.rsplit_once(' ') {
        Some((label, role @ ("button" | "link"))) => (label, format!(" as a {role}")),
        _ => (name, String::new()),
    };
    if text.contains(char::is_control) || guard::Redactor::default().secret(text)
        || invalid_route_label(label) || guard::danger(label) || navigation::application(label).is_some()
        || label.contains(" in ") || label.contains(" as a ") || label.ends_with(" checkbox")
        || label.split_whitespace().any(|w| matches!(w, "or" | "instead")) {
        return Some(invalid);
    }
    let mut position = String::new();
    if let Some(area) = area {
        let area = area.replace('-', " ");
        if !explicit::REGIONS.iter().flatten().any(|&r| r == area) {
            return Some(invalid);
        }
        position = format!(" in the {area}");
    }
    let Some(Task::Navigate(mut routes)) = single(&format!("Take me to {label}{role}{position} in this window"))
        else { return Some(invalid) };
    if !routes[0].via.is_empty() { return Some(invalid); }
    routes[0].verb = Verb::Locate;
    Some(Task::Navigate(routes))
}

pub(super) fn parse(text: &str) -> Option<Task> {
    let core = crate::utterance::core(text);
    if let Some(task) = location_question(text, core).or_else(|| window_alias(text, core)) {
        return Some(task);
    }
    if core.split_whitespace().next()?.eq_ignore_ascii_case("help") {
        let normalized = core
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if let Some(rest) = normalized.strip_prefix("help me get to ") {
            let label = rest.strip_suffix(" in this window").unwrap_or(rest);
            let invalid = Task::Invalid("Ask for Notifications or Appearance in this window.");
            if matches!(label, "notifications" | "appearance") {
                if text.contains(char::is_control) || guard::danger(label) {
                    return Some(invalid);
                }
                let Some(Task::Navigate(mut routes)) =
                    single(&format!("Navigate in this window to {label}"))
                else {
                    return Some(invalid);
                };
                routes[0].verb = Verb::Settings;
                return Some(Task::Navigate(routes));
            }
            // Reject compound navigation, including punctuation after a
            // destination. A longer word such as "appearances" is unrelated.
            let first = label.split(|c: char| !c.is_alphanumeric() && c != '_').next();
            if matches!(first, Some("notifications" | "appearance"))
                || rest.contains("in this window")
                || (guard::danger(label)
                    && (!conversational(&normalized) || explicit_desktop(label)))
            {
                return Some(invalid);
            }
        }
        if let Some(rest) = normalized
            .strip_prefix("help me find ")
            .filter(|s| s.contains("in this window"))
        {
            let invalid = Task::Invalid("Try “Help me find Advanced Settings in this window”.");
            let Some(label) = rest.strip_suffix(" in this window") else {
                return Some(invalid);
            };
            if text.contains(char::is_control)
                || invalid_route_label(label)
                || guard::danger(label)
                || label.contains(" or ")
                || label.contains(" as a ")
            {
                return Some(invalid);
            }
            let Some(Task::Navigate(mut routes)) =
                single(&format!("Navigate in this window to {label}"))
            else {
                return Some(invalid);
            };
            if routes[0].destination != label {
                return Some(invalid);
            }
            routes[0].verb = Verb::Discover;
            routes[0].adaptive = true;
            return Some(Task::Navigate(routes));
        }
    }
    if let Some(task) = scope_first(text, core) {
        return Some(task);
    }
    if core
        .split_whitespace()
        .next()?
        .eq_ignore_ascii_case("click")
    {
        let normalized = core
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if normalized.contains(" and expect ") || normalized.ends_with(" and expect") {
            let invalid = Task::Invalid("Try “Click Tools in this window and expect Preferences”.");
            let Some((button, destination)) = normalized
                .strip_prefix("click ")?
                .split_once(" in this window and expect ")
            else {
                return Some(invalid);
            };
            let click_expected = destination.contains(", then click ");
            let next_step = if click_expected {
                let (expected, rest) = destination.split_once(", then click ")?;
                let Some((second, last)) = rest.split_once(" and expect ") else {
                    return Some(invalid);
                };
                if second != expected {
                    return Some(invalid);
                }
                Some((expected, last))
            } else {
                destination.split_once(", then find ")
            };
            let (destination, next) = match next_step {
                Some((expected, next)) => {
                    if next == button
                        || next == expected
                        || next.contains(" in ")
                        || !matches!(single(&format!("Navigate in this window to {next}")),
                            Some(Task::Navigate(ref routes)) if routes.first().is_some_and(|r| r.destination == next))
                    {
                        return Some(invalid);
                    }
                    (expected, Some(next))
                }
                None => (destination, None),
            };
            if text.contains(char::is_control)
                || [button, destination].into_iter().chain(next).any(|name| {
                    invalid_route_label(name)
                        || guard::danger(name)
                        || name.contains(" in the ")
                        || name.contains(" as a ")
                        || name
                            .split_whitespace()
                            .any(|w| matches!(w, "expect" | "or" | "instead"))
                })
            {
                return Some(invalid);
            }
            let Some(Task::Navigate(mut routes)) = single(&format!(
                "Navigate in this window to {destination} via {button}"
            )) else {
                return Some(invalid);
            };
            routes[0].verb = Verb::Expect;
            routes[0].after_expect = next.map(str::to_owned);
            routes[0].click_expected = click_expected;
            return Some(Task::Navigate(routes));
        }
    }
    if core
        .split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("find"))
    {
        let normalized = core
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if normalized.contains(" then find ")
            && (normalized.contains(" button in ") || normalized.contains(" link in "))
        {
            let invalid = Task::Invalid("Name a button or link in each app, like “Find the Search button in Notes, then find the Downloads link in Safari”.");
            if text.contains(char::is_control) {
                return Some(invalid);
            }
            let mut routes: Vec<Route> = Vec::new();
            for leg in normalized
                .strip_prefix("find ")?
                .replace(", then ", " then ")
                .split(" then find ")
            {
                let Some(Task::Navigate(mut parsed)) =
                    control_question(text, &format!("show me {leg}"))
                else {
                    return Some(invalid);
                };
                let route = parsed.pop()?;
                if routes.len() == 4
                    || route.app.is_none()
                    || guard::danger(&route.destination)
                    || routes.iter().any(|r| r.app == route.app)
                {
                    return Some(invalid);
                }
                routes.push(route);
            }
            return Some(Task::Navigate(routes));
        }
        if let Some(task) = natural_across(text, &normalized) {
            return Some(task);
        }
        if normalized.starts_with("find the ") {
            if let Some(question) = control_question(text, &normalized) {
                return Some(question);
            }
        }
    }
    if core.split_whitespace().next().is_some_and(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "show" | "where" | "where's" | "where’s"
        )
    }) {
        let request = core.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        if let Some(task) = natural_across(text, &request).or_else(|| control_question(text, core)) {
            return Some(task);
        }
        if let Some(rest) = ["where is ", "where's ", "where’s ", "where can i find "]
            .iter()
            .find_map(|prefix| request.strip_prefix(prefix))
            .filter(|rest| rest.contains("in this window"))
        {
            let invalid = Task::Invalid("Ask about one control, like “Where is Preferences in this window?”");
            if request.starts_with("where can i find ")
                && (rest.ends_with(" in this window") || rest.contains(" in this window in the "))
            {
                if let Some(question) = control_question(text, &format!("where’s {rest}")) {
                    return Some(question);
                }
            }
            let (label, area) = if let Some(head) = rest.strip_suffix(" in this window") {
                head.rsplit_once(" in the ").map_or((head, None), |(name, area)| (name, Some(area)))
            } else if let Some((name, area)) = rest.split_once(" in this window in the ") {
                (name, Some(area))
            } else {
                return Some(invalid);
            };
            let position = match area {
                Some(area) => {
                    let area = area.replace('-', " ");
                    if label.contains(" in the ") || !explicit::REGIONS.iter().flatten().any(|&r| r == area) {
                        return Some(invalid);
                    }
                    format!(" in the {area}")
                }
                None => String::new(),
            };
            let label = label.strip_prefix("the ").unwrap_or(label);
            if text.contains(char::is_control) || invalid_route_label(label)
                || guard::danger(label)
                || label.rsplit_once(" in ").is_some_and(|(_, app)| navigation::application(app).is_some())
                || label.split_whitespace().any(|w| w == "or")
            {
                return Some(invalid);
            }
            let Some(Task::Navigate(mut routes)) =
                single(&format!("Find {label}{position} in this window"))
            else {
                return Some(invalid);
            };
            routes[0].window_question = true;
            return Some(Task::Navigate(routes));
        }
    }
    if core
        .split_whitespace()
        .next()
        .is_some_and(|w| w.eq_ignore_ascii_case("navigate"))
    {
        let normalized = core
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if let Some(rest) = normalized.strip_prefix("navigate adaptively") {
            let invalid = Task::Invalid("Name a route with at least one button. Try “Navigate adaptively in this window to Preferences via Tools”.");
            if text.contains(char::is_control) {
                return Some(invalid);
            }
            let plan = if let Some(legs) = rest
                .strip_prefix(" across apps: ")
                .or_else(|| rest.strip_prefix(" across apps "))
            {
                across(legs)
            } else if rest.starts_with(" in this window to ") {
                single(&format!("Navigate{rest}"))
            } else {
                None
            };
            let Some(Task::Navigate(mut routes)) = plan else {
                return Some(invalid);
            };
            if routes.iter().all(|r| r.via.is_empty())
                || routes.iter().any(|r| {
                    guard::danger(&r.destination)
                        || std::iter::once(&r.destination)
                            .chain(&r.via)
                            .any(|label| invalid_route_label(label))
                })
            {
                return Some(invalid);
            }
            for route in &mut routes {
                // Every unlisted click shares the request budget, even in an app without a via path.
                route.adaptive = true;
            }
            return Some(Task::Navigate(routes));
        }
        if let Some(rest) = normalized.strip_prefix("navigate across apps") {
            let invalid = Task::Invalid("Name two to four different apps and up to five navigation buttons. Try “Navigate across apps: find Search in Notes then find Downloads in Safari”.");
            if text.contains(char::is_control) || !rest.starts_with([' ', ':']) {
                return Some(invalid);
            }
            if let Some(legs) = rest.strip_prefix(" and recheck:") {
                let Some(Task::Navigate(mut routes)) = across(legs.trim()) else {
                    return Some(invalid);
                };
                for route in &mut routes {
                    if route.role.is_some() || route.app.is_none_or(navigation::is_browser) {
                        return Some(Task::Invalid("Use native apps and plain control names for rechecks."));
                    }
                    route.recheck = true;
                }
                return Some(Task::Navigate(routes));
            }
            return Some(across(rest.strip_prefix(':').unwrap_or(rest).trim()).unwrap_or(invalid));
        }
    }
    single(text)
}

// Recognize the scope before interpreting any labels. Once reserved, malformed
// routes must not become an open-ended request or a browser search.
fn natural_across(text: &str, request: &str) -> Option<Task> {
    static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r", ?(?:and )?| and | or ").unwrap());
    if request.starts_with("show me how to ") {
        return None;
    }
    let body = ["find ", "show me ", "where is ", "where's ", "where’s ", "where can i find "]
        .iter().find_map(|prefix| request.strip_prefix(prefix))?;
    let parts: Vec<_> = SEPARATOR.split(body).collect();
    if parts.len() < 2 { return None; }
    let (first, scope) = parts[0].rsplit_once(" in ")?;
    let both = scope.starts_with("both ");
    let paired = parts[1..].iter().any(|part| part.contains(" in "));
    let target = first.split_once(" in the ").map_or(first, |(name, _)| name);
    let role = target.ends_with(" button") || target.ends_with(" link") || target.ends_with(" checkbox");
    if !paired && !both && !role && !request.starts_with("where") {
        return None;
    }
    // Research may end with a single app (for example, saving a report in
    // Notes). A location in the first clause does not make that an app route.
    let first_app = scope.split_once(" via ").map_or(scope, |(app, _)| app);
    if !both && !role && first_app != "this window" && navigation::application(first_app).is_none() {
        // Reserve an unknown first app only for a fully paired lookup.
        if !parts.iter().all(|part| part.rsplit_once(" in ").is_some_and(|(name, _)|
            name.starts_with("the ") || !name.contains(' '))) {
            return None;
        }
    }
    if !parts.iter().any(|part| {
        let app = part.rsplit_once(" in ").map_or(*part, |(_, app)| app);
        navigation::application(app.strip_prefix("both ").unwrap_or(app)).is_some()
    }) {
        return None;
    }
    let invalid = Task::Invalid("Name two to four different apps and one visible control per app. Try “Find the Print button in both Preview and TextEdit”.");
    if parts.len() > 4 || (both && (paired || parts.len() != 2)) || text.contains(char::is_control)
        || body.split_whitespace().any(|w| matches!(w, "or" | "via" | "then" | "instead"))
    {
        return Some(invalid);
    }
    let mut legs = Vec::new();
    let mut roles = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let (name, app) = if paired {
            let Some(pair) = part.rsplit_once(" in ") else { return Some(invalid) };
            pair
        } else {
            (first, if i == 0 { scope.strip_prefix("both ").unwrap_or(scope) } else { *part })
        };
        let name = if paired && i > 0 && request.starts_with("find ") && name.starts_with("find the ") {
            name.strip_prefix("find ").unwrap_or(name)
        } else {
            name
        };
        let (name, position) = name.split_at(name.find(" in the ").unwrap_or(name.len()));
        // Check the noun phrase before stripping a role. Otherwise “save the
        // link” would turn into a lookup for a link named “save the”.
        let name = match name.strip_prefix("the ") {
            Some(literal) => literal,
            None if matches!(name.split_once(' '), None | Some((_, "button" | "link"))) => name,
            None => return Some(invalid),
        };
        let (label, kind) = match name.rsplit_once(' ') {
            Some((label, role @ ("button" | "link"))) => (label, Some(role.to_owned())),
            _ => (name, None),
        };
        if navigation::application(app).is_none() || label.contains(" in ") || label.contains(" as a ")
            || label.ends_with(" checkbox") || invalid_route_label(label) {
            return Some(invalid);
        }
        legs.push(format!("find {label}{position} in {app}"));
        roles.push(kind);
    }
    let Some(Task::Navigate(mut routes)) = across(&legs.join(" then ")) else { return Some(invalid) };
    for (route, role) in routes.iter_mut().zip(roles) {
        route.role = role;
        route.natural_across = true;
    }
    Some(Task::Navigate(routes))
}

fn across(text: &str) -> Option<Task> {
    let mut routes: Vec<Route> = Vec::new();
    let mut remaining = LIMIT;
    for leg in text
        .strip_prefix("find ")?
        .replace(", then ", " then ")
        .split(" then find ")
    {
        if routes.len() == 4 {
            return None;
        }
        let (goal, via) = leg.split_at(leg.find(" via ").unwrap_or(leg.len()));
        let (label, raw) = goal.rsplit_once(" in ")?;
        let app = navigation::application(raw)?;
        if routes.iter().any(|r| r.app == Some(app)) {
            return None;
        }
        // Share the single-app safety and label checks, including region qualifiers.
        let Task::Navigate(mut parsed) =
            single(&format!("Open {raw} and find {label} in this window{via}"))?
        else {
            return None;
        };
        let route = parsed.pop()?;
        if route.app != Some(app) || guard::danger(&route.destination) {
            return None;
        }
        remaining = remaining.checked_sub(route.via.len())?;
        routes.push(route);
    }
    (routes.len() >= 2).then_some(Task::Navigate(routes))
}

fn single(text: &str) -> Option<Task> {
    let core = crate::utterance::core(text);
    static OPEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?is)^open\s+(.+?)\s+(?:and|then)\s+((?:find|take\s+me\s+to)\b.*)$").unwrap()
    });
    let (app, request) = if let Some(parts) = OPEN.captures(core) {
        let invalid = Task::Invalid("Open one known app and name a destination in this window.");
        let Some(name) = navigation::application(&parts[1]) else {
            // Leave unrelated site searches to the browser router.
            return parts[2]
                .to_lowercase()
                .contains("this window")
                .then_some(invalid);
        };
        let window = WindowInfo {
            app: name.into(),
            ..Default::default()
        };
        if text.contains(char::is_control)
            || guard::sensitive_window(&window)
            || guard::private_window(&window)
            || guard::danger(name)
        {
            return Some(invalid);
        }
        (Some(name), parts.get(2)?.as_str())
    } else {
        (None, core)
    };
    let mut words = request.split_whitespace();
    let (verb, prefix): (Verb, &[&str]) = match words.next()?.to_ascii_lowercase().as_str() {
        "navigate" => (Verb::Navigate, &["in", "this", "window"]),
        "take" => (Verb::Take, &["me", "to"]),
        "find" => (Verb::Find, &[]),
        _ => return None,
    };
    for word in prefix {
        if !words.next()?.eq_ignore_ascii_case(word) {
            return None;
        }
    }
    let invalid = Task::Invalid("Name a destination and up to five navigation buttons. Try “Navigate in this window to Preferences via Tools then Options”.");
    if verb == Verb::Navigate && !words.next().is_some_and(|s| s.eq_ignore_ascii_case("to")) {
        return Some(invalid);
    }
    let rest = words.collect::<Vec<_>>().join(" ").to_lowercase();
    let (destination, via) = match rest.split_once(" via ") {
        Some((end, path)) => (
            end,
            path.split(" then ").map(str::to_owned).collect::<Vec<_>>(),
        ),
        None => (rest.as_str(), vec![]),
    };
    // Unscoped Find and Take me to requests belong to other routes.
    let destination = if verb == Verb::Navigate {
        destination
    } else {
        if destination == "in this window" || destination.ends_with(" in this window via") {
            return Some(invalid);
        }
        let Some(label) = destination.strip_suffix(" in this window") else {
            return app.map(|_| invalid);
        };
        if text.contains(char::is_control) || label.contains(" in this window") {
            return Some(invalid);
        }
        label
    };
    let (destination, region) = match destination.rsplit_once(" in the ") {
        Some((label, area)) if explicit::REGIONS.iter().flatten().any(|&r| area == r) => {
            (label, Some(area.to_owned()))
        }
        Some(_) => return Some(invalid),
        None => (destination, None),
    };
    // A role retry inspects the current window only. It cannot start a path.
    let (destination, role) = match destination.rsplit_once(" as a ") {
        Some((label, role @ ("button" | "link"))) => {
            if app.is_some()
                || !via.is_empty()
                || label.contains(" as a ")
                || label.contains(" in the ")
            {
                return Some(invalid);
            }
            (label, Some(role.to_owned()))
        }
        _ => (destination, None),
    };
    if via.len() > LIMIT
        || std::iter::once(destination)
            .chain(via.iter().map(String::as_str))
            .any(|s| {
                s.is_empty()
                    || s.len() > 80
                    || (app.is_some() && invalid_route_label(s))
                    || s.contains(" then ")
                    || s.contains(" via ")
                    || s.contains(" and ")
                    || !s
                        .chars()
                        .all(|ch| ch.is_alphanumeric() || " '-_".contains(ch))
                    || guard::injected(s)
            })
        || via
            .iter()
            .enumerate()
            .any(|(i, s)| guard::danger(s) || s == destination || via[..i].contains(s))
    {
        return Some(invalid);
    }
    Some(Task::Navigate(vec![Route {
        app,
        verb,
        window_question: false,
        natural_across: false,
        adaptive: false,
        recheck: false,
        destination: destination.into(),
        via,
        region,
        role,
        after_expect: None,
        click_expected: false,
        follow_up: None,
    }]))
}

// One clarification and one explicit correction can only point.
pub(in crate::engine) struct FindChoice {
    route: Route,
    proof: Box<FindProof>,
}

struct FindProof {
    at: Instant,
    stops: tokio::sync::watch::Receiver<()>,
    pin: Pin,
    pair: [(String, String); 2],
    selected: Option<usize>,
}

#[derive(Clone, Copy)]
enum Choice {
    Unclear,
    Other,
    Reference { role: Option<&'static str>, side: Option<&'static str>, exclude: bool },
}

// Only the original bare answers are reserved outside Find. In particular,
// “the other one” can answer a pending browser display question.
fn bare_choice(goal: &str) -> bool {
    let core = crate::utterance::core(goal).to_ascii_lowercase();
    matches!(core.as_str(),
        "the link" | "the button" | "the left" | "left one" | "the left one"
        | "on the left" | "the one on the left" | "the right" | "right one"
        | "the right one" | "on the right" | "the one on the right"
        | "the top" | "top one" | "the top one" | "the one on top"
        | "the bottom" | "bottom one" | "the bottom one" | "the one on the bottom"
    ) || matches!(core.strip_prefix("the ").unwrap_or(&core).split_once(' '),
        Some(("first" | "second", "one" | "button" | "link")))
}

impl crate::engine::Chat {
    pub(crate) fn is_find_answer(&self, goal: &str) -> bool {
        self.find_choice.is_some() && choice(goal).is_some()
    }
}

fn choice(goal: &str) -> Option<Choice> {
    let words = goal.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    let text = crate::utterance::core(&words);
    // The general command wrapper also strips cancellation. Never treat it as assent.
    if words.contains("never mind") || words.contains("nevermind") {
        return None;
    }
    // Do not reserve standalone conversational words like “right”.
    if !text.contains(' ') { return None; }
    let correction = text.strip_prefix("no, ")
        .or_else(|| text.strip_prefix("no. "))
        .or_else(|| text.strip_prefix("no "));
    let text = correction.unwrap_or(text);
    if matches!(text, "the other one" | "the other") {
        return Some(if correction.is_some() { Choice::Other } else { Choice::Unclear });
    }
    let exclude = text.starts_with("not ");
    let text = text.strip_prefix("not ").unwrap_or(text);
    let text = text.strip_prefix("the ").unwrap_or(text);
    if let Some((prefix, _)) = text.split_once(" and ").or_else(|| text.split_once(" or ")) {
        if matches!(prefix.split_whitespace().next(), Some("link" | "button" | "one" | "left" | "right" | "top" | "bottom" | "other")) {
            return Some(Choice::Unclear);
        }
    }
    let tokens = text.split_whitespace().collect::<Vec<_>>();
    let (role, position) = match tokens.as_slice() {
        ["first" | "second", "one" | "link" | "button"] => return Some(Choice::Unclear),
        ["button"] => (Some("button"), None),
        ["link"] => (Some("link"), None),
        [side, "button"] => (Some("button"), Some(*side)),
        [side, "link"] => (Some("link"), Some(*side)),
        [side] | [side, "one"] | ["on", side] | ["on", "the", side] => (None, Some(*side)),
        [kind, "on", side] | [kind, "on", "the", side] => {
            let role = match *kind {
                "one" => None,
                "link" => Some("link"),
                "button" => Some("button"),
                _ => return None,
            };
            (role, Some(*side))
        }
        _ => return None,
    };
    let side = match position {
        None => None,
        Some("left") => Some("left"),
        Some("right") => Some("right"),
        Some("top") => Some("top"),
        Some("bottom") => Some("bottom"),
        _ => return None,
    };
    Some(Choice::Reference { role, side, exclude })
}

const EXPIRED: &str = "Repeat Find in this window with a control type or position.";

pub(in crate::engine) fn resolve_find(
    goal: &str,
    pending: Option<FindChoice>,
) -> Result<Option<Task>> {
    let Some(FindChoice { mut route, proof }) = pending else {
        ensure!(!bare_choice(goal), EXPIRED);
        return Ok(None);
    };
    let Some(pick) = choice(goal) else {
        return Ok(None);
    };
    ensure!(!matches!(pick, Choice::Unclear) && proof.live()
        && matches!(pick, Choice::Other) == proof.selected.is_some(), EXPIRED);
    route.follow_up = Some((proof, pick));
    Ok(Some(Task::Navigate(vec![route])))
}

impl FindProof {
    fn live(&self) -> bool {
        self.at.elapsed() < Duration::from_secs(60) && !self.stops.has_changed().unwrap_or(true)
    }

    fn check_frame(&self, frame: &Frame) -> Result<()> {
        check(frame, &self.pin)?;
        ensure!(self.live() && self.pair.iter().all(|(id, digest)| {
            frame.find(id).is_some_and(|t| signature(t) == *digest)
        }), EXPIRED);
        Ok(())
    }
}

impl Choice {
    fn select(self, pair: [&Target; 2], selected: Option<usize>) -> Option<usize> {
        let Self::Reference { role, side, exclude } = self else {
            return match self {
                Self::Other => selected.map(|i| 1 - i),
                _ => None,
            };
        };
        let matches = |i: usize| {
            let (a, b) = (pair[i].rect, pair[1 - i].rect);
            role.is_none_or(|r| has_role(pair[i], r)) && match side {
                None => true,
                Some("left") => a.x + a.w <= b.x,
                Some("right") => b.x + b.w <= a.x,
                Some("top") => a.y + a.h <= b.y,
                Some("bottom") => b.y + b.h <= a.y,
                _ => false,
            }
        };
        match (matches(0), matches(1)) {
            (true, false) => Some(usize::from(exclude)),
            (false, true) => Some(usize::from(!exclude)),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub(in crate::engine) struct InterruptedBeforeInput;
impl std::fmt::Display for InterruptedBeforeInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("A dialog or sheet interrupted navigation before the reviewed click. Resolve it manually.")
    }
}
impl std::error::Error for InterruptedBeforeInput {}

pub(in crate::engine) const PREVIEW_EXPIRED: &str =
    "Navigation preview unavailable. Start a new route for a fresh review.";
pub(in crate::engine) const PREVIEW: &str = "Preview interrupted navigation";

pub(in crate::engine) fn preview_request(goal: &str) -> bool {
    let lower = goal.to_ascii_lowercase();
    let words: Vec<_> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    words.windows(3).any(|w| {
        matches!(w[0], "preview" | "continue" | "resume")
            && w[1] == "interrupted"
            && w[2] == "navigation"
    })
}

// No action, approval, image, document content or executable route survives.
pub(in crate::engine) struct InterruptedRoute {
    until: Instant,
    sequence: u64,
    settings: String,
    window: WindowInfo,
    identity: String,
    destination: String,
    target: String,
}

fn native_preview_frame(f: &Frame) -> bool {
    f.source == "Accessibility"
        && !navigation::is_browser(&f.window.app)
        && f.document.is_none()
        && f.page_digest.is_empty()
        && f.x_page.url.is_empty()
        && !f.restricted
        && !f.browser_alert
        && !f.controls_capped
        && !guard::private_frame(f)
        && !guard::sensitive_window(&f.window)
        && !guard::danger(&f.all_text())
        && guard::injection_region(f).is_none()
        && !f.targets.iter().any(|t| t.protected || t.editable)
        && !f.scene_signals.iter().any(|t| {
            t.protected
                || guard::danger(&t.label)
                || guard::danger(&t.context)
                || matches!(t.role.as_str(), "AXDialog" | "AXSheet" | "AXMenu")
        })
}

// Only translate the shared native reader's finish-specific diagnostics.
// Leave Stop, dialog, privacy and other safety errors intact.
pub(in crate::engine) fn settings_before_click(error: anyhow::Error) -> anyhow::Error {
    match error.to_string().as_str() {
        "Finish window changed." | "The settings view changed. Navigation stopped." => {
            anyhow::anyhow!("The settings window changed. No click sent.")
        }
        "Finish check stopped." | "Finish check interrupted or stale." => {
            anyhow::anyhow!("Settings navigation interrupted. No click sent.")
        }
        _ => error,
    }
}

pub(in crate::engine) fn settings_frame(f: &Frame) -> bool {
    native_preview_frame(f)
        && f.window.bounds.valid()
        && !loading(f)
        && !f.window.app.trim().is_empty()
        && !matches!(
            f.window.app.trim().to_ascii_lowercase().as_str(),
            "system settings" | "system preferences" | "settings" | "systempreferences"
        )
        && !f
            .targets
            .iter()
            .any(|t| matches!(t.role.as_str(), "AXDialog" | "AXSheet" | "AXMenu"))
}

impl InterruptedRoute {
    fn current(&self, run: &Run<'_>) -> bool {
        let e = run.engine;
        e.lock.live(run.ticket)
            && e.lock.sequence() == self.sequence
            && Instant::now() < self.until
            && *e.mode.lock().unwrap() == Mode::Drive
            && e.device.drive_ready()
            && signature((e.preferences(), e.device.permissions())) == self.settings
    }
}

impl Run<'_> {
    pub(in crate::engine) async fn preview_interrupted(
        &mut self,
        saved: InterruptedRoute,
    ) -> Result<Value> {
        ensure!(saved.current(self), PREVIEW_EXPIRED);
        self.engine.event(
            "request",
            json!({"req_id":self.id,"controlTicket":self.ticket.to_string(),"goal":PREVIEW,"desktop":true,"widget":false}),
        );
        let mut area = None;
        for pass in 0..2 {
            if pass == 1 {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            ensure!(saved.current(self), PREVIEW_EXPIRED);
            let device = self.engine.device.clone();
            let window = saved.window.clone();
            tokio::task::spawn_blocking(move || device.check_dialog(&window)).await??;
            ensure!(saved.current(self), PREVIEW_EXPIRED);
            let f = self.checked_native_read(Some(&saved.window), true).await?;
            ensure!(
                saved.current(self)
                    && native_preview_frame(&f)
                    && signature((f.identity(), &f.scene_signals)) == saved.identity
                    && !f.targets.iter().any(|t| name(t) == saved.destination),
                PREVIEW_EXPIRED
            );
            let mut matches = f.targets.iter().filter(|t| signature(t) == saved.target);
            let target = matches.next().context(PREVIEW_EXPIRED)?;
            ensure!(
                matches.next().is_none() && visible(&f, target) && target.role == "AXButton",
                PREVIEW_EXPIRED
            );
            area = Some(explicit::position(f.window.bounds, target.rect));
        }
        let area = area.context(PREVIEW_EXPIRED)?;
        ensure!(saved.current(self), PREVIEW_EXPIRED);
        Ok(json!({"preview":true,"executed":false,"area":area,
            "answer":format!("The reviewed button is still in the {area}. The destination is not visible yet. No click was sent. Start the route again for a new review.")}))
    }
}

pub(in crate::engine) struct RouteSteer {
    ticket: u64,
    id: String,
    revision: String,
    settings: String,
    sequence: u64,
    window: (u32, u64),
    until: Instant,
    queued: Option<Redirect>,
    applied: bool,
    may_show: bool,
    console_owned: bool,
}

impl RouteSteer {
    fn queue(&mut self, redirect: Redirect, now: Instant) -> Result<()> {
        ensure!(now < self.until, "Target change expired.");
        ensure!(!self.applied && self.queued.is_none(), "A change is already queued.");
        // End intake and give the accepted lookup its own bounded verification time.
        self.until = now + Duration::from_secs(10);
        self.queued = Some(redirect);
        Ok(())
    }

    fn current(&self, e: &Runtime) -> bool {
        e.lock.live(self.ticket)
            && *e.mode.lock().unwrap() == Mode::Drive
            && signature(e.preferences()) == self.settings
            && self.sequence == e.lock.sequence()
            && Instant::now() < self.until
            && e.lock.live(self.ticket)
    }
}

impl Runtime {
    // Native focus resolution can dispatch synchronously to the main thread,
    // which must always be able to stop this run while a probe is in flight.
    fn checked_route<T>(&self, revision: &str, check: impl FnOnce(&mut RouteSteer) -> Result<T>) -> Result<T> {
        let (ticket, window) = {
            let slot = self.route_steer.lock().unwrap();
            let offer = slot.as_ref().context("Route stopped.")?;
            ensure!(offer.revision == revision && offer.current(self), "Target change expired.");
            (offer.ticket, offer.window)
        };
        ensure!(self.device.drive_ready() && self.device.observe_front_window() == Some(window),
            "Click sent. The window changed. No further clicks.");
        let mut slot = self.route_steer.lock().unwrap();
        let offer = slot.as_mut().context("Route stopped.")?;
        ensure!(offer.ticket == ticket && offer.revision == revision && offer.current(self),
            "Target change expired.");
        check(offer)
    }

    pub fn claim_route_console(&self, revision: &str, owned: bool) -> bool {
        self.checked_route(revision, |offer| {
            ensure!(offer.may_show && !offer.applied && offer.queued.is_none(), "Already changed.");
            offer.may_show = false;
            offer.console_owned = owned;
            Ok(())
        }).is_ok()
    }

    pub fn route_console_hidden(&self, revision: &str) {
        let mut slot = self.route_steer.lock().unwrap();
        if let Some(offer) = slot.as_mut().filter(|o| o.revision == revision) {
            offer.console_owned = false;
        }
    }

    pub(in crate::engine) fn close_route(&self, ticket: Option<u64>) {
        let old = {
            let mut slot = self.route_steer.lock().unwrap();
            if !slot.as_ref().is_some_and(|o| ticket.is_none_or(|t| t == o.ticket)) {
                return;
            }
            slot.take().unwrap()
        };
        if old.console_owned {
            self.event("route_hide", json!({"revision":old.revision}));
        }
    }

    pub fn steer_route(
        &self,
        id: &str,
        revision: &str,
        settings: &str,
        goal: &str,
        spoken: bool,
    ) -> Result<Value> {
        let slot = self.route_steer.lock().unwrap();
        let offer = slot.as_ref().context("No target change pending.")?;
        ensure!(
            offer.id == id && offer.revision == revision && offer.settings == settings,
            "This target change expired."
        );
        ensure!(goal.len() <= 128 && !goal.contains(char::is_control), "Use a short control name.");
        let command = goal.trim().to_ascii_lowercase();
        let spoken_stop = spoken
            && matches!(
                command.trim_end_matches(['.', '?', '!']),
                "stop" | "stop watching" | "stop the watch"
            );
        let command = command.strip_suffix(['.', '?', '!']).unwrap_or(&command);
        if spoken_stop || command == "stop" {
            ensure!(self.lock.belongs(offer.ticket), "Route stopped.");
            self.lock.finish(offer.ticket);
            return Ok(json!({"answer":"Route stopped. The approved click was already sent."}));
        }
        drop(slot);
        ensure!(
            !guard::danger(goal) && !guard::injected(goal),
            "Use one safe control name."
        );
        let label = if spoken {
            let command = command
                .strip_prefix("actually, ")
                .or_else(|| command.strip_prefix("actually "))
                .unwrap_or(command);
            command.strip_prefix("change the destination to ")
                .or_else(|| command.strip_prefix("change the target to "))
                .or_else(|| command.strip_prefix("find ")?.strip_suffix(" instead"))
                .or_else(|| command.strip_prefix("look for ")?.strip_suffix(" instead"))
                .context("Say find followed by one control name and instead, or say Stop.")?
        } else {
            goal.trim()
        };
        let redirect = Redirect::parse(label, &self.secrets().redactor)?;
        ensure!(
            redirect.plain_find_label() && redirect.0.destination == label.to_lowercase()
                && !guard::injected(label),
            "Use only one plain control name."
        );
        self.checked_route(revision, |offer| offer.queue(redirect, Instant::now()))?;
        Ok(json!({"queued":true,"answer":"Queued. The approved click was already sent. I'll look for the new target after the window settles. No more clicks."}))
    }
}

impl Run<'_> {
    fn open_route(&self, c: &Session<'_>, pin: &Pin) -> Result<()> {
        let e = self.engine;
        let offer = RouteSteer {
            ticket: self.ticket,
            id: self.id.clone(),
            revision: Uuid::new_v4().to_string(),
            settings: signature(c.p),
            sequence: self.start_sequence.wrapping_add(2),
            window: (pin.window.pid, pin.window.id),
            until: Instant::now() + Duration::from_secs(45),
            queued: None,
            applied: false,
            may_show: false,
            console_owned: false,
        };
        ensure!(e.device.drive_ready() && e.device.observe_front_window() == Some(offer.window),
            "Click sent. The window changed. No further clicks.");
        let payload = json!({"req_id":self.id,"revision":offer.revision,"settings":offer.settings});
        {
            let mut slot = e.route_steer.lock().unwrap();
            ensure!(offer.current(e), "Click sent. Route changed. No further clicks.");
            // The only remaining paths are a visible lookup or exit. Escape still stops.
            e.lock.hands_off(self.ticket);
            *slot = Some(offer);
        }
        e.event("route_steer", payload);
        Ok(())
    }

    async fn wait_for_target(&self, pin: &Pin) -> Result<Redirect> {
        let e = self.engine;
        let revision = {
            let slot = e.route_steer.lock().unwrap();
            slot.as_ref().filter(|o| o.ticket == self.ticket).context("Route stopped.")?.revision.clone()
        };
        let mut first = true;
        loop {
            let (change, owned, settings) = e.checked_route(&revision, |offer| {
                let change = offer.queued.take();
                offer.applied = change.is_some();
                if first && !offer.applied {
                    offer.may_show = true;
                }
                Ok((change, offer.console_owned, offer.settings.clone()))
            })?;
            if let Some(change) = change {
                if owned {
                    e.event("route_hide", json!({"revision":revision}));
                    loop {
                        let hidden = {
                            let slot = e.route_steer.lock().unwrap();
                            let offer = slot.as_ref().context("Route stopped.")?;
                            ensure!(offer.revision == revision && offer.current(e), "Target change expired.");
                            !offer.console_owned
                        };
                        if hidden { break; }
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                }
                e.checked_route(&revision, |_| Ok(()))?;
                return Ok(change);
            }
            if first {
                first = false;
                e.event("route_ready", json!({"req_id":self.id,"revision":revision,"settings":settings}));
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            let dev = e.device.clone();
            let window = pin.window.clone();
            tokio::task::spawn_blocking(move || dev.check_dialog(&window)).await??;
        }
    }
}

struct Pin {
    window: WindowInfo,
    document: Option<Rect>,
    page_digest: String,
    source: String,
    url: String,
}

impl Pin {
    fn after_disclosure(&mut self, label: Option<&str>, after: &Frame) {
        // A reviewed sidebar disclosure can shrink the content pane.
        // The next observation must confirm the same new boundary.
        if matches!(label, Some("show sidebar" | "expand sidebar")) {
            if let Some(rect) = after
                .document
                .filter(|r| r.valid() && self.window.bounds.contains(r.center()))
            {
                self.document = Some(rect);
            }
        }
    }
}

fn check(f: &Frame, pin: &Pin) -> Result<()> {
    ensure!(
        f.window == pin.window
            && f.source == pin.source
            && f.document == pin.document
            && f.x_page.url == pin.url
            && f.page_digest == pin.page_digest
            && pin.window.pid != 0
            && pin.window.id != 0
            && pin.window.bounds.valid()
            && !f.browser_alert
            && !f.controls_capped
            && !f.source.contains("(partial)")
            && !guard::sensitive_window(&pin.window)
            && !guard::private_frame(f)
            && guard::injection_region(f).is_none()
            && !f.targets.iter().any(|t| t.protected),
        "The window changed or cannot be checked safely. Navigation stopped."
    );
    Ok(())
}

// Vision copies each word into spans. Require a separate title-bar label,
// not the word itself or the full-window span carrying the same text.
fn in_title(f: &Frame, t: &Target) -> bool {
    t.role == "ocr"
        && f.spans.iter().any(|s| {
            s.text == f.window.title
                && !s.text.is_empty()
                && s.rect != t.rect
                && s.rect.valid()
                && s.rect.y >= f.window.bounds.y
                && s.rect.y + s.rect.h <= f.window.bounds.y + 32.
                && s.rect.h < f.window.bounds.h
                && s.rect.contains(t.rect.center())
        })
}

// Vision supplements a toolbar while the content below it is loading.
// Only allow the switch if each native button or link is still in place.
fn unchanged_toolbar(before: &Frame, after: &Frame) -> bool {
    let bottom = crate::platform::toolbar_bottom(before);
    !before.restricted
        && before.targets.iter().filter(|t| t.role != "ocr").all(|t| {
            t.is_button_or_link()
                && t.rect.center().1 <= bottom
                && after.targets.iter().any(|next| {
                    next.role == t.role
                        && next.label == t.label
                        && next.rect == t.rect
                        && !next.editable
                })
        })
}

fn loading(f: &Frame) -> bool {
    loading_evidence(f, false)
}

// The settle loop also waits on empty views and lone items named Loading.
// Only an explicit status or standalone progress message can justify a skip.
fn loading_evidence(f: &Frame, explicit_only: bool) -> bool {
    let marker = |text: &str| {
        let text = text.trim().trim_end_matches(['.', '…']);
        text.eq_ignore_ascii_case("loading")
            || text.eq_ignore_ascii_case("please wait")
            || text.split_once(' ').is_some_and(|(label, amount)| {
                label.eq_ignore_ascii_case("loading")
                    && amount.trim_end_matches('%').parse::<u32>().is_ok()
            })
    };
    let standalone = |center| {
        f.window.bounds.contains(center)
            && !f
                .targets
                .iter()
                .any(|item| item.role != "ocr" && item.rect.contains(center))
    };
    // Vision can split the window title into several words. A title and
    // progress text alone are still a wait screen, never click candidates.
    let vision_wait = !explicit_only && f.targets.iter().all(|t| t.role == "ocr")
        && (f.targets.iter().all(|t| marker(&t.label) || in_title(f, t))
            || f.targets
                .iter()
                .flat_map(|t| t.label.split_whitespace())
                .eq(f.window.title.split_whitespace())
            || f.targets
                .iter()
                .filter(|t| !marker(&t.label))
                .flat_map(|t| t.label.split_whitespace())
                .eq(f.window.title.split_whitespace()));
    // In populated windows a file or control can also be named "Loading".
    vision_wait
        || f.targets.iter().any(|t| {
            !t.editable
                && ((!explicit_only && f.targets.len() == 1)
                    || matches!(
                        t.role.as_str(),
                        "AXStaticText" | "AXStatus" | "AXProgressIndicator" | "AXBusyIndicator"
                    ))
                && marker(&t.label)
        })
        || f.scene_signals.iter().any(|signal| {
            matches!(signal.role.as_str(), "AXStatus" | "AXStaticText")
                && marker(&signal.label)
                && signal.rect.valid()
                && standalone(signal.rect.center())
        })
        || f.spans.iter().any(|span| {
            let text = span.text.trim();
            marker(text)
                && (text.ends_with("...") || text.ends_with(['…', '%']))
                && span.rect.valid()
                && standalone(span.rect.center())
        })
}

fn name(t: &Target) -> String {
    match t.label.trim() {
        "⚙" | "⚙️" => "settings".into(),
        "…" | "⋯" => "more".into(),
        "🔍" | "🔎" => "search".into(),
        s => s.to_lowercase(),
    }
}

fn visible(f: &Frame, t: &Target) -> bool {
    screen_map::layout::describe(t, f.window.bounds, f.document).is_some()
}

fn has_role(t: &Target, role: &str) -> bool {
    let native = t.role.to_ascii_lowercase();
    t.is_button_or_link() && native.strip_prefix("ax").unwrap_or(&native) == role
}

// Count every candidate before checking visibility. A clipped or unverified
// duplicate would still make a regional retry ambiguous.
fn match_hint(
    f: &Frame,
    candidates: &[&Target],
    role: Option<&str>,
    region: Option<&str>,
    fresh: bool,
) -> String {
    let mut choices = Vec::new();
    for &area in explicit::REGIONS.iter().flatten() {
        let mut local = candidates
            .iter()
            .filter(|t| explicit::position(f.window.bounds, t.rect) == area);
        if local.next().is_some_and(|t| visible(f, t)) && local.next().is_none() {
            if fresh {
                choices.push(format!("“Where is X in this window in the {area}?”"));
                continue;
            }
            choices.push(match role {
                Some(kind) => format!("“as a {kind} in the {area}”"),
                None => format!("“in the {area}”"),
            });
        }
    }
    if fresh && !choices.is_empty() {
        return format!("Check the intended window. Type a new question like {} Replace X with the visible control name.", choices.join(" or "));
    }
    if !fresh && choices.is_empty() && candidates.len() > 1 {
        for role in ["button", "link"] {
            let mut typed = candidates.iter().filter(|t| has_role(t, role));
            if typed.next().is_some_and(|t| visible(f, t)) && typed.next().is_none() {
                choices.push(match region {
                    Some(area) => format!("“as a {role} in the {area}”"),
                    None => format!("“as a {role}”"),
                });
            }
        }
    }
    if choices.is_empty() {
        return "Bring one match fully into view or try “Number the controls in this window”."
            .into();
    }
    format!("After the control name, use {}.", choices.join(" or "))
}

pub(in crate::engine) const STALE_ROUTE: &str = "That route is no longer available. Start a new route.";

const UNSAFE_STEP: &str = "The next navigation button is ambiguous, repeated or unsafe.";
const NO_STEP: &str = "No clear next step. Specify a visible navigation button using “via”.";

#[derive(Debug, PartialEq)]
pub(in crate::engine) enum Recovery {
    Recheck(&'static str),
    Skip(&'static str),
    Find(String),
    Invalid,
}

// Reserve the same forms even after Stop or expiry. A malformed correction
// must not become a planner request just because the offer was consumed.
pub(in crate::engine) fn recovery_request(goal: &str) -> Option<Recovery> {
    let first = goal.split_whitespace().next()?;
    let first = first.strip_suffix(',').unwrap_or(first);
    if first.eq_ignore_ascii_case("recheck") {
        let normalized = goal.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let rest = normalized.strip_prefix("recheck skipped")?;
        if rest.starts_with(char::is_alphanumeric) { return None; }
        let valid = rest.starts_with(' ') && !goal.contains(char::is_control);
        let name = rest.strip_suffix(['.', '?', '!']).unwrap_or(rest).trim_start();
        let app = if name == "zoom.us" { Some("zoom.us") } else { navigation::application(name) };
        return Some(match app {
            Some(app) if valid => Recovery::Recheck(app),
            _ => Recovery::Invalid,
        });
    }
    if !first.eq_ignore_ascii_case("skip") && !first.eq_ignore_ascii_case("look")
        && !first.eq_ignore_ascii_case("please") {
        return None;
    }
    let normalized = goal.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let core = normalized.strip_suffix(['.', '?', '!']).unwrap_or(&normalized);
    let valid = goal.len() <= 160 && !goal.chars().any(|c| c.is_control() && c != '\t');
    let polite = core.strip_prefix("please ").or_else(|| core.strip_prefix("please, "));
    if matches!(polite, Some("skip" | "skip,")) { return Some(Recovery::Invalid); }
    let correction = polite.unwrap_or(core);
    if let Some(rest) = correction.strip_prefix("skip ").or_else(|| correction.strip_prefix("skip, ")) {
        let name = rest.strip_suffix(" please").or_else(|| rest.strip_suffix(" now")).unwrap_or(rest);
        let application = |s: &str| match s {
            "zoom.us" => Some("zoom.us"),
            _ => navigation::application(s),
        };
        if let Some(app) = application(name) {
            return Some(if valid && (polite.is_none() || name == rest) {
                Recovery::Skip(app)
            } else { Recovery::Invalid });
        }
        // Match only a full supported name before a clause separator.
        for (at, _) in rest.match_indices([' ', ',', ';', ':', '.', '!', '?', '&', '|', '/']).take_while(|(at, _)| *at <= 32) {
            let tail = &rest[at..];
            if (!tail.starts_with(' ') || matches!(tail.split_whitespace().next(),
                Some("and" | "then" | "or" | "instead" | "via" | "also" | "before" | "after" | "please" | "now")))
                && application(&rest[..at]).is_some() {
                return Some(Recovery::Invalid);
            }
        }
    }
    if let Some(rest) = correction.strip_prefix("look for ") {
        if let Some(text) = rest.strip_suffix(" instead") {
            let text = text.strip_suffix(',').unwrap_or(text);
            return Some(if valid { Recovery::Find(text.to_owned()) } else { Recovery::Invalid });
        }
        if rest.split(|c: char| !c.is_alphanumeric()).any(|w| w == "instead")
            && !rest.contains(" instead of ") {
            return Some(Recovery::Invalid);
        }
    }
    None
}

#[derive(Default)]
struct Progress {
    areas: Vec<&'static str>,
    hops: usize,
    replans: usize,
    skipped: Option<&'static str>,
}

const SKIP_ONLY: &str = "Safari was still loading, so only “Skip Safari” could continue this route. No click sent.";
const CHANGING: &str = "The window is still changing or loading. No further clicks.";

enum Stall {
    Missing(String),
    Blocked(String),
    Loading,
}

impl Stall {
    fn find_identity(&self) -> Result<&str> {
        match self {
            Self::Missing(identity) | Self::Blocked(identity) => Ok(identity),
            Self::Loading => bail!(SKIP_ONLY),
        }
    }
}

pub(in crate::engine) enum RecoveryOffer {
    Stalled(StalledRoute),
    Skipped(SkippedLeg),
}

pub(in crate::engine) struct SkippedLeg {
    until: Instant,
    sequence: u64,
    settings: String,
    app: &'static str,
    pin: (u32, u64),
    window: String,
    target: String,
}

pub(in crate::engine) struct StalledRoute {
    target: Option<String>,
    until: Instant,
    sequence: u64,
    settings: String,
    app: &'static str,
    window: WindowInfo,
    stall: Stall,
    progress: Progress,
    remaining: Vec<Route>,
}

pub(in crate::engine) const RESUME: &str = "Resume app route";

pub(in crate::engine) fn resume_request(goal: &str) -> bool {
    static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\bresume[\W_]+(?:the[\W_]+)?app[\W_]+routes?\b").unwrap()
    });
    REQUEST.is_match(goal)
}

#[derive(Default)]
pub(in crate::engine) struct RouteSlot {
    pub(in crate::engine) generation: u64,
    offer: Option<RemainingRoute>,
    pub(in crate::engine) point: Option<Box<crate::engine::explicit::spatial::Point>>,
    pub(in crate::engine) recent_point: bool,
}

impl RouteSlot {
    pub(in crate::engine) fn take(&mut self) -> (u64, Option<RemainingRoute>) {
        self.point = None;
        self.generation = self.generation.wrapping_add(1);
        (self.generation, self.offer.take().filter(|r| Instant::now() < r.until))
    }
}

pub(in crate::engine) struct RemainingRoute {
    until: Instant,
    sequence: u64,
    settings: String,
    window: WindowInfo,
    app: &'static str,
    hops: usize,
    legs: Vec<Route>,
}

pub(in crate::engine) struct LocalRoute {
    pub(in crate::engine) generation: u64,
    settings: String,
    pub(in crate::engine) until: Option<Instant>,
}

impl LocalRoute {
    pub(in crate::engine) fn start(routes: &[Route], generation: u64, p: &Prefs, permissions: Permissions) -> Option<Self> {
        // Only plain, typed native routes with an intermediate step.
        (routes.len() >= 2 && routes.iter().any(|r| !r.via.is_empty())
            && routes.iter().all(|r| r.verb == Verb::Find && !r.recheck && !r.adaptive
                && r.app.is_some_and(|app| !navigation::is_browser(app))
                && r.role.is_none() && r.after_expect.is_none() && !r.click_expected
                && r.follow_up.is_none()))
            .then(|| Self { generation, settings: signature((p, permissions)), until: None })
    }

    pub(in crate::engine) fn current(&self, run: &Run<'_>, sequence: u64) -> bool {
        let e = run.engine;
        self.until.is_none_or(|until| Instant::now() < until)
            && self.generation == e.remaining_route.lock().unwrap().generation
            && e.lock.live(run.ticket) && e.lock.sequence() == sequence
            && *e.mode.lock().unwrap() == Mode::Drive && e.device.drive_ready()
            && signature((e.preferences(), e.device.permissions())) == self.settings
            && std::env::var_os("REFLEXDESK_TARGET_PID").is_none()
    }
}

impl Run<'_> {
    fn offer_route(&self, sequence: u64, app: &'static str, window: WindowInfo, hops: usize, legs: Vec<Route>) -> bool {
        let Some(local) = &self.local_route else { return false };
        if legs.is_empty() || legs.iter().any(|r| !r.via.is_empty())
            || !local.current(self, sequence)
            || self.engine.device.observe_front_window() != Some((window.pid, window.id))
        {
            return false;
        }
        let slot = self.engine.remaining_route.clone();
        let until = Instant::now() + Duration::from_secs(120);
        {
            let mut pending = slot.lock().unwrap();
            if pending.generation != local.generation || !self.engine.lock.live(self.ticket)
                || self.engine.lock.sequence() != sequence {
                return false;
            }
            pending.offer = Some(RemainingRoute {
                until, sequence: sequence.wrapping_add(2), settings: local.settings.clone(),
                app, window, hops, legs,
            });
        }
        tokio::spawn(async move {
            tokio::time::sleep_until(until.into()).await;
            slot.lock().unwrap().offer.take_if(|r| r.until == until);
        });
        true
    }

    pub(in crate::engine) async fn resume_route(
        &mut self, c: &Session<'_>, saved: RemainingRoute, generation: u64,
    ) -> Result<Value> {
        let local = LocalRoute { generation, settings: saved.settings, until: Some(saved.until) };
        ensure!(self.mode == Mode::Drive && c.p.local_only && c.p.screen
            && c.p.vessel == crate::settings::Vessel::Local && local.current(self, saved.sequence)
            && self.engine.device.observe_front_window() == Some((saved.window.pid, saved.window.id)),
            STALE_ROUTE);
        self.local_route = Some(local);
        let source = tokio::time::timeout_at(saved.until.into(),
            self.agent_observation(false, Some((saved.window.pid, saved.window.id))))
            .await.context(STALE_ROUTE)??;
        ensure!(source.window == saved.window && recovery_safe(&source), STALE_ROUTE);
        let handoff = Handoff::Next {
            until: Some(saved.until), find: false, editable: false, app: saved.app,
            pid: saved.window.pid, window: saved.window.id,
        };
        self.resume_source = Some(saved.window);
        let progress = Progress { hops: saved.hops, ..Default::default() };
        let result = tokio::time::timeout_at(saved.until.into(),
            Box::pin(self.visit_apps(c, saved.legs, handoff, false, progress)))
            .await.context(STALE_ROUTE)??;
        self.update_progress("complete", "Remaining destinations located");
        Ok(result)
    }
}

fn recovery_safe(f: &Frame) -> bool {
    f.source == "Accessibility" && !f.restricted
        && !f.browser_alert && !f.controls_capped && !guard::private_frame(f)
        && !guard::sensitive_window(&f.window) && guard::injection_region(f).is_none()
        && !f.targets.iter().any(|t| t.protected)
        && !f.scene_signals.iter().any(|t| t.protected || matches!(t.role.as_str(), "AXSheet" | "AXDialog" | "AXMenu"))
}

fn recovery_identity(f: &Frame) -> Result<String> {
    ensure!(recovery_safe(f) && !loading(f), STALE_ROUTE);
    Ok(signature((f.identity(), &f.scene_signals, &f.document, &f.page_digest)))
}

impl StalledRoute {
    fn current(&self, run: &Run<'_>) -> bool {
        let e = run.engine;
        e.lock.live(run.ticket) && self.sequence == e.lock.sequence() && Instant::now() < self.until
            && *e.mode.lock().unwrap() == Mode::Drive
            && signature((e.preferences(), e.device.permissions())) == self.settings
            && e.device.drive_ready()
            && e.device.observe_front_window() == Some((self.window.pid, self.window.id))
            && self.sequence == e.lock.sequence()
            && Instant::now() < self.until
            && e.lock.live(run.ticket)
    }
}

fn recovered_result(progress: &Progress, total: usize) -> Value {
    let done = progress.areas.len();
    let skipped = progress.skipped.map(|app| format!(" {app} skipped.")).unwrap_or_default();
    json!({"receipt_only":true,"verified":progress.skipped.is_none(),"located":progress.skipped.is_none(),
        "appsCompleted":done,"areas":progress.areas,"skippedApp":progress.skipped,
        "hops":progress.hops,"replans":progress.replans,
        "answer":format!("Located {done} of {total} destinations.{skipped} Locations in order: {}.",progress.areas.join(", "))})
}

impl Run<'_> {
    pub(in crate::engine) async fn resume_stalled(
        &mut self, c: &Session<'_>, offer: RecoveryOffer, goal: &str, request: Recovery,
    ) -> Result<Value> {
        let mut saved = match (offer, &request) {
            (RecoveryOffer::Skipped(leg), Recovery::Recheck(app)) if *app == leg.app =>
                return self.check_skipped(c, leg).await,
            (_, Recovery::Recheck(_)) => bail!("No skipped app to check."),
            (RecoveryOffer::Skipped(_), _) => bail!("No active route to correct."),
            (RecoveryOffer::Stalled(saved), _) => saved,
        };
        let total = saved.progress.areas.len() + 1 + saved.remaining.len();
        self.progress = Some((saved.progress.areas.len(), total));
        ensure!(self.mode == Mode::Drive && c.p.screen && !c.p.local_only && saved.current(self), STALE_ROUTE);
        let target = match request {
            Recovery::Skip(app) if app == saved.app => None,
            Recovery::Find(text) => {
                let identity = saved.stall.find_identity()?;
                let invalid = "The correction did not identify one safe control. No click sent.";
                ensure!(!c.k.redactor.secret(goal) && !guard::injected(goal), invalid);
                let change = Redirect::parse(&text, &c.k.redactor).context(invalid)?;
                ensure!(change.plain_find_label() && change.0.destination == text
                    && !guard::danger(&text) && !guard::injected(&text), invalid);
                Some((change.0.destination, identity))
            }
            Recovery::Invalid => bail!("Correction rejected. Only one supported correction was allowed. No click sent."),
            _ if matches!(saved.stall, Stall::Loading) => bail!(SKIP_ONLY),
            _ => bail!("{} was the stalled app. No click sent.", saved.app),
        };
        self.engine.event("request", json!({"req_id":self.id,"controlTicket":self.ticket.to_string(),"goal":"Continue app navigation","desktop":true,"widget":false}));
        let window = &saved.window;
        let mut found = None;
        for pass in 0..2 {
            if pass == 1 {
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            ensure!(saved.current(self), STALE_ROUTE);
            let dev = self.engine.device.clone();
            let win = window.clone();
            tokio::task::spawn_blocking(move || dev.check_dialog(&win)).await??;
            ensure!(saved.current(self), STALE_ROUTE);
            let identity = match (&target, &saved.stall) {
                (Some((_, identity)), _) => *identity,
                (None, Stall::Blocked(identity)) => identity.as_str(),
                _ => break,
            };
            let f = self.agent_observation(false, Some((window.pid, window.id))).await?;
            ensure!(
                f.window == *window && recovery_identity(&f)? == identity,
                STALE_ROUTE
            );
            let Some((label, _)) = &target else { continue };
            let mut matches = f.targets.iter().filter(|t| name(t) == *label);
            let t = matches.next().context("The new target is not visible. No click sent.")?;
            ensure!(matches.next().is_none() && visible(&f,t) && !t.protected
                && !(t.label == window.title && in_title(&f,t)), "No unique visible target. No click sent.");
            found = Some(t.rect);
        }
        if found.is_some() {
            let dev = self.engine.device.clone();
            let win = window.clone();
            tokio::task::spawn_blocking(move || dev.check_dialog(&win)).await??;
        }
        ensure!(saved.current(self), STALE_ROUTE);
        if let Some(rect) = found {
            let area = explicit::position(window.bounds, rect);
            self.log("point","Destination located",area,None,None,Some(rect))?;
            saved.progress.areas.push(area);
        } else {
            saved.progress.skipped = Some(saved.app);
            self.skipped_app = Some(saved.app);
        }
        let mut result = if saved.remaining.is_empty() {
            let mut receipt = recovered_result(&saved.progress, total);
            if matches!(saved.stall, Stall::Blocked(_)) {
                receipt["originalLocated"] = json!(false);
                if let Some(rect) = found {
                    receipt["answer"] = json!(format!(
                        "Located the replacement control in {} at {}. The original destination was not located. No click sent.",
                        saved.app, explicit::position(window.bounds, rect)
                    ));
                }
            }
            receipt
        } else {
            self.resume_source = Some(window.clone());
            let handoff = Handoff::Next {
                until: None, find: false, editable: false, app: saved.app,
                pid: window.pid, window: window.id,
            };
            Box::pin(self.visit_apps(c, saved.remaining, handoff, false, saved.progress)).await?
        };
        if found.is_none() && self.engine.device.supports().platform == "macos" {
            if let Some(target) = saved.target {
                let mut slot = self.engine.stalled.lock().unwrap();
                if slot.is_some() || result["skippedApp"] != saved.app || result.get("failedApp").is_some() {
                    return Ok(result);
                }
                let sequence = self.engine.lock.sequence();
                ensure!(self.engine.lock.live(self.ticket), "Stopped");
                *slot = Some(RecoveryOffer::Skipped(SkippedLeg {
                    until: Instant::now() + Duration::from_secs(120),
                    sequence: sequence.wrapping_add(2), settings: saved.settings, app: saved.app,
                    pin: (window.pid, window.id), window: signature(window), target,
                }));
                result["answer"] = json!(format!("{} Bring the skipped window forward and type “Recheck skipped {}” within two minutes to check only what is visible now.",
                    result["answer"].as_str().unwrap_or_default(), saved.app));
            }
        }
        Ok(result)
    }

    async fn check_skipped(&mut self, c: &Session<'_>, leg: SkippedLeg) -> Result<Value> {
        let e = self.engine;
        let ticket = self.ticket;
        let current = || {
            e.lock.live(ticket) && e.lock.sequence() == leg.sequence
                && *e.mode.lock().unwrap() == Mode::Drive && e.device.drive_ready()
                && signature((e.preferences(), e.device.permissions())) == leg.settings
                && e.device.observe_front_window() == Some(leg.pin)
                && Instant::now() < leg.until && e.lock.sequence() == leg.sequence && e.lock.live(ticket)
        };
        ensure!(self.mode == Mode::Drive && c.p.screen && !c.p.local_only && current(), STALE_ROUTE);
        e.event("request", json!({"req_id":self.id,"controlTicket":self.ticket.to_string(),"goal":"Check skipped window","desktop":true,"widget":false}));
        let read = async || -> Result<Frame> {
            ensure!(current(), STALE_ROUTE);
            // Standard scans can invoke OCR even with pixels disabled. Monitor is AX-only.
            let dev = e.device.clone();
            let start = Instant::now();
            let mut frame = tokio::task::spawn_blocking(move || dev.observe_monitor(leg.pin)).await??;
            frame.index()?;
            let f = e.check_observation(frame, start)?;
            ensure!(current() && signature(&f.window) == leg.window && recovery_safe(&f), STALE_ROUTE);
            ensure!(!loading(&f) && checkable(&f), CHANGING);
            let dev = e.device.clone();
            let window = f.window.clone();
            tokio::task::spawn_blocking(move || dev.check_dialog(&window)).await??;
            ensure!(current(), STALE_ROUTE);
            Ok(f)
        };
        let first = recovery_identity(&read().await?)?;
        tokio::time::sleep(Duration::from_millis(150)).await;
        let f = read().await?;
        ensure!(first == recovery_identity(&f)?, CHANGING);
        let mut matches = f.targets.iter().filter(|t| signature(name(t)) == leg.target);
        let t = matches.next().context("The skipped target is not visible.")?;
        ensure!(matches.next().is_none() && visible(&f, t) && !t.protected
            && !(t.label == f.window.title && in_title(&f,t)), "No unique visible target.");
        let area = explicit::position(f.window.bounds, t.rect);
        ensure!(current(), STALE_ROUTE);
        self.log("point","Skipped target visible now",area,None,None,Some(t.rect))?;
        Ok(json!({"receipt_only":true,"verified":false,"located":false,
            "lateLocated":{"app":leg.app,"area":area},
            "answer":format!("The skipped target is visible now in {}, {area}. This checks only the current view. The earlier page and route remain unverified.",leg.app)}))
    }
}

// Run-local digests only. Frame identity includes the indexed controls and their geometry.
struct LegProof {
    window: String,
    identity: String,
    label: String,
}

fn checkable(f: &Frame) -> bool {
    recovery_safe(f) && f.window.pid != 0 && f.window.id != 0 && !loading_evidence(f, true)
        && !f.targets.iter().chain(&f.scene_signals).any(|t| {
            let role = t.role.to_ascii_lowercase();
            matches!(role.trim_start_matches("ax"), "dialog" | "systemdialog" | "sheet"
                | "menu" | "menuitem" | "busyindicator" | "progressindicator" | "progressbar" | "ocr")
        })
}

impl LegProof {
    fn new(f: &Frame, target: &Target) -> Self {
        Self { window: signature(&f.window), identity: f.identity(), label: signature(name(target)) }
    }

    fn matches_arrival(&self, peer: &Frame) -> bool {
        // Standard adds nearby AX text even without pixels. Peer deliberately
        // skips it. Normalize only a temporary copy for this digest comparison.
        let mut comparable = peer.clone();
        crate::platform::annotate(&mut comparable);
        comparable.identity() == self.identity
    }

    fn classify(&self, f: &Frame) -> &'static str {
        if !checkable(f) || signature(&f.window) != self.window {
            "unavailable"
        } else if self.matches_arrival(f)
            && f.targets.iter().filter(|t| signature(name(t)) == self.label).count() == 1
        {
            "held"
        } else {
            "changed"
        }
    }
}

fn append_recheck(answer: &mut String, app: &str, state: &str) {
    let detail = match state {
        "held" => "still matched",
        "changed" => "changed since arrival",
        _ => "could not be verified",
    };
    answer.push_str(&format!(" {app} {detail}."));
}

const MANUAL_UNKNOWN: &str = "I couldn't verify a change after your step.";
const MANUAL_UNCHANGED: &str = "No change seen after your step. No click sent.";
const MANUAL_NEW: &str = "A new control was visible in two checks after your step.";

// This evidence is descriptive only. The normal route still chooses and reviews the next step.
fn manual_observation(f: &Frame) -> Option<String> {
    (checkable(f) && !loading(f)).then(|| signature((f.identity(), &f.scene_signals)))
}

enum Outcome {
    AmbiguousAppFind,
    Stalled(WindowInfo, Stall),
    Located {
        area: &'static str,
        redirected: bool,
        steps: usize,
        manual: usize,
        manual_note: Option<&'static str>,
        skipped_first: bool,
        proof: Option<LegProof>,
    },
    Preview(Value),
}

// Only return fixed messages. Device errors may contain private window data.
// Frame::index assigns IDs by list position. Compare only unique matches in
// pinned observations, never use this to authorize a click.
fn same_observation(a: &Target, b: &Target) -> bool {
    a.role == b.role
        && a.label == b.label
        && a.context == b.context
        && a.rect == b.rect
        && a.editable == b.editable
        && a.protected == b.protected
}

fn verification_reason(error: anyhow::Error) -> String {
    let cause = error.to_string();
    let reason = match cause.as_str() {
        "The window changed or cannot be checked safely. Navigation stopped."
        | "Focus changed. I stopped before working in a different window."
        | "More than one expected control appeared."
        | "Expected control is unclear."
        | "More than one final control appeared."
        | "Final control is unclear."
        | "The expected control did not stay visible."
        | "The final control did not stay visible."
        | "Verification timed out. Check the window before trying again."
        | "Screen access disabled."
        | "Mode changed"
        | "Stopped" => cause.as_str(),
        _ => "Could not verify the expected control.",
    };
    reason.to_owned()
}

impl Run<'_> {
    async fn settings_hit(&self, frame: &Frame, target: &Target) -> Result<()> {
        let device = self.engine.device.clone();
        let window = frame.window.clone();
        let control = target.clone();
        tokio::task::spawn_blocking(move || {
            // Hover can still own keyboard focus. Verify the actual AX hit
            // under the button center in the pinned external window.
            ensure!(
                device.observe_front_window() == Some((window.pid, window.id)),
                "The settings control is covered or the window changed."
            );
            device.check_dialog(&window)?;
            device.check_gesture_target(&window, &control)?;
            device.check_dialog(&window)
        })
        .await??;
        ensure!(self.engine.lock.live(self.ticket), "Stopped");
        Ok(())
    }

    async fn settings_pair(&mut self, pin: Option<&WindowInfo>, seq: u64) -> Result<Frame> {
        ensure!(
            self.engine.lock.sequence() == seq,
            "Navigation interrupted."
        );
        let first = self.checked_native_read(pin, true).await?;
        ensure!(
            settings_frame(&first),
            "Cannot verify a safe native settings route."
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
        let second = self.checked_native_read(Some(&first.window), true).await?;
        ensure!(
            self.engine.lock.sequence() == seq
                && settings_frame(&second)
                && first.identity() == second.identity()
                && first.scene_signals == second.scene_signals,
            "The settings view changed. Navigation stopped."
        );
        Ok(second)
    }

    async fn settings_destination(&mut self, c: &Session<'_>, destination: &str) -> Result<Value> {
        ensure!(
            self.typed_console && c.p.local_only && c.p.vessel == crate::settings::Vessel::Local,
            "Type this request directly in device-only mode."
        );
        self.settings_route = true;
        let mut frame = self
            .settings_pair(None, self.start_sequence)
            .await
            .map_err(settings_before_click)?;
        let mut hops = 0;
        if !frame.targets.iter().any(|t| name(t) == destination) {
            let mut choices = frame
                .targets
                .iter()
                .filter(|t| matches!(name(t).as_str(), "settings" | "preferences"));
            let button = choices
                .next()
                .context("No visible Settings or Preferences button.")?;
            ensure!(
                choices.next().is_none()
                    && matches!(
                        button.label.to_ascii_lowercase().as_str(),
                        "settings" | "preferences"
                    )
                    && button.role == "AXButton"
                    && visible(&frame, button)
                    && !guard::danger(&button.context)
                    && !guard::injected(&button.context),
                "The settings button is ambiguous or unsafe."
            );
            self.settings_hit(&frame, button).await?;
            let step = Step::new(format!("Click {}", button.label));
            let pick = agent::window_pick(&button.id);
            let action = Action::resolve(&frame, &step, &pick)?;
            ensure!(
                matches!(action.gesture, Gesture::Click) && action.target == *button,
                "Settings control changed."
            );
            self.sequence_started = true;
            self.report(
                0,
                1,
                "running",
                "Review one settings button. The destination will stay untouched.",
            );
            let mut checks = agent::ActionChecks::default();
            checks.seek = true;
            checks.direct_gesture = true;
            if let Some(preview) = self
                .execute_agent_action(c, &mut frame, &step, &pick, &action, checks)
                .await?
            {
                return Ok(preview);
            }
            hops = 1;
            frame = self
                .settings_pair(Some(&frame.window), self.start_sequence.wrapping_add(2))
                .await
                .context("Clicked once. I couldn't verify the destination in the original window. No further clicks.")?;
        }
        let mut matches = frame.targets.iter().filter(|t| name(t) == destination);
        let target = matches
            .next()
            .context("Destination not found. No further clicks.")?;
        ensure!(
            matches.next().is_none()
                && matches!(target.role.as_str(), "AXButton" | "AXTab" | "AXTabButton")
                && visible(&frame, target)
                && !guard::danger(&target.context)
                && !guard::injected(&target.context),
            "The destination is ambiguous or unsafe."
        );
        self.settings_hit(&frame, target).await?;
        ensure!(
            self.engine.lock.sequence() == self.start_sequence.wrapping_add(2 * hops)
                && self.engine.preferences() == *c.p,
            "Navigation interrupted."
        );
        let area = explicit::position(frame.window.bounds, target.rect);
        Ok(
            json!({"located":true,"verified":true,"hops":hops,"clicked":hops==1,"area":area,
            "answer":format!("Found {destination} in the {area}. I left it untouched.")}),
        )
    }

    pub(in crate::engine) async fn navigate_window(
        &mut self,
        c: &Session<'_>,
        routes: Vec<Route>,
        previous: Option<Handoff<'_>>,
    ) -> Result<Value> {
        let total = routes.len();
        let across = total > 1;
        let adaptive = routes.iter().any(|r| r.adaptive);
        ensure!(
            self.origin == Origin::Local
                || (self.origin == Origin::Voice
                    && self.chat.is_some()
                    && (matches!(routes.as_slice(), [route] if route.allows_voice(self.mode))
                        || (self.mode == Mode::Drive && voice_app_pair(&routes)))),
            "Type navigation requests directly in Hover."
        );
        if routes.iter().any(|r| r.verb == Verb::Locate) {
            ensure!(self.typed_console && !across && previous.is_none(), "Type location questions directly in Hover.");
        }
        if routes[0].recheck {
            ensure!(self.typed_console && self.origin == Origin::Local && previous.is_none()
                && c.p.local_only && c.p.vessel == crate::settings::Vessel::Local
                && std::env::var_os("REFLEXDESK_TARGET_PID").is_none(),
                "Type rechecks locally with Device only and the local planner enabled.");
        }
        for label in routes
            .iter()
            .flat_map(|r| r.via.iter().chain([&r.destination]).chain(&r.after_expect))
        {
            ensure!(!c.k.redactor.secret(label), "Use a plain control name.");
        }
        let reviewed_apps = routes[0].natural_across || ((across || previous.is_some()) && routes[0].role.is_some());
        let expect = routes[0].verb == Verb::Expect;
        let chained = routes[0].after_expect.is_some();
        let two_clicks = routes[0].click_expected;
        let discover = routes[0].verb == Verb::Discover;
        let settings = routes[0].verb == Verb::Settings;
        let preview = if settings {
            "Check this window twice. If needed, review one Settings or Preferences click, then verify the destination twice without activating it."
        } else if discover {
            "Look for the destination in this window. Review up to two disclosure clicks separately. Point without clicking the destination."
        } else if chained {
            "Review at most one click. Verify the expected control twice, then find the final control twice in the same window without clicking it."
        } else if expect {
            "If the expected control is missing, review one button click and check for the new control twice. Never repeat the click."
        } else if reviewed_apps {
            "Review each app before opening it, then point at the requested control without clicking."
        } else if routes[0].role.is_some() {
            "Look for the requested control type in this window and point without clicking."
        } else {
            "Locate the destination, review each intermediate click and stop before activating the destination."
        };
        if matches!(self.mode, Mode::DryRun | Mode::Guide) {
            let preview = match routes[0].app {
                _ if across => format!(
                    "Visit {} in order. {preview}",
                    routes
                        .iter()
                        .filter_map(|r| r.app)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                Some(app) => format!("Open {app}. {preview}"),
                None if two_clicks => format!(
                    "Review {} to reveal {}, then review {} to reveal {}. Skip a click if its result is already visible. Verify each result twice in this window.",
                    routes[0].via[0], routes[0].destination, routes[0].destination,
                    routes[0].after_expect.as_deref().context("Missing final control.")?
                ),
                None => preview.to_owned(),
            };
            let preview = if adaptive && !discover {
                format!("{preview} Review up to two extra navigation buttons across the entire request, within the five-click limit.")
            } else {
                preview
            };
            return Ok(json!({"message":preview,"proposed":preview}));
        }
        ensure!(
            self.mode == Mode::Drive
                && c.p.screen
                && self.engine.device.supports().platform == "macos",
            "Use Safety mode with screen access on Mac."
        );
        self.engine
            .event("desktop", json!({"req_id":self.id,"mode":self.mode}));
        self.via = "Direct · Reviewed navigation".into();
        if settings {
            ensure!(!across && previous.is_none(), "Use a single window.");
            return Box::pin(self.settings_destination(c, &routes[0].destination)).await;
        }
        let handoff = if let Some(pin) = previous {
            pin
        } else if routes[0].app.is_some()
            && (self.origin == Origin::Voice || routes[0].role.is_some() || routes[0].natural_across)
        {
            ensure!(!c.p.local_only, "Device only is enabled.");
            Handoff::AppFind {
                editable: reviewed_apps,
            }
        } else if across {
            Handoff::First
        } else {
            Handoff::Single
        };
        if across {
            let steps = routes
                .iter()
                .filter_map(|r| r.app)
                .map(|app| format!("Find a control in {app}"))
                .collect::<Vec<_>>();
            self.engine
                .event("plan", json!({"req_id":self.id,"steps":steps}));
        }
        Box::pin(self.visit_apps(c, routes, handoff, reviewed_apps, Progress::default())).await
    }

    async fn visit_apps(&mut self, c: &Session<'_>, routes: Vec<Route>, mut handoff: Handoff<'_>,
        reviewed_apps: bool, progress: Progress) -> Result<Value> {
        let Progress { mut areas, mut hops, mut replans, skipped } = progress;
        let offset = areas.len() + usize::from(skipped.is_some());
        let total = offset + routes.len();
        let resuming = self.local_route.as_ref().and_then(|local| local.until);
        let across = total > 1 || resuming.is_some();
        let adaptive = routes.iter().any(|r| r.adaptive);
        let expect = routes[0].verb == Verb::Expect;
        let chained = routes[0].after_expect.is_some();
        let two_clicks = routes[0].click_expected;
        let discover = routes[0].verb == Verb::Discover;
        let mut manual_steps = 0;
        let mut last_manual_note = None;
        let apps: Vec<_> = routes.iter().filter_map(|route| route.app).collect();
        let recheck = routes[0].recheck;
        let mut proofs = Vec::new();
        let mut anchor = None;
        let mut legs = routes.into_iter().enumerate();
        while let Some((index, mut route)) = legs.next() {
            let i = offset + index;
            self.ready().await?;
            if let Some(local) = self.local_route.as_ref().filter(|r| r.until.is_some()) {
                ensure!(local.current(self, self.start_sequence.wrapping_add(2 * index as u64)), STALE_ROUTE);
            }
            if recheck {
                ensure!(self.engine.preferences() == *c.p, "Route settings changed.");
            }
            if across {
                self.report(areas.len(), total, "running", "Checking the next app");
            }
            let f = if let Some(app) = route.app {
                ensure!(
                    self.engine.prefs.read().unwrap().screen,
                    "Screen access disabled."
                );
                self.check_drive_mode()?;
                self.engine.device.require_control()?;
                self.sequence_started = true;
                let launch = loop {
                    let mut nav = navigation::Navigation::app(app);
                    if handoff.app_find() && route.role.is_some() {
                        let kind = route.role.as_deref().context("Name a button or link.")?;
                        nav.label = format!("{app} and find the “{}” {kind}", route.destination);
                    } else if handoff.app_find() {
                        nav.label = format!("{app} and find “{}”", route.destination);
                    }
                    if handoff.app_find() {
                        if let Some(area) = &route.region {
                            nav.label.push_str(&format!(" in the {area}"));
                        }
                    }
                    if route.natural_across && index == 0 {
                        nav.label = format!("{} (route: {})", nav.label, apps.join(", "));
                    }
                    match self.launch_from(c, nav, None, 0., true, handoff).await {
                        Ok(launch) => break launch,
                        Err(error) if reviewed_apps && error.is::<Redirect>() => {
                            let editable = match &mut handoff {
                                Handoff::AppFind { editable } | Handoff::Next { editable, .. } => {
                                    editable
                                }
                                _ => return Err(error),
                            };
                            ensure!(*editable, "The target has already changed.");
                            *editable = false;
                            route.destination = error.downcast::<Redirect>()?.0.destination;
                            self.check_drive_mode()?;
                        }
                        Err(error) => return Err(error),
                    }
                };
                if launch.missing_window && manual_steps == 0 && hops < LIMIT {
                    if let Some((previous, window)) = anchor {
                        // Only completed click reviews count. An interruption
                        // or takeover adds transitions and invalidates the offer.
                        let sequence = self.start_sequence.wrapping_add(2 * hops as u64);
                        let remaining = std::iter::once(route).chain(legs.map(|(_, leg)| leg)).collect();
                        ensure!(self.offer_route(sequence, previous, window, hops, remaining),
                            "Could not verify the launched window.");
                        self.suppress_route_replay = true;
                        self.report(i, total, "stopped", "Could not verify the next window");
                        let answer = format!("Located {i} of {total} destinations on arrival. Earlier locations were not rechecked. I couldn’t verify a window for {app}. Within 120 seconds, bring {previous} forward if needed and type “{RESUME}” to review opening each remaining app, starting with {app}. Earlier apps won’t be reopened.");
                        return Ok(json!({"receipt_only":true,"verified":false,"located":false,
                            "appsCompleted":i,"checkedOnArrival":i,"areas":areas,"failedApp":app,
                            "hops":hops,"answer":answer}));
                    }
                }
                let pid = launch
                    .pid
                    .filter(|&pid| pid != 0 && launch.window != 0)
                    .context("Could not verify the launched window.")?;
                self.check_drive_mode()?;
                // The window server can briefly lose the front record after a
                // reviewed launch. Only repeat this pinned read, never a launch
                // or a scan following input.
                let retry = handoff.app_find() && route.verb == Verb::Find
                    && hops == 0 && manual_steps == 0 && self.step == 0
                    && self.confirmed_window.is_none()
                    && self.engine.device.supports().platform == "macos";
                let mut waits = [80, 160].into_iter();
                let frame = loop {
                    match self.agent_observation(false, Some((pid, launch.window))).await {
                        Err(error) if retry && error.to_string() == "Focus a desktop window first" => {
                            let Some(ms) = waits.next() else { return Err(error) };
                            self.update_progress("recovering", "Waiting for the launched window");
                            tokio::time::sleep(Duration::from_millis(ms)).await;
                            self.ready().await?;
                            self.check_drive_mode()?;
                            ensure!(self.engine.preferences() == *c.p && c.p.screen, "Route settings changed.");
                            self.engine.device.require_control()?;
                        }
                        result => break result?,
                    }
                };
                ensure!(
                    navigation::same_app(app, &frame.window.app),
                    "The launched app changed."
                );
                if resuming.is_some() {
                    ensure!(recovery_safe(&frame), STALE_ROUTE);
                }
                if self.resume_source.is_some() {
                    self.resume_source = Some(frame.window.clone());
                }
                handoff = Handoff::Next {
                    until: resuming,
                    find: reviewed_apps,
                    editable: reviewed_apps,
                    app,
                    pid,
                    window: launch.window,
                };
                frame
            } else {
                self.agent_observation(false, None).await?
            };
            // Keep the nested review and verification state off the voice worker's stack.
            let current_app = route.app;
            let source = self.local_route.as_ref().filter(|r| r.until.is_none() && recovery_safe(&f))
                .map(|_| f.window.clone());
            let target = (across && route.role.is_none()).then(|| signature(&route.destination));
            let locating = self.locate_control(c, route, f, hops + manual_steps, across, &areas, &mut replans);
            let (area, redirected, steps, manual, skipped_first) = match Box::pin(locating).await? {
                Outcome::AmbiguousAppFind => {
                    let app = current_app.context("Missing application.")?;
                    let caveat = if i == 0 { "" } else { " The earlier location was not rechecked." };
                    let guidance = match (i, total, apps.get(1)) {
                        (0, 2, Some(next)) => format!("{next} was not checked. Bring just one match into view and repeat Find for both apps. Please name both targets and apps."),
                        (1, 2, _) => format!("Bring just one match into view and repeat Find for {app} only. If you need both locations, name both targets and apps in a new Find request."),
                        _ => format!("Bring just one match into view and repeat Find for {app} only."),
                    };
                    let answer = format!("Find incomplete. Located {i} of {total} controls on arrival.{caveat} Two controls matched in {app}. No input was sent. {guidance}");
                    return Ok(json!({"receipt_only":true,"verified":false,"located":false,
                        "appsCompleted":i,"appsTotal":total,"failedApp":app,"hops":hops,"answer":answer}));
                }
                Outcome::Stalled(window, stall) => {
                    let failure = match stall {
                        Stall::Loading => CHANGING,
                        Stall::Missing(_) => NO_STEP,
                        Stall::Blocked(_) => UNSAFE_STEP,
                    };
                    let app = current_app.context("Missing application.")?;
                    let e = self.engine;
                    let sequence = self.start_sequence.wrapping_add(2 * hops as u64);
                    ensure!(manual_steps == 0 && e.preferences() == *c.p && e.device.drive_ready()
                        && e.device.observe_front_window() == Some((window.pid,window.id)), failure);
                    let settings = signature((c.p, e.device.permissions()));
                    let locations = apps.iter().zip(&areas).map(|(app, area)| format!("{app} ({area})"))
                        .collect::<Vec<_>>().join(", ");
                    let answer = match stall {
                        Stall::Loading => format!("Located {i} of {total} destinations in {locations}. Safari is still loading. No click sent there. Within 45 seconds type “Skip Safari”."),
                        Stall::Blocked(_) => format!("Located {i} of {total} destinations in {locations}. I blocked a navigation step in {app}. No click sent there. Within 45 seconds type “Skip {app}” or name a different visible control, for example “Look for History instead”."),
                        Stall::Missing(_) => format!("Located {i} of {total} destinations in {locations}. I couldn’t find the target in {app}. No click sent there. Within 45 seconds type “Skip {app}” or name another control, for example “Look for History instead”."),
                    };
                    let result = json!({"verified":false,"located":false,"appsCompleted":i,
                        "areas":areas,"failedApp":app,"hops":hops,"answer":answer});
                    let mut slot = e.stalled.lock().unwrap();
                    ensure!(e.lock.live(self.ticket), "Stopped");
                    ensure!(e.lock.sequence() == sequence, failure);
                    *slot = Some(RecoveryOffer::Stalled(StalledRoute {
                        target,
                        until: Instant::now() + Duration::from_secs(45),
                        sequence: sequence.wrapping_add(2), settings, window, stall, app,
                        progress: Progress { areas, hops, replans, skipped: None },
                        remaining: legs.map(|(_, route)| route).collect(),
                    }));
                    return Ok(result);
                }
                Outcome::Preview(value) => return Ok(value),
                Outcome::Located {
                    area,
                    redirected,
                    steps,
                    manual,
                    manual_note,
                    skipped_first,
                    proof,
                } => {
                    if manual_note.is_some() { last_manual_note = manual_note; }
                    if recheck { proofs.push(proof); }
                    (area, redirected, steps, manual, skipped_first)
                }
            };
            if let Some(local) = self.local_route.as_ref().filter(|r| r.until.is_some()) {
                ensure!(local.current(self, self.start_sequence.wrapping_add(2 * (index as u64 + 1))), STALE_ROUTE);
            }
            hops += steps - manual;
            manual_steps += manual;
            let completed = if redirected { i } else { i + 1 };
            if across {
                if redirected {
                    self.report(i, total, "stopped", "Route changed");
                } else {
                    areas.push(area);
                    self.report(areas.len(), total, "running", "Destination located");
                    if completed < total {
                        anchor = current_app.zip(source);
                        continue;
                    }
                }
            }
            if self.resume_source.is_some() {
                return Ok(recovered_result(&Progress { areas, hops, replans, skipped }, total));
            }
            let mut answer = if self.suppress_route_replay && redirected {
                format!("Found the new target in the {area}. I left it untouched.")
            } else {
                format!("Found the destination in the {area}. I left it untouched.")
            };
            let mut result = json!({"verified":true,"located":true,"hops":hops,"redirected":redirected,"area":area});
            if discover {
                result["clicked"] = json!(hops > 0);
            }
            if expect {
                result["clicked"] = json!(hops > 0);
                answer = if chained {
                    let action = if hops == 2 {
                        "Clicked twice."
                    } else if hops == 1 && two_clicks {
                        if skipped_first {
                            "Clicked the second button only."
                        } else {
                            "Clicked the first button only."
                        }
                    } else if hops == 1 {
                        "Clicked once."
                    } else {
                        "Nothing clicked."
                    };
                    format!("{action} Verified the expected control and found the final control in the {area}. I left it untouched.")
                } else if hops == 1 {
                    format!("Clicked once. The expected control appeared in the {area}. I left it untouched.")
                } else {
                    format!("The expected control is already in the {area}. Nothing clicked.")
                };
            }
            if across {
                result["appsCompleted"] = json!(completed);
                answer = if redirected {
                    format!("Stopped the original route after {completed} of {total} apps. {answer}")
                } else {
                    result["areas"] = json!(areas);
                    let locations = areas
                        .iter()
                        .enumerate()
                        .map(|(index, region)| format!("{}. {region}.", index + 1))
                        .collect::<Vec<_>>()
                        .join(" ");
                    if recheck {
                        format!("Locations on arrival in all {total} apps. {locations} I left the destinations untouched.")
                    } else {
                        format!("Located controls in all {total} apps. {locations} I left the destinations untouched.")
                    }
                };
            }
            if adaptive {
                result["replans"] = json!(replans);
                if discover && hops > 0 {
                    answer.push_str(if hops == 1 {
                        " I clicked one disclosure button."
                    } else {
                        " I clicked two disclosure buttons."
                    });
                } else if !discover && replans > 0 {
                    answer.push_str(if replans == 1 {
                        " I adjusted the route once."
                    } else {
                        " I adjusted the route twice."
                    });
                }
            }
            if self.pause_after_click {
                answer = format!("Clicked once. Found the new target in the {area}. I left it untouched.");
            }
            if manual_steps > 0 {
                result["manualSteps"] = json!(manual_steps);
                let noun = if manual_steps == 1 { "step" } else { "steps" };
                answer.push_str(&format!(" You took over {manual_steps} {noun}."));
                if let Some(note) = last_manual_note {
                    answer.push(' ');
                    answer.push_str(note);
                }
            }
            if recheck && !redirected {
                let mut sequence = self.engine.lock.sequence();
                let mut states = Vec::new();
                let source = proofs.last().and_then(Option::as_ref);
                for (app, proof) in apps.iter().zip(&proofs).take(total - 1) {
                    let state = match (source, proof) {
                        (Some(front), Some(earlier)) => self.reviewed_route_peer(
                            c, app, &front.window, &earlier.window, &mut sequence,
                        ).await?.as_ref().map_or("unavailable", |frame| earlier.classify(frame)),
                        _ => "unavailable",
                    };
                    states.push(state);
                    append_recheck(&mut answer, app, state);
                }
                answer.push_str(" The last app was checked on arrival only.");
                result["verified"] = json!(states.len() == total - 1 && states.iter().all(|s| *s == "held"));
                result["finalCheck"] = json!(states);
            }
            if redirected && manual_steps == 0 {
                if let (Some(app), Some(window)) = (current_app, source) {
                    // Count each approved click and the skipped review.
                    let sequence = self.start_sequence.wrapping_add(2 * (hops as u64 + 1));
                    if self.offer_route(sequence, app, window, hops, legs.map(|(_, leg)| leg).collect()) {
                        self.suppress_route_replay = true;
                        answer.push_str(" Within 120 seconds, type “Resume app route” to review each unvisited app. I’ll only look for visible controls.");
                    }
                }
            }
            result["answer"] = json!(answer);
            return Ok(result);
        }
        bail!("Missing navigation destination.")
    }

    async fn finish_expected(
        &mut self,
        c: &Session<'_>,
        pin: &Pin,
        mut route: Route,
        initial: Option<Target>,
    ) -> Result<Outcome> {
        let skipped_first = initial.is_some();
        let mut clicks = usize::from(!skipped_first);
        let mut second = if route.click_expected {
            route.after_expect.take()
        } else {
            None
        };
        let total = if second.is_some() { 3 } else { 2 };
        let mut anchor = initial.filter(|_| second.is_none());
        loop {
            self.report(
                if second.is_some() { 1 } else { total - 1 },
                total,
                "running",
                "Checking for the expected control",
            );
            let (mut frame, target) = tokio::time::timeout(
                Duration::from_secs(8),
                self.wait_expected(pin, &route, anchor.take(), route.click_expected && second.is_none()),
            )
            .await
            .map_err(|_| {
                anyhow::anyhow!("Verification timed out. Check the window before trying again.")
            })
            .and_then(|result| result)
            .map_err(|error| {
                let reason = verification_reason(error);
                match clicks {
                    0 if reason.starts_with("Verification timed out.") => {
                        anyhow::anyhow!("Verification timed out. Nothing clicked.")
                    }
                    0 => anyhow::anyhow!("{reason} Nothing clicked."),
                    1 => anyhow::anyhow!("Clicked once. {reason} I won't click again."),
                    _ => anyhow::anyhow!("Clicked twice. {reason} I won't click again."),
                }
            })?;
            if let Some(last) = second.take() {
                route.destination = last;
                if !frame.targets.iter().any(|t| name(t) == route.destination) {
                    self.second_click = Some(SecondClick::Review {
                        first_clicked: !skipped_first,
                    });
                    let result = self
                        .review_second_button(c, &mut frame, &target, clicks + 1)
                        .await?;
                    if let Some(preview) = result {
                        ensure!(skipped_first, "Second action switched to preview.");
                        self.second_click = None;
                        return Ok(Outcome::Preview(preview));
                    }
                    self.second_click = None;
                    clicks += 1;
                }
                continue;
            }
            let area = explicit::position(frame.window.bounds, target.rect);
            let status = if total == 3 || route.after_expect.is_some() { "Final control located" } else { "Expected control verified" };
            self.step = 2;
            self.log(
                "point",
                status,
                area,
                None,
                None,
                Some(target.rect),
            )?;
            self.report(total, total, "running", status);
            return Ok(Outcome::Located {
                area,
                redirected: false,
                proof: None,
                steps: clicks,
                manual: 0,
                manual_note: None,
                skipped_first,
            });
        }
    }

    async fn review_second_button(
        &mut self,
        c: &Session<'_>,
        frame: &mut Frame,
        target: &Target,
        step_number: usize,
    ) -> Result<Option<Value>> {
        ensure!(
            !loading(frame)
                && !target.editable
                && matches!(target.role.as_str(), "AXButton" | "button")
                && !guard::danger(&target.label)
                && !guard::danger(&target.context),
            "The second button is not safe to click."
        );
        let step = Step::new(format!("Click {}", target.label));
        let pick = agent::window_pick(&target.id);
        let action = Action::resolve(frame, &step, &pick)?;
        ensure!(
            matches!(action.gesture, Gesture::Click) && action.target == *target,
            "The second button changed."
        );
        self.step = step_number;
        self.sequence_started = true;
        self.report(2, 3, "running", "Review the second button");
        let mut checks = agent::ActionChecks::default();
        checks.seek = true;
        checks.steerable = false;
        self.execute_agent_action(c, frame, &step, &pick, &action, checks)
            .await
    }

    async fn wait_expected(
        &mut self,
        pin: &Pin,
        route: &Route,
        mut anchor: Option<Target>,
        final_step: bool,
    ) -> Result<(Frame, Target)> {
        let mut previous = None;
        for delay in [100, 150, 250, 400, 600, 800, 800, 800, 300] {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            self.check_drive_mode()?;
            ensure!(
                self.engine.prefs.read().unwrap().screen,
                "Screen access disabled."
            );
            let f = self
                .agent_observation(false, Some((pin.window.pid, pin.window.id)))
                .await?;
            check(&f, pin)?;
            let dev = self.engine.device.clone();
            let window = f.window.clone();
            tokio::task::spawn_blocking(move || dev.check_dialog(&window)).await??;
            self.check_drive_mode()?;
            ensure!(self.engine.lock.live(self.ticket), "Stopped");
            ensure!(
                self.engine.prefs.read().unwrap().screen,
                "Screen access disabled."
            );
            let destination = if let Some(expected) = &anchor {
                let mut controls = f.targets.iter().filter(|t| name(t) == route.destination);
                ensure!(
                    controls.next().is_some_and(|t| same_observation(t, expected))
                        && controls.next().is_none(),
                    "The expected control did not stay visible."
                );
                route
                    .after_expect
                    .as_deref()
                    .context("Missing final control.")?
            } else {
                route.destination.as_str()
            };
            let pointing = final_step || anchor.is_some();
            let mut matches = f.targets.iter().filter(|t| name(t) == destination);
            let target = matches.next();
            ensure!(
                matches.next().is_none(),
                if pointing {
                    "More than one final control appeared."
                } else {
                    "More than one expected control appeared."
                }
            );
            if let Some(t) = target {
                let final_tab = pointing
                    && !t.editable
                    && matches!(
                        t.role.to_ascii_lowercase().as_str(),
                        "axtab" | "axtabbutton" | "tab" | "tabbutton"
                    );
                ensure!(
                    (t.is_button_or_link() || final_tab) && visible(&f, t),
                    if pointing {
                        "Final control is unclear."
                    } else {
                        "Expected control is unclear."
                    }
                );
                if previous.as_ref().is_some_and(|old| same_observation(old, t)) {
                    if route.after_expect.is_some() && anchor.is_none() {
                        anchor = Some(t.clone());
                        previous = None;
                        self.update_progress(
                            "running",
                            "Expected control verified. Checking the final control",
                        );
                        continue;
                    }
                    let target = t.clone();
                    return Ok((f, target));
                }
            }
            previous = target.cloned();
        }
        ensure!(!final_step && anchor.is_none(), "The final control did not stay visible.");
        bail!("The expected control did not stay visible.")
    }

    async fn locate_control(
        &mut self,
        c: &Session<'_>,
        mut route: Route,
        mut f: Frame,
        prior: usize,
        across: bool,
        prior_areas: &[&str],
        replans: &mut usize,
    ) -> Result<Outcome> {
        let mut pin = Pin {
            window: f.window.clone(),
            document: f.document,
            page_digest: f.page_digest.clone(),
            source: f.source.clone(),
            url: f.x_page.url.clone(),
        };
        let typed_window =
            self.typed_console && self.origin == Origin::Local && !across && route.app.is_none();
        let mut redirected = false;
        let mut used = Vec::new();
        let mut manual = 0;
        let mut verifying = None;
        let mut manual_before = None;
        let mut manual_note = None;
        let mut next_named = 0;
        let mut visited = Vec::new();
        let mut prior_labels = Vec::new();
        loop {
            self.check_drive_mode()?;
            ensure!(
                self.engine.prefs.read().unwrap().screen,
                "Screen access disabled."
            );
            // A direct manual card has no associated disclosure or approved button.
            let manual_only = verifying.is_some() && used.is_empty();
            if manual_only {
                ensure!(
                    self.engine.preferences() == *c.p
                        && self.engine.lock.sequence() == self.start_sequence.wrapping_add(2),
                    "Navigation interrupted. Repeat the task."
                );
            }
            let original_document = pin.document;
            let sequence = if verifying.is_some() {
                during_verification(verifying, self.ready()).await??;
                let sequence = self.engine.lock.sequence();
                let dev = self.engine.device.clone();
                let win = pin.window.clone();
                during_verification(verifying, async move {
                    tokio::task::spawn_blocking(move || {
                        ensure!(
                            dev.observe_front_window() == Some((win.pid, win.id)),
                            "Return to the original window before resuming navigation."
                        );
                        dev.check_dialog(&win)
                    }).await?
                }).await??;
                f = during_verification(verifying,
                    self.agent_observation(false, Some((pin.window.pid, pin.window.id))),
                ).await??;
                pin.after_disclosure(used.last().map(String::as_str), &f);
                Some(sequence)
            } else {
                None
            };
            check(&f, &pin)?;
            if let Some((proof, _)) = &route.follow_up {
                proof.check_frame(&f)?;
            }
            let mut stable = false;
            let mut manual_pair = manual_before.as_ref().and_then(|_| manual_observation(&f));
            // Only the destination can finish early. A partially loaded list of
            // intermediate buttons must not trigger an earlier click review.
            let is_destination = |t: &Target| {
                name(t) == route.destination
                    && route.role.as_deref().is_none_or(|role| has_role(t, role))
            };
            let has_destination = |frame: &Frame| frame.targets.iter().any(is_destination);
            let can_offer = across && !route.natural_across && self.typed_console && self.resume_source.is_none()
                && self.progress.is_some_and(|(done, _)| done > 0)
                && self.origin == Origin::Local && self.mode == Mode::Drive
                && !c.p.local_only && route.verb == Verb::Find && route.via.is_empty()
                && route.region.is_none() && route.follow_up.is_none() && used.is_empty();
            let mut waiting = loading(&f);
            let mut skip_loading = can_offer && route.app == Some("Safari") && route.role.is_none()
                && waiting && recovery_safe(&f) && loading_evidence(&f, true);
            let mut previous_vision_wait = false;
            let mut allow_extra = false;
            let mut destination_only = false;
            'settle: for (round, budget) in [100, 250, 500, 400, 400, 400, 400, 400]
                .into_iter()
                .enumerate()
            {
                if round >= 3 && !allow_extra {
                    break;
                }
                let first = if budget > 100 && has_destination(&f) {
                    100
                } else {
                    budget
                };
                for delay in [first, budget - first] {
                    if delay == 0 {
                        break;
                    }
                    during_verification(verifying, tokio::time::sleep(Duration::from_millis(delay))).await?;
                    self.check_drive_mode()?;
                    ensure!(
                        self.engine.prefs.read().unwrap().screen,
                        "Screen access disabled."
                    );
                    let fresh = during_verification(verifying,
                        self.agent_observation(false, Some((pin.window.pid, pin.window.id))),
                    ).await??;
                    // AX is sampled before Vision. A newly painted button may
                    // appear as one noisy OCR frame between the loading screen
                    // and its native controls. Never use that text for input.
                    if pin.source == "Accessibility + Vision"
                        && fresh.source == "Accessibility"
                        && (waiting
                            || previous_vision_wait
                            || f.targets.iter().any(|t| name(t) == route.destination))
                        && has_destination(&fresh)
                        && (f.targets.iter().all(|t| t.role == "ocr")
                            || (waiting && unchanged_toolbar(&f, &fresh)))
                    {
                        pin.source.clone_from(&fresh.source);
                        destination_only = true;
                    }
                    check(&fresh, &pin)?;
                    if let Some((proof, _)) = &route.follow_up {
                        proof.check_frame(&fresh)?;
                    }
                    if manual_pair.is_some() && manual_pair != manual_observation(&fresh) {
                        manual_pair = None;
                    }
                    let pending = loading(&fresh);
                    // Use only the existing bounded reads. One interruption
                    // or changing scene rules out the skip-only offer.
                    skip_loading = skip_loading && pending && recovery_safe(&fresh)
                        && f.identity() == fresh.identity() && f.scene_signals == fresh.scene_signals;
                    previous_vision_wait = waiting && f.targets.iter().all(|t| t.role == "ocr");
                    allow_extra = waiting || pending || f.source != fresh.source;
                    // A file or label named “Loading” must not hide an already
                    // visible destination. This path can only point, never click.
                    let can_point = fresh
                        .targets
                        .iter()
                        .any(|t| is_destination(t) && visible(&fresh, t));
                    stable = ((!waiting && !pending) || can_point)
                        && f.source == fresh.source
                        && (first == budget || has_destination(&fresh))
                        && f.content_identity() == fresh.content_identity();
                    waiting = pending;
                    f = fresh;
                    // A populated toolbar can settle before the rest of a newly
                    // opened app. Give a reviewed Find one more existing round.
                    let early_miss = route.natural_across && round == 0 && !has_destination(&f);
                    if stable && !early_miss {
                        break 'settle;
                    }
                    if route.natural_across {
                        ensure!(self.engine.lock.live(self.ticket), "Stopped");
                        ensure!(self.engine.prefs.read().unwrap().screen, "Screen access disabled.");
                        let dev = self.engine.device.clone();
                        let win = pin.window.clone();
                        during_verification(verifying, async move {
                            tokio::task::spawn_blocking(move || dev.check_dialog(&win)).await?
                        }).await??;
                    }
                }
                let message = if waiting {
                    "Waiting for the window to load"
                } else {
                    "Waiting for the window to settle"
                };
                if across {
                    self.update_progress("recovering", message);
                } else {
                    self.report(used.len(), LIMIT + 1, "recovering", message);
                }
            }
            if manual_before.is_some() && !stable {
                self.update_progress("stopped", MANUAL_UNKNOWN);
            }
            ensure!(stable || skip_loading, CHANGING);
            ensure!(
                !destination_only || has_destination(&f),
                if self.pause_after_click { "Destination disappeared after the approved click. No further clicks." }
                else { "The destination disappeared after loading. No click sent." }
            );
            during_verification(verifying, self.ready()).await??;
            self.check_drive_mode()?;
            let dev = self.engine.device.clone();
            let win = pin.window.clone();
            during_verification(verifying, async move {
                tokio::task::spawn_blocking(move || {
                    if verifying.is_some() {
                        ensure!(
                            dev.observe_front_window() == Some((win.pid, win.id)),
                            "Focus changed. Repeat the task in the original window."
                        );
                    }
                    dev.check_dialog(&win)
                }).await?
            }).await??;
            if sequence.is_some_and(|seq| seq != self.engine.lock.sequence()) {
                // A pause invalidates both samples, even if already resumed.
                pin.document = original_document;
                continue;
            }
            ensure!(self.engine.lock.live(self.ticket), "Stopped");
            ensure!(
                self.engine.prefs.read().unwrap().screen,
                "Screen access disabled."
            );
            let just_resumed = manual_before.is_some();
            if let Some(before) = manual_before.take() {
                let note = if manual_pair.is_none() {
                    MANUAL_UNKNOWN
                } else if Some(before) == manual_pair {
                    MANUAL_UNCHANGED
                } else if f.targets.iter().any(|t| t.is_button_or_link()
                    && visible(&f, t) && !prior_labels.contains(&name(t))) {
                    MANUAL_NEW
                } else {
                    MANUAL_UNKNOWN
                };
                self.update_progress("running", note);
                manual_note = Some(note);
            }
            if !stable {
                return Ok(Outcome::Stalled(f.window, Stall::Loading));
            }
            if self.pause_after_click {
                if !redirected {
                    route = self.wait_for_target(&pin).await?.0;
                    redirected = true;
                    self.update_progress("running", "Click sent. Looking for the new target only");
                    f = self.agent_observation(false, Some((pin.window.pid, pin.window.id))).await?;
                    continue;
                }
                let revision = {
                    let slot = self.engine.route_steer.lock().unwrap();
                    slot.as_ref().filter(|o| o.ticket == self.ticket && o.applied)
                        .context("Route stopped.")?.revision.clone()
                };
                self.engine.checked_route(&revision, |_| Ok(()))?;
            }
            if let Some(role) = &route.role {
                let literal = format!("{} as a {role}", route.destination);
                let qualified = route
                    .region
                    .as_ref()
                    .map(|area| format!("{literal} in the {area}"));
                ensure!(
                    !f.targets.iter().any(|t| {
                        let label = name(t);
                        label == literal || qualified.as_ref() == Some(&label)
                    }),
                    "The name could include the control type. Try “Number the controls in this window”."
                );
            }
            let candidates: Vec<_> = f
                .targets
                .iter()
                .filter(|t| is_destination(t) && !(t.label == f.window.title && in_title(&f, t)))
                .collect();
            let mut matches: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|t| {
                    route
                        .region
                        .as_ref()
                        .is_none_or(|area| area == explicit::position(pin.window.bounds, t.rect))
                })
                .collect();
            let pair = match matches.as_slice() {
                &[a, b] if visible(&f, a) && visible(&f, b) => Some([a, b]),
                _ => None,
            };
            if let Some((proof, pick)) = &mut route.follow_up {
                let pair = pair.context(EXPIRED)?;
                ensure!(proof.live() && proof.pair.each_ref().map(|(id, _)| id) == pair.map(|t| &t.id)
                    && self.engine.lock.live(self.ticket), EXPIRED);
                let index = pick.select(pair, proof.selected).context(EXPIRED)?;
                proof.selected = Some(index);
                matches = vec![pair[index]];
            } else if self.origin == Origin::Voice
                && route.verb == Verb::Find
                && !redirected
                && used.is_empty()
            {
                if let (Some(chat), Some([a, b])) = (self.chat, pair) {
                    // A window-only clarification cannot carry the reviewed app route.
                    if across {
                        ensure!(self.engine.lock.live(self.ticket), "Stopped");
                        return Ok(Outcome::AmbiguousAppFind);
                    }
                    ensure!(
                        has_role(a, "link") != has_role(b, "link")
                            || has_role(a, "button") != has_role(b, "button")
                            || ["left", "top"].into_iter().any(|side| {
                                Choice::Reference { role: None, side: Some(side), exclude: false }
                                    .select([a, b], None).is_some()
                            }),
                        "The two controls cannot be distinguished safely."
                    );
                    let proof = Box::new(FindProof {
                        at: Instant::now(),
                        stops: self.engine.stop_events.subscribe(),
                        pin,
                        pair: [a, b].map(|t| (t.id.clone(), signature(t))),
                        selected: None,
                    });
                    ensure!(self.engine.lock.live(self.ticket), "Stopped");
                    // A clarification rechecks the pinned window and can never reopen the app.
                    route.app = None;
                    chat.lock().unwrap().find_choice = Some(FindChoice { route, proof });
                    bail!("Two controls match. Specify a type or position.");
                }
            }
            if let Some(&target) = matches.first() {
                ensure!(
                    route.verb != Verb::Expect || target.is_button_or_link(),
                    "Expected a button or link. Nothing clicked."
                );
                ensure!(
                    matches.len() == 1 && visible(&f, target),
                    "Destination ambiguous or clipped. {}",
                    match_hint(
                        &f,
                        &matches,
                        route.role.as_deref(),
                        route.region.as_deref(),
                        typed_window
                            && matches.len() > 1
                            && redirected
                            && (verifying.is_some() || self.pause_after_click),
                    )
                );
                if route.after_expect.is_some() {
                    return self
                        .finish_expected(c, &pin, route, Some(target.clone()))
                        .await;
                }
                if let Some(step) = verifying {
                    step.check()?;
                    ensure!(
                        self.engine.lock.live(self.ticket) && sequence == Some(self.engine.lock.sequence()),
                        "Navigation interrupted. Repeat the task."
                    );
                }
                ensure!(
                    !manual_only || self.engine.preferences() == *c.p,
                    "Route settings changed."
                );
                let area = explicit::position(pin.window.bounds, target.rect);
                self.log(
                    "point",
                    "Destination located",
                    area,
                    None,
                    None,
                    Some(target.rect),
                )?;
                if !across && (!self.suppress_route_replay || (manual_only && !redirected)) {
                    self.report(
                        used.len() + 1,
                        used.len() + 1,
                        "running",
                        "Destination located",
                    );
                }
                let outcome = Outcome::Located {
                    area,
                    redirected,
                    proof: (route.recheck && !redirected && checkable(&f)
                        && self.safe_finish_frame(&f).is_ok()).then(|| LegProof::new(&f, target)),
                    steps: used.len() + usize::from(manual_only),
                    manual,
                    manual_note,
                    skipped_first: false,
                };
                // Retain the original deadline and Stop subscription, never the
                // correction itself. Any intervening turn consumes this choice.
                if let Some((proof, Choice::Reference { .. })) = route.follow_up.take() {
                    ensure!(proof.live() && self.engine.lock.live(self.ticket), EXPIRED);
                    self.chat.context(EXPIRED)?.lock().unwrap().find_choice = Some(FindChoice { route, proof });
                }
                return Ok(outcome);
            }
            if route.natural_across {
                let mut message = String::from("No matching visible control. Nothing clicked.");
                for (i, area) in prior_areas.iter().enumerate() {
                    message.push_str(&format!(" In app {}, the control was in the {area} on arrival.", i + 1));
                }
                bail!("{message}");
            }
            ensure!(!self.local_route.as_ref().is_some_and(|r| r.until.is_some()),
                "Destination not visible. Resumed routes never click.");
            ensure!(!self.pause_after_click,
                "The new target is not visible after the approved click. No further clicks.");
            ensure!(
                !manual_only || redirected,
                "The control is not visible here. No input was sent."
            );
            ensure!(
                !self.suppress_route_replay,
                "The new target is not visible here. No further input was sent."
            );
            ensure!(
                !redirected,
                "The new target is not visible here. The pending click was skipped."
            );
            ensure!(
                candidates.is_empty(),
                "The destination is in a different region. {}",
                match_hint(&f, &candidates, route.role.as_deref(), None, false)
            );
            ensure!(
                route.role.is_none(),
                "No matching button or link of the requested type is visible. Check the control name and type."
            );
            ensure!(
                !has_destination(&f),
                "Only the window title matched. Bring the control into view."
            );
            // Location questions and spoken Find can only point.
            ensure!(
                !route.window_question
                    && route.verb != Verb::Locate
                    && (self.origin != Origin::Voice || route.verb != Verb::Find),
                "No matching visible control. Check the label and try again."
            );
            ensure!(
                !across || prior + used.len() < LIMIT,
                "Reached the shared five-click limit across apps."
            );
            if used.len() >= LIMIT || visited.contains(&f.content_identity()) {
                const STOP: &str = "Navigation limit or repeated view. No further clicks.";
                // Keep the last manual note for the receipt, but never attach it to a later click.
                if just_resumed {
                    if let Some(note @ (MANUAL_UNCHANGED | MANUAL_UNKNOWN)) = manual_note {
                        bail!("{note} {STOP}");
                    }
                }
                bail!(STOP);
            }
            visited.push(f.content_identity());
            // An extra disclosure consumes a click, never a named waypoint.
            // Even an unusable exact match must go through the strict checks below.
            let wanted = route.via.get(next_named);
            let replan =
                route.adaptive && !wanted.is_some_and(|w| f.targets.iter().any(|t| name(t) == *w));
            ensure!(
                !replan || *replans < REPLAN_LIMIT,
                "Reached the two-step replanning limit. No further clicks."
            );
            let reviewed_path = typed_window && !route.via.is_empty() && used.len() > manual;
            const FRESH: &str = "Check the intended window. If the control is visible, type a new question like “Where is X in this window?” Replace X with its visible name. I’ll only point.";
            if !route.via.is_empty() && wanted.is_none() && !replan {
                const END: &str = "The requested path ended without revealing the destination.";
                if reviewed_path {
                    bail!("{END} {FRESH}");
                }
                bail!(END);
            }
            let topic = route.destination.split_once(' ').map(|(first, _)| first);
            let targeted = |t: &Target| {
                matches!(t.role.as_str(), "AXButton" | "button") && topic.is_some_and(|word| word.chars().count() >= 4
                    && matches!(name(t).split_once(' '), Some(("show" | "expand", rest)) if rest == word))
            };
            let prefer_topic = (route.verb == Verb::Discover
                || (across && route.verb == Verb::Find && route.via.is_empty()))
                && f.targets.iter().any(targeted);
            let named = wanted.filter(|_| !replan && !prefer_topic);
            // Nearby spans can rule out a disclosure, never prove one. Keep an
            // unsafe topic candidate selected so More cannot replace it.
            let mut candidates = f.targets.iter().filter(|t| {
                if prefer_topic {
                    return targeted(t);
                }
                let n = name(t);
                match named {
                    Some(w) => *w == n,
                    None => matches!(
                        n.as_str(),
                        "more"
                            | "more options"
                            | "show sidebar"
                            | "show navigation"
                            | "show more"
                            | "open menu"
                            | "show menu"
                            | "expand sidebar"
                            | "all tools"
                    ),
                }
            });
            let next = candidates.next();
            if next.is_none() && can_offer {
                if let Ok(identity) = recovery_identity(&f) {
                    return Ok(Outcome::Stalled(f.window, Stall::Missing(identity)));
                }
            }
            if next.is_none() && named.is_some() && reviewed_path {
                bail!("The next named button is missing. {FRESH}");
            }
            let t = next.context(if route.verb == Verb::Discover {
                    "No clear way to reveal it. Bring the control into view."
                } else {
                    NO_STEP
                })?;
            let label = name(t);
            ensure!(
                !replan || !route.via.contains(&label),
                "Cannot skip ahead to a later named button."
            );
            ensure!(!prior_labels.contains(&label), "The previous click did not reveal this button. Check the window before continuing.");
            ensure!(
                candidates.next().is_none()
                    && (!prefer_topic || !topic.is_some_and(guard::calendar_topic))
                    && !used.contains(&label)
                    && !t.editable
                    && visible(&f, t)
                    && matches!(t.role.as_str(), "AXButton" | "button")
                    && !guard::danger(&t.label)
                    && !guard::danger(&t.context),
                UNSAFE_STEP
            );
            let step = Step::new(format!("Click {}", t.label));
            let pick = agent::window_pick(&t.id);
            let action = Action::resolve(&f, &step, &pick)?;
            ensure!(
                matches!(action.gesture, Gesture::Click) && action.target == *t,
                "Navigation target changed."
            );
            if named.is_none() && guard::risky_disclosure(&f, t) {
                if can_offer && self.progress.is_some_and(|(done, total)| done + 1 == total) {
                    if let Ok(identity) = recovery_identity(&f) {
                        return Ok(Outcome::Stalled(f.window, Stall::Blocked(identity)));
                    }
                }
                bail!(UNSAFE_STEP);
            }
            if route.verb == Verb::Find
                && !across
                && route.app.is_none()
                && !route.adaptive
                && route.via.is_empty()
                && f.targets
                    .iter()
                    .any(|other| other.id != t.id && targeted(other) && visible(&f, other))
            {
                ensure!(
                    self.typed_console
                        && self.literal_find
                        && self.origin == Origin::Local
                        && self.mode == Mode::Drive
                        && c.p.screen
                        && self.engine.device.supports().platform == "macos"
                        && self.resume_source.is_none()
                        && route.role.is_none()
                        && route.region.is_none()
                        && route.follow_up.is_none()
                        && !redirected
                        && prior == 0
                        && used.is_empty()
                        && self.engine.lock.sequence() == self.start_sequence
                        && self.engine.preferences() == *c.p,
                    "Multiple possible buttons. Add “via” followed by one button name after “in this window”, or reveal the control manually and try again."
                );
                self.suppress_route_replay = true;
                self.progress = Some((0, 1));
                let card = Review {
                    nonce: Uuid::new_v4().to_string(),
                    req_id: self.id.clone(),
                    label: "Your turn".into(),
                    context: "This window only".into(),
                    reason: "Multiple possible buttons. Reveal the control manually, then resume, or change the target. I’ll only look.".into(),
                    details: String::new(),
                    probability: 0.,
                    rect: Rect::default(),
                    expires: 0,
                };
                let window = Some((pin.window.pid, pin.window.id));
                let Err(error) = self
                    .review_card(card, window, ReviewKind::Manual, None, Vec::new())
                    .await
                else {
                    bail!("Expected a manual step.");
                };
                let ManualResume(step, target) = error.downcast::<ManualResume>()?;
                if let Some(target) = target {
                    route = target.0;
                    redirected = true;
                }
                verifying = Some(step);
                manual = 1;
                manual_before = manual_observation(&f);
                prior_labels = f.targets.iter().map(name).collect();
                self.update_progress("running", "Checking the visible control only");
                continue;
            }
            self.step = prior + used.len() + 1;
            let detail = if replan {
                "Review a route change to reveal the missing control"
            } else {
                "Review the next navigation button"
            };
            if across {
                self.update_progress("running", detail);
            } else {
                self.report(used.len(), LIMIT + 1, "running", detail);
            }
            self.sequence_started = true;
            let mut checks = agent::ActionChecks::default();
            checks.seek = true;
            checks.replan = replan;
            checks.steerable = self.resume_source.is_none()
                && match route.verb {
                    Verb::Expect => false,
                    Verb::Discover => self.typed_console && self.origin == Origin::Local,
                    _ => true,
                };
            checks.pausable = self.typed_console && self.origin == Origin::Local
                && c.p.vessel == crate::settings::Vessel::Local
                && self.mode == Mode::Drive && c.p.local_only && c.p.screen
                && self.engine.device.supports().platform == "macos"
                && !across && prior == 0 && used.is_empty() && !redirected
                && route.app.is_none() && route.follow_up.is_none()
                && matches!(route.verb, Verb::Navigate | Verb::Find)
                && self.engine.lock.sequence() == self.start_sequence
                && self.engine.preferences() == *c.p;
            let named = wanted.is_some();
            self.manual_review = verifying.zip(sequence);
            let result = self
                .execute_agent_action(c, &mut f, &step, &pick, &action, checks)
                .await;
            self.manual_review = None;
            verifying = match result {
                Ok(Some(preview)) => return Ok(Outcome::Preview(preview)),
                Ok(None) => None,
                Err(error) if error.is::<InterruptedBeforeInput>() => {
                    let e = self.engine;
                    // Only the first review of a single, unchanged, typed native route.
                    // The review and its approval are the only allowed interlock transitions.
                    let seq = self.start_sequence.wrapping_add(2);
                    if !self.typed_console
                        || across
                        || prior != 0
                        || !used.is_empty()
                        || redirected
                        || route.app.is_some()
                        || route.verb != Verb::Navigate
                        || route.adaptive
                        || route.after_expect.is_some()
                        || route.click_expected
                        || route.follow_up.is_some()
                        || route.via.len() > 1
                        || route.region.is_some()
                        || route.role.is_some()
                        || !c.p.local_only
                        || c.p.vessel != crate::settings::Vessel::Local
                        || !c.p.screen
                        || self.mode != Mode::Drive
                        || !native_preview_frame(&f)
                        || action.target.role != "AXButton"
                        || self.safe_finish_frame(&f).is_err()
                        || guard::danger(&route.destination)
                        || guard::injected(&route.destination)
                        || !e.device.drive_ready()
                        || e.preferences() != *c.p
                    {
                        return Err(error);
                    }
                    let slot = e.interrupted.clone();
                    let until = Instant::now() + Duration::from_secs(45);
                    {
                        let mut pending = slot.lock().unwrap();
                        ensure!(
                            e.lock.live(self.ticket) && e.lock.sequence() == seq,
                            "Stopped"
                        );
                        *pending = Some(InterruptedRoute {
                            until,
                            sequence: seq.wrapping_add(2), // Finish this run and begin the preview.
                            settings: signature((c.p, e.device.permissions())),
                            window: f.window.clone(),
                            identity: signature((f.identity(), &f.scene_signals)),
                            destination: route.destination,
                            target: signature(&action.target),
                        });
                    }
                    tokio::spawn(async move {
                        tokio::time::sleep_until(until.into()).await;
                        let mut pending = slot.lock().unwrap();
                        if pending.as_ref().is_some_and(|p| p.until == until) {
                            pending.take();
                        }
                    });
                    bail!("{error} Within 45 seconds, type “{PREVIEW}” for a read-only check.")
                }
                Err(error) if error.is::<ManualResume>() => {
                    let ManualResume(step, target) = error.downcast::<ManualResume>()?;
                    if let Some(target) = target {
                        self.suppress_route_replay = true;
                        route = target.0;
                        redirected = true;
                    }
                    Some(step)
                }
                Err(error) => {
                    let redirect = error.downcast::<Redirect>()?;
                    // Only a valid redirect from the new review can reach
                    // this branch. Its target starts with fresh observations.
                    verifying = None;
                    self.suppress_route_replay |= route.verb == Verb::Discover;
                    route = redirect.0;
                    redirected = true;
                    if across {
                        self.update_progress(
                            "running",
                            "Skipped click. Looking for the new target",
                        );
                    } else {
                        self.report(
                            used.len(),
                            used.len() + 1,
                            "running",
                            "Skipped click. Looking for the new target",
                        );
                    }
                    self.check_drive_mode()?;
                    f = self
                        .agent_observation(false, Some((pin.window.pid, pin.window.id)))
                        .await?;
                    continue;
                }
            };
            if route.verb == Verb::Expect {
                return self.finish_expected(c, &pin, route, None).await;
            }
            if replan {
                *replans += 1;
            } else if named {
                next_named += 1;
            }
            used.push(label);
            if verifying.is_some() {
                manual += 1;
                manual_before = manual_observation(&f);
                manual_note = Some(MANUAL_UNKNOWN);
                self.update_progress(
                    "running",
                    "Checking your step. If paused, select Resume within the original 45 seconds.",
                );
                prior_labels = f.targets.iter().map(name).collect();
                continue;
            }
            let after = {
                if self.pause_after_click {
                    self.open_route(c, &pin)?;
                }
                let (verified, after) = self
                    .verify_agent_action(c, &mut f, &action, &pick, None, true)
                    .await?;
                ensure!(
                    (!self.pause_after_click || verified) && after.content_identity() != f.content_identity(),
                    "No verified progress. I won't click again."
                );
                // A changing counter or unrelated update is not evidence that
                // the reviewed button worked. Require a newly revealed choice.
                prior_labels.clear();
                if !verified {
                    prior_labels.extend(f.targets.iter().map(name));
                }
                after
            };
            pin.after_disclosure(used.last().map(String::as_str), &after);
            f = after;
        }
    }
}

#[test]
fn phase62_expired_choice_is_rejected_before_observation() {
    let (_stop, stops) = tokio::sync::watch::channel(());
    let parse_find_test_route = || {
        let Some(Task::Navigate(mut routes)) = parse("Find Preview in this window") else {
            panic!("missing Find route");
        };
        routes.pop().unwrap()
    };
    let pending = |selected| FindChoice {
        route: parse_find_test_route(),
        proof: Box::new(FindProof {
            at: Instant::now() - Duration::from_secs(60),
            stops: stops.clone(),
            pin: Pin {
                window: WindowInfo::default(),
                document: None,
                page_digest: String::new(),
                source: String::new(),
                url: String::new(),
            },
            pair: Default::default(),
            selected,
        }),
    };
    assert!(resolve_find("the button", Some(pending(None))).is_err());
    assert!(resolve_find("No, the other one", Some(pending(Some(1)))).is_err());
    assert!(!is_voice_locator("the link instead"));
    for goal in ["the other one", "No, the other one", "not the link", "the left button"] {
        assert!(resolve_find(goal, None).unwrap().is_none(), "{goal}");
        assert!(!is_voice_locator(goal), "{goal}");
    }
    for goal in ["Okay, the link", "Yes, the left one", "the first button"] {
        assert!(resolve_find(goal, None).is_err(), "{goal}");
    }
    for goal in ["Stop, the link", "never mind, the left one", "Okay, nevermind, the link",
                 "don't pick the button", "not not the link"] {
        assert!(choice(goal).is_none(), "{goal}");
    }
}

#[test]
fn phase66_regional_questions_stay_in_one_window() {
    for question in [
        "Show me the Preview link in the top right.",
        "Where’s the Preview link in top-right?",
        "Where's the Preview link in the top right, please?",
    ] {
        let Some(Task::Navigate(routes)) = parse(question) else {
            panic!("missing locator: {question}");
        };
        assert!(is_voice_locator(question));
        assert_eq!(routes.len(), 1);
        let route = &routes[0];
        assert_eq!(route.region.as_deref(), Some("top right"));
        assert_eq!(route.role.as_deref(), Some("link"));
        assert!(route.app.is_none() && route.via.is_empty());
    }
    for bad in [
        "Show me the Preview link in the top right and click it",
        "Where’s the Preview link in the middle-right via More?",
        "Show me the Preview link in the top-right in Terminal",
        "Where's the Preview link in the far right?",
        "Show me the Preview link in the top right or bottom left",
    ] {
        assert!(matches!(parse(bad), Some(Task::Invalid(_))), "{bad}");
    }
}

#[test]
fn phase64_scoped_questions_are_not_searches_or_steps() {
    let Some(Task::Navigate(routes)) =
        parse("Where’s the Preview link in the top right in this window?")
    else {
        panic!("missing locator");
    };
    assert_eq!(routes[0].region.as_deref(), Some("top right"));
    assert_eq!(routes[0].role.as_deref(), Some("link"));
    assert!(routes[0].app.is_none() && routes[0].via.is_empty());
    assert!(is_voice_locator(
        "Where's the Downloads button in Safari, please?"
    ));
    for question in [
        "Show me drones in Safari",
        "Show me how to use the Downloads button in Safari",
        "Where is the Preview link?",
        "Where is the Export button in the top right?",
    ] {
        assert!(parse(question).is_none(), "{question}");
    }
    for question in [
        "Show me the Downloads button in Safari and click it",
        "Show me the Save or Cancel button in Safari",
        "Where is the Preview link in the kitchen in this window?",
        "Where is the Search button in Notes via More?",
        "Show me the Search link in UnknownApp",
        "Where is the Open File button in Safari?",
    ] {
        assert!(
            matches!(parse(question), Some(Task::Invalid(_))),
            "{question}"
        );
    }
}

#[test]
fn phase81_find_one_scoped_control_without_starting_a_search() {
    for (goal, app, region) in [
        ("Find the Downloads button in Safari.", Some("Safari"), None),
        (
            "Find the Downloads button in Safari in the top-right",
            Some("Safari"),
            Some("top right"),
        ),
        (
            "Find the Downloads button in the top right in Safari",
            Some("Safari"),
            Some("top right"),
        ),
        ("Find the Downloads button in this window", None, None),
        (
            "Find the Downloads button in this window in the center",
            None,
            Some("center"),
        ),
        (
            "Find the Downloads button in the center",
            None,
            Some("center"),
        ),
    ] {
        let Some(Task::Navigate(routes)) = parse(goal) else {
            panic!("{goal}")
        };
        assert_eq!(routes.len(), 1);
        let route = &routes[0];
        assert_eq!(route.app, app);
        assert_eq!(route.destination, "downloads");
        assert_eq!(route.role.as_deref(), Some("button"));
        assert_eq!(route.region.as_deref(), region);
        assert!(route.via.is_empty() && route.voice_locator());
    }
    for bad in [
        "Find the Downloads button in Safari and click it",
        "Find the Preview link in Notes in the kitchen",
        "Find the Preview link in Notes in the center then click Save",
        "Find the Preview link in Notes in the center in the top left",
        "Find the Preview link in Notes via More",
        "Find the Downloads button in Safari and save the link in Notes",
    ] {
        assert!(matches!(parse(bad), Some(Task::Invalid(_))), "{bad}");
    }
    for other in [
        "Find reports in Notes",
        "Find the download link in my email",
        "Find the reset link in Gmail",
        "Find the release link in the Rust docs",
        "Find the download link in Safari for Rust 1.90",
        "Find the Downloads button in UnknownApp",
        "Find the warranty policy on this site and save the link in Notes",
        "Find the warranty policy on this site then save the link in Notes",
    ] {
        assert!(parse(other).is_none(), "{other}");
    }
}

#[test]
fn phase81_preserves_literal_checkbox_and_explicit_navigation() {
    let Some(Task::Navigate(routes)) = parse("Find the Preview as a link in this window") else {
        panic!("missing role retry")
    };
    assert_eq!(routes[0].role.as_deref(), Some("link"));
    assert_eq!(routes[0].destination, "the preview");
    for (goal, literal) in [
        (
            "Find the Remember me checkbox in this window",
            "the remember me checkbox",
        ),
        (
            "Find the Preview button in this window via Tools",
            "the preview button",
        ),
        ("Find Copy link in this window", "copy link"),
    ] {
        let Some(Task::Navigate(routes)) = parse(goal) else {
            panic!("{goal}")
        };
        assert_eq!(routes[0].destination, literal);
        assert_eq!(routes[0].role, None);
        assert_eq!(routes[0].via.is_empty(), !goal.contains(" via "));
    }
}

#[test]
fn phase94_scope_first_and_possessive_preserve_the_same_find_route() {
    for (goal, app, area) in [
        ("In Safari, find the Downloads link", Some("Safari"), None),
        ("In T3 Code, find the Downloads link", Some("T3 Code"), None),
        ("Show me T3 Code’s Downloads link", Some("T3 Code"), None),
        ("Where’s Safari’s Downloads link?", Some("Safari"), None),
        (
            "Could you show me Google Chrome's Downloads link in the top right?",
            Some("Google Chrome"),
            Some("top right"),
        ),
        (
            "In this window show me the Downloads link in the top-right",
            None,
            Some("top right"),
        ),
    ] {
        let Some(Task::Navigate(routes)) = parse(goal) else {
            panic!("{goal}")
        };
        assert_eq!(routes.len(), 1);
        let route = &routes[0];
        assert!(route.voice_locator() && route.via.is_empty());
        assert_eq!(route.app, app);
        assert_eq!(route.region.as_deref(), area);
        assert_eq!(route.role.as_deref(), Some("link"));
        assert_eq!(route.destination, "downloads");
    }
    // Numeric aliases must still pass the sensitive-window check.
    assert!(matches!(parse("Show me iTerm2’s Downloads link"), Some(Task::Invalid(_))));
    for label in ["Copy Link", "Zoom In", "Sign In"] {
        let goal = format!("In Safari, show me the {label} button");
        let Some(Task::Navigate(routes)) = parse(&goal) else {
            panic!("{goal}")
        };
        assert_eq!(routes[0].destination, label.to_lowercase());
    }
    for other in [
        "Where’s UnknownApp’s Downloads link?",
        "Find my friend's profile link",
        "In UnknownApp, show me the Search button",
    ] {
        assert!(parse(other).is_none(), "{other}");
    }
    for bad in [
        "In Safari, show me the Downloads link then click it",
        "Where is Safari's Downloads link in Notes?",
        "In Notes, find the Search button or Delete button",
        "Show me Safari's Downloads link in the top right via More",
    ] {
        assert!(matches!(parse(bad), Some(Task::Invalid(_))), "{bad}");
    }
    for other in [
        "In Safari, find weather for Saturday",
        "Where is New York's train station?",
    ] {
        assert!(parse(other).is_none(), "{other}");
    }
}

#[test]
fn phase118_window_questions_do_not_allow_a_path_or_action() {
    for goal in [
        "Where is Preferences via More in this window?",
        "Where’s Preferences or Tools in this window?",
        "Where can I find Preferences in this window then click it?",
        "Where is the Delete button in this window and send?",
        "Where is Open Notes in this window?",
        "Where can I find Preferences in Safari in this window?",
    ] {
        assert!(matches!(parse(goal), Some(Task::Invalid(_))), "{goal}");
    }
    assert!(parse("Where is New Hartford?").is_none());
    assert!(matches!(parse("Where is Sign In in this window?"), Some(Task::Invalid(_))));
    for label in ["Zoom In", "Save As", "Save As PDF", "Log In with Google", "Save As a Copy", "Text Size", "Text Color"] {
        let goal = format!("Where is {label} in this window?");
        let Some(Task::Navigate(routes)) = parse(&goal) else { panic!("{goal}") };
        assert_eq!(routes[0].destination, label.to_lowercase());
        assert!(routes[0].voice_locator() && routes[0].app.is_none());
    }
}

#[test]
fn phase120_region_before_or_after_window_is_point_only() {
    for &area in explicit::REGIONS.iter().flatten() {
        for scope in [format!("in the {area} in this window"), format!("in this window in the {}", area.replace(' ', "-"))] {
            let goal = format!("Where’s Zoom In {scope}?");
            let Some(Task::Navigate(routes)) = parse(&goal) else { panic!("{goal}") };
            assert_eq!(routes[0].destination, "zoom in");
            assert_eq!(routes[0].region.as_deref(), Some(area));
            assert!(routes[0].voice_locator() && routes[0].app.is_none());
        }
    }
    let Some(Task::Navigate(routes)) =
        parse("Where can I find the Preview link in this window in the top right?")
    else { panic!("missing scoped link") };
    assert_eq!(routes[0].destination, "preview");
    assert_eq!(routes[0].role.as_deref(), Some("link"));
    assert_eq!(routes[0].region.as_deref(), Some("top right"));
    assert!(routes[0].app.is_none());
    for goal in [
        "Where is More via Tools in this window in the center?",
        "Where can I find More in Notes in the center in this window?",
        "Where is More in the center in this window in the top right?",
        "Where is More in this window in the bottom right then click it?",
        "Where is More in this window in Notes?",
    ] {
        assert!(matches!(parse(goal), Some(Task::Invalid(_))), "{goal}");
    }
}

#[test]
fn phase125_only_two_named_app_role_lookups_are_voice_locators() {
    let goal = "Find the Preview button in Notes, then find the General link in Reminders";
    assert!(is_voice_locator(goal));
    for invalid in [
        "Find the Preview button in Notes, then find the General link in Notes",
        "Find the Preview button in Notes, then find the General link in this window",
        "Find the Preview button in Notes, then find the General link in Reminders via More",
        "Navigate across apps: find Preview in Notes then find General in Reminders",
        "Find the Preview button in Notes, then find the General link in Reminders, then find the Help link in Safari",
    ] {
        assert!(!is_voice_locator(invalid), "{invalid}");
    }
}

#[test]
fn phase155_ordinary_language_and_direct_requests_keep_their_meaning() {
    for text in [
        "Help me get to work",
        "Explain how to get to Notifications",
        "Write a note about Notifications",
        "Click Settings",
    ] {
        assert!(parse(text).is_none(), "{text}");
    }
    let Some(Task::Navigate(routes)) = parse("Navigate in this window to Notifications via More")
    else {
        panic!()
    };
    assert!(routes[0].verb == Verb::Navigate);
    assert_eq!(routes[0].via, ["more"]);
}

#[test]
fn phase155_travel_chat_and_destination_boundaries() {
    for text in [
        "Help me get to the bank by 5pm",
        "Help me get to appearances on time",
        "Help me get to the post office",
        "Help me get to post office by noon",
        "Help me get to notificationstown",
    ] {
        assert!(parse(text).is_none(), "{text}");
        assert!(conversational(text), "{text}");
    }
    for text in [
        "Help me get to Notifications, then delete this",
        "Help me get to Appearance: click Save",
        "Help me get to Notifications/Privacy",
        "Help me get to Appearance—then open Files",
        "Help me get to delete this file",
        "Help me get to the post office then delete this file",
        "Help me get to Delete Account",
        "Help me get to Payment in this window",
    ] {
        assert!(matches!(parse(text), Some(Task::Invalid(_))), "{text}");
    }
    for text in ["Help me get to Notifications!", "Help me get to Appearance?"] {
        assert!(matches!(parse(text), Some(Task::Navigate(_))), "{text}");
    }
}

#[test]
fn phase162_last_instant_change_has_its_own_verification_deadline() {
    let end = Instant::now() + Duration::from_secs(45);
    let mut offer = RouteSteer {
        ticket: 1, id: "test".into(), revision: "one".into(), settings: String::new(),
        sequence: 1, window: (1, 1), until: end, queued: None, applied: false,
        may_show: false, console_owned: false,
    };
    let change = || Redirect::parse("General", &guard::Redactor::default()).unwrap();
    assert!(offer.queue(change(), end).is_err());
    let accepted = end - Duration::from_nanos(1);
    offer.queue(change(), accepted).unwrap();
    assert_eq!(offer.until, accepted + Duration::from_secs(10));
    assert!(offer.queue(change(), end).is_err());
}

#[test]
fn phase174_recheck_skipped_is_one_reserved_command() {
    for goal in ["Recheck skipped Safari", "recheck skipped safari.", "RECHECK SKIPPED SAFARI!"] {
        assert_eq!(recovery_request(goal), Some(Recovery::Recheck("Safari")));
    }
    for goal in ["Recheck skipped Safari and click Downloads", "Recheck skipped Safari, then go back",
        "Recheck skipped Safari—click it", "Recheck skipped Safari…", "Recheck skipped Safari；open Notes",
        "Recheck skipped Safari\nnow", "Recheck skipped Safari via Tools", "Recheck skipped: Safari",
        "Recheck skipped Safari??", "Recheck skipped Safari/Notes", "Recheck skipped Safari or Chrome"] {
        assert_eq!(recovery_request(goal), Some(Recovery::Invalid), "{goal}");
    }
    for goal in ["Check Weather again tomorrow", "Check Mail again", "Check Safari again",
        "Check the forecast again", "Check Safari settings", "Recheck Safari", "Recheck skippedness"] {
        assert_eq!(recovery_request(goal), None, "{goal}");
    }
}

#[test]
fn phase163_recovery_grammar_reserves_only_corrections() {
    for goal in ["Look for resources", "Look for documents instead of photos", "Skip the introduction",
        "Skip Safari tips", "Skip Chrome extensions", "Skip ahead", "Look for the word insteadness"] {
        assert_eq!(recovery_request(goal), None, "{goal}");
    }
    for goal in ["skip  Chrome.", "SKIP Google Chrome?", " skip\tchrome! "] {
        assert_eq!(recovery_request(goal), Some(Recovery::Skip("Google Chrome")));
    }
    for goal in ["Look for  History instead!", "LOOK FOR History  instead.", "Look for History instead?"] {
        assert_eq!(recovery_request(goal), Some(Recovery::Find("history".into())));
    }
}

#[test]
fn phase203_polite_skip_requires_one_supported_app() {
    for goal in ["Please skip Google Chrome!", "please  skip\tChrome", "Skip Chrome please",
        "Please, skip Chrome", "Please skip, Chrome", "Please, skip, Chrome"] {
        assert_eq!(recovery_request(goal), Some(Recovery::Skip("Google Chrome")));
    }
    for goal in ["Please, look for History instead", "Please look for History instead!"] {
        assert_eq!(recovery_request(goal), Some(Recovery::Find("history".into())));
    }
    for goal in ["Please look for History instead then click More", "please skip", "please skip Safari and open Notes", "please skip Safari; click",
        "please skip Safari please", "please skip Safari now", "please\nskip Safari",
        "Please, skip Safari then open Mail", "Please skip, Safari then open Mail",
        "Please, skip, Safari; open Mail", "Please, skip", "Please skip, Safari now",
        "skip Safari please then open Mail", "please skip Safari!!"] {
        assert_eq!(recovery_request(goal), Some(Recovery::Invalid), "{goal}");
    }
    for goal in ["Please skip the introduction", "Please skip Safari tips", "Please skip Chrome extensions",
        "Please, skip Safari tips", "Please skip, Chrome extensions", "Please, look for History instead of Favorites",
        "Please look for History"] {
        assert_eq!(recovery_request(goal), None, "{goal}");
    }
}

#[test]
fn phase173_location_questions_match_take_routes() {
    for (goal, target) in [
        ("Show me where Preferences is in this window", "Preferences"),
        ("Can you show me where Preferences is in the top left in this window?", "Preferences in the top left"),
        ("Show me where the Preferences button is in this window in the top left", "Preferences as a button in the top left"),
        ("Where do I find Preferences in this window?", "Preferences"),
        ("Where would I find the Downloads link in this window?", "Downloads as a link"),
        ("I can't find Preferences in this window", "Preferences"),
        ("I can’t find Preferences in this window.", "Preferences"),
        ("I cannot find Preferences in this window", "Preferences"),
    ] {
        let Some(Task::Navigate(routes)) = parse(goal) else { panic!("{goal}") };
        let Some(Task::Navigate(expected)) = single(&format!("Take me to {target} in this window")) else { panic!("{target}") };
        let [r] = routes.as_slice() else { panic!("{goal}") };
        assert!(r.verb == Verb::Locate && r.app.is_none() && !r.adaptive && r.via.is_empty());
        assert_eq!(r.destination, expected[0].destination);
        assert_eq!(r.region, expected[0].region);
        assert_eq!(r.role, expected[0].role);
        assert!(!r.allows_voice(Mode::Drive));
    }
    for goal in ["Show me where the Pricing link is", "Show me where the pricing is on this site",
        "Don't show me where Preferences is in this window", "Where do I find a good drone on Amazon",
        "I can't find my keys", "Where do I find Preferences in this windowless room"] {
        assert!(parse(goal).is_none(), "{goal}");
    }
    for goal in ["Show me where Delete is in this window", "Show me where Preferences in this window",
        "Show me where Settings or Help is in this window", "I cannot find Settings instead in this window",
        "Where do I find Preferences in this window via Tools", "I can't find click Save in this window",
        "I cannot find Safari in this window", "Show me where Preferences in Safari is in this window",
        "Where do I find “Save As…” in this window", "Where would I find \"Export\" in this window",
        "Show me where Pref\nerences is in this window", "I can't find canary-fictional in this window",
        "I can't find Preferences in the sidebar in this window", "I cannot find Preferences in this window, don't click it",
        "Show me where Preferences is in this window and click it", "Where do I find Preferences in this window then open it",
        "Where do I find Settings in this window in the top right in the top left",
        "Where do I find the Preferences checkbox in this window"] {
        assert!(matches!(parse(goal), Some(Task::Invalid(_))), "{goal}");
    }
}

#[test]
fn phase165_scoped_aliases_match_take_routes_and_keep_voice_limits() {
    for (goal, end) in [
        ("Go to Preferences in this window", "Preferences in this window"),
        ("Okay, could you get me to Appearance in this window please?", "Appearance in this window"),
        ("Bring me to Downloads in this window", "Downloads in this window"),
        ("Go to Preferences in this window via Tools then Options", "Preferences in this window via Tools then Options"),
        ("Head to Downloads in the top right in this window", "Downloads in the top right in this window"),
        ("Jump to Settings in this window as a link", "Settings as a link in this window"),
        ("Go to Settings as a button in this window", "Settings as a button in this window"),
    ] {
        let Some(Task::Navigate(routes)) = parse(goal) else { panic!("{goal}") };
        let Some(Task::Navigate(expected)) = single(&format!("Take me to {end}")) else { panic!("{end}") };
        let [r] = routes.as_slice() else { panic!("{goal}") };
        assert!(r.app.is_none() && !r.adaptive && r.verb == Verb::Take);
        assert_eq!(r.destination, expected[0].destination);
        assert_eq!(r.via, expected[0].via);
        assert_eq!(r.region, expected[0].region);
        assert_eq!(r.role, expected[0].role);
        assert!(!r.allows_voice(Mode::Drive));
    }
    for phrase in ["Skip Safari tips please", "Skip, Safari tips", "Skip the introduction now",
        "Look for documents instead of photos", "Look for History, instead of Geography"] {
        assert_eq!(recovery_request(phrase), None);
    }
    for goal in ["Go to YouTube", "Go to amazon and find me a good drone on the site",
        "Go to the next tab", "Go to Safari and search for lunar eclipse",
        "Go to Preferences on this site", "Go to the next tab in this windowless room"] {
        assert!(parse(goal).is_none(), "{goal}");
    }
    for goal in ["Head to Downloads in the sidebar in this window",
        "Get me to Settings or Help in this window", "Go to Settings in this window instead",
        "Go to Settings in this window via Tools then Tools", "Go to Settings in this window via Delete",
        "Go to Preferences in this window and delete it", "Go to Delete in this window",
        "Go to Settings in this window via More then File then View then Options then Tools then Help",
        "Go to in this window as a link", "Go to Settings instead in this window",
        "Go to Settings in this window via click More", "Go to Settings in this window as a field", "Go to Settings in this window via More instead",
        "No, go to Settings in this window", "Actually, bring me to Settings in this window",
        "I meant jump to Settings in this window", "Go to Pref\nerences in this window",
        "Go to canary-fictional in this window", "Go to Preferences in Safari in this window"] {
        assert!(matches!(parse(goal), Some(Task::Invalid(_))), "{goal}");
    }
}

#[test]
fn phase166_loading_never_has_a_find_identity() {
    assert!(Stall::Loading.find_identity().is_err());
    assert_eq!(Stall::Missing("verified".into()).find_identity().unwrap(), "verified");
}

#[test]
fn phase167_only_unique_unchanged_native_controls_hold() {
    let mut f = Frame {
        source: "Accessibility".into(),
        window: WindowInfo {
            app: "Notes".into(), id: 500, pid: 50,
            bounds: Rect { x: 0., y: 0., w: 500., h: 400. },
            ..Default::default()
        },
        targets: vec![Target {
            label: "Downloads".into(), role: "AXButton".into(),
            rect: Rect { x: 50., y: 60., w: 100., h: 30. },
            ..Default::default()
        }],
        ..Default::default()
    };
    f.index().unwrap();
    let proof = LegProof::new(&f, &f.targets[0]);
    assert_eq!(proof.classify(&f), "held");
    let mut moved = f.clone();
    moved.targets[0].rect.x += 1.;
    assert_eq!(proof.classify(&moved), "changed");
    let mut missing = f.clone();
    missing.targets.clear();
    assert_eq!(proof.classify(&missing), "changed");
    let mut duplicate = f.clone();
    duplicate.targets.push(f.targets[0].clone());
    assert_eq!(proof.classify(&duplicate), "changed");
    assert_eq!(LegProof::new(&duplicate, &duplicate.targets[0]).classify(&duplicate), "changed");
    for role in ["AXSheet", "AXDialog", "AXMenu", "AXBusyIndicator", "AXProgressIndicator"] {
        let mut blocked = f.clone();
        blocked.scene_signals.push(Target { role: role.into(), ..Default::default() });
        assert_eq!(proof.classify(&blocked), "unavailable");
    }
    f.controls_capped = true;
    assert_eq!(proof.classify(&f), "unavailable");
    f.controls_capped = false;
    f.window.id += 1;
    assert_eq!(proof.classify(&f), "unavailable");
}

#[test]
fn phase167_rechecks_append_to_the_existing_receipt() {
    let receipt = "1. top left. 2. middle right. I used one extra step. You took over 1 step.";
    let mut answer = receipt.to_owned();
    append_recheck(&mut answer, "Notes", "changed");
    assert_eq!(answer, format!("{receipt} Notes changed since arrival."));
}

#[test]
fn phase190_expired_offer_and_reserved_resume_grammar() {
    let mut slot = RouteSlot {
        generation: 7,
        point: None,
        recent_point: false,
        offer: Some(RemainingRoute {
            until: Instant::now(), sequence: 5, settings: String::new(),
            app: "Notes", window: WindowInfo::default(), hops: LIMIT, legs: Vec::new(),
        }),
    };
    assert!(slot.take().1.is_none());
    assert!(slot.offer.is_none());
    assert_eq!(slot.generation, 8);
    for text in [RESUME, "resume app route.", "Resume the app route", "Resume app routes",
        "then resume-app-route and click", "Resume\napp route", "RESUME APP ROUTE, then open Notes"] {
        assert!(resume_request(text), "{text}");
    }
    for text in ["Resume app plan", "Resume", "Resume interrupted navigation",
        "Point to resources for visually impaired users", "Explain how the app routes requests"] {
        assert!(!resume_request(text), "{text}");
    }
}

#[tokio::test]
async fn phase190_direct_research_consumes_offer_but_keeps_query_as_data() {
    let (rt, _dir) = crate::engine::local_no_screen_runtime();
    rt.remaining_route.lock().unwrap().offer = Some(RemainingRoute {
        until: Instant::now() + Duration::from_secs(120), sequence: 5, settings: String::new(),
        app: "Notes", window: WindowInfo::default(), hops: 0, legs: Vec::new(),
    });
    let offline = rt.preferences().require_network().unwrap_err().to_string();
    let result = rt.voice_research("how do I resume app routes in Remix", "search", None).await;
    assert!(rt.remaining_route.lock().unwrap().offer.is_none());
    assert_eq!(result.unwrap_err().to_string(), offline);
}

#[test]
fn phase191_natural_cross_app_corpus() {
    let mut total = 0;
    let mut accepted = 0;
    let mut equivalent = 0;
    for opening in ["Find", "Find the", "Where is", "Where’s", "Where can I find", "Show me"] {
        for apps in [&["Notes", "Calendar"][..], &["Safari", "Chrome"],
            &["Preview", "TextEdit", "Finder"], &["Notes", "Calendar", "Finder", "Preview"]] {
            for role in ["", " button", " link"] {
                for shared in [true, false] {
                    let both = if apps.len() == 2 { "both " } else { "" };
                    if shared && both.is_empty() && role.is_empty() && !opening.starts_with("Where") {
                        continue;
                    }
                    let sep = if apps.len() == 2 { " and " } else { ", " };
                    let mut legs = Vec::new();
                    let mut canonical = Vec::new();
                    for (i, app) in apps.iter().enumerate() {
                        let label = if shared { "Print" } else { ["History", "Bookmarks", "Search", "Help"][i] };
                        legs.push(format!("{label}{role} in {app}"));
                        canonical.push(format!("find {label} in {app}"));
                    }
                    let body = if shared {
                        format!("Print{role} in {both}{}", apps.join(sep))
                    } else {
                        legs.join(sep)
                    };
                    let text = format!("{opening} {body}?");
                    total += 1;
                    let Some(Task::Navigate(actual)) = super::parse(&text) else { continue };
                    accepted += 1;
                    let Some(Task::Navigate(expected)) = parse(&format!("Navigate across apps: {}", canonical.join(" then ")))
                        else { panic!("canonical {text}") };
                    if actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| {
                        a.app == b.app && a.destination == b.destination && a.verb == b.verb
                            && a.region == b.region && a.via.is_empty() && !a.adaptive && !a.recheck
                            && a.role.as_deref().unwrap_or("") == role.trim()
                    }) { equivalent += 1; }
                }
            }
        }
    }
    let invalid = [
        "Find the Delete button in Notes and Calendar", "Show me Send in Notes and Help in Calendar",
        "Where is Password in Safari and Chrome?", "Find Help in both Notes and Apple Notes",
        "Find the Help button in Notes and Unknown", "Find Help in Notes and Search in Unknown",
        "Find Help in both Notes and Calendar and Finder", "Find Help in Notes or Search in Finder",
        "Find the Help button in Notes or Finder", "Find Help in Notes and Zoom in this window",
        "Find the Help link in Notes, Finder, Preview, Calendar and TextEdit",
        "Find Search in Notes via Tools and Help in Calendar", "Find Search in Notes and Help in Calendar then click Send",
        "Show me the Help checkbox in Notes and Finder", "Find Help in Notes and Click Send in Finder",
        "Find Help in Notes and Help in Finder and Delete", "Find Help in Notes and Help in Finder via Tools",
    ];
    let rejected = invalid.iter().filter(|s| matches!(super::parse(s), Some(Task::Invalid(_)))).count();
    eprintln!("corpus accepted {accepted}/{total} equivalent {equivalent} rejected {rejected}/{}", invalid.len());
    for text in invalid {
        assert!(matches!(super::parse(text), Some(Task::Invalid(_))), "{text}");
    }
    assert_eq!((accepted, equivalent, rejected), (total, total, invalid.len()));
}

#[test]
fn phase191_nonclaims() {
    let notes = r#"Some("Notes")/help/Some("button")/None"#;
    for (text, expected) in [
        ("Find flights in Safari and Chrome", "none"),
        ("Find the Help button in Notes", notes),
        ("Open Notes and find Help in this window", r#"Some("Notes")/help/None/None"#),
        ("In Notes, find the Help button", notes),
        ("Where is the Help button in the top left?", "other"),
        ("Find Help in this window", "None/help/None/None"),
        ("Where is the Help button in Notes?", notes),
        ("Point to resources for visually impaired users", "none"),
        ("Find the Search button in Notes, then find the Downloads link in Safari",
            r#"Some("Notes")/search/Some("button")/None;Some("Safari")/downloads/Some("link")/None"#),
    ] {
        let result = match super::parse(text) {
            Some(Task::Navigate(routes)) => routes.iter().map(|r| format!("{:?}/{}/{:?}/{:?}", r.app, r.destination, r.role, r.region)).collect::<Vec<_>>().join(";"),
            Some(Task::Invalid(_)) => "invalid".into(),
            Some(_) => "other".into(),
            None => "none".into(),
        };
        assert_eq!(result, expected, "{text}");
    }
}


#[test]
fn phase191_voice_still_requires_two_role_scoped_apps() {
    assert!(is_voice_locator("Find the Search button in Notes and the Downloads link in Safari"));
    assert!(is_voice_locator("Find the Print button in both Preview and TextEdit"));
    assert!(!is_voice_locator("Where can I find History in Safari and Bookmarks in Chrome?"));
    assert!(!is_voice_locator("Find the Print button in Preview, TextEdit and Notes"));
}

#[test]
fn phase191_regions_stay_bound_to_their_leg() {
    let Some(Task::Navigate(routes)) = super::parse(
        "Show me Search in the top left in Notes, the History link in the top right in Safari, and Help in Preview"
    ) else { panic!("missing regional route") };
    assert_eq!(routes.len(), 3);
    assert_eq!(routes[0].region.as_deref(), Some("top left"));
    assert_eq!(routes[1].role.as_deref(), Some("link"));
    assert_eq!(routes[1].region.as_deref(), Some("top right"));
    assert!(routes[2].region.is_none());
    assert!(matches!(super::parse("Find Search in the attic in Notes and Help in Preview"), Some(Task::Invalid(_))));
}

#[test]
fn phase191_leave_guidance_and_research_to_their_own_parsers() {
    for text in [
        "Show me how to print in Preview and how to zoom in TextEdit",
        "Show me how to search in Notes and Calendar",
        "Find the five best restaurants in Charleston, compare their reviews and prices, and save the results in Notes.",
        "Find six cafes in Charleston, compare prices and save the results in Notes",
        "Find restaurants in Charleston and save the results in Notes",
    ] {
        assert!(parse(text).is_none(), "{text}");
        assert!(!matches!(super::parse(text), Some(Task::Navigate(_))), "{text}");
    }
}

#[test]
fn phase191_action_clauses_are_not_control_names() {
    assert!(matches!(super::parse("Find Help in Unknown and Search in Notes"), Some(Task::Invalid(_))));
    for clause in ["save the link", "print the page", "copy it", "paste this",
        "show me the Help link", "click the Help button", "save the Search button",
        "find the Delete button", "find the Help button via Tools"] {
        let text = format!("Find the Downloads button in Safari and {clause} in Notes");
        assert!(matches!(super::parse(&text), Some(Task::Invalid(_))), "{text}");
    }
}

#[test]
fn phase191_repeated_find_and_literal_controls() {
    for (text, expected) in [
        ("Find the Explore link in Spotify and find the Search button in Apple Music", "search"),
        ("Find the Save button in Notes and the Print button in Preview", "print"),
        ("Find the Copy button in Notes and the Save As button in TextEdit", "save as"),
    ] {
        let Some(Task::Navigate(routes)) = super::parse(text) else { panic!("{text}") };
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[1].destination, expected);
        assert_eq!(routes[1].role.as_deref(), Some("button"));
        assert!(routes.iter().all(|r| r.natural_across && r.via.is_empty()));
    }
}
