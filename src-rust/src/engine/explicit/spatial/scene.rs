use super::{layout, Frame, Layout};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Scene {
    pub(super) controls: Layout,
    dialog: bool,
    menu: bool,
    loading: bool,
    error: bool,
}

impl Scene {
    pub(super) fn read(frame: &Frame, region: &str) -> Self {
        let mut scene = Self {
            controls: layout(frame, region),
            dialog: false,
            menu: false,
            loading: false,
            error: false,
        };
        let bounds = frame.window.bounds;
        // Untyped spans can also come from disabled controls or document prose.
        for t in frame.targets.iter().chain(&frame.scene_signals) {
            let r = t.rect;
            if t.protected || t.editable || !r.valid() || !bounds.contains(r.center()) {
                continue;
            }
            let role = t.role.to_ascii_lowercase();
            match role.strip_prefix("ax").unwrap_or(&role) {
                "dialog" | "systemdialog" | "sheet" => scene.dialog = true,
                _ if !region.is_empty() && super::super::position(bounds, r) != region => continue,
                "menu" | "menuitem" => scene.menu = true,
                "progressindicator" | "busyindicator" | "progressbar" => scene.loading = true,
                "statictext" | "status" | "alert" if t.label.len() <= 48 => {
                    match t.label.trim().to_ascii_lowercase().as_str() {
                        "loading" | "loading..." | "loading…" | "in progress" => {
                            scene.loading = true
                        }
                        "error"
                        | "an error occurred"
                        | "an error occurred."
                        | "failed to load"
                        | "connection failed"
                        | "something went wrong"
                        | "something went wrong." => scene.error = true,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        scene
    }

    pub(super) fn dialog(&self) -> bool {
        self.dialog
    }

    pub(super) fn overview(&self) -> String {
        let total: usize = self.controls.values().sum();
        let mut answer = format!(
            "{total} visible control{}.",
            if total == 1 { "" } else { "s" }
        );
        for (active, description) in [
            (self.dialog, " Dialog open."),
            (self.menu, " Menu open."),
            (self.loading, " Loading or in progress."),
            (self.error, " Error visible."),
        ] {
            if active {
                answer.push_str(description);
            }
        }
        let mut groups: Vec<_> = self.controls.iter().collect();
        groups.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
        for ((role, area), count) in groups {
            let detail = format!(" {role} ×{count} ({area}).");
            if answer.len() + detail.len() > 300 {
                break;
            }
            answer.push_str(&detail);
        }
        answer
    }

    pub(super) fn delta(&self, previous: &Self) -> Option<String> {
        let mut changes = Vec::new();
        for (now, before, on, off) in [
            (
                self.dialog,
                previous.dialog,
                "Dialog opened.",
                "Dialog closed.",
            ),
            (self.menu, previous.menu, "Menu opened.", "Menu closed."),
            (
                self.loading,
                previous.loading,
                "Loading or progress started.",
                "Loading or progress ended.",
            ),
            (
                self.error,
                previous.error,
                "Error appeared.",
                "Error cleared.",
            ),
        ] {
            if now != before {
                changes.push(if now { on } else { off });
            }
        }
        (!changes.is_empty()).then(|| changes.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Rect, Target};

    fn frame() -> Frame {
        let mut frame = Frame::default();
        frame.window.bounds = Rect {
            x: 0.,
            y: 0.,
            w: 300.,
            h: 300.,
        };
        frame.window.app = "private app".into();
        frame.window.title = "private title".into();
        frame
    }

    fn target(role: &str, label: &str) -> Target {
        Target {
            role: role.into(),
            label: label.into(),
            rect: Rect {
                x: 10.,
                y: 10.,
                w: 20.,
                h: 20.,
            },
            ..Target::default()
        }
    }

    #[test]
    fn regional_controls_use_window_coordinates_even_in_a_document_or_toolbar() {
        let mut f = frame();
        f.document = Some(Rect {
            x: 0.,
            y: 50.,
            w: 300.,
            h: 250.,
        });
        let mut toolbar = target("AXButton", "Preview");
        toolbar.rect.x = 250.;
        let mut link = target("AXLink", "Details");
        link.rect.x = 250.;
        link.rect.y = 60.;
        f.targets = vec![toolbar, link];
        let scoped = Scene::read(&f, "top right");
        assert_eq!(scoped.controls.get(&("button", "top right")), Some(&1));
        assert_eq!(scoped.controls.get(&("link", "top right")), Some(&1));
        let full = Scene::read(&f, "");
        assert_eq!(full.controls.get(&("button", "right of toolbar")), Some(&1));
        assert_eq!(
            full.controls.get(&("link", "top right of document")),
            Some(&1)
        );
    }

    #[test]
    fn region_ignores_unrelated_layout_and_status_but_never_dialogs() {
        let mut f = frame();
        let idle = Scene::read(&f, "top right");
        f.targets.push(target("AXButton", "Preview"));
        f.scene_signals.push(target("AXProgressIndicator", ""));
        assert_eq!(Scene::read(&f, "top right"), idle);
        let left = Scene::read(&f, "top left");
        assert!(left.loading && !left.controls.is_empty());
        f.scene_signals.push(target("AXSheet", ""));
        assert!(Scene::read(&f, "top right").dialog());
    }

    #[test]
    fn reports_state_changes_in_both_directions() {
        let mut f = frame();
        let idle = Scene::read(&f, "");
        f.scene_signals = vec![
            target("AXSheet", ""),
            target("AXMenu", ""),
            target("AXProgressIndicator", ""),
            target("AXStaticText", "An error occurred."),
        ];
        let active = Scene::read(&f, "");
        assert!(active.dialog());
        assert_eq!(active.delta(&active), None);
        assert_eq!(
            active.delta(&idle).unwrap(),
            "Dialog opened. Menu opened. Loading or progress started. Error appeared."
        );
        assert_eq!(
            idle.delta(&active).unwrap(),
            "Dialog closed. Menu closed. Loading or progress ended. Error cleared."
        );
        assert_eq!(
            active.overview(),
            "0 visible controls. Dialog open. Menu open. Loading or in progress. Error visible."
        );
    }

    #[test]
    fn requires_visible_role_specific_evidence() {
        let mut f = frame();
        let idle = Scene::read(&f, "");
        f.targets = vec![
            target("AXMenuButton", "Loading"),
            target("AXPopUpButton", "Error"),
            target("AXButton", "Dialog"),
        ];
        f.scene_signals = vec![
            target("AXStaticText", "Loading data can cause an error."),
            target("AXAlert", "Confirm deletion"),
            target("AXDialog", ""),
            target("AXBusyIndicator", ""),
            target("AXStatus", "Error"),
        ];
        f.scene_signals[2].rect.x = -100.;
        f.scene_signals[3].protected = true;
        f.scene_signals[4].editable = true;
        assert_eq!(Scene::read(&f, "").delta(&idle), None);
        f.targets.push(target("AXMenuItem", "private item"));
        f.scene_signals.push(target("AXStaticText", " Loading… "));
        assert_eq!(
            Scene::read(&f, "").delta(&idle).unwrap(),
            "Menu opened. Loading or progress started."
        );
    }

    #[test]
    fn overview_is_bounded_and_independent_of_labels_and_order() {
        let mut f = frame();
        for role in ["AXButton", "AXLink", "AXRow", "AXTab", "AXTextField"] {
            for i in 0..9 {
                let mut t = target(role, "private label");
                t.rect.x += (i % 3) as f64 * 100.;
                t.rect.y += (i / 3) as f64 * 100.;
                f.targets.push(t);
            }
        }
        f.targets.push(target("AXButton", "Search"));
        let scene = Scene::read(&f, "");
        let summary = scene.overview();
        assert!(summary.starts_with("46 visible controls. button ×2 (top left)."));
        assert!(summary.chars().count() <= 300);
        assert!(!summary.contains("private"));
        f.targets.reverse();
        f.targets[0].label = "Close".into();
        assert_eq!(scene, Scene::read(&f, ""));
    }
}
