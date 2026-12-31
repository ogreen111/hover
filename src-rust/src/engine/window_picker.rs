//! A local choice grants one AX scan, never a share or a desktop action.
use super::*;

impl Run<'_> {
    pub(super) async fn pick_window(&self, redactor: &guard::Redactor) -> Result<WindowInfo> {
        let mut labels = Vec::new();
        let mut windows = Vec::new();
        let limit = std::env::var_os("REFLEXDESK_TARGET_PID");
        let dev = self.engine.device.clone();
        let displays = tokio::task::spawn_blocking(move || dev.accessibility_windows()).await??;
        for (i, screen) in displays.into_iter().enumerate() {
            for w in screen.windows {
                if w.id == 0
                    || w.pid == 0
                    || !w.bounds.valid()
                    || limit
                        .as_ref()
                        .is_some_and(|v| v.to_str().and_then(|s| s.parse().ok()) != Some(w.pid))
                {
                    continue;
                }
                // Titles may reveal private documents. Use only the app and
                // geometry relative to its display, even with capture allowed.
                let app: String = guard::safe_app_name(&w, redactor)
                    .chars()
                    .filter(|c| {
                        !c.is_control()
                            && !matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                    .collect();
                if app.trim().is_empty() {
                    continue;
                }
                let b = w.bounds;
                labels.push(format!(
                    "{} · Display {} · {:.0}×{:.0} at {:.0}, {:.0}",
                    app.trim(),
                    i + 1,
                    b.w,
                    b.h,
                    b.x - screen.bounds.x,
                    b.y - screen.bounds.y
                ));
                windows.push(w);
            }
        }
        ensure!(
            !windows.is_empty(),
            "No eligible windows. Show the window and try again."
        );
        let card = Review {
            nonce: Uuid::new_v4().to_string(),
            req_id: self.id.clone(),
            label: "Choose a window".into(),
            context: "Local window selection".into(),
            reason: "Scan text locally. Hover will ask again before sharing.".into(),
            details: String::new(),
            probability: 1.,
            rect: Rect::default(),
            expires: review_expiry(),
        };
        // Different processes can have the same redacted name and geometry.
        // Never resolve indistinguishable choices by list order.
        let (_, ReviewReply::Window(index)) = self
            .review_card(card, None, ReviewKind::Standard, None, labels.clone())
            .await?
        else {
            bail!("Select a window first");
        };
        ensure!(
            labels
                .iter()
                .filter(|label| **label == labels[index])
                .count()
                == 1,
            "Two windows look identical. Move them apart and pick again."
        );
        Ok(windows.swap_remove(index))
    }
}

// Describe the redacted snapshot before approval. Counts exclude field values.
// Finishing an AX traversal cannot establish that the app exposed every view.
pub(super) fn coverage(f: &Frame, summary: &Value) -> String {
    let text = summary["other_text"].as_str().unwrap_or_default();
    let status = if text.chars().count() >= Frame::SUMMARY_TEXT_LIMIT {
        "Text at limit"
    } else if text.trim().is_empty() || text.trim() == f.window.title.trim() {
        "No extra text"
    } else {
        "Text found"
    };
    let controls = f.targets.len();
    let fields = f
        .targets
        .iter()
        .filter(|t| t.editable && !t.protected)
        .count();
    let suffix = |n| if n == 1 { "" } else { "s" };
    format!(
        "{status} · {controls} control{} · {fields} field{}",
        suffix(controls),
        suffix(fields)
    )
}
