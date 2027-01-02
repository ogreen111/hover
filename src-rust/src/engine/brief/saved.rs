use super::*;

pub(in crate::engine) enum Saved {
    Save,
    Restore,
    Discard,
}

// Keep only public source hosts and screened display fields. Never persist
// paths, queries, raw provider responses, instructions or approvals.
fn snapshot(rows: &Value, redactor: &guard::Redactor) -> Result<Vec<Value>> {
    let mut saved = Vec::new();
    for row in rows.as_array().context("Invalid research table.")? {
        let source = row["source"].as_str().unwrap_or_default();
        let Ok(url) = crate::firecrawl::public_url(source) else {
            continue;
        };
        let Some(domain) = url.domain() else { continue };
        let title = row["title"].as_str().unwrap_or_default();
        let summary = row["summary"].as_str().unwrap_or_default();
        if summary.trim().is_empty()
            || summary.len() > 400
            || title.len() > 200
            || !clean(source, redactor)
            || [title, summary].iter().any(|s| {
                !clean(s, redactor)
                    || s.contains(['@', '<', '>', '|'])
                    || s.contains("://")
                    || s.to_ascii_lowercase().contains("www.")
            })
        {
            continue;
        }
        saved.push(json!({"source":format!("https://{domain}/"),"title":title,"summary":summary}));
        if saved.len() == 5 {
            break;
        }
    }
    let data = json!({"mode":"search","rows":saved});
    draft(&data, redactor)
        .or_else(|_| ratings::ranked(&data, redactor, 2))
        .context("No safe brief to restore. Prepare a different brief.")?;
    Ok(saved)
}

impl Saved {
    pub(in crate::engine) fn parse(command: &str) -> Option<Self> {
        match command.to_ascii_lowercase().as_str() {
            "save research checkpoint" => Some(Self::Save),
            "restore research checkpoint" => Some(Self::Restore),
            "discard research checkpoint" => Some(Self::Discard),
            _ => None,
        }
    }

    pub(in crate::engine) fn apply(self, rt: &Runtime) -> Result<Value> {
        let keys = rt.secrets();
        // Admission released the mode lock. Serialize the mutation with
        // select_mode and begin_run, which both acquire mode first.
        let mode = rt.mode.lock().unwrap();
        ensure!(
            *mode == Mode::Drive,
            "Use Safety mode to manage saved checkpoints."
        );
        ensure!(
            rt.active.lock().unwrap().is_none(),
            "Finish or stop your current task first"
        );
        let mut state = rt.chat.lock().unwrap();
        match self {
            Self::Save => {
                let pin = state
                    .prepared_brief
                    .as_ref()
                    .context("Prepare a brief first.")?;
                let data = rt.results.lock().unwrap().get(&pin.id)?;
                ensure!(
                    pin.active()
                        && data["origin"] == json!(Origin::Local)
                        && signature(&data["rows"]) == pin.digest,
                    "Prepare the brief again."
                );
                let rows = snapshot(&data["rows"], &keys.redactor)?;
                rt.store.save_research(&serde_json::to_string(&rows)?)?;
                state.prepared_brief = None;
                Ok(
                    json!({"answer":"Research saved locally for 24 hours. Type ‘Restore research checkpoint’ in this chat to continue.","sources":rows.len()}),
                )
            }
            Self::Discard => {
                let raw = rt.store.saved_research()?;
                rt.store.consume_research(&raw)?;
                Ok(json!({"answer":"Discarded the saved research checkpoint."}))
            }
            Self::Restore => {
                ensure!(
                    !state
                        .prepared_brief
                        .as_ref()
                        .is_some_and(Checkpoint::active),
                    "Discard the current brief before restoring saved research."
                );
                let raw = rt.store.saved_research()?;
                let rows: Value = serde_json::from_str(&raw)?;
                let checked = snapshot(&rows, &keys.redactor)?;
                ensure!(
                    rows == json!(checked),
                    "Saved research no longer passes checks. Discard it."
                );
                let data = crate::research::Dataset {
                    mode: "search".into(),
                    pages: 1,
                    rows: checked,
                };
                // Consume once, before exposing a new session-local table.
                rt.store.consume_research(&raw)?;
                let table = rt.results.lock().unwrap().insert(data, Origin::Local)?;
                state.prepared_brief = Some(Checkpoint {
                    id: table["id"].as_str().context("Missing table ID")?.to_owned(),
                    created: Instant::now(),
                    digest: signature(&rows),
                    topic: None,
                });
                drop(state);
                drop(mode);
                rt.event("dataset", table);
                Ok(
                    json!({"answer":"Research restored for ten minutes. Request a draft or note from that brief to review it.","prepared":true}),
                )
            }
        }
    }
}

#[cfg(all(test, feature = "desktop"))]
#[tokio::test]
async fn phase240_restore_cannot_cross_mode_change_or_run_start() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    for switch_mode in [true, false] {
        let (mut rt, _dir) = isolated_control_runtime(false, Arc::new(console_ipc_tests::Offline));
        let rows = json!([{"source":"https://example.org/", "title":"Weather", "summary":"Rain eased across the valley."}]).to_string();
        rt.store.save_research(&rows)?;
        let events = Arc::new(AtomicUsize::new(0));
        let seen = events.clone();
        rt.sink = Arc::new(move |name, _| {
            if name == "dataset" {
                seen.fetch_add(1, SeqCst);
            }
        });

        // Model the gap between admission in run_request and Saved::apply.
        let command = "Restore research checkpoint";
        let restore = Saved::parse(command).unwrap();
        assert_eq!(*rt.mode.lock().unwrap(), Mode::Drive);
        assert!(rt.active.lock().unwrap().is_none());
        let stops = rt.stop_events.subscribe();
        let active = if switch_mode {
            rt.select_mode(Mode::DryRun, false)?;
            None
        } else {
            Some(rt.begin_run(
                "other".into(),
                Origin::Local,
                Some(&rt.chat),
                false,
                false,
                false,
                &stops,
                rt.lock.emergencies(),
            )?)
        };
        assert!(rt.results.lock().unwrap().recent().is_empty());
        assert_eq!(rt.store.saved_research()?, rows);
        assert!(restore.apply(&rt).is_err());
        assert_eq!(rt.store.saved_research()?, rows);
        assert!(rt.chat.lock().unwrap().prepared_brief.is_none());
        assert!(rt.results.lock().unwrap().recent().is_empty());
        assert_eq!(events.load(SeqCst), 0);

        drop(active);
        if switch_mode {
            rt.select_mode(Mode::Drive, false)?;
        }
        let result = rt
            .run("retry".into(), command.into(), Origin::Local)
            .await?;
        assert_eq!(result["prepared"], true);
        assert!(rt.store.saved_research().is_err());
        assert!(rt.chat.lock().unwrap().prepared_brief.is_some());
        assert!(rt
            .run("repeat".into(), command.into(), Origin::Local)
            .await
            .is_err());
        assert_eq!(rt.results.lock().unwrap().recent().len(), 1);
        assert_eq!(events.load(SeqCst), 1);

        rt.run(
            "save".into(),
            "Save research checkpoint".into(),
            Origin::Local,
        )
        .await?;
        assert_eq!(rt.store.saved_research()?, rows);
        assert!(rt.chat.lock().unwrap().prepared_brief.is_none());
        rt.run(
            "discard".into(),
            "Discard research checkpoint".into(),
            Origin::Local,
        )
        .await?;
        assert!(rt.store.saved_research().is_err());
    }
    Ok(())
}
