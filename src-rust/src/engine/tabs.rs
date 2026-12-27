//! Platform-neutral ordered browser tab strip verification, local window resolution,
//! and deterministic tab operations (switch, move/reorder, detach, close, new tab).
use super::*;
use crate::{
    navigation,
    platform::{Display, TabInfo, TabStrip},
};
use std::sync::LazyLock;

const VERIFY_DELAYS_MS: &[u64] = &[0, 30, 80, 160, 300, 500, 750];
pub(super) const SETTLE_DELAY_MS: u64 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowSide {
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabAction {
    Next,
    Previous,
    First,
    Last,
    Number(usize),
    NamedSwitch(String),
    MoveLeft,
    MoveRight,
    MoveStart,
    MoveEnd,
    MoveNewWindow,
    MoveToDisplay,
    CloseCurrent,
    CloseNamed(String),
    NewTab,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabCommand {
    pub action: TabAction,
    pub browser: Option<&'static str>,
    pub display: Option<displays::TargetDisplay>,
    pub side_hint: Option<WindowSide>,
}

impl TabCommand {
    pub fn route_name(&self) -> &'static str {
        match self.action {
            TabAction::Next
            | TabAction::Previous
            | TabAction::First
            | TabAction::Last
            | TabAction::Number(_)
            | TabAction::NamedSwitch(_) => "browser.tab.switch",
            TabAction::MoveLeft
            | TabAction::MoveRight
            | TabAction::MoveStart
            | TabAction::MoveEnd
            | TabAction::MoveNewWindow
            | TabAction::MoveToDisplay => "browser.tab.move",
            TabAction::CloseCurrent => "browser.tab.close_current",
            TabAction::CloseNamed(_) => "browser.tab.close_named",
            TabAction::NewTab => "browser.tab.new",
        }
    }

    pub fn is_destructive(&self) -> bool {
        matches!(
            self.action,
            TabAction::CloseCurrent | TabAction::CloseNamed(_)
        )
    }
}

/// Ordered exact-ID close verifier. Only `intended_id` may disappear and every
/// remaining tab must preserve its exact relative order across two stable reads.
pub fn tab_closed_exact(
    before: &TabStrip,
    intended_id: u64,
    read: impl FnMut() -> Option<TabStrip>,
) -> bool {
    tab_closed_exact_with_delays(before, intended_id, VERIFY_DELAYS_MS, SETTLE_DELAY_MS, read)
}

pub fn tab_closed_exact_with_delays(
    before: &TabStrip,
    intended_id: u64,
    delays_ms: &[u64],
    settle_ms: u64,
    mut read: impl FnMut() -> Option<TabStrip>,
) -> bool {
    if !before.valid() || before.tabs.len() <= 1 || before.index_of(intended_id).is_none() {
        return false;
    }
    let before_ids = before.ids();
    let expected_ids: Vec<u64> = before_ids
        .iter()
        .copied()
        .filter(|&id| id != intended_id)
        .collect();
    for &delay in delays_ms {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let Some(now) = read() else { return false };
        if !now.same_window(&before.window) || !now.valid() {
            return false;
        }
        let now_ids = now.ids();
        if now_ids == before_ids {
            continue;
        }
        if now_ids != expected_ids {
            return false;
        }
        if settle_ms > 0 {
            std::thread::sleep(Duration::from_millis(settle_ms));
        }
        let Some(confirm) = read() else { return false };
        return confirm.same_window(&before.window)
            && confirm.valid()
            && confirm.ids() == expected_ids;
    }
    false
}

/// Ordered exact-ID switch verifier. Membership and order must remain identical
/// while the unique selected tab becomes `target_id` across two stable reads.
pub fn tab_selected_exact(
    before: &TabStrip,
    target_id: u64,
    read: impl FnMut() -> Option<TabStrip>,
) -> bool {
    tab_selected_exact_with_delays(before, target_id, VERIFY_DELAYS_MS, SETTLE_DELAY_MS, read)
}

pub fn tab_selected_exact_with_delays(
    before: &TabStrip,
    target_id: u64,
    delays_ms: &[u64],
    settle_ms: u64,
    mut read: impl FnMut() -> Option<TabStrip>,
) -> bool {
    if !before.valid() || before.index_of(target_id).is_none() {
        return false;
    }
    let before_ids = before.ids();
    for &delay in delays_ms {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let Some(now) = read() else { return false };
        if !now.same_window(&before.window) || !now.valid() || now.ids() != before_ids {
            return false;
        }
        if now.selected_id() != Some(target_id) {
            continue;
        }
        if settle_ms > 0 {
            std::thread::sleep(Duration::from_millis(settle_ms));
        }
        let Some(confirm) = read() else { return false };
        return confirm.same_window(&before.window)
            && confirm.valid()
            && confirm.ids() == before_ids
            && confirm.selected_id() == Some(target_id);
    }
    false
}

/// Ordered exact-ID reorder verifier. Exact same tab membership must remain,
/// with `moved_id` relocated to `target_index` and every other tab shifting cleanly.
pub fn tab_moved_exact(
    before: &TabStrip,
    moved_id: u64,
    target_index: usize,
    read: impl FnMut() -> Option<TabStrip>,
) -> bool {
    tab_moved_exact_with_delays(
        before,
        moved_id,
        target_index,
        VERIFY_DELAYS_MS,
        SETTLE_DELAY_MS,
        read,
    )
}

pub fn tab_moved_exact_with_delays(
    before: &TabStrip,
    moved_id: u64,
    target_index: usize,
    delays_ms: &[u64],
    settle_ms: u64,
    mut read: impl FnMut() -> Option<TabStrip>,
) -> bool {
    let Some(from_index) = before.index_of(moved_id) else {
        return false;
    };
    if before.tabs.len() < 2 || target_index >= before.tabs.len() || from_index == target_index {
        return false;
    }
    let before_ids = before.ids();
    let mut expected_ids = before_ids.clone();
    let id = expected_ids.remove(from_index);
    expected_ids.insert(target_index, id);

    for &delay in delays_ms {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let Some(now) = read() else { return false };
        if !now.same_window(&before.window) || !now.valid() {
            return false;
        }
        let now_ids = now.ids();
        if now_ids == before_ids {
            continue;
        }
        if now_ids != expected_ids {
            return false;
        }
        if settle_ms > 0 {
            std::thread::sleep(Duration::from_millis(settle_ms));
        }
        let Some(confirm) = read() else { return false };
        return confirm.same_window(&before.window)
            && confirm.valid()
            && confirm.ids() == expected_ids;
    }
    false
}

/// Ordered new-tab verifier. All previous tabs must remain in relative order
/// with exactly one new non-zero tab ID added, confirmed across two stable reads.
pub fn tab_added_exact(before: &TabStrip, read: impl FnMut() -> Option<TabStrip>) -> Option<u64> {
    tab_added_exact_with_delays(before, VERIFY_DELAYS_MS, SETTLE_DELAY_MS, read)
}

pub fn tab_added_exact_with_delays(
    before: &TabStrip,
    delays_ms: &[u64],
    settle_ms: u64,
    mut read: impl FnMut() -> Option<TabStrip>,
) -> Option<u64> {
    if !before.valid() {
        return None;
    }
    let before_ids = before.ids();
    for &delay in delays_ms {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let now = read()?;
        if !now.same_window(&before.window) || !now.valid() {
            return None;
        }
        let now_ids = now.ids();
        if now_ids == before_ids {
            continue;
        }
        if now_ids.len() != before_ids.len() + 1 {
            return None;
        }
        let added = single_ordered_insertion(&before_ids, &now_ids)?;
        if settle_ms > 0 {
            std::thread::sleep(Duration::from_millis(settle_ms));
        }
        let confirm = read()?;
        if confirm.same_window(&before.window) && confirm.valid() && confirm.ids() == now_ids {
            return Some(added);
        }
        return None;
    }
    None
}

fn single_ordered_insertion(before: &[u64], after: &[u64]) -> Option<u64> {
    if after.len() != before.len() + 1 {
        return None;
    }
    let mut i = 0;
    let mut j = 0;
    let mut added = None;
    while i < before.len() && j < after.len() {
        if before[i] == after[j] {
            i += 1;
            j += 1;
        } else if added.is_none() {
            added = Some(after[j]);
            j += 1;
        } else {
            return None;
        }
    }
    if i != before.len() {
        return None;
    }
    if added.is_none() && j + 1 == after.len() {
        added = Some(after[j]);
    }
    added.filter(|&id| id != 0)
}

fn is_ordered_single_removal(before: &[u64], after: &[u64]) -> bool {
    single_ordered_insertion(after, before).is_some()
}

/// Ordered fallback verifier when a legacy driver only exposes `Vec<u64>` without
/// selected-tab metadata. Rejects duplicates, zero IDs, and strip reorderings.
pub fn ordered_one_tab_removed(before: &[u64], read: impl FnMut() -> Option<Vec<u64>>) -> bool {
    ordered_one_tab_removed_with_delays(before, &[0, 60, 120, 240, 360], SETTLE_DELAY_MS, read)
}

pub fn ordered_one_tab_removed_with_delays(
    before: &[u64],
    delays_ms: &[u64],
    settle_ms: u64,
    mut read: impl FnMut() -> Option<Vec<u64>>,
) -> bool {
    let valid_ids = |ids: &[u64]| -> bool {
        let unique: std::collections::BTreeSet<_> = ids.iter().copied().collect();
        !ids.is_empty() && unique.len() == ids.len() && !unique.contains(&0)
    };
    if before.len() <= 1 || !valid_ids(before) {
        return false;
    }
    for &delay in delays_ms {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let Some(now) = read() else { return false };
        if !valid_ids(&now) {
            return false;
        }
        if now == before {
            continue;
        }
        if !is_ordered_single_removal(before, &now) {
            return false;
        }
        if settle_ms > 0 {
            std::thread::sleep(Duration::from_millis(settle_ms));
        }
        return read().as_deref() == Some(now.as_slice());
    }
    false
}

/// Compute the wrap-around neighbor tab ID from a validated ordered strip.
pub fn neighbor_tab(strip: &TabStrip, forward: bool) -> Result<u64> {
    let idx = strip.selected_index().context(
        "Hover couldn’t verify the browser’s ordered tab strip and active tab. No input sent.",
    )?;
    ensure!(
        strip.tabs.len() > 1,
        "There’s only one tab open in this window."
    );
    let len = strip.tabs.len();
    let next_idx = if forward {
        (idx + 1) % len
    } else {
        (idx + len - 1) % len
    };
    Ok(strip.tabs[next_idx].id)
}

/// Resolve a tab by title locally without guessing among duplicates.
pub fn match_tab_title<'a>(
    strip: &'a TabStrip,
    query: &str,
    exact_only: bool,
) -> Result<&'a TabInfo> {
    ensure!(
        strip.valid(),
        "Hover couldn’t verify the browser’s ordered tab strip and active tab. No input sent."
    );
    let q = query.trim().to_ascii_lowercase();
    ensure!(!q.is_empty(), "Name the tab you want to target.");
    let exact: Vec<&TabInfo> = strip
        .tabs
        .iter()
        .filter(|tab| tab.title.trim().to_ascii_lowercase() == q)
        .collect();
    if exact.len() == 1 {
        return Ok(exact[0]);
    }
    ensure!(
        exact.is_empty(),
        "Multiple tabs share that exact title. Switch to the one you mean or specify its position."
    );
    ensure!(
        !exact_only,
        "No tab with that exact title was found in this window."
    );
    let contains: Vec<&TabInfo> = strip
        .tabs
        .iter()
        .filter(|tab| tab.title.to_ascii_lowercase().contains(&q))
        .collect();
    match contains.len() {
        1 => Ok(contains[0]),
        0 => bail!("No open tab matching that title was found in this window."),
        _ => {
            bail!("Multiple tabs match that name. Be more specific or switch to the tab directly.")
        }
    }
}

fn extract_browser_clause(text: &str) -> (String, Option<&'static str>) {
    static LEAD_BROWSER: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?:in|on|using) (?:the )?(?P<browser>(?:google )?chrome|safari|firefox|brave(?: browser)?|(?:microsoft )?edge|arc)(?: browser)?,?\s+(?P<rest>.+)$",
        )
        .unwrap()
    });
    static TRAIL_BROWSER: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?P<rest>.+?)\s+(?:in|on|using) (?:the )?(?P<browser>(?:google )?chrome|safari|firefox|brave(?: browser)?|(?:microsoft )?edge|arc)(?: browser)?$",
        )
        .unwrap()
    });
    if let Some(caps) = LEAD_BROWSER.captures(text) {
        if let Some(app) = navigation::application(&caps["browser"]) {
            return (caps["rest"].trim().to_owned(), Some(app));
        }
    }
    if let Some(caps) = TRAIL_BROWSER.captures(text) {
        if let Some(app) = navigation::application(&caps["browser"]) {
            return (caps["rest"].trim().to_owned(), Some(app));
        }
    }
    (text.to_owned(), None)
}

fn extract_side_hint(text: &str) -> (String, Option<WindowSide>) {
    static TRAIL_SIDE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)^(?P<rest>.+?)\s+on the (?P<side>left|right)(?: side)?$").unwrap()
    });
    if let Some(caps) = TRAIL_SIDE.captures(text) {
        let side = if caps["side"].eq_ignore_ascii_case("left") {
            WindowSide::Left
        } else {
            WindowSide::Right
        };
        return (caps["rest"].trim().to_owned(), Some(side));
    }
    (text.to_owned(), None)
}

fn reserved_tab_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "active"
            | "current"
            | "this"
            | "that"
            | "those"
            | "these"
            | "last"
            | "first"
            | "next"
            | "previous"
            | "prev"
            | "other"
            | "selected"
            | "pinned"
            | "new"
            | "browser"
            | "chrome"
            | "google chrome"
            | "safari"
            | "firefox"
            | "edge"
            | "microsoft edge"
            | "brave"
            | "brave browser"
            | "arc"
            | "terminal"
            | "iterm"
            | "vscode"
            | "vs code"
            | "opened"
            | "all"
    )
}

fn ordinal_number(word: &str) -> Option<usize> {
    match word.to_ascii_lowercase().as_str() {
        "1" | "one" | "first" | "1st" => Some(1),
        "2" | "two" | "second" | "2nd" => Some(2),
        "3" | "three" | "third" | "3rd" => Some(3),
        "4" | "four" | "fourth" | "4th" => Some(4),
        "5" | "five" | "fifth" | "5th" => Some(5),
        "6" | "six" | "sixth" | "6th" => Some(6),
        "7" | "seven" | "seventh" | "7th" => Some(7),
        "8" | "eight" | "eighth" | "8th" => Some(8),
        "9" | "nine" | "ninth" | "9th" => Some(9),
        _ => None,
    }
}

/// Recognize deterministic browser tab commands (switch, move/reorder, detach,
/// close current/named, new tab) with optional explicit browser and display.
pub fn parse(goal: &str) -> Option<TabCommand> {
    if goal.chars().any(char::is_control) {
        return None;
    }
    let core = crate::utterance::core(goal).trim();
    if core.is_empty() {
        return None;
    }
    let lower_full = core.to_ascii_lowercase();
    static REJECT_LEAD: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?:don['’]?t|do not|never|how|why|what|where|which|when|who|explain|describe)\b",
        )
        .unwrap()
    });
    static REJECT_COMPOUND: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:and|then|unless|if|except|but|or|before|after)\b|[;]").unwrap()
    });
    if REJECT_LEAD.is_match(&lower_full) || REJECT_COMPOUND.is_match(&lower_full) {
        return None;
    }
    // Never steal plural tab-batch follow-ups ("close those tabs", "close the tabs you opened").
    if post_tabs::close_request(goal).is_some() || post_tabs::unresolved_tab_follow_up(goal) {
        return None;
    }

    // A named tab may itself contain "on display 2". Only interpret a
    // display qualifier after the tab noun as a destination.
    let (without_display, display) = if let Some(at) = lower_full.rfind(" tab") {
        let (head, tail) = core.split_at(at + 4);
        let (rest, display) = displays::extract_source(tail);
        (format!("{head}{rest}"), display)
    } else {
        displays::extract_source(core)
    };
    let cleaned = without_display
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let (after_side, side_hint) = if display.is_none() {
        extract_side_hint(&cleaned)
    } else {
        (cleaned, None)
    };
    let (mut rest, mut browser) = extract_browser_clause(&after_side);
    // Also handle "in Chrome on the right" where side hint followed browser.
    let (rest_side, side2) = if display.is_none() && side_hint.is_none() {
        extract_side_hint(&rest)
    } else {
        (rest.clone(), None)
    };
    let side_hint = side_hint.or(side2);
    if side2.is_some() {
        let (r2, b2) = extract_browser_clause(&rest_side);
        rest = r2;
        browser = browser.or(b2);
    }

    let rest = rest.trim().trim_end_matches(['.', '!', '?']).trim();
    let q = rest.to_ascii_lowercase();

    // 1. Move tab to display ("move this tab to the right screen")
    static MOVE_TO_DISPLAY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?:move|send|put) (?:this |the |my )?(?:(?:current|active|selected) )?(?:(?P<browser>(?:google )?chrome|safari|firefox|brave(?: browser)?|(?:microsoft )?edge|arc|browser) )?tab$",
        )
        .unwrap()
    });
    if let Some(caps) = MOVE_TO_DISPLAY.captures(&q).filter(|_| display.is_some()) {
        if let Some(inline) = caps.name("browser").filter(|m| m.as_str() != "browser") {
            let named = navigation::application(inline.as_str())?;
            if browser.is_some_and(|other| other != named) {
                return None;
            }
            browser = Some(named);
        }
        return Some(TabCommand {
            action: TabAction::MoveToDisplay,
            browser,
            display,
            side_hint: None,
        });
    }

    // 2. Move / detach tab to new window
    static MOVE_NEW_WINDOW: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?:move|pop|pull|detach|break) (?:this |the |my )?(?:(?:current|active|selected) )?(?:browser )?tab (?:(?:out )?(?:to|into) )?a (?:new|separate) (?:browser )?window$",
        )
        .unwrap()
    });
    if MOVE_NEW_WINDOW.is_match(&q) {
        return Some(TabCommand {
            action: TabAction::MoveNewWindow,
            browser,
            display,
            side_hint,
        });
    }

    // 3. Reorder tab left / right / start / end
    static MOVE_DIR: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^move (?:(?:this|the|my) )?(?:(?:current|active|selected) )?(?:browser )?tab ",
            r"(?:(?:one (?:spot|position|place) )?(?:to (?:the )?)?(?P<dir>left|right)(?: (?:by )?(?:one|1)(?: (?:spot|position|place))?)?|",
            r"to (?:the )?(?P<edge>start|beginning|front|first(?: (?:position|spot))?|end|back|last(?: (?:position|spot))?))$"
        ))
        .unwrap()
    });
    if let Some(caps) = MOVE_DIR.captures(&q) {
        let action = if let Some(dir) = caps.name("dir") {
            if dir.as_str() == "left" {
                TabAction::MoveLeft
            } else {
                TabAction::MoveRight
            }
        } else {
            match caps.name("edge")?.as_str() {
                s if s.starts_with("start")
                    || s.starts_with("beginning")
                    || s.starts_with("front")
                    || s.starts_with("first") =>
                {
                    TabAction::MoveStart
                }
                _ => TabAction::MoveEnd,
            }
        };
        return Some(TabCommand {
            action,
            browser,
            display,
            side_hint,
        });
    }

    // 4. Switch tab: next / previous / first / last / numbered
    if matches!(
        q.as_str(),
        "next tab"
            | "next browser tab"
            | "go to next tab"
            | "go to the next tab"
            | "switch to next tab"
            | "switch to the next tab"
            | "move to next tab"
            | "move to the next tab"
            | "tab right"
            | "go one tab right"
    ) {
        return Some(TabCommand {
            action: TabAction::Next,
            browser,
            display,
            side_hint,
        });
    }
    if matches!(
        q.as_str(),
        "previous tab"
            | "prev tab"
            | "previous browser tab"
            | "go to previous tab"
            | "go to the previous tab"
            | "go to prev tab"
            | "switch to previous tab"
            | "switch to the previous tab"
            | "switch to prev tab"
            | "move to previous tab"
            | "move to the previous tab"
            | "tab left"
            | "go one tab left"
            | "back a tab"
            | "go back a tab"
    ) {
        return Some(TabCommand {
            action: TabAction::Previous,
            browser,
            display,
            side_hint,
        });
    }
    if matches!(
        q.as_str(),
        "first tab"
            | "go to first tab"
            | "go to the first tab"
            | "switch to first tab"
            | "switch to the first tab"
    ) {
        return Some(TabCommand {
            action: TabAction::First,
            browser,
            display,
            side_hint,
        });
    }
    if matches!(
        q.as_str(),
        "last tab"
            | "go to last tab"
            | "go to the last tab"
            | "switch to last tab"
            | "switch to the last tab"
    ) {
        return Some(TabCommand {
            action: TabAction::Last,
            browser,
            display,
            side_hint,
        });
    }
    static TAB_NUM: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^(?:(?:go to|switch to|select|show|open) )?(?:the )?",
            r"(?:tab (?P<after>[1-9]|one|two|three|four|five|six|seven|eight|nine)|",
            r"(?P<before>first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|[1-9](?:st|nd|rd|th)) tab)$"
        ))
        .unwrap()
    });
    if let Some(caps) = TAB_NUM.captures(&q) {
        let word = caps.name("after").or_else(|| caps.name("before"))?.as_str();
        let n = ordinal_number(word)?;
        let action = if n == 1 {
            TabAction::First
        } else {
            TabAction::Number(n)
        };
        return Some(TabCommand {
            action,
            browser,
            display,
            side_hint,
        });
    }

    // 5. Switch to named tab ("switch to the Gmail tab in Chrome")
    static NAMED_SWITCH: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?:switch to|go to|find|focus|show|select) (?:the |my )?(?P<title>.{1,120}) tab$",
        )
        .unwrap()
    });
    if let Some(caps) = NAMED_SWITCH.captures(rest) {
        let title = caps["title"].trim();
        if !title.is_empty() && !reserved_tab_name(title) {
            return Some(TabCommand {
                action: TabAction::NamedSwitch(title.to_owned()),
                browser,
                display,
                side_hint,
            });
        }
    }

    // 6. Close current tab ("close this tab", "close the active Chrome tab", "in Chrome close this tab")
    static CLOSE_CURRENT: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^close ",
            r"(?:(?:this|that|the|my|a) )?(?:(?:current|active|selected) )?",
            r"(?:(?P<browser>(?:google )?chrome|safari|firefox|brave(?: browser)?|(?:microsoft )?edge|arc|browser) )?tab$"
        ))
        .unwrap()
    });
    if let Some(caps) = CLOSE_CURRENT.captures(&q) {
        if let Some(inline) = caps.name("browser") {
            let inline_str = inline.as_str();
            if !inline_str.eq_ignore_ascii_case("browser") {
                browser = browser.or_else(|| navigation::application(inline_str));
            }
        }
        return Some(TabCommand {
            action: TabAction::CloseCurrent,
            browser,
            display,
            side_hint,
        });
    }

    // 7. Close named tab ("close the Example Domain tab in Chrome")
    static CLOSE_NAMED: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)^close (?:the |my )?(?P<title>.{1,160}) tab$").unwrap()
    });
    if let Some(caps) = CLOSE_NAMED.captures(rest) {
        let title = caps["title"].trim();
        // Exclude explicit non-browser app tabs like "Close this Terminal tab".
        let last_word = title.split_whitespace().last().unwrap_or("");
        if !title.is_empty()
            && !reserved_tab_name(title)
            && !reserved_tab_name(last_word)
            && browser.is_some()
        {
            return Some(TabCommand {
                action: TabAction::CloseNamed(title.to_owned()),
                browser,
                display,
                side_hint,
            });
        }
    }

    // 8. New tab with explicit browser or display qualifier
    if (browser.is_some() || display.is_some() || side_hint.is_some())
        && matches!(
            q.as_str(),
            "new tab" | "open a new tab" | "open new tab" | "open a new browser tab"
        )
    {
        return Some(TabCommand {
            action: TabAction::NewTab,
            browser,
            display,
            side_hint,
        });
    }

    None
}

// Another window from the same process can appear while a tab is detaching.
fn detached_tab_matches(dev: &dyn DesktopDriver, win: &WindowInfo, tab: u64) -> bool {
    win.id != 0
        && !guard::private_window(win)
        && dev
            .browser_tab_strip(win)
            .ok()
            .flatten()
            .is_some_and(|strip| {
                strip.same_window(win) && strip.tabs.len() == 1 && strip.selected_id() == Some(tab)
            })
}

/// Result of resolving which browser window a tab command should target.
pub enum WindowTarget {
    /// Bound uniquely to one non-private browser window.
    Bound {
        window: WindowInfo,
        needs_activation: bool,
        display_id: Option<u32>,
        observed: Option<Box<Frame>>,
    },
    /// Multiple candidate browser windows exist; return local choices with zero input.
    Ambiguous { message: String },
}

/// Resolve the target browser window locally without ever sending non-front window
/// titles to any model or guessing between multiple matching browser windows.
pub fn resolve_browser_window(
    device: &dyn DesktopDriver,
    browser: Option<&str>,
    display: Option<displays::TargetDisplay>,
    side_hint: Option<WindowSide>,
    reference_display: Option<u32>,
    origin: Origin,
    redactor: &guard::Redactor,
) -> Result<WindowTarget> {
    if browser.is_none() && display.is_none() && side_hint.is_none() {
        let frame = device.observe(false)?;
        ensure!(
            !frame.restricted && !guard::private_frame(&frame),
            "Protected window excluded"
        );
        if !navigation::is_browser(&frame.window.app) {
            if origin == Origin::Voice
                || frame.window.app.trim().is_empty()
                || guard::private_window(&frame.window)
            {
                bail!("{TAB_FOCUS}");
            }
            let app = redactor.display(&frame.window.app);
            bail!(
                "No input sent. {app} is in front, not a browser. Bring the intended browser window to the front, or name the browser (for example, in Chrome), then ask again."
            );
        }
        return Ok(WindowTarget::Bound {
            window: frame.window.clone(),
            needs_activation: false,
            display_id: None,
            observed: Some(Box::new(frame)),
        });
    }

    // When a browser is named without a display or side qualifier, use the
    // already-frontmost window directly if it matches that browser.
    if let (Some(wanted), None, None) = (browser, display, side_hint) {
        if let Ok(frame) = device.observe(false) {
            if navigation::is_browser(&frame.window.app)
                && navigation::same_app(wanted, &frame.window.app)
            {
                ensure!(
                    !frame.restricted && !guard::private_frame(&frame),
                    "Protected window excluded"
                );
                return Ok(WindowTarget::Bound {
                    window: frame.window.clone(),
                    needs_activation: false,
                    display_id: None,
                    observed: Some(Box::new(frame)),
                });
            }
        }
    }

    let screens = device.displays(true)?;
    ensure!(!screens.is_empty(), "No active displays found.");

    let mut target_display_id = None;
    let selected_screens: Vec<&Display> = if let Some(target) = display {
        let chosen = displays::select_relative(&screens, target, reference_display)?;
        target_display_id = Some(chosen.id);
        vec![chosen]
    } else if let Some(side) = side_hint.filter(|_| screens.len() > 1) {
        let spatial = match side {
            WindowSide::Left => displays::TargetDisplay::Left,
            WindowSide::Right => displays::TargetDisplay::Right,
        };
        let chosen = displays::select_relative(&screens, spatial, reference_display)?;
        target_display_id = Some(chosen.id);
        vec![chosen]
    } else {
        screens.iter().collect()
    };

    let mut private_matched = false;
    let mut candidates: Vec<(u32, WindowInfo)> = Vec::new();
    for screen in &selected_screens {
        for win in &screen.windows {
            if !navigation::is_browser(&win.app) {
                continue;
            }
            if let Some(wanted) = browser {
                if !navigation::same_app(wanted, &win.app) {
                    continue;
                }
            }
            if guard::private_window(win) {
                private_matched = true;
                continue;
            }
            candidates.push((screen.id, win.clone()));
        }
    }

    // On a single display the side still constrains even a lone candidate.
    if let Some(side) = side_hint.filter(|_| screens.len() == 1 && display.is_none()) {
        let bounds = screens[0].bounds;
        candidates.retain(|(_, win)| {
            let mid = bounds.x + bounds.w / 2.;
            bounds.valid()
                && win.bounds.valid()
                && match side {
                    WindowSide::Left => win.bounds.center().0 < mid,
                    WindowSide::Right => win.bounds.center().0 > mid,
                }
        });
    }

    if candidates.is_empty() {
        ensure!(!private_matched, "Protected browser window excluded");
        let app_label = browser.unwrap_or("browser");
        if target_display_id.is_some() {
            bail!(
                "No visible {app_label} window was found on the requested display. No input sent."
            );
        }
        bail!(
            "No visible {app_label} window was found. Bring the intended browser window to the front, then ask again."
        );
    }

    if candidates.len() > 1 {
        let app_label = browser.unwrap_or("browser");
        let mut labels = Vec::new();
        for (disp_id, _) in &candidates {
            let label = displays::display_label(&screens, *disp_id);
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
        let message = format!(
            "Found {} {app_label} windows ({}). Specify which display (for example, 'on display 1' or 'on the right screen') or click the window you want first. No input sent.",
            candidates.len(),
            labels.join(", ")
        );
        return Ok(WindowTarget::Ambiguous { message });
    }

    let (disp_id, window) = candidates.into_iter().next().unwrap();
    let already_front = device.observe_front_window() == Some((window.pid, window.id));
    Ok(WindowTarget::Bound {
        window,
        needs_activation: !already_front,
        display_id: target_display_id.or(Some(disp_id)),
        observed: None,
    })
}

impl Run<'_> {
    /// Handle a parsed deterministic browser tab command.
    /// Returns `Ok(None)` ONLY when the driver lacks native `browser_tab_strip`
    /// support for a legacy `CloseCurrent` / `CloseNamed` fixture path.
    pub(super) async fn browser_tab_command(
        &mut self,
        c: &Session<'_>,
        goal: &str,
        cmd: TabCommand,
    ) -> Result<Option<Value>> {
        // Connected clients must stay on the normal reviewed desktop path.
        ensure!(
            self.origin != Origin::Mcp,
            "Use Hover directly to control browser tabs."
        );
        ensure!(
            self.mode != Mode::Background,
            "Choose a desktop mode to control browser tabs"
        );
        ensure!(
            c.p.screen,
            "Turn on Read the active window to control browser tabs"
        );
        if let TabAction::CloseNamed(ref title) = cmd.action {
            ensure!(
                !guard::injected(title)
                    && !guard::private_window(&WindowInfo {
                        title: title.clone(),
                        ..Default::default()
                    }),
                "Protected tab title"
            );
        }

        self.via = "Direct · Browser tab".into();
        self.step = 1;
        let proposal = c.k.redactor.display(goal);
        if !self.mode.drives_desktop() {
            self.log("preview", &proposal, "No input sent", None, None, None)?;
            return Ok(Some(json!({
                "message": format!("Preview · {proposal}. No input sent."),
                "proposed": proposal,
                "needs_drive": self.mode == Mode::DryRun,
            })));
        }

        let engine = self.engine;
        engine.device.require_control()?;
        self.ready().await?;

        let reference_display = self.chat.and_then(|scope| {
            let scope = scope.lock().unwrap();
            scope
                .pending_browser
                .and_then(|pending| pending.reference)
                .or(scope.inspected_display)
        });

        let dev = engine.device.clone();
        let redactor = c.k.redactor.clone();
        let origin = self.origin;
        let browser_req = cmd.browser;
        let display_req = if cmd.action == TabAction::MoveToDisplay {
            None
        } else {
            cmd.display
        };
        let side_req = cmd.side_hint;

        let started = Instant::now();
        let resolved = tokio::task::spawn_blocking(move || {
            resolve_browser_window(
                dev.as_ref(),
                browser_req,
                display_req,
                side_req,
                reference_display,
                origin,
                &redactor,
            )
        })
        .await??;

        let (window, needs_activation, bound_display, initial_frame) = match resolved {
            WindowTarget::Ambiguous { message } => {
                self.log(
                    "complete",
                    &message,
                    "Multiple matching browser windows",
                    None,
                    None,
                    None,
                )?;
                return Ok(Some(json!({
                    "answer": message,
                    "message": message,
                    "clarification": true,
                    "steps": 0,
                    "verified": false,
                })));
            }
            WindowTarget::Bound {
                window,
                needs_activation,
                display_id,
                observed,
            } => (window, needs_activation, display_id, observed),
        };

        if let Some(target_pid) = std::env::var_os("REFLEXDESK_TARGET_PID") {
            ensure!(
                target_pid.to_str().and_then(|v| v.parse::<u32>().ok()) == Some(window.pid),
                "This session is limited to the selected application"
            );
        }

        // Handle explicit browser activation when Terminal or another app was frontmost.
        if needs_activation {
            let dev = engine.device.clone();
            let win = window.clone();
            let activated =
                tokio::task::spawn_blocking(move || dev.activate_window(&win)).await??;
            if !activated {
                if self.origin == Origin::Voice {
                    bail!("{TAB_FOCUS}");
                }
                bail!(
                    "No input sent. Bring the {} window to the front, then ask again.",
                    c.k.redactor.display(&window.app)
                );
            }
        }

        // Verify the active window is non-private, clean of prompt injection, and pinned.
        let mut frame = match initial_frame {
            Some(f) if !needs_activation => {
                self.check_agent_frame(engine.check_observation(*f, started)?)?
            }
            _ => {
                self.agent_observation(false, Some((window.pid, window.id)))
                    .await?
            }
        };
        ensure!(
            !frame.restricted && !guard::private_frame(&frame),
            "Protected window excluded"
        );
        ensure!(
            frame.window.pid == window.pid && frame.window.id == window.id,
            "Front window changed before tab action. No input sent."
        );

        // Only retry the initial read for a switch. Never replay an input or
        // substitute a different tab after approval or dispatch.
        let read_strip = || {
            let dev = engine.device.clone();
            let pinned = window.clone();
            tokio::task::spawn_blocking(move || dev.browser_tab_strip(&pinned))
        };
        let strip_opt = match read_strip().await? {
            Err(e)
                if e.is::<platform::TabStripUnavailable>()
                    && matches!(
                        cmd.action,
                        TabAction::Next
                            | TabAction::Previous
                            | TabAction::First
                            | TabAction::Last
                            | TabAction::Number(_)
                            | TabAction::NamedSwitch(_)
                    ) =>
            {
                self.log(
                    "retry",
                    &proposal,
                    "Reading the browser tab bar again",
                    None,
                    None,
                    None,
                )?;
                tokio::time::sleep(Duration::from_millis(150)).await;
                self.check_drive_mode()?;
                let current = self
                    .agent_observation(false, Some((window.pid, window.id)))
                    .await?;
                ensure!(
                    !guard::private_frame(&current) && current.window.title == frame.window.title,
                    "Browser window changed while reading tabs. No input sent."
                );
                frame = current;
                read_strip().await??
            }
            result => result?,
        };

        let Some(before) = strip_opt else {
            // Driver does not implement native TabStrip (e.g. legacy mock fixtures):
            // fall through only for legacy CloseCurrent / CloseNamed / NewTab routes.
            if matches!(
                cmd.action,
                TabAction::CloseCurrent | TabAction::CloseNamed(_) | TabAction::NewTab
            ) {
                return Ok(None);
            }
            bail!("Hover couldn’t read the browser’s tab strip. No input sent.");
        };

        ensure!(
            before.same_window(&window) && before.valid(),
            "Hover couldn’t verify the browser’s ordered tab strip and active tab. No input sent."
        );

        // Resolve MoveToDisplay destination up front so an invalid/disconnected display fails before input.
        let move_dest_display = if cmd.action == TabAction::MoveToDisplay {
            let target = cmd
                .display
                .context("Name the destination display for the tab.")?;
            Some(engine.display_relative(target, reference_display).await?)
        } else {
            None
        };

        // Pre-compute exact operation target and handle zero-input no-ops cleanly.
        enum PlannedOp {
            Select(u64),
            Move { tab: u64, to_index: usize },
            Detach { tab: u64, dest_display: Option<u32> },
            MoveWholeWindow(u32),
            Close { tab: u64, label: String },
            NewTab,
        }

        let selected_idx = before.selected_index().unwrap();
        let selected_id = before.tabs[selected_idx].id;

        let planned = match &cmd.action {
            TabAction::Next => PlannedOp::Select(neighbor_tab(&before, true)?),
            TabAction::Previous => PlannedOp::Select(neighbor_tab(&before, false)?),
            TabAction::First => {
                if selected_idx == 0 {
                    let msg = "The first tab is already active.";
                    self.log("complete", msg, "Already selected", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Select(before.tabs[0].id)
            }
            TabAction::Last => {
                let last = before.tabs.len() - 1;
                if selected_idx == last {
                    let msg = "The last tab is already active.";
                    self.log("complete", msg, "Already selected", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Select(before.tabs[last].id)
            }
            TabAction::Number(n) => {
                ensure!(
                    *n >= 1 && *n <= before.tabs.len(),
                    "There are only {} tabs open in this window.",
                    before.tabs.len()
                );
                let target_idx = *n - 1;
                if target_idx == selected_idx {
                    let msg = format!("Tab {n} is already active.");
                    self.log("complete", &msg, "Already selected", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Select(before.tabs[target_idx].id)
            }
            TabAction::NamedSwitch(query) => {
                let target = match_tab_title(&before, query, false)?;
                if target.id == selected_id {
                    let msg = "That tab is already active.";
                    self.log("complete", msg, "Already selected", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Select(target.id)
            }
            TabAction::MoveLeft => {
                if before.tabs.len() < 2 || selected_idx == 0 {
                    let msg = "This tab is already at the far left.";
                    self.log("complete", msg, "No move needed", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Move {
                    tab: selected_id,
                    to_index: selected_idx - 1,
                }
            }
            TabAction::MoveRight => {
                if before.tabs.len() < 2 || selected_idx + 1 >= before.tabs.len() {
                    let msg = "This tab is already at the far right.";
                    self.log("complete", msg, "No move needed", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Move {
                    tab: selected_id,
                    to_index: selected_idx + 1,
                }
            }
            TabAction::MoveStart => {
                if before.tabs.len() < 2 || selected_idx == 0 {
                    let msg = "This tab is already the first tab.";
                    self.log("complete", msg, "No move needed", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Move {
                    tab: selected_id,
                    to_index: 0,
                }
            }
            TabAction::MoveEnd => {
                let last = before.tabs.len() - 1;
                if before.tabs.len() < 2 || selected_idx == last {
                    let msg = "This tab is already the last tab.";
                    self.log("complete", msg, "No move needed", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Move {
                    tab: selected_id,
                    to_index: last,
                }
            }
            TabAction::MoveNewWindow => {
                if before.tabs.len() <= 1 {
                    let msg = "This tab is already in its own window.";
                    self.log("complete", msg, "Single tab window", None, None, None)?;
                    return Ok(Some(json!({"answer": msg, "steps": 0, "verified": true})));
                }
                PlannedOp::Detach {
                    tab: selected_id,
                    dest_display: None,
                }
            }
            TabAction::MoveToDisplay => {
                let dest = move_dest_display.as_ref().unwrap().id;
                if before.tabs.len() <= 1 {
                    PlannedOp::MoveWholeWindow(dest)
                } else {
                    PlannedOp::Detach {
                        tab: selected_id,
                        dest_display: Some(dest),
                    }
                }
            }
            TabAction::CloseCurrent => {
                ensure!(
                    before.tabs.len() > 1,
                    "Closing the only tab would close the browser window. No input sent."
                );
                PlannedOp::Close {
                    tab: selected_id,
                    label: format!("Close active tab in {}", window.app),
                }
            }
            TabAction::CloseNamed(query) => {
                ensure!(
                    before.tabs.len() > 1,
                    "Closing the only tab would close the browser window. No input sent."
                );
                let target = match_tab_title(&before, query, true)?;
                PlannedOp::Close {
                    tab: target.id,
                    label: format!(
                        "Close tab “{}” in {}",
                        c.k.redactor.display(&short(&target.title, 80)),
                        window.app
                    ),
                }
            }
            TabAction::NewTab => PlannedOp::NewTab,
        };

        let closing = matches!(planned, PlannedOp::Close { .. });
        let reason = if self.mode.bypasses_review(self.origin) {
            None
        } else if closing {
            Some("Close one browser tab. Unsaved work may be lost.")
        } else if guard::danger(goal) {
            Some("Money, access, data or an external change")
        } else {
            guard::window_review(&frame, false)
        };
        let needs_review = reason.is_some();
        let deadline = if let Some(reason) = reason {
            let label = match &planned {
                PlannedOp::Close { label, .. } => label.clone(),
                _ => proposal.clone(),
            };
            self.log("review", &label, reason, None, None, Some(window.bounds))?;
            Some(
                self.review(Review {
                    nonce: Uuid::new_v4().to_string(),
                    req_id: self.id.clone(),
                    label,
                    context: window.app.clone(),
                    reason: reason.into(),
                    details: if closing {
                        format!("Close one verified tab in {}.", window.app)
                    } else {
                        proposal.clone()
                    },
                    probability: 0.,
                    rect: window.bounds,
                    expires: review_expiry(),
                })
                .await?,
            )
        } else {
            None
        };

        // Revalidate state immediately before input (catches display unplug, strip reorder,
        // focus change, approval expiry, physical takeover, or mode change).
        if let Some(exp) = deadline {
            ensure!(Instant::now() < exp, "Approval expired. Repeat the task.");
        }
        self.ready().await?;
        self.check_drive_mode()?;

        if let Some(disp_id) = bound_display {
            let dev = engine.device.clone();
            let screens = tokio::task::spawn_blocking(move || dev.displays(false)).await??;
            ensure!(
                screens.iter().any(|s| s.id == disp_id),
                "The target display disconnected before input. No input sent."
            );
        }
        if let Some(dest) = &move_dest_display {
            let dev = engine.device.clone();
            let dest_id = dest.id;
            let screens = tokio::task::spawn_blocking(move || dev.displays(false)).await??;
            ensure!(
                screens.iter().any(|s| s.id == dest_id),
                "The destination display disconnected before input. No input sent."
            );
        }

        // A lost focus check must never authorize activating a different window.
        self.focus_with_retry(&window, needs_review).await?;

        if needs_review {
            let current = self
                .agent_observation(false, Some((window.pid, window.id)))
                .await?;
            ensure!(
                !guard::private_frame(&current)
                    && current.window.title == frame.window.title
                    && guard::window_review(&current, false) == guard::window_review(&frame, false)
                    && !current
                        .targets
                        .iter()
                        .any(|t| t.protected && !frame.targets.contains(t)),
                "Browser window changed during approval. No input sent."
            );
        }

        // Confirm the exact ordered tab strip and selection did not change since planning.
        let dev = engine.device.clone();
        let win = window.clone();
        let fresh = tokio::task::spawn_blocking(move || dev.browser_tab_strip(&win)).await??;
        ensure!(
            fresh.as_ref().is_some_and(|s| {
                s.same_window(&window)
                    && s.valid()
                    && s.ids() == before.ids()
                    && s.selected_id() == before.selected_id()
                    && s.tabs
                        .iter()
                        .zip(&before.tabs)
                        .all(|(now, old)| now.title == old.title)
            }),
            "Browser tabs changed before input. No input sent."
        );
        ensure!(engine.lock.live(self.ticket), "This run has stopped");

        if let Some(exp) = deadline {
            ensure!(Instant::now() < exp, "Approval expired. Repeat the task.");
        }

        // Dispatch ONCE and verify strictly against ordered tab identity.
        match planned {
            PlannedOp::Select(target_id) => {
                let (dev, win, lock, ticket) = (
                    engine.device.clone(),
                    window.clone(),
                    engine.lock.clone(),
                    self.ticket,
                );
                tokio::task::spawn_blocking(move || {
                    dev.select_browser_tab(&win, target_id, &lock, ticket)
                })
                .await??;
                let (dev, win, lock, ticket, snap) = (
                    engine.device.clone(),
                    window.clone(),
                    engine.lock.clone(),
                    self.ticket,
                    before.clone(),
                );
                let ok = tokio::task::spawn_blocking(move || {
                    tab_selected_exact(&snap, target_id, || {
                        if !lock.live(ticket) {
                            return None;
                        }
                        dev.browser_tab_strip(&win).ok().flatten()
                    })
                })
                .await?;
                self.ready().await?;
                ensure!(
                    ok,
                    "I tried switching tabs, but I couldn’t confirm which one became active. Check the tab bar."
                );
                let answer = format!("Switched tabs in {}.", window.app);
                self.log(
                    "verified",
                    &answer,
                    "Verified ordered tab strip and active tab identity",
                    None,
                    None,
                    None,
                )?;
                Ok(Some(
                    json!({"answer": answer, "steps": 1, "verified": true}),
                ))
            }
            PlannedOp::Move { tab, to_index } => {
                let (dev, win, lock, ticket) = (
                    engine.device.clone(),
                    window.clone(),
                    engine.lock.clone(),
                    self.ticket,
                );
                tokio::task::spawn_blocking(move || {
                    dev.move_browser_tab(&win, tab, to_index, &lock, ticket)
                })
                .await??;
                let (dev, win, lock, ticket, snap) = (
                    engine.device.clone(),
                    window.clone(),
                    engine.lock.clone(),
                    self.ticket,
                    before.clone(),
                );
                let ok = tokio::task::spawn_blocking(move || {
                    tab_moved_exact(&snap, tab, to_index, || {
                        if !lock.live(ticket) {
                            return None;
                        }
                        dev.browser_tab_strip(&win).ok().flatten()
                    })
                })
                .await?;
                self.ready().await?;
                ensure!(
                    ok,
                    "I tried moving the tab, but I couldn’t confirm its new position. Check the tab bar."
                );
                let answer = format!("Moved the tab in {}.", window.app);
                self.log(
                    "verified",
                    &answer,
                    "Verified ordered tab strip position and unchanged membership",
                    None,
                    None,
                    None,
                )?;
                Ok(Some(
                    json!({"answer": answer, "steps": 1, "verified": true}),
                ))
            }
            PlannedOp::MoveWholeWindow(dest_display) => {
                let (dev, lock, ticket) = (engine.device.clone(), engine.lock.clone(), self.ticket);
                let info = platform::LaunchInfo {
                    app: window.app.clone(),
                    pid: window.pid,
                    title: window.title,
                    document: String::new(),
                    window: window.id.try_into()?,
                };
                tokio::task::spawn_blocking(move || {
                    ensure!(lock.live(ticket), "Window action stopped");
                    dev.place_launch(dest_display, &info)
                })
                .await??;
                let answer = format!("Moved {} to the requested display.", window.app);
                self.log(
                    "verified",
                    &answer,
                    "Moved single-tab browser window to requested display",
                    None,
                    None,
                    None,
                )?;
                Ok(Some(
                    json!({"answer": answer, "steps": 1, "verified": true}),
                ))
            }
            PlannedOp::Detach { tab, dest_display } => {
                let dev_list = engine.device.clone();
                let pid = window.pid;
                let prev_windows: std::collections::BTreeSet<u64> =
                    tokio::task::spawn_blocking(move || {
                        Ok::<_, anyhow::Error>(
                            dev_list
                                .displays(true)?
                                .into_iter()
                                .flat_map(|d| d.windows)
                                .filter(|w| w.pid == pid)
                                .map(|w| w.id)
                                .collect(),
                        )
                    })
                    .await??;
                let (dev, win, lock, ticket) = (
                    engine.device.clone(),
                    window.clone(),
                    engine.lock.clone(),
                    self.ticket,
                );
                tokio::task::spawn_blocking(move || {
                    dev.detach_browser_tab(&win, tab, &lock, ticket)
                })
                .await??;
                // Require the reviewed tab identity in a new single-tab window.
                let start = Instant::now();
                let mut new_win = None;
                for at in [40, 120, 260, 480, 800, 1200] {
                    tokio::time::sleep(Duration::from_millis(at).saturating_sub(start.elapsed()))
                        .await;
                    self.ready().await?;
                    let dev = engine.device.clone();
                    let known = prev_windows.clone();
                    let found = tokio::task::spawn_blocking(move || {
                        dev.displays(true).ok().and_then(|screens| {
                            screens.into_iter().flat_map(|d| d.windows).find(|w| {
                                w.pid == pid
                                    && !known.contains(&w.id)
                                    && detached_tab_matches(dev.as_ref(), w, tab)
                            })
                        })
                    })
                    .await?;
                    if found.is_some() {
                        new_win = found;
                        break;
                    }
                }
                let Some(detached) = new_win else {
                    bail!("I asked the browser to move the tab to a new window, but couldn’t confirm the new window.");
                };
                tokio::time::sleep(Duration::from_millis(SETTLE_DELAY_MS)).await;
                self.ready().await?;
                let (dev, lock, ticket) = (engine.device.clone(), engine.lock.clone(), self.ticket);
                tokio::task::spawn_blocking(move || {
                    ensure!(
                        detached_tab_matches(dev.as_ref(), &detached, tab),
                        "The detached tab changed before I could verify it."
                    );
                    ensure!(lock.live(ticket), "Stopped before placing window");
                    if let Some(dest) = dest_display {
                        let info = platform::LaunchInfo {
                            app: detached.app,
                            pid: detached.pid,
                            title: detached.title,
                            document: String::new(),
                            window: detached.id.try_into()?,
                        };
                        dev.place_launch(dest, &info)?;
                    }
                    Ok::<_, anyhow::Error>(())
                })
                .await??;
                let answer = if dest_display.is_some() {
                    format!(
                        "Moved the tab to a new {} window on the requested display.",
                        window.app
                    )
                } else {
                    format!("Moved the tab to a new {} window.", window.app)
                };
                self.log(
                    "verified",
                    &answer,
                    "Verified detached browser window",
                    None,
                    None,
                    None,
                )?;
                Ok(Some(
                    json!({"answer": answer, "steps": 1, "verified": true}),
                ))
            }
            PlannedOp::Close { tab, .. } => {
                let (dev, win, lock, ticket) = (
                    engine.device.clone(),
                    window.clone(),
                    engine.lock.clone(),
                    self.ticket,
                );
                tokio::task::spawn_blocking(move || {
                    dev.close_identified_browser_tab(&win, tab, &lock, ticket)
                })
                .await??;
                let (dev, win, lock, ticket, snap) = (
                    engine.device.clone(),
                    window.clone(),
                    engine.lock.clone(),
                    self.ticket,
                    before.clone(),
                );
                let ok = tokio::task::spawn_blocking(move || {
                    tab_closed_exact(&snap, tab, || {
                        if !lock.live(ticket) {
                            return None;
                        }
                        dev.browser_tab_strip(&win).ok().flatten()
                    })
                })
                .await?;
                self.ready().await?;
                ensure!(ok, "{TAB_UNCONFIRMED}");
                let answer = match cmd.action {
                    TabAction::CloseNamed(_) => format!("Closed the named {} tab.", window.app),
                    _ => format!("Closed the active tab in {}.", window.app),
                };
                self.log(
                    "verified",
                    &answer,
                    "Verified exact tab removal and remaining ordered tab identities",
                    None,
                    None,
                    None,
                )?;
                Ok(Some(json!({
                    "answer": answer,
                    "steps": 1,
                    "closed": 1,
                    "verified": true,
                })))
            }
            PlannedOp::NewTab => {
                let action = Action {
                    target: Target {
                        id: "win".into(),
                        role: "window".into(),
                        label: window.app.clone(),
                        rect: window.bounds,
                        ..Default::default()
                    },
                    gesture: Gesture::Shortcut {
                        key: "new_tab".into(),
                    },
                };
                let (dev, win, lock, ticket, snap) = (
                    engine.device.clone(),
                    window.clone(),
                    engine.lock.clone(),
                    self.ticket,
                    before.clone(),
                );
                let added = tokio::task::spawn_blocking(move || -> Result<Option<u64>> {
                    dev.focus(&win)?;
                    dev.dispatch(&win, &action, &lock, ticket)?;
                    Ok(tab_added_exact(&snap, || {
                        if !lock.live(ticket) {
                            return None;
                        }
                        dev.browser_tab_strip(&win).ok().flatten()
                    }))
                })
                .await??;
                self.ready().await?;
                if added.is_none() {
                    let msg = "Sent the new-tab shortcut once. I couldn’t confirm exactly one new tab in the original window. Check the tab bar before trying again.";
                    self.log("unverified", msg, "Direct procedure", None, None, None)?;
                    return Ok(Some(
                        json!({"answer": msg, "message": msg, "verified": false}),
                    ));
                }
                let msg = format!("Opened a new tab in {}.", window.app);
                self.log(
                    "verified",
                    &msg,
                    "Verified new tab identity",
                    None,
                    None,
                    None,
                )?;
                Ok(Some(
                    json!({"answer": msg, "message": msg, "verified": true}),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(ids: &[u64], selected: u64) -> TabStrip {
        TabStrip {
            window: WindowInfo {
                id: 9,
                pid: 25,
                app: "Google Chrome".into(),
                ..Default::default()
            },
            tabs: ids
                .iter()
                .map(|&id| TabInfo {
                    id,
                    title: format!("Tab {id}"),
                    selected: id == selected,
                    rect: Rect {
                        x: id as f64 * 100.,
                        y: 10.,
                        w: 90.,
                        h: 32.,
                    },
                    has_close: true,
                })
                .collect(),
        }
    }

    #[test]
    fn tab_closed_exact_rejects_wrong_tab_removal_and_reordering() {
        let before = strip(&[11, 22, 33], 22);
        // Removing intended tab 22 twice succeeds.
        let mut seq =
            std::collections::VecDeque::from([strip(&[11, 33], 33), strip(&[11, 33], 33)]);
        assert!(tab_closed_exact_with_delays(&before, 22, &[0], 0, || seq.pop_front()));

        // Removing wrong tab 33 instead of 22 MUST fail!
        let mut wrong =
            std::collections::VecDeque::from([strip(&[11, 22], 22), strip(&[11, 22], 22)]);
        assert!(!tab_closed_exact_with_delays(&before, 22, &[0], 0, || {
            wrong.pop_front()
        }));

        // Reordering remaining tabs [33, 11] MUST fail!
        let mut reordered =
            std::collections::VecDeque::from([strip(&[33, 11], 33), strip(&[33, 11], 33)]);
        assert!(!tab_closed_exact_with_delays(&before, 22, &[0], 0, || {
            reordered.pop_front()
        }));
    }

    #[test]
    fn tab_parser_recognizes_switch_move_close_and_rejects_questions() {
        assert_eq!(
            parse("Next tab in Chrome on the right"),
            Some(TabCommand {
                action: TabAction::Next,
                browser: Some("Google Chrome"),
                display: None,
                side_hint: Some(WindowSide::Right),
            })
        );
        assert_eq!(
            parse("Move this tab right in Chrome on the right screen"),
            Some(TabCommand {
                action: TabAction::MoveRight,
                browser: Some("Google Chrome"),
                display: Some(displays::TargetDisplay::Right),
                side_hint: None,
            })
        );
        assert_eq!(
            parse("Move this tab to the left"),
            Some(TabCommand {
                action: TabAction::MoveLeft,
                browser: None,
                display: None,
                side_hint: None,
            })
        );
        assert_eq!(
            parse("Move this tab to display 2"),
            Some(TabCommand {
                action: TabAction::MoveToDisplay,
                browser: None,
                display: Some(displays::TargetDisplay::Index(2)),
                side_hint: None,
            })
        );
        assert_eq!(
            parse("Close the Example Domain tab in Chrome"),
            Some(TabCommand {
                action: TabAction::CloseNamed("Example Domain".into()),
                browser: Some("Google Chrome"),
                display: None,
                side_hint: None,
            })
        );
        for rejected in [
            "How do I switch tabs?",
            "Don't close this tab",
            "Close this tab and open Notes",
            "Close the tabs you opened",
            "Close this Terminal tab",
        ] {
            assert!(parse(rejected).is_none(), "{rejected}");
        }
    }
}
