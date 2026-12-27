use super::*;
use regex::Regex;
use std::sync::LazyLock;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

// Match the instruction, never a provider mentioned inside someone else's prompt.
pub(super) fn prompt(goal: &str) -> Option<&str> {
    static TASK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
        r"(?is)^(?:ask\s+codex\s+(?:to\s+)?|",
        r"(?:open|create|start|make)\s+(?:(?:a|another)\s+)?(?:new\s+|fresh\s+)?",
        r"(?:codex\s+(?:thread|chat|conversation)|(?:thread|chat|conversation)\s+(?:in|on|with)\s+codex)",
        r"(?:\s*[:,]\s*|\s+(?:(?:and\s+)?then\s+|and\s+)?",
        r"(?:ask(?:\s+(?:it|codex))?|tell\s+(?:it|codex)|have\s+it|asking(?:\s+it)?|to)\s+(?:to\s+)?))",
        r"(?P<question>\S.*)$"
    )).unwrap()
    });
    let text = crate::controls::command(goal);
    let start = TASK.captures(text)?.name("question")?.start();
    // Preserve original question marks, casing and punctuation.
    let offset = goal.find(text)?;
    goal.get(offset + start..)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

#[derive(Default)]
struct Thread {
    id: Option<Uuid>,
    reply: String,
    completed: bool,
}

impl Thread {
    fn accept(&mut self, event: &Value) -> Result<()> {
        match event["type"].as_str() {
            Some("thread.started") => {
                ensure!(self.id.is_none(), "Unexpected second Codex thread");
                self.id = Some(
                    serde_json::from_value(event["thread_id"].clone())
                        .context("Codex returned an invalid thread ID")?,
                );
            }
            Some("item.completed") if event["item"]["type"] == "agent_message" => {
                self.reply = event["item"]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
            }
            Some("turn.failed") => {
                bail!("Codex could not finish. Check the thread and your subscription.")
            }
            Some("turn.completed") => self.completed = true,
            _ => {}
        }
        Ok(())
    }
    fn result(self) -> Result<(Uuid, String)> {
        ensure!(
            self.completed && !self.reply.trim().is_empty(),
            "Codex stopped before answering. Check the thread before retrying."
        );
        Ok((
            self.id.context("Codex did not confirm a thread")?,
            self.reply,
        ))
    }
}

#[cfg(target_os = "macos")]
async fn show_thread(id: Uuid) -> bool {
    tokio::process::Command::new("/usr/bin/open")
        .args(["-b", "com.openai.codex", &format!("codex://threads/{id}")])
        .status()
        .await
        .is_ok_and(|s| s.success())
}
#[cfg(not(target_os = "macos"))]
async fn show_thread(_: Uuid) -> bool {
    false
}

/// Start Codex, write the question and follow the events until it exits.
/// `None` means the time ran out. Codex has then been stopped, and `thread`
/// keeps the ID it reported so the unfinished thread can still be opened.
/// Dropping this future stops Codex too, with everything its launcher started.
async fn follow(
    cmd: &mut tokio::process::Command,
    question: &str,
    thread: &mut Thread,
    limit: Duration,
    mut started: impl FnMut() -> Result<()>,
) -> Result<Option<bool>> {
    let (mut child, mut tree) = providers::spawn_tree(cmd).context("Could not start Codex")?;
    let mut input = child.stdin.take().context("Missing Codex input")?;
    let output = child.stdout.take().context("Missing Codex result")?;
    let work = async {
        // Codex can exit before it reads the question. Its exit status then
        // explains more than a broken pipe does.
        for sent in [
            input.write_all(question.as_bytes()).await,
            input.shutdown().await,
        ] {
            if sent
                .as_ref()
                .is_err_and(|e| e.kind() != std::io::ErrorKind::BrokenPipe)
            {
                sent?;
            }
        }
        drop(input);
        let mut lines = BufReader::new(output.take(4_194_304)).lines();
        while let Some(line) = lines.next_line().await? {
            if line.trim().is_empty() {
                continue;
            }
            let event: Value = serde_json::from_str(&line).context("Invalid Codex response")?;
            thread.accept(&event)?;
            if event["type"] == "thread.started" {
                started()?;
            }
        }
        drop(lines);
        Ok::<_, anyhow::Error>(child.wait().await?.success())
    };
    let finished = tokio::time::timeout(limit, work).await;
    if let Ok(result) = finished {
        let success = result?;
        tree.finished = true;
        return Ok(Some(success));
    }
    drop(tree);
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    Ok(None)
}

/// Codex can search and think for several minutes. The whole request, with its
/// approval card, stays inside the caller's own limit.
const WORK_LIMIT: Duration = Duration::from_secs(300);
const REQUEST_LIMIT: Duration = Duration::from_secs(320);

impl Run<'_> {
    pub(super) async fn codex_thread(&mut self, c: &Session<'_>, question: &str) -> Result<Value> {
        ensure!(
            self.origin != Origin::Mcp,
            "Only a local request can start a Codex thread"
        );
        ensure!(
            self.mode != Mode::Background,
            "Choose Safety or YOLO to start a Codex thread"
        );
        if !self.mode.drives_desktop() {
            return Ok(json!({"proposed":"Ask Codex in a new thread","needs_drive":true}));
        }
        c.p.require_network()?;
        let asked = Instant::now();
        self.via = "Codex · New thread".into();
        if !self.mode.bypasses_review(self.origin) {
            self.review(Review {
                nonce: Uuid::new_v4().to_string(),
                req_id: self.id.clone(),
                label: "Start a new Codex thread".into(),
                context: "Codex · Read-only web search".into(),
                reason: "Send this question and keep the thread in Codex.".into(),
                details: c.k.redactor.display(question),
                probability: 1.,
                rect: Rect::default(),
                expires: review_expiry(),
            })
            .await?;
        }
        self.check_drive_mode()?;
        self.engine.lock.hands_off(self.ticket);
        self.log("routing", "Starting a Codex thread", "", None, None, None)?;
        let account = crate::accounts::Account::from_prefs("codex", c.p)?;
        account.authorize(c.k).await?;
        let mut cmd = account.command(c.k)?;
        let work = crate::settings::data_dir().join("Codex");
        ensure!(!work.is_symlink(), "Choose a local Codex folder");
        crate::settings::private_dir(&work)?;
        cmd.current_dir(work);
        providers::codex_command(&mut cmd, c.p, true);
        cmd.arg("-");
        self.ready().await?;
        let mut thread = Thread::default();
        let limit = WORK_LIMIT.min(REQUEST_LIMIT.saturating_sub(asked.elapsed()));
        let finished = follow(&mut cmd, question, &mut thread, limit, || {
            self.log("working", "Codex is working", "", None, None, None)
        })
        .await?;
        let Some(success) = finished else {
            let opened = match thread.id {
                Some(id) if c.p.codex_profile.is_empty() => show_thread(id).await,
                _ => false,
            };
            bail!(
                "Codex was still working after five minutes, so I stopped waiting. {}",
                if opened {
                    "I opened the thread so you can continue it there."
                } else {
                    "Check the thread in Codex before you ask again."
                }
            );
        };
        ensure!(
            success,
            "Codex stopped. Check the thread and your subscription."
        );
        let (id, reply) = thread.result()?;
        // The exec process owns the thread until it exits. Opening the deep
        // link sooner leaves Codex Desktop on a thread-lock error screen.
        if c.p.codex_profile.is_empty() {
            show_thread(id).await;
        }
        self.log(
            "complete",
            "Codex answered in a new thread",
            "",
            None,
            None,
            None,
        )?;
        Ok(json!({"answer":c.k.redactor.clean(&reply),"via":self.via}))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn codex(script: &str) -> tokio::process::Command {
        let mut command = tokio::process::Command::new("/bin/sh");
        command
            .args(["-c", script])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true);
        command
    }
    const STARTED: &str = r#"cat >/dev/null; echo '{"type":"thread.started","thread_id":"0199a213-81c0-7800-8aa1-bbab2a035a53"}'"#;

    #[tokio::test]
    async fn a_slow_thread_is_stopped_and_keeps_its_id_so_it_can_be_opened() {
        let mut command = codex(&format!("{STARTED}; exec sleep 30"));
        let mut thread = Thread::default();
        let mut started = 0;
        let begin = Instant::now();
        let finished = follow(
            &mut command,
            "question",
            &mut thread,
            Duration::from_millis(700),
            || {
                started += 1;
                Ok(())
            },
        )
        .await
        .unwrap();
        assert_eq!(finished, None);
        assert_eq!(started, 1);
        assert!(thread.id.is_some() && !thread.completed);
        assert!(begin.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn an_early_exit_reports_the_exit_and_not_a_broken_pipe() {
        // The question is longer than a pipe holds, so writing it outlives Codex.
        let mut command = codex("exec 0<&-; exit 3");
        let finished = follow(
            &mut command,
            &"question".repeat(65536),
            &mut Thread::default(),
            Duration::from_secs(5),
            || Ok(()),
        )
        .await
        .unwrap();
        assert_eq!(finished, Some(false));
    }
}

#[cfg(test)]
mod launcher_tests {
    use super::*;

    #[tokio::test]
    async fn a_timed_out_thread_stops_the_tool_behind_its_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let mut command = providers::test_launcher(dir.path(), providers::TEST_TOOL);
        let finished = follow(
            &mut command,
            "question",
            &mut Thread::default(),
            Duration::from_secs(2),
            || Ok(()),
        )
        .await
        .unwrap();
        assert_eq!(finished, None);
        assert!(
            dir.path().join("started").exists(),
            "the tool never started"
        );
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(
            !dir.path().join("survived").exists(),
            "the tool kept running"
        );
    }

    #[tokio::test]
    async fn stopping_a_thread_stops_the_tool_behind_its_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let mut command = providers::test_launcher(dir.path(), providers::TEST_TOOL);
        let mut thread = Thread::default();
        let running = follow(
            &mut command,
            "question",
            &mut thread,
            Duration::from_secs(30),
            || Ok(()),
        );
        let started = async {
            while !dir.path().join("started").exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::select! {
            _ = running => panic!("the tool ended early"),
            _ = started => {}
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(
            !dir.path().join("survived").exists(),
            "the tool kept running"
        );
    }
}
