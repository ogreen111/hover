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
    Find {
        label: String,
        role: String,
        region: String,
    },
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

impl Query {
    pub(super) fn read<'a>(&self, f: &'a Frame) -> Result<Vec<Reading<'a>>> {
        let mut readings = Vec::new();
        for t in &f.targets {
            let Some((kind, area)) = layout::describe(t, f.window.bounds, f.document) else {
                continue;
            };
            let mut nearby = None;
            match self {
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
        matches!(self, Self::Find { .. })
    }

    pub(super) fn validate(&self, redactor: &guard::Redactor) -> Result<()> {
        if let Self::Find { label, .. }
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
