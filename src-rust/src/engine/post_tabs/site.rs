use super::*;

fn words(text: &str) -> Vec<&str> {
    text.split([' ', '-'])
        .filter(|word| !word.is_empty())
        .collect()
}

fn phrase_matches(goal: &[&str], label: &str) -> bool {
    if goal.len() < 2
        || label.len() > 80
        || !label
            .chars()
            .all(|ch| ch.is_alphanumeric() || " &'-".contains(ch))
    {
        return false;
    }
    let parts = words(label);
    parts.len() <= goal.len() + 2
        && parts.windows(goal.len()).any(|phrase| phrase == goal)
        && !parts
            .iter()
            .any(|word| matches!(*word, "not" | "without" | "except" | "exclude"))
        && !guard::danger(label)
        && !guard::injected(label)
}

// Only "find" expands these labels. Explicit "open" steps stay literal.
const GOALS: &[&[&str]] = &[
    &["faq", "faqs", "frequently asked questions"],
    &["contact", "contact us"],
    &["shipping", "shipping information", "shipping policy"],
    &["returns", "return policy", "returns policy"],
];
const HELP: &[&str] = &["help", "support", "help center", "customer support"];

#[derive(PartialEq)]
struct Hop {
    label: String,
    url: Url,
    intermediate: bool,
}

fn choose(
    page: &BrowserPage,
    matches: impl Fn(&str) -> bool,
    visited: &[Url],
    intermediate: bool,
    redactor: &guard::Redactor,
) -> Result<Option<Hop>> {
    let source = crate::firecrawl::public_url(&page.document)?;
    ensure!(
        source.scheme() == "https" && !redactor.secret(source.as_str()),
        "Use a public HTTPS page."
    );
    let mut choice: Option<Hop> = None;
    for link in page
        .links
        .as_ref()
        .context("Incomplete browser link list.")?
    {
        let label = link.label.trim().to_lowercase();
        if !matches(&label) {
            continue;
        }
        let url = crate::firecrawl::public_url(&link.url)?;
        ensure!(
            source.origin() == url.origin()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.as_str().len() <= 400
                && !redactor.secret(url.as_str())
                && redactor.display(url.as_str()) == url.as_str()
                && !redactor.secret(&label)
                && redactor.display(&label) == label
                && usable_link(&url, &source, redactor),
            "This link is outside the permitted site or address format."
        );
        if intermediate && visited.contains(&url) {
            continue;
        }
        if let Some(previous) = &choice {
            ensure!(
                previous.url == url,
                "Multiple destinations match. Use ‘open’ with the exact label."
            );
        } else {
            choice = Some(Hop {
                label,
                url,
                intermediate,
            });
        }
    }
    Ok(choice)
}

fn unchanged(a: &BrowserPage, b: &BrowserPage) -> Result<()> {
    ensure!(
        a.same_window(b)
            && a.window.app == b.window.app
            && a.document == b.document
            && a.tabs == b.tabs
            && a.tab_ids == b.tab_ids,
        "The browser page or tabs changed."
    );
    Ok(())
}

pub(in crate::engine) struct Checkpoint {
    at: Instant,
    page: BrowserPage,
    remaining: Vec<String>,
    visited: Vec<Url>,
    save: bool,
}

impl Run<'_> {
    pub(in crate::engine) async fn resume_site(&mut self, c: &Session<'_>) -> Result<Value> {
        let mut pause = self
            .paused_site
            .take()
            .filter(|pause| pause.at.elapsed() < Duration::from_secs(120))
            .context("No recent site navigation to resume.")?;
        let labels = std::mem::take(&mut pause.remaining);
        self.follow_site(c, labels, false, pause.save, Some(pause))
            .await
    }

    pub(in crate::engine) async fn follow_site(
        &mut self,
        c: &Session<'_>,
        labels: Vec<String>,
        discover: bool,
        save: bool,
        resume: Option<Checkpoint>,
    ) -> Result<Value> {
        ensure!(
            labels.iter().all(|s| !c.k.redactor.secret(s)),
            "Use plain link names."
        );
        let goal = labels[0].as_str();
        let phrase = words(goal);
        let aliases = GOALS.iter().copied().find(|names| names.contains(&goal));
        let auto_help = discover && aliases.is_some() && labels.len() == 1;
        let describe = |label: &str| format!("Review and open “{label}” in a new tab");
        let mut steps: Vec<_> = labels
            .iter()
            .take(if discover { 1 } else { labels.len() })
            .map(|label| describe(label))
            .collect();
        if save {
            steps.push("Review and save the verified link in Apple Notes".into());
        }
        if matches!(self.mode, Mode::Guide | Mode::DryRun) {
            let mut preview = steps.join(", then ");
            if auto_help {
                preview.push_str(". If needed, review up to two Help or Support pages first");
            } else if discover && labels.len() > 1 {
                preview.push_str(&format!(
                    ". If needed, first review {}",
                    labels[1..].join(" then ")
                ));
            }
            return Ok(json!({"proposed":preview, "message":preview}));
        }
        ensure!(
            self.mode == Mode::Drive
                && c.p.screen
                && self.engine.device.supports().tab_batches
                && std::env::var_os("REFLEXDESK_TARGET_PID").is_none(),
            "Use Safety mode with browser access."
        );
        if save {
            ensure!(
                self.engine.device.supports().platform == "macos" && !c.p.local_only,
                "Saving links requires macOS and permission to use synced apps."
            );
        }
        c.p.require_network()?;
        self.engine.device.require_control()?;
        let mut page = self.read_browser_links().await?;
        ensure!(
            page.window.id != 0 && page.window.pid != 0 && page.tabs > 0,
            "Cannot verify the browser window."
        );
        self.engine
            .event("plan", json!({"req_id":self.id,"steps":steps}));
        let mut visited = if let Some(pause) = resume {
            unchanged(&pause.page, &page)?;
            pause.visited
        } else {
            vec![crate::firecrawl::public_url(&page.document)?]
        };
        let mut index = 0;
        while index + usize::from(save) < steps.len() {
            self.step = index + 1;
            self.report(index, steps.len(), "running", &steps[index]);
            let literal = [if discover {
                goal
            } else {
                labels[index].as_str()
            }];
            let names = if discover {
                aliases.unwrap_or(&literal)
            } else {
                &literal
            };
            // Recompute the full choice after approval. A newly visible direct
            // link invalidates approval for a detour, even if its URL still exists.
            let select = |current: &BrowserPage| -> Result<Option<Hop>> {
                let mut direct = choose(
                    current,
                    |label| names.contains(&label),
                    &visited,
                    false,
                    &c.k.redactor,
                )?;
                if discover && direct.is_none() && phrase.len() >= 2 {
                    direct = choose(
                        current,
                        |label| phrase_matches(&phrase, label),
                        &visited,
                        false,
                        &c.k.redactor,
                    )?;
                }
                if direct.is_some() || !discover || index >= 2 {
                    return Ok(direct);
                }
                if let Some(via) = labels.get(index + 1) {
                    choose(current, |label| label == via, &visited, true, &c.k.redactor)
                } else if auto_help {
                    choose(
                        current,
                        |label| HELP.contains(&label),
                        &visited,
                        true,
                        &c.k.redactor,
                    )
                } else {
                    Ok(None)
                }
            };
            let mut target = select(&page)?;
            for (attempt, delay) in [200, 450].into_iter().enumerate() {
                // A Help link can render before the direct destination.
                if target
                    .as_ref()
                    .is_some_and(|hop| !hop.intermediate || attempt > 0)
                {
                    break;
                }
                self.update_progress("recovering", "Checking for a direct link on the same page");
                tokio::time::sleep(Duration::from_millis(delay)).await;
                let fresh = self.read_browser_links().await?;
                unchanged(&page, &fresh)?;
                target = select(&fresh)?;
                page = fresh;
            }
            if target.is_none()
                && index > 0
                && !discover
                && self.origin == Origin::Local
                && page.has_tab_ids()
            {
                page.links = None;
                page.window.title.clear();
                self.paused_site = Some(Checkpoint {
                    at: Instant::now(),
                    page,
                    remaining: labels[index..].to_vec(),
                    visited,
                    save,
                });
                bail!("Link missing. Keep this tab open and type “resume site navigation” as your next request within two minutes.");
            }
            let hop = target.context("No matching link appeared within the route limit.")?;
            let url = &hop.url;
            ensure!(!visited.contains(url), "This route would revisit a page.");
            if hop.intermediate {
                steps.insert(index, describe(&hop.label));
                self.engine
                    .event("plan", json!({"req_id":self.id,"steps":steps}));
                self.report(index, steps.len(), "running", &steps[index]);
            }
            let frame = Frame {
                window: page.window.clone(),
                ..Default::default()
            };
            let step = navigation::Navigation::web(url.as_str(), None).step();
            let reason = match guard::judge_with(
                &frame,
                &step,
                &agent::window_pick("open_url"),
                self.mode,
                self.origin,
                false,
                c.p.client_yolo,
            ) {
                Verdict::Allow => "Check this destination before continuing.".to_owned(),
                Verdict::Confirm(reason) => reason,
                Verdict::Block(reason) => bail!("{reason}"),
                _ => bail!("Could not validate this destination."),
            };
            let deadline = self
                .review(Review {
                    nonce: Uuid::new_v4().to_string(),
                    req_id: self.id.clone(),
                    label: describe(&hop.label),
                    context: page.window.app.clone(),
                    reason,
                    details: format!("Open in a new tab · {url}"),
                    probability: 0.,
                    rect: page.window.bounds,
                    expires: review_expiry(),
                })
                .await?;
            let fresh = self.read_browser_links().await?;
            unchanged(&page, &fresh)?;
            ensure!(
                select(&fresh)?.as_ref() == Some(&hop),
                "The reviewed link or route changed."
            );
            self.sequence_started = true;
            let (mut next, tab) = self
                .open_and_verify_destination(
                    fresh,
                    url.to_string(),
                    Destination::Tab,
                    true,
                    Some(deadline),
                )
                .await?;
            for delay in [100, 250, 500] {
                if next.restricted
                    || guard::private_window(&next.window)
                    || !matches!(next.document.as_str(), "" | "about:blank")
                {
                    break;
                }
                self.update_progress("recovering", "Waiting for the new tab without reopening it");
                tokio::time::sleep(Duration::from_millis(delay)).await;
                let fresh = self.read_browser_links().await?;
                ensure!(
                    next.same_window(&fresh)
                        && next.tabs == fresh.tabs
                        && next.tab_ids == fresh.tab_ids,
                    "The new tab changed before loading."
                );
                next = fresh;
            }
            ensure!(
                !next.restricted
                    && !guard::private_window(&next.window)
                    && (!page.has_tab_ids() || tab.is_some())
                    && web_url(&next.document).as_ref() == Some(url),
                "A tab opened but the destination was not confirmed. Stopped."
            );
            visited.push(hop.url);
            index += 1;
            if index < steps.len() {
                page = self.read_browser_links().await?;
                unchanged(&next, &page)?;
            }
            self.report(index, steps.len(), "running", "Destination verified");
        }
        if save {
            self.step = index + 1;
            self.report(index, steps.len(), "running", &steps[index]);
            let item = crate::platform::OrganizerItem::Note(visited.last().unwrap().to_string());
            let (context, _, deadline) = self
                .review_item(c, "Save link in Apple Notes", &item)
                .await?;
            let fresh = self.read_browser_links().await?;
            unchanged(&page, &fresh)?;
            self.check_drive_mode()?;
            let mut result = self
                .write_item(&item, context, steps.len(), deadline)
                .await?;
            result["opened"] = json!(index);
            return Ok(result);
        }
        let noun = if index == 1 { "tab" } else { "tabs" };
        Ok(
            json!({"verified":true,"opened":index,"answer":format!("Verified {index} new {noun} on the same site.")}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrase_matching_requires_ordered_whole_words_and_plain_labels() {
        for label in [
            "product warranty policy",
            "warranty-policy details",
            "warranty   policy",
        ] {
            assert!(phrase_matches(&words("warranty policy"), label), "{label}");
        }
        for label in [
            "warranty policyholder",
            "policy warranty",
            "warranty other policy",
            "download warranty policy",
            "warranty policy\ncontinue",
            "not warranty policy",
            "reviews for product warranty policy",
        ] {
            assert!(!phrase_matches(&words("warranty policy"), label), "{label}");
        }
        assert!(!phrase_matches(&words("policy"), "warranty policy"));
    }
}
