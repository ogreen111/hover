// User-authored goals only. No model-generated steps or saved workflow replay.
use super::*;
use crate::{navigation, platform::OrganizerItem};
use regex::Regex;
use std::sync::LazyLock;

pub(super) enum Task {
    Create(OrganizerItem),
    SaveBrief(Option<String>),
    Search(Box<navigation::Navigation>, post_tabs::Request),
    Invalid(&'static str),
}

impl Task {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Create(OrganizerItem::Note(_)) | Self::SaveBrief(_) => "Create an Apple note",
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
    if matches!(
        lower.trim_end_matches(['.', '!']),
        "save that brief in notes" | "save that brief in apple notes"
    ) {
        return Some(Task::SaveBrief(None));
    }
    if let Some(rest) = lower.trim_end_matches(['.', '!']).strip_prefix("research ") {
        for suffix in [
            " and save a brief in notes",
            " and create a summary in notes",
        ] {
            if let Some(topic) = rest.strip_suffix(suffix) {
                let topic = &core["research ".len().."research ".len() + topic.len()];
                return Some(if brief_goal::public_topic(topic) {
                    Task::SaveBrief(Some(topic.to_owned()))
                } else {
                    Task::Invalid("Choose one short public research topic.")
                });
            }
        }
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
        } else if matches!(task, Task::SaveBrief(Some(_))) {
            [
                "Prepare attributed excerpts using Firecrawl or a matching brief",
                "Review and save in Apple Notes",
            ]
        } else if matches!(task, Task::SaveBrief(None)) {
            ["Check the prepared brief", "Review and save in Apple Notes"]
        } else {
            ["Review the exact item", label]
        };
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
        self.report(0, 2, "running", steps[0]);
        if let Task::Search(nav, batch) = task {
            return self.search_results(c, *nav, batch).await;
        }
        ensure!(
            self.engine.device.supports().platform == "macos",
            "Apple organizer actions require macOS."
        );
        ensure!(
            !c.p.local_only,
            "Apple apps may sync items. Device only mode blocks this action."
        );
        let mut checkpoint = None;
        let item = match task {
            Task::Create(item) => item,
            Task::SaveBrief(topic) => {
                if let Some(topic) = topic {
                    self.plan_brief(
                        c,
                        agent::BriefRequest::Goal(brief_goal::Goal::Search(&topic)),
                    )
                    .await?;
                }
                let (pin, text) = self.prepared_note(c)?;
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
            self.consume_brief(&pin)?;
        }
        self.report(1, 2, "running", "Creating and checking the approved item");
        self.sequence_started = true;
        let dev = self.engine.device.clone();
        let lock = self.engine.lock.clone();
        let ticket = self.ticket;
        tokio::task::spawn_blocking(move || {
            ensure!(
                lock.live(ticket) && Instant::now() < deadline,
                "Approval expired or task stopped."
            );
            dev.create_item(&item)
        })
        .await??;
        self.report(2, 2, "running", "Saved item verified");
        Ok(
            json!({"verified":true,"steps":2,"answer":format!("Created and verified one item in {context}.")}),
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
