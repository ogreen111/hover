use super::{layout, Frame, Layout};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::engine) enum Condition {
    Maximum,
    LoadingStopped,
    Error,
    Indicator(&'static str),
}

impl Condition {
    pub(in crate::engine) fn peer_seen(
        self,
        frame: &Frame,
        settling: bool,
    ) -> anyhow::Result<bool> {
        let scene = Scene::read(frame, "");
        anyhow::ensure!(!scene.dialog() && !scene.menu, "Peer obscured.");
        match self {
            Self::Maximum => {
                let bars = frame
                    .scene_signals
                    .iter()
                    .chain(&frame.targets)
                    .filter(|t| {
                        matches!(
                            t.role.to_ascii_lowercase().trim_start_matches("ax"),
                            "progressindicator" | "progressbar"
                        )
                    })
                    .count();
                if bars == 0 {
                    return Ok(false);
                }
                anyhow::ensure!(
                    bars == 1 && scene.progress.is_some(),
                    "Need one readable peer progress bar."
                );
            }
            Self::Indicator(name) => {
                let family = if name == "Saved" {
                    ["Saved", "Saving", "Save failure"]
                } else {
                    ["Synced", "Syncing", "Sync failure"]
                };
                anyhow::ensure!(
                    settling
                        || family
                            .iter()
                            .filter(|s| scene.indicators.contains(**s))
                            .count()
                            <= 1,
                    "Ambiguous peer indicators."
                );
            }
            _ => {}
        }
        Ok(self.matches(&scene, None))
    }

    pub(in crate::engine) fn parse(request: &str) -> Option<(usize, Self)> {
        let goal = request
            .strip_prefix("tell me when ")
            .or_else(|| request.strip_prefix("let me know when "))
            .or_else(|| request.strip_prefix("watch this window until "))?;
        for (phrase, condition) in [
            ("the progress bar reaches 100%", Self::Maximum),
            ("loading stops", Self::LoadingStopped),
            ("an error appears", Self::Error),
            ("it says saving", Self::Indicator("Saving")),
            ("it says saved", Self::Indicator("Saved")),
            ("a save failure appears", Self::Indicator("Save failure")),
            ("it says syncing", Self::Indicator("Syncing")),
            ("it says synced", Self::Indicator("Synced")),
            ("a sync failure appears", Self::Indicator("Sync failure")),
        ] {
            if let Some(tail) = goal.strip_prefix(phrase) {
                if tail.is_empty() || tail.starts_with(char::is_whitespace) || tail.starts_with(',')
                {
                    return Some((request.len() - tail.len(), condition));
                }
            }
        }
        None
    }

    pub(in crate::engine) fn description(self) -> &'static str {
        match self {
            Self::Maximum => "Progress bar at 100%",
            Self::LoadingStopped => "Loading indicator gone after being visible",
            Self::Error => "Error indicator",
            Self::Indicator(name) => name,
        }
    }

    pub(super) fn matches(self, scene: &Scene, prior_loading: Option<bool>) -> bool {
        match self {
            Self::Maximum => scene.progress == Some("100%"),
            Self::LoadingStopped => !scene.loading && prior_loading == Some(true),
            Self::Error => scene.error,
            Self::Indicator(name) => {
                let family = match name {
                    "Saved" | "Saving" | "Save failure" => ["Saved", "Saving", "Save failure"],
                    _ => ["Synced", "Syncing", "Sync failure"],
                };
                scene.indicators.contains(name)
                    && family
                        .iter()
                        .filter(|&&s| scene.indicators.contains(s))
                        .count()
                        == 1
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Scene {
    pub(super) controls: Layout,
    dialog: bool,
    menu: bool,
    pub(super) loading: bool,
    progress: Option<&'static str>,
    error: bool,
    // Store only fixed categories. Separate notices can coexist in a single window.
    indicators: std::collections::BTreeSet<&'static str>,
}

impl Scene {
    pub(super) fn read(frame: &Frame, region: &str) -> Self {
        let mut scene = Self {
            controls: layout(frame, region),
            dialog: false,
            menu: false,
            loading: false,
            progress: None,
            error: false,
            indicators: Default::default(),
        };
        let bounds = frame.window.bounds;
        // Untyped spans can also come from disabled controls or document prose.
        let mut saw_bar = false;
        let controls = frame.targets.iter().map(|t| (t, false));
        let signals = frame.scene_signals.iter().map(|t| (t, true));
        for (t, signal) in controls.chain(signals) {
            let r = t.rect;
            if t.protected || t.editable || !r.valid() || !bounds.contains(r.center()) {
                continue;
            }
            let role = t.role.to_ascii_lowercase();
            match role.strip_prefix("ax").unwrap_or(&role) {
                "dialog" | "systemdialog" | "sheet" => scene.dialog = true,
                _ if !region.is_empty() && super::super::position(bounds, r) != region => continue,
                "menu" | "menuitem" => scene.menu = true,
                "busyindicator" => scene.loading = true,
                "progressindicator" | "progressbar" => {
                    scene.loading = true;
                    // Never attribute a range to one of several visible bars.
                    scene.progress = if saw_bar || !signal || t.role != "AXProgressIndicator" {
                        None
                    } else {
                        match t.context.as_str() {
                            "progress:0" => Some("under 25%"),
                            "progress:25" => Some("25% to under 50%"),
                            "progress:50" => Some("50% to under 75%"),
                            "progress:75" => Some("75% to under 100%"),
                            "progress:100" => Some("100%"),
                            _ => None,
                        }
                    };
                    saw_bar = true;
                }
                "statictext" | "status" | "alert" if t.label.len() <= 48 => {
                    let indicator = match t.label.trim().to_ascii_lowercase().as_str() {
                        "loading" | "loading..." | "loading…" | "in progress" => {
                            scene.loading = true;
                            continue;
                        }
                        "error"
                        | "an error occurred"
                        | "an error occurred."
                        | "failed to load"
                        | "connection failed"
                        | "something went wrong"
                        | "something went wrong." => {
                            scene.error = true;
                            continue;
                        }
                        "saving" | "saving..." | "saving…" => "Saving",
                        "saved" | "all changes saved" => "Saved",
                        "save failed" | "failed to save" => "Save failure",
                        "syncing" | "syncing..." | "syncing…" => "Syncing",
                        "synced" => "Synced",
                        "sync failed" | "failed to sync" => "Sync failure",
                        _ => continue,
                    };
                    // A button or link can expose its caption again as a text child.
                    if matches!(role.as_str(), "axstatictext" | "statictext")
                        && frame.targets.iter().any(|control| {
                            !std::ptr::eq(control, t) && control.rect.contains(r.center())
                        })
                    {
                        continue;
                    }
                    scene.indicators.insert(indicator);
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
        if let Some(range) = self.progress {
            answer.push_str(&format!(" Progress bar shows {range}."));
        }
        for name in &self.indicators {
            answer.push_str(&format!(" {name} indicator visible."));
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
                changes.push(if now { on } else { off }.to_owned());
            }
        }
        if self.progress != previous.progress {
            if let Some(range) = self.progress {
                changes.push(format!("Progress bar now shows {range}."));
            } else if self.loading {
                changes.push("Progress range no longer available.".into());
            }
        }
        for name in previous.indicators.difference(&self.indicators) {
            changes.push(format!("{name} indicator disappeared."));
        }
        for name in self.indicators.difference(&previous.indicators) {
            changes.push(format!("{name} indicator appeared."));
        }
        (!changes.is_empty()).then(|| changes.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Rect, Target};

    #[test]
    fn phase142_conditions_require_unambiguous_evidence() {
        let mut f = frame();
        let synced = Condition::Indicator("Synced");
        f.scene_signals.push(target("AXStatus", "Synced"));
        assert!(synced.matches(&Scene::read(&f, ""), None));
        for other in ["Syncing", "Sync failed"] {
            f.scene_signals.push(target("AXStatus", other));
            let scene = Scene::read(&f, "");
            assert!(!synced.matches(&scene, None));
            assert!(!Condition::Indicator("Sync failure").matches(&scene, None));
            f.scene_signals.pop();
        }
        let idle = Scene::read(&f, "");
        assert!(!Condition::LoadingStopped.matches(&idle, None));
        assert!(!Condition::LoadingStopped.matches(&idle, Some(false)));
        assert!(Condition::LoadingStopped.matches(&idle, Some(true)));
        let mut bar = target("AXProgressIndicator", "");
        bar.context = "progress:100".into();
        f.scene_signals.push(bar);
        let full = Scene::read(&f, "");
        assert!(Condition::Maximum.matches(&full, None));
        assert!(!Condition::LoadingStopped.matches(&full, Some(true)));
    }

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
    fn phase141_only_fixed_progress_ranges_reach_reports() {
        let mut f = frame();
        f.scene_signals
            .push(target("AXProgressIndicator", "Private upload"));
        let generic = Scene::read(&f, "");
        for (category, range) in [
            ("progress:0", "under 25%"),
            ("progress:25", "25% to under 50%"),
            ("progress:50", "50% to under 75%"),
            ("progress:75", "75% to under 100%"),
            ("progress:100", "100%"),
        ] {
            f.scene_signals[0].context = category.into();
            let next = Scene::read(&f, "");
            assert!(next
                .overview()
                .ends_with(&format!("Progress bar shows {range}.")));
            assert_eq!(
                next.delta(&generic),
                Some(format!("Progress bar now shows {range}."))
            );
            assert_eq!(
                generic.delta(&next).as_deref(),
                Some("Progress range no longer available.")
            );
            assert!(!next.overview().contains("Private"));
        }
        f.scene_signals[0].context = "progress:93 Private".into();
        assert_eq!(Scene::read(&f, ""), generic);
        f.scene_signals[0].context = "progress:100".into();
        f.targets = std::mem::take(&mut f.scene_signals);
        assert!(!Scene::read(&f, "").overview().contains('%'));
    }

    #[test]
    fn phase141_ranges_require_one_visible_bar_in_scope() {
        let mut f = frame();
        let mut bar = target("AXProgressIndicator", "");
        bar.context = "progress:50".into();
        f.scene_signals = vec![bar.clone(), bar];
        assert!(!Scene::read(&f, "").overview().contains('%'));
        f.scene_signals[1].context.clear();
        assert!(!Scene::read(&f, "").overview().contains('%'));
        f.scene_signals[1].rect.x = 250.;
        assert!(Scene::read(&f, "top left").overview().contains("50%"));
        f.scene_signals[0].protected = true;
        assert!(!Scene::read(&f, "top left").overview().contains('%'));
    }

    #[test]
    fn phase140_status_transitions_are_exact_scoped_and_label_free() {
        let mut f = frame();
        let idle = Scene::read(&f, "");
        for (text, category) in [
            (" Saving… ", "Saving"),
            ("ALL CHANGES SAVED", "Saved"),
            ("Save failed", "Save failure"),
            ("Syncing...", "Syncing"),
            ("Synced", "Synced"),
            ("Sync failed", "Sync failure"),
        ] {
            f.scene_signals = vec![target("AXStaticText", text), target("AXStatus", text)];
            let next = Scene::read(&f, "top left");
            assert_eq!(
                next.overview(),
                format!("0 visible controls. {category} indicator visible.")
            );
            assert_eq!(
                next.delta(&idle).unwrap(),
                format!("{category} indicator appeared.")
            );
            assert_eq!(
                idle.delta(&next).unwrap(),
                format!("{category} indicator disappeared.")
            );
            assert_eq!(Scene::read(&f, "bottom right"), idle);
            f.scene_signals.reverse();
            assert_eq!(Scene::read(&f, ""), next);
        }
    }

    #[test]
    fn phase140_concurrent_notices_change_independently() {
        let mut f = frame();
        f.scene_signals = vec![
            target("AXStatus", "Saving"),
            target("AXStaticText", "Syncing…"),
        ];
        let before = Scene::read(&f, "");
        f.scene_signals.reverse();
        f.scene_signals[1] = target("AXAlert", "Failed to save");
        let after = Scene::read(&f, "");
        assert_eq!(
            after.delta(&before).unwrap(),
            "Saving indicator disappeared. Save failure indicator appeared."
        );
        assert!(after.overview().contains("Syncing indicator visible."));
    }

    #[test]
    fn phase140_control_captions_are_not_save_notices() {
        for role in ["AXButton", "AXLink", "AXCell", "AXTextField"] {
            let mut f = frame();
            f.targets.push(target(role, "Saved"));
            let idle = Scene::read(&f, "");
            let mut caption = target("AXStaticText", "Saved");
            caption.rect.w = 10.;
            f.scene_signals.push(caption);
            assert_eq!(Scene::read(&f, ""), idle, "{role}");
            f.scene_signals[0].rect.x += 40.;
            assert_eq!(
                Scene::read(&f, "").delta(&idle).unwrap(),
                "Saved indicator appeared."
            );
        }
    }

    #[test]
    fn phase140_ignores_prose_actions_and_hidden_or_private_status_text() {
        let mut f = frame();
        let idle = Scene::read(&f, "");
        f.scene_signals = vec![
            target("AXStatus", "Saved"),
            target("AXAlert", "Sync failed"),
            target("AXStaticText", "Saving"),
            target("AXStaticText", "Saved to private-project"),
            target("AXStaticText", "Not synced"),
            target("AXButton", "Saved"),
        ];
        f.scene_signals[0].protected = true;
        f.scene_signals[1].editable = true;
        f.scene_signals[2].rect.y = -120.;
        assert_eq!(Scene::read(&f, ""), idle);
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
