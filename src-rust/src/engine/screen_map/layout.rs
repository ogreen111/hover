use crate::model::{Rect, Target};

// Native capture already excludes disabled controls. Target has no enabled flag.
pub(in crate::engine) fn describe(
    target: &Target,
    bounds: Rect,
    document: Option<Rect>,
) -> Option<(&'static str, &'static str)> {
    let r = target.rect;
    if target.protected
        || !r.valid()
        || !bounds.contains((r.x, r.y))
        || r.x + r.w > bounds.x + bounds.w
        || r.y + r.h > bounds.y + bounds.h
    {
        return None;
    }

    let role = target.role.to_ascii_lowercase();
    let kind = match role.strip_prefix("ax").unwrap_or(&role) {
        "button" => match target.label.trim().to_ascii_lowercase().as_str() {
            "🔍" | "🔎" | "search" => "search button",
            "←" | "‹" | "back" => "back button",
            "→" | "›" | "forward" => "forward button",
            "×" | "✕" | "✖" | "close" => "close button",
            "⚙" | "⚙️" | "settings" => "settings button",
            "↻" | "⟳" | "refresh" => "refresh button",
            "+" => "plus button",
            "…" | "⋯" | "more" => "more button",
            _ => "button",
        },
        "link" => "link",
        "menu" => "menu",
        "menubutton" | "popupbutton" => "menu button",
        "menuitem" => "menu item",
        "tab" | "tabbutton" => "tab",
        "textfield" | "textbox" => "text field",
        "textarea" => "text area",
        "searchfield" => "search field",
        "combobox" => "combo box",
        "checkbox" => "checkbox",
        "radiobutton" => "radio button",
        "switch" => "switch",
        "row" | "tablerow" => "row",
        "listitem" => "list item",
        "cell" => "cell",
        "slider" => "slider",
        "incrementor" => "stepper",
        "disclosuretriangle" => "disclosure triangle",
        _ => return None,
    };

    let (x, y) = r.center();
    let third = |offset: f64, size: f64| ((offset * 3. / size) as usize).min(2);
    let location = match document.filter(|d| d.valid()) {
        Some(d) if d.contains((x, y)) => [
            [
                "top left of document",
                "top center of document",
                "top right of document",
            ],
            [
                "middle left of document",
                "center of document",
                "middle right of document",
            ],
            [
                "bottom left of document",
                "bottom center of document",
                "bottom right of document",
            ],
        ][third(y - d.y, d.h)][third(x - d.x, d.w)],
        Some(d) if r.y + r.h <= d.y && d.y < bounds.y + bounds.h && x >= d.x && x < d.x + d.w => {
            ["left of toolbar", "center of toolbar", "right of toolbar"][third(x - d.x, d.w)]
        }
        _ => [
            ["top left", "top center", "top right"],
            ["middle left", "center", "middle right"],
            ["bottom left", "bottom center", "bottom right"],
        ][third(y - bounds.y, bounds.h)][third(x - bounds.x, bounds.w)],
    };
    Some((kind, location))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect {
        x: -300.,
        y: 50.,
        w: 300.,
        h: 300.,
    };

    fn control(role: &str) -> Target {
        Target {
            role: role.into(),
            label: "private title".into(),
            context: "private context".into(),
            rect: Rect {
                x: -300.,
                y: 50.,
                w: 20.,
                h: 20.,
            },
            ..Target::default()
        }
    }

    #[test]
    fn only_exact_symbols_name_buttons() {
        let mut t = control("AXButton");
        t.label = "🔍 private query".into();
        assert_eq!(describe(&t, WINDOW, None), Some(("button", "top left")));
        t.label = "🔍".into();
        assert_eq!(
            describe(&t, WINDOW, None),
            Some(("search button", "top left"))
        );
        t.role = "AXLink".into();
        assert_eq!(describe(&t, WINDOW, None), Some(("link", "top left")));
    }

    #[test]
    fn uses_window_coordinates_and_native_document_evidence() {
        let mut t = control("AXTabButton");
        let doc = Rect {
            y: 100.,
            h: 250.,
            ..WINDOW
        };
        assert_eq!(
            describe(&t, WINDOW, Some(doc)),
            Some(("tab", "left of toolbar"))
        );
        t.rect.x = -160.;
        t.rect.y = 190.;
        assert_eq!(
            describe(&t, WINDOW, Some(doc)),
            Some(("tab", "center of document"))
        );
        assert_eq!(
            describe(&t, WINDOW, Some(Rect::default())),
            Some(("tab", "center"))
        );
        t.rect.x = -20.;
        t.rect.y = 330.;
        assert_eq!(describe(&t, WINDOW, None), Some(("tab", "bottom right")));
    }

    #[test]
    fn document_position_is_relative_to_its_own_bounds() {
        let mut t = control("AXLink");
        t.rect.x = -60.;
        t.rect.y = 190.;
        let doc = Rect {
            x: -100.,
            w: 100.,
            ..WINDOW
        };
        assert_eq!(
            describe(&t, WINDOW, Some(doc)),
            Some(("link", "center of document"))
        );
    }

    #[test]
    fn fields_and_rows_use_static_roles() {
        for role in ["AXTextField", "textbox"] {
            let mut t = control(role);
            t.editable = true;
            assert_eq!(describe(&t, WINDOW, None), Some(("text field", "top left")));
        }
        assert_eq!(
            describe(&control("AXRow"), WINDOW, None),
            Some(("row", "top left"))
        );
    }

    #[test]
    fn omits_unknown_protected_and_clipped_controls() {
        for role in ["AXSecureTextField", "AXStaticText", "private role"] {
            assert_eq!(describe(&control(role), WINDOW, None), None);
        }
        let mut t = control("AXSwitch");
        t.protected = true;
        assert_eq!(describe(&t, WINDOW, None), None);
        t.protected = false;
        for x in [f64::NAN, -301., -19., 10.] {
            t.rect.x = x;
            assert_eq!(describe(&t, WINDOW, None), None);
        }
    }
}
