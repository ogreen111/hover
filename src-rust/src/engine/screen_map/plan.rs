//! Local suggestions only. No executable actions or reusable target IDs.
use super::Reading;
use crate::guard;
use anyhow::{ensure, Context, Result};

pub(in crate::engine) enum Goal {
    Search,
    Form,
    NumberFields,
    Settings,
    Named { label: String, role: &'static str },
}

impl Goal {
    pub(in crate::engine) fn parse(request: &str) -> Option<Self> {
        if guard::injected(request) {
            return None;
        }
        match request {
            "search" | "search this window" | "find the search box" => return Some(Self::Search),
            "fill out this form" | "fill in this form" | "complete this form"
            | "fill this form" => return Some(Self::Form),
            "open settings" | "open the settings" | "open preferences" => {
                return Some(Self::Settings)
            }
            _ => {}
        }
        if let Some(topic) = request.strip_prefix("search for ") {
            return (!topic.trim().is_empty() && !guard::danger(topic)).then_some(Self::Search);
        }
        let target = request
            .strip_prefix("open ")
            .or_else(|| request.strip_prefix("switch to "))?;
        let target = target.strip_prefix("the ").unwrap_or(target);
        for role in ["menu", "tab"] {
            if let Some(label) = target.strip_suffix(role).and_then(|s| s.strip_suffix(' ')) {
                if !label.is_empty()
                    && label.len() <= 80
                    && ((role == "menu" && label == "format") || !guard::danger(label))
                {
                    return Some(Self::Named {
                        label: label.into(),
                        role,
                    });
                }
            }
        }
        None
    }

    pub(in crate::engine) fn steps<'a>(
        &self,
        items: &'a [Reading<'a>],
        document: Option<crate::model::Rect>,
    ) -> Result<(Vec<String>, Vec<&'a Reading<'a>>)> {
        let in_document = |item: &Reading| {
            document
                .filter(|r| r.valid())
                .is_none_or(|r| r.contains(item.target.rect.center()))
        };
        let unique = |matches: &dyn Fn(&Reading) -> bool| -> Result<_> {
            let mut found = items.iter().filter(|item| matches(item));
            let first = found.next();
            ensure!(
                found.next().is_none(),
                "Multiple controls match. Narrow the visible choices and ask again."
            );
            Ok(first)
        };
        let missing =
            "The requested control isn't visible. Show the intended window and ask again.";
        match self {
            Self::Search => {
                let field = unique(&search_field)?;
                let button = unique(&|item| item.role == "search button")?;
                let Some(field) = field else {
                    let reveal = button.context(missing)?;
                    return Ok((vec![
                        format!("Check the search button in the {}.", reveal.area),
                        "If it opens a search box, ask for a new plan once the box appears. Stop if it would submit an existing query.".into(),
                    ], vec![reveal]));
                };
                let mut steps = vec![
                    format!("Focus the search field in the {}.", field.area),
                    "Check for existing text before entering your search terms.".into(),
                ];
                if let Some(button) = button.filter(|b| in_document(b) == in_document(field)) {
                    steps.push(format!(
                        "If the search button in the {} belongs to this field, use it when ready.",
                        button.area
                    ));
                } else {
                    steps.push(
                        "Check that Return runs the intended search before pressing it.".into(),
                    );
                }
                steps.push("Check the results for your search terms.".into());
                Ok((steps, vec![field]))
            }
            Self::Form | Self::NumberFields => {
                let mut fields = items
                    .iter()
                    .filter(|item| {
                        in_document(item)
                            && item.target.editable
                            && matches!(item.role, "text field" | "text area" | "combo box")
                            && !search_field(item)
                    })
                    .collect::<Vec<_>>();
                ensure!(!fields.is_empty(), "No editable form fields are visible.");
                ensure!(
                    fields.len() <= 8,
                    "Show a smaller section of the form with up to eight fields."
                );
                fields.sort_by(|a, b| {
                    let (a, b) = (a.target.rect, b.target.rect);
                    a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
                });
                let mut steps = Vec::new();
                for (i, field) in fields.iter().enumerate() {
                    ensure!(
                        !guard::danger(&field.target.label),
                        "Review sensitive fields yourself. No plan created."
                    );
                    let r = field.target.rect;
                    ensure!(
                        !fields[..i].iter().any(|other| {
                            let o = other.target.rect;
                            r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h
                        }),
                        "Overlapping fields. Show one form at a time."
                    );
                    let ordinal = fields[..=i]
                        .iter()
                        .filter(|other| other.role == field.role && other.area == field.area)
                        .count();
                    let order = if ordinal == 1 {
                        String::new()
                    } else {
                        format!(" #{ordinal}")
                    };
                    steps.push(format!(
                        "Check the {}{order} in the {} and fill it only if needed.",
                        field.role, field.area
                    ));
                }
                steps.push("Review the entries and stop before submitting.".into());
                Ok((steps, fields))
            }
            Self::Settings => {
                let control = unique(&|item| {
                    item.role == "settings button"
                        || (matches!(item.role, "button" | "menu item" | "tab" | "link")
                            && matches!(
                                item.target.label.trim().to_ascii_lowercase().as_str(),
                                "settings" | "preferences"
                            ))
                })?
                .context(missing)?;
                Ok((
                    vec![
                        format!("Open the {} in the {}.", control.role, control.area),
                        "Check that the intended settings appear. Stop before changing anything."
                            .into(),
                    ],
                    vec![control],
                ))
            }
            Self::Named { label, role } => {
                let control = unique(&|item| {
                    (item.role == *role || (*role == "menu" && item.role == "menu button"))
                        && item.target.label.trim().to_lowercase() == *label
                })?
                .context(missing)?;
                Ok((
                    vec![
                        format!(
                            "Open the matching {} in the {}.",
                            control.role, control.area
                        ),
                        format!(
                            "Verify the intended {role} is open before choosing anything else."
                        ),
                    ],
                    vec![control],
                ))
            }
        }
    }
}

fn search_field(item: &Reading) -> bool {
    item.target.editable
        && (item.role == "search field"
            || (item.role == "text field"
                && matches!(
                    item.target.label.trim().to_ascii_lowercase().as_str(),
                    "search" | "search field" | "find"
                )))
}
