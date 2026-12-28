// User-authored goals only. No model-generated steps or saved workflow replay.
use super::*;
use crate::{navigation, platform::OrganizerItem};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Selection {
    Brief,
    Sources(usize),
    Ratings(usize),
}

pub(super) enum Task {
    Create(OrganizerItem),
    SaveBrief {
        topic: Option<String>,
        selection: Selection,
        textedit: bool,
    },
    Search(Box<navigation::Navigation>, post_tabs::Request),
    Invalid(&'static str),
}

impl Task {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::SaveBrief { textedit: true, .. } => "Draft research in TextEdit",
            Self::Create(OrganizerItem::Note(_)) | Self::SaveBrief { .. } => "Create an Apple note",
            Self::Create(OrganizerItem::Reminder(_)) => "Create a reminder",
            Self::Create(OrganizerItem::Event { .. }) => "Create a calendar event",
            Self::Search(..) => "Search and open results",
            Self::Invalid(_) => "Check task wording",
        }
    }
    pub(super) fn browser(&self) -> bool {
        matches!(self, Self::Search(..))
    }
}

fn event(text: &str) -> Option<OrganizerItem> {
    static EVENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^(.+?) on ([0-9]{4})-([0-9]{2})-([0-9]{2}) at ([0-9]{1,2}):([0-9]{2}) for ([0-9]{1,3}) minutes[.!]?$"
    ).unwrap()
    });
    let m = EVENT.captures(text)?;
    let year = m[2].parse().ok()?;
    let month = m[3].parse().ok()?;
    let day = m[4].parse().ok()?;
    let hour = m[5].parse().ok()?;
    let minute = m[6].parse().ok()?;
    let duration = m[7].parse().ok()?;
    time::Date::from_calendar_date(year, time::Month::try_from(month).ok()?, day).ok()?;
    if year < 1900 || hour > 23 || minute > 59 || !(1..=480).contains(&duration) {
        return None;
    }
    Some(OrganizerItem::Event {
        title: m[1].trim().to_owned(),
        year,
        month,
        day,
        hour,
        minute,
        duration,
    })
}

pub(super) fn parse(text: &str) -> Option<Task> {
    let core = crate::utterance::lead(text);
    let lower = core.to_ascii_lowercase();
    static SAVE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^(?:research (?P<topic>.+?)(?P<compare>,? (?:and )?compare (?:their )?(?:reviews|ratings),?)? and )?",
            r"(?P<verb>save|create|draft|put) (?:a brief|a summary|that brief|",
            r"(?:(?:the )?top (?P<top>\w+)(?: by rating)?|(?P<sources>\w+) sources?)(?P<reuse> from that brief)?)",
            r" in (?P<app>(?:apple )?notes|textedit)$"
        )).unwrap()
    });
    if let Some(m) = SAVE.captures(crate::utterance::tail(core)) {
        let topic = m.name("topic").map(|v| v.as_str());
        let textedit = m["app"].eq_ignore_ascii_case("textedit");
        let top = m.name("top");
        let requested = top.or_else(|| m.name("sources"));
        if m.name("compare").is_some() && top.is_none() {
            return Some(Task::Invalid(
                "Specify the top two to five results by rating.",
            ));
        }
        // Preserve the existing plain TextEdit brief route.
        if textedit && requested.is_none() {
            return None;
        }
        if requested.is_none() && topic.is_none() && !lower.starts_with("save that brief in ") {
            return None;
        }
        if text.contains(char::is_control) || topic.is_some_and(|t| !brief_goal::public_topic(t)) {
            return Some(Task::Invalid("Choose one short public research topic."));
        }
        if requested.is_some() && (topic.is_some() == m.name("reuse").is_some()) {
            return Some(Task::Invalid(
                "Name a research topic or ask for results from that brief.",
            ));
        }
        let verb = m["verb"].to_ascii_lowercase();
        if textedit != matches!(verb.as_str(), "draft" | "put") {
            return Some(Task::Invalid("Save in Notes or draft in TextEdit."));
        }
        let selection = if let Some(word) = requested {
            let n = match word.as_str().to_ascii_lowercase().as_str() {
                "two" | "2" => 2,
                "three" | "3" => 3,
                "four" | "4" => 4,
                "five" | "5" => 5,
                _ => {
                    return Some(Task::Invalid(
                        "Ask for two to five sources or rated results.",
                    ))
                }
            };
            if top.is_some() {
                Selection::Ratings(n)
            } else {
                Selection::Sources(n)
            }
        } else {
            Selection::Brief
        };
        return Some(Task::SaveBrief {
            topic: topic.map(str::to_owned),
            selection,
            textedit,
        });
    }
    for (prefix, note) in [
        ("create a note saying ", true),
        ("create a note in apple notes: ", true),
        ("create a reminder to ", false),
        ("add a reminder to ", false),
    ] {
        if lower.starts_with(prefix) {
            let title = core[prefix.len()..].trim().to_owned();
            return Some(Task::Create(if note {
                OrganizerItem::Note(title)
            } else {
                OrganizerItem::Reminder(title)
            }));
        }
    }
    let prefix = "create a calendar event ";
    if lower.starts_with(prefix) {
        return Some(event(&core[prefix.len()..]).map(Task::Create).unwrap_or(Task::Invalid("Use a title followed by ‘on YYYY-MM-DD at HH:MM for 30 minutes’ in local 24-hour time.")));
    }
    static BATCH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^((?:open |search |google ).+?),? (?:and then|then|and) (open (?:the )?first (?:two|three|four|five|[2-5]) results in new tabs)[.!?]?$"
    ).unwrap()
    });
    let m = BATCH.captures(core)?;
    let nav = navigation::parse(&m[1])?;
    let terms = nav.google_terms.as_deref()?;
    if nav.browser.is_none() || guard::injected(terms) || terms.contains(char::is_control) {
        return Some(Task::Invalid(
            "Name the browser and a single public Google search.",
        ));
    }
    Some(Task::Search(Box::new(nav), post_tabs::requested(&m[2])?))
}

impl Run<'_> {
    pub(super) fn report(&mut self, done: usize, total: usize, status: &str, detail: &str) {
        self.progress = Some((done, total));
        self.update_progress(status, detail);
    }

    pub(super) fn update_progress(&self, status: &str, detail: &str) {
        if let Some((completed, total)) = self.progress {
            self.engine.event("plan_progress",json!({"req_id":self.id,"completed":completed,"total":total,"status":status,"detail":detail}));
        }
    }

    pub(super) async fn run_task(&mut self, c: &Session<'_>, task: Task) -> Result<Value> {
        let label = task.label();
        if let Task::Invalid(message) = task {
            bail!(message)
        }
        let steps = if task.browser() {
            [
                "Verify the Google search in the requested browser",
                "Review and open matching result tabs",
            ]
        } else if matches!(task, Task::SaveBrief { topic: Some(_), .. }) {
            [
                "Prepare attributed excerpts using Firecrawl or a matching brief",
                "Review and save in Apple Notes",
            ]
        } else if matches!(task, Task::SaveBrief { .. }) {
            ["Check the prepared brief", "Review and save in Apple Notes"]
        } else {
            ["Review the exact item", label]
        };
        let (selection, textedit) = match &task {
            Task::SaveBrief {
                selection,
                textedit,
                ..
            } => (*selection, *textedit),
            _ => (Selection::Brief, false),
        };
        let mut steps = steps.to_vec();
        if textedit {
            steps[1] = "Review and verify an unsaved TextEdit draft";
        }
        let check = match selection {
            Selection::Sources(n) => {
                Some(format!("Check {n} excerpts from distinct source domains"))
            }
            Selection::Ratings(n) => {
                Some(format!("Rank {n} results by explicit ratings out of five"))
            }
            Selection::Brief => None,
        };
        if let Some(detail) = &check {
            steps.insert(1, detail);
        }
        let total = steps.len();
        if matches!(self.mode, Mode::DryRun | Mode::Guide) {
            return Ok(
                json!({"message":format!("Preview · {}",steps.join(", then ")),"proposed":steps.join(", then ")}),
            );
        }
        ensure!(
            self.mode == Mode::Drive && c.p.screen,
            "Use Safety mode with desktop access for this task."
        );
        ensure!(
            std::env::var_os("REFLEXDESK_TARGET_PID").is_none(),
            "This session is limited to one app."
        );
        self.engine.device.require_control()?;
        self.ready().await?;
        self.check_drive_mode()?;
        self.engine
            .event("plan", json!({"req_id":self.id,"steps":steps}));
        self.report(0, total, "running", steps[0]);
        if let Task::Search(nav, batch) = task {
            return self.search_results(c, *nav, batch).await;
        }
        ensure!(
            self.engine.device.supports().platform == "macos",
            "Apple organizer actions require macOS."
        );
        ensure!(
            textedit || !c.p.local_only,
            "Apple apps may sync items. Device only mode blocks this action."
        );
        let mut checkpoint = None;
        let item = match task {
            Task::Create(item) => item,
            Task::SaveBrief { topic, .. } => {
                if let Some(topic) = topic {
                    self.plan_brief(
                        c,
                        agent::BriefRequest::Goal(brief_goal::Goal::Search(&topic)),
                    )
                    .await?;
                }
                let (pin, text) = self.prepared_output(c, selection)?;
                if check.is_some() {
                    self.report(2, total, "running", steps[2]);
                }
                if textedit {
                    let result = self
                        .deliver_brief(c, pin, brief_goal::Goal::Deliver, selection)
                        .await?;
                    if result["verified"] == true {
                        self.report(total, total, "running", "TextEdit draft verified");
                    }
                    return Ok(result);
                }
                checkpoint = Some(pin);
                OrganizerItem::Note(text)
            }
            _ => unreachable!(),
        };
        let (context, details) = match &item {
            OrganizerItem::Note(body) => ("Notes · default folder", body.clone()),
            OrganizerItem::Reminder(title) => {
                ("Reminders · default list, no due date", title.clone())
            }
            OrganizerItem::Event {
                title,
                year,
                month,
                day,
                hour,
                minute,
                duration,
            } => {
                let when = format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}");
                (
                    "Calendar · only writable calendar",
                    format!("{title} · {when} local time · {duration} minutes"),
                )
            }
        };
        static HIDDEN: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]").unwrap());
        ensure!(
            !details.trim().is_empty()
                && details.len() <= 400
                && !HIDDEN.is_match(&details)
                && !guard::injected(&details)
                && !c.k.redactor.secret(&details)
                && c.k.redactor.display(&details) == details,
            "Use short, plain text without private values or instructions."
        );
        self.via = "Direct · Apple apps".into();
        let reason =
            "Creates one saved item. It may sync or be visible to others sharing the destination.";
        let deadline = self
            .review(Review {
                nonce: Uuid::new_v4().to_string(),
                req_id: self.id.clone(),
                label: label.into(),
                context: context.into(),
                reason: reason.into(),
                details: format!("Create item · {context}\n{details}"),
                probability: 0.,
                rect: Rect::default(),
                expires: review_expiry(),
            })
            .await?;
        self.check_drive_mode()?;
        self.engine.device.require_control()?;
        if let Some(pin) = checkpoint {
            let (current, text) = self.prepared_output(c, selection)?;
            ensure!(
                current == pin && text == details,
                "The sources changed. Review the brief again."
            );
            self.consume_brief(&pin)?;
        }
        self.report(
            total - 1,
            total,
            "running",
            "Creating and checking the approved item",
        );
        self.sequence_started = true;
        ensure!(
            self.engine.lock.live(self.ticket) && Instant::now() < deadline,
            "Approval expired or task stopped."
        );
        tokio::time::timeout_at(deadline.into(), self.engine.device.create_item(&item))
            .await
            .context("Approval expired. Check the destination before trying again.")??;
        self.report(total, total, "running", "Saved item verified");
        Ok(
            json!({"verified":true,"steps":total,"answer":format!("Created and verified one item in {context}.")}),
        )
    }

    async fn search_results(
        &mut self,
        c: &Session<'_>,
        nav: navigation::Navigation,
        batch: post_tabs::Request,
    ) -> Result<Value> {
        ensure!(
            self.engine.device.supports().tab_batches,
            "This browser adapter cannot verify result tabs."
        );
        c.p.require_network()?;
        let terms = nav.google_terms.clone().context("Missing search")?;
        let browser = nav.browser.context("Name a browser.")?;
        self.sequence_started = true;
        let launch = self.launch(c, nav, None, 0., true).await?;
        let pid = launch
            .pid
            .filter(|_| launch.window != 0)
            .context("Could not verify the search window. No result tabs opened.")?;
        self.report(1, 2, "running", "Checking result links");
        for attempt in 0..3 {
            self.ready().await?;
            self.check_drive_mode()?;
            let dev = self.engine.device.clone();
            let page = tokio::task::spawn_blocking(move || dev.browser_page(true))
                .await??
                .context("The search window disappeared.")?;
            ensure!(
                !page.restricted
                    && !guard::private_window(&page.window)
                    && page.window.pid == pid
                    && page.window.id == launch.window
                    && navigation::same_app(browser, &page.window.app)
                    && launch::search_matches(&terms, &page.document),
                "The search page changed. No result tabs opened."
            );
            if page
                .links
                .as_ref()
                .is_some_and(|links| links.iter().any(|l| l.heading && !l.navigation))
            {
                let result = self
                    .open_post_tabs(c, batch, Some(page))
                    .await?
                    .context("Result tabs unavailable.")?;
                if result["verified"] == true {
                    self.report(2, 2, "running", "Result tabs verified");
                }
                return Ok(result);
            }
            if attempt < 2 {
                self.update_progress(
                    "recovering",
                    "Waiting for result headings without repeating the search",
                );
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
        bail!("The search opened but no result headings appeared. No links opened.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranked_request_separates_public_topic_from_comparison_and_destination() {
        let command = "Research the best restaurants in Charleston, compare their reviews, and save the top five in Notes.";
        let Some(Task::SaveBrief {
            topic: Some(topic),
            selection: Selection::Ratings(5),
            textedit: false,
        }) = parse(command)
        else {
            panic!("missing ranked request")
        };
        assert_eq!(topic, "the best restaurants in Charleston");
        for invalid in [
            "Research my medical records and save the top five in Notes",
            "Research museums and email Bob and save the top three in Notes",
            "Research parks and save the top three from that brief in Notes",
            "Research cafes and compare ratings and save two sources in Notes",
            "Save the top six from that brief in Notes",
            "Save the top two from that brief in TextEdit",
        ] {
            assert!(
                matches!(parse(invalid), Some(Task::Invalid(_))),
                "{invalid}"
            );
        }
    }
}
