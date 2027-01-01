//! Read-only descriptions of stable, visible controls. No observed text is returned.
pub(super) mod layout;
mod plan;
pub(super) use plan::Goal;

use super::{explicit::position, guard, Frame, Rect, Target};
use anyhow::{ensure, Result};
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Default)]
pub(super) enum Query {
    #[default]
    All,
    Plan {
        goal: Goal,
        coach: bool,
    },
    Group(&'static str),
    Relative {
        label: String,
        side: &'static str,
        region: String,
        button: bool,
    },
    Find {
        label: String,
        role: String,
        region: String,
    },
}

static RELATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)^(?:the\s+)?(icon|button)\s+(?P<immediate>immediately\s+)?(?:to\s+the\s+)?(?P<side>right\s+of|left\s+of|above|below|under)\b(?P<anchor>.*)$").unwrap()
});

// A reference alone is neither a lookup nor permission to inspect the screen.
pub(super) fn relative_description(text: &str) -> bool {
    RELATION.is_match(crate::utterance::core(text))
}

pub(super) fn relative(text: &str) -> Option<Result<Query, &'static str>> {
    static ANCHOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r#"^(?P<open>["“]?)(?P<label>[\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79}?)(?P<close>["”]?)"#,
            r"(?P<window> in this window)?",
            r"(?: (?:in|at) (?:the )?(?P<area>(?:top|bottom)[ -](?:left|center|right)|middle[ -](?:left|right)|center))?$"
        )).unwrap()
    });
    let lower = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let which;
    let (request, extended) = if let Some(rest) = lower.strip_prefix("show me which ") {
        let (role, relation) = rest.split_once(" is ")?;
        if !matches!(role, "button" | "icon") {
            return None;
        }
        which = format!("{role} {relation}");
        (which.as_str(), true)
    } else if let Some(rest) = ["point out ", "point at ", "where can i find ", "find "]
        .iter()
        .find_map(|lead| lower.strip_prefix(lead))
    {
        (rest, true)
    } else {
        let rest = ["point to ", "where is ", "where's ", "where’s ", "highlight ", "show me "]
            .iter()
            .find_map(|lead| lower.strip_prefix(lead))?;
        (rest, false)
    };
    let m = RELATION.captures(request)?;
    // An explicit current window can precede or follow a recognized area.
    // Consume it at most once; never treat another app as part of the label.
    let target = m["anchor"].trim();
    let local = target.strip_suffix(" in this window");
    let Some(anchor) = ANCHOR.captures(local.unwrap_or(target)) else {
        return Some(Err("Specify one visible text label."));
    };
    let quoted = match (&anchor["open"], &anchor["close"]) {
        ("", "") => false,
        ("\"", "\"") | ("“", "”") => true,
        _ => return Some(Err("Specify one visible text label.")),
    };
    if local.is_some() && anchor.name("window").is_some() {
        return Some(Err("Ask about one visible label in this window."));
    }
    let label = &anchor["label"];
    // A final word such as "In" in "Sign In" has no scope after it.
    if !quoted && label.split_whitespace().rev().skip(1).any(|word| matches!(word,
        "in" | "at" | "on" | "from" | "within" | "inside" | "using" | "via" | "across"
    )) {
        return Some(Err("Ask about one visible label in this window."));
    }
    let extended = extended || quoted || m.name("immediate").is_some();
    if label.split_whitespace().any(|word| {
        matches!(word, "and" | "then" | "click" | "press" | "launch" | "tap")
            || extended && matches!(word, "or" | "open" | "type" | "drag")
    }) || extended && (guard::danger(label) || guard::injected(label))
    {
        return Some(Err("Ask for one icon without additional actions."));
    }
    Some(Ok(Query::Relative {
        label: label.trim().into(),
        side: match &m["side"] {
            "right of" => "right of",
            "left of" => "left of",
            "above" => "above",
            _ => "below",
        },
        region: anchor
            .name("area")
            .map_or(String::new(), |v| v.as_str().replace('-', " ")),
        button: &m[1] == "button",
    }))
}

pub(super) fn parse(text: &str) -> Option<Query> {
    let lower = text.to_lowercase();
    match lower.as_str() {
        "number the fields in this form" | "number the form fields" | "number these fields" => {
            return Some(Query::Plan {
                goal: Goal::NumberFields,
                coach: false,
            });
        }
        "describe this window"
        | "describe the layout of this window"
        | "describe the screen layout"
        | "show me the controls"
        | "what controls are on this screen"
        | "what can i click here" => return Some(Query::All),
        "show me the form fields"
        | "what fields are on this screen"
        | "map the form fields"
        | "where can i type"
        | "what fields are in this form" => return Some(Query::Group("field")),
        "show me the menus" | "what menus are visible" => return Some(Query::Group("menu")),
        "show me the icons" | "what icons are visible" => return Some(Query::Group("icon")),
        "show me the buttons" | "what buttons are visible" => return Some(Query::Group("button")),
        _ => {}
    }
    static FIND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"^(?:point to|where is|highlight|show me) (?:the )?",
        r"(?:([\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79}?) )??",
        r"(search field|text field|field|text area|combo box|dropdown|menu button|menu|radio button|slider|stepper|disclosure triangle|icon)",
        r"(?: (?:in|at) (?:the )?((?:top|bottom)[ -](?:left|center|right)|middle[ -](?:left|right)|center))?$"
    )).unwrap()
    });
    let m = FIND.captures(&lower)?;
    // Preserve explicit OCR phrases while retaining bare "text field" and "text area".
    if !lower.starts_with("show me ")
        && m.get(1)
            .is_some_and(|v| v.as_str() == "text" || v.as_str().starts_with("text "))
    {
        return None;
    }
    Some(Query::Find {
        label: m.get(1).map_or("", |v| v.as_str()).to_owned(),
        role: m[2].to_string(),
        region: m
            .get(3)
            .map_or(String::new(), |v| v.as_str().replace('-', " ")),
    })
}

fn matches_role(kind: &str, role: &str) -> bool {
    match role {
        "field" => matches!(
            kind,
            "search field" | "text field" | "text area" | "combo box"
        ),
        "menu" => kind.starts_with("menu"),
        "dropdown" => matches!(kind, "menu button" | "combo box"),
        "icon" => kind.ends_with(" button") && !matches!(kind, "radio button" | "menu button"),
        "button" => kind.ends_with("button"),
        _ => kind == role,
    }
}

// Keep geometry and labels in memory for verification only. Counts alone
// cannot distinguish a moving or replaced control in the same region.
#[derive(PartialEq)]
pub(super) struct Reading<'a> {
    pub(super) target: &'a Target,
    role: &'static str,
    pub(super) area: &'static str,
    anchor: Option<Rect>,
}

fn anchor(f: &Frame, t: &Target, wanted: &str) -> Option<Rect> {
    let field = t.rect;
    let mut nearby = f.spans.iter().filter(|s| {
        let r = s.rect;
        let left = (0.0..=80.0).contains(&(field.x - r.x - r.w))
            && (r.center().1 - field.center().1).abs() <= field.h.min(r.h) * 0.5;
        let above = (0.0..=24.0).contains(&(field.y - r.y - r.h)) && (r.x - field.x).abs() <= 12.;
        let same_pane = f
            .document
            .is_none_or(|d| d.contains(r.center()) == d.contains(field.center()));
        r.valid()
            && f.window.bounds.contains((r.x, r.y))
            && r.y + r.h <= f.window.bounds.y + f.window.bounds.h
            && r.x + r.w <= f.window.bounds.x + f.window.bounds.w
            && same_pane
            && (left || above)
            && !s.text.trim().is_empty()
    });
    let span = nearby.next()?;
    (nearby.next().is_none()
        && span.text.trim().trim_end_matches(':').trim().to_lowercase() == wanted)
        .then_some(span.rect)
}

pub(super) fn adjacent(anchor: Rect, icon: Rect, side: &str) -> bool {
    let (x, y) = anchor.center();
    let (ix, iy) = icon.center();
    let (gap, aligned) = match side {
        "right of" => (
            icon.x - anchor.x - anchor.w,
            (iy - y).abs() <= anchor.h.min(icon.h) / 2.,
        ),
        "left of" => (
            anchor.x - icon.x - icon.w,
            (iy - y).abs() <= anchor.h.min(icon.h) / 2.,
        ),
        "above" => (
            anchor.y - icon.y - icon.h,
            (ix - x).abs() <= anchor.w.min(icon.w) / 2.,
        ),
        "below" => (
            icon.y - anchor.y - anchor.h,
            (ix - x).abs() <= anchor.w.min(icon.w) / 2.,
        ),
        _ => return false,
    };
    aligned && (0.0..=80.0).contains(&gap)
}

fn relative_read<'a>(
    f: &'a Frame,
    label: &str,
    side: &'static str,
    region: &str,
    button: bool,
) -> Result<Vec<Reading<'a>>> {
    let bounds = f.window.bounds;
    let visible = |r: Rect| {
        r.valid()
            && bounds.contains((r.x, r.y))
            && r.x + r.w <= bounds.x + bounds.w
            && r.y + r.h <= bounds.y + bounds.h
    };
    let mut spans = f
        .spans
        .iter()
        .filter(|s| s.text.trim().to_lowercase() == label && visible(s.rect));
    let Some(span) = spans.next() else {
        return Ok(vec![]);
    };
    ensure!(
        spans.next().is_none() && !guard::injected(&span.text),
        "Use one unique visible label."
    );
    let mut anchors = f
        .icon_evidence
        .iter()
        .filter(|t| t.role == "AXStaticText" && t.rect == span.rect);
    let Some(anchor) = anchors.next() else {
        return Ok(vec![]);
    };
    ensure!(
        anchors.next().is_none()
            && !anchor.context.is_empty()
            && !anchor.protected
            && !anchor.editable,
        "Cannot confirm the label's pane."
    );
    let mut matches = f.icon_evidence.iter().filter(|t| {
        (t.role == "AXButton" || (!button && t.role == "AXImage"))
            && t.label.is_empty()
            && t.id.is_empty()
            && !t.protected
            && !t.editable
            && visible(t.rect)
            && t.context == anchor.context
            && f.document
                .is_none_or(|d| d.contains(span.rect.center()) == d.contains(t.rect.center()))
            && adjacent(span.rect, t.rect, side)
            && (region.is_empty() || position(bounds, t.rect) == region)
    });
    let Some(target) = matches.next() else {
        return Ok(vec![]);
    };
    ensure!(
        matches.next().is_none(),
        "More than one icon there. Add an area."
    );
    // Consider all siblings, including candidates outside the requested region.
    // Any overlap with the box enclosing the pair makes adjacency uncertain.
    let a = anchor.rect;
    let b = target.rect;
    let blocked = f.icon_evidence.iter().any(|other| {
        if other.context != anchor.context
            || std::ptr::eq(other, anchor)
            || std::ptr::eq(other, target)
        {
            return false;
        }
        let r = other.rect;
        !r.valid()
            || (r.x < (a.x + a.w).max(b.x + b.w)
                && r.x + r.w > a.x.min(b.x)
                && r.y < (a.y + a.h).max(b.y + b.h)
                && r.y + r.h > a.y.min(b.y))
    });
    ensure!(
        !blocked,
        "Cannot confirm an adjacent icon. Nothing clicked."
    );
    Ok(vec![Reading {
        target,
        role: side,
        area: position(bounds, target.rect),
        anchor: Some(span.rect),
    }])
}

impl Query {
    pub(super) fn read<'a>(&self, f: &'a Frame) -> Result<Vec<Reading<'a>>> {
        if let Self::Relative {
            label,
            side,
            region,
            button,
        } = self
        {
            return relative_read(f, label, side, region, *button);
        }
        let mut readings = Vec::new();
        for t in &f.targets {
            let Some((kind, area)) = layout::describe(t, f.window.bounds, f.document) else {
                continue;
            };
            let mut nearby = None;
            match self {
                Self::Relative { .. } => unreachable!(),
                Self::All | Self::Plan { .. } => {}
                Self::Group(role) if !matches_role(kind, role) => continue,
                Self::Group(_) => {}
                Self::Find {
                    label,
                    role,
                    region,
                } => {
                    let name = t.label.trim().to_lowercase();
                    let search = role == "search field"
                        && kind == "text field"
                        && matches!(name.as_str(), "search" | "find" | "search field");
                    if !(matches_role(kind, role) || search)
                        || (!region.is_empty() && position(f.window.bounds, t.rect) != region)
                    {
                        continue;
                    }
                    if !label.is_empty()
                        && name != *label
                        && !(role == "icon" && kind.strip_suffix(" button") == Some(label.as_str()))
                    {
                        if !t.editable || !matches!(name.as_str(), "text field" | "text area") {
                            continue;
                        }
                        nearby = anchor(f, t, label);
                        if nearby.is_none() {
                            continue;
                        }
                    }
                }
            }
            readings.push(Reading {
                target: t,
                role: kind,
                area,
                anchor: nearby,
            });
        }
        ensure!(
            !matches!(self, Self::Find { .. }) || readings.len() <= 1,
            "More than one matching control. Specify a region such as top right."
        );
        Ok(readings)
    }

    pub(super) fn is_find(&self) -> bool {
        matches!(self, Self::Find { .. } | Self::Relative { .. })
    }

    pub(super) fn validate(&self, redactor: &guard::Redactor) -> Result<()> {
        if let Self::Find { label, .. }
        | Self::Relative { label, .. }
        | Self::Plan {
            goal: Goal::Named { label, .. },
            ..
        } = self
        {
            ensure!(
                !redactor.secret(label) && !guard::injected(label),
                "Use a plain control label."
            );
        }
        Ok(())
    }
}

pub(super) fn point(readings: &[Reading<'_>]) -> (Rect, &'static str, &'static str, &'static str) {
    let item = &readings[0];
    (
        item.target.rect,
        item.role,
        item.area,
        if item.anchor.is_some() {
            "nearby_label"
        } else {
            "accessibility"
        },
    )
}

pub(super) fn summary(readings: &[Reading<'_>]) -> String {
    let mut areas = BTreeMap::<_, BTreeMap<_, usize>>::new();
    for item in readings {
        *areas
            .entry(item.area)
            .or_default()
            .entry(item.role)
            .or_default() += 1;
    }
    let mut lines = Vec::new();
    for (area, roles) in areas {
        let items = roles
            .into_iter()
            .map(|(role, n)| {
                let suffix = match (n, role) {
                    (1, _) => "",
                    (_, "checkbox" | "switch" | "combo box") => "es",
                    _ => "s",
                };
                format!("{n} {role}{suffix}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("{area} ({items})"));
    }
    format!("Visible controls by location. {}.", lines.join(". "))
}

#[cfg(test)]
mod icon_tests {
    use super::*;

    #[test]
    fn phase149_relations_are_aligned_and_bounded() {
        let anchor = Rect {
            x: 100.,
            y: 100.,
            w: 40.,
            h: 40.,
        };
        for (side, dx, dy) in [
            ("right of", 1., 0.),
            ("left of", -1., 0.),
            ("above", 0., -1.),
            ("below", 0., 1.),
        ] {
            let at = |gap, drift| Rect {
                x: 100. + dx * (40. + gap) + dy * drift,
                y: 100. + dy * (40. + gap) + dx * drift,
                ..anchor
            };
            assert!(adjacent(anchor, at(80., 0.), side));
            assert!(!adjacent(anchor, at(81., 0.), side));
            assert!(!adjacent(anchor, at(-1., 0.), side));
            assert!(!adjacent(anchor, at(5., 21.), side));
        }
    }
}

#[cfg(test)]
#[test]
fn phase221_relative_lookups_keep_literal_anchors_and_scope() {
    use super::tasks::{parse, Task};
    for request in [
        "Where can I find the icon left of Reports?", "Point out the icon left of Reports",
        "Find the button left of Reports", "Where is the icon immediately left of Reports?",
        "Show me which button is left of Reports", "Point at the icon left of Reports",
    ] {
        assert!(matches!(parse(request), Some(Task::Guide(_))), "{request}");
        let Some(Ok(Query::Relative { label, side, .. })) = relative(crate::utterance::core(request))
            else { panic!("{request}") };
        assert_eq!((label.as_str(), side), ("reports", "left of"));
    }
    assert!(matches!(relative("Point to the icon below Sign In"),
        Some(Ok(Query::Relative { label, .. })) if label == "sign in"));
    assert!(matches!(relative("Point to the icon below Open"),
        Some(Ok(Query::Relative { label, .. })) if label == "open"));
    assert!(matches!(relative("Find the icon below the Reports label"),
        Some(Ok(Query::Relative { label, .. })) if label == "the reports label"));
    assert!(matches!(parse("Find the Print button in both Preview and TextEdit"), Some(Task::Navigate(_))));
    for text in ["Click the icon below Reports", "Don't point at the icon below Reports",
        "The icon immediately below Reports", "Search the web for the icon below Reports"] {
        assert!(relative(crate::utterance::core(text)).is_none(), "{text}");
    }
}

#[cfg(test)]
#[test]
fn phase149_requires_a_lookup_before_claiming_a_conversation() {
    assert!(matches!(
        super::tasks::parse("On this site show me the icon under Status"),
        Some(super::tasks::Task::Site { discover: true, .. })
    ));
    assert!(super::discovery::web_task(
        "Search the web for the icon above Status"
    ));
    for text in [
        "The button below the chart isn't working.",
        "The icon above is broken, why?",
        "the icon under Status in the top right",
        "icon left of Total",
    ] {
        assert!(relative(crate::utterance::core(text)).is_none(), "{text}");
        for voice in [true, false] {
            let preview = super::preview::preview(
                text,
                super::preview::Context {
                    voice,
                    ..Default::default()
                },
            );
            assert_eq!(preview.route, "lane.answer", "{text}");
            assert!(!preview.reads_screen, "{text}");
        }
    }
}
