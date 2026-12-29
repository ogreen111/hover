//! File handoff to the optional briefing companion. No desktop actions or approvals.
use crate::{engine::Runtime, model::Mode};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
struct Job {
    id: String,
    origin: String,
    kind: String,
    state: String,
    delivery: String,
    at: u64,
    result: Option<String>,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 65536 {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn jobs(dir: &Path, now: u64) -> Vec<Job> {
    let mut jobs = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return jobs;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(id) = path.file_stem().and_then(|v| v.to_str()) else {
            continue;
        };
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let mut job = match path.extension().and_then(|v| v.to_str()) {
            Some("json") => match read::<Job>(&path) {
                Some(j) if j.id == id => j,
                _ => continue,
            },
            Some("request") if !path.is_symlink() => {
                let Some(at) = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                else {
                    continue;
                };
                Job {
                    id: id.into(),
                    origin: "desktop".into(),
                    kind: "briefing".into(),
                    state: "queued".into(),
                    delivery: "none".into(),
                    at: at.as_secs(),
                    result: None,
                }
            }
            _ => continue,
        };
        if job.origin != "desktop" {
            job.result = None;
        }
        if (job.state == "running" && now.saturating_sub(job.at) > 120)
            || (job.state == "queued" && now.saturating_sub(job.at) >= 45)
        {
            job.state = "failed".into();
        }
        jobs.push(job);
    }
    jobs.sort_by_key(|j| std::cmp::Reverse(j.at));
    jobs
}

pub(crate) fn command(input: &str) -> Option<&'static str> {
    match crate::utterance::core(input).to_ascii_lowercase().as_str() {
        "start a briefing"
        | "start briefing"
        | "start my briefing"
        | "start a morning briefing"
        | "start my morning briefing"
        | "start a background briefing" => Some("background_start"),
        "briefing status"
        | "check briefing status"
        | "check my briefing"
        | "background status"
        | "background tasks" => Some("background"),
        "cancel briefing"
        | "cancel my briefing"
        | "cancel the briefing"
        | "cancel my morning briefing" => Some("background_cancel"),
        _ => None,
    }
}

pub(crate) fn handle(rt: &Runtime, op: &str, id: Option<&str>) -> Result<Value> {
    let folder = rt.dir.join("morning");
    let dir = folder.join("tasks");
    ensure!(
        !folder.is_symlink() && !dir.is_symlink(),
        "Invalid briefing directory"
    );
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let ready = read::<u64>(&dir.join("heartbeat")).is_some_and(|t| t <= now && now - t < 30)
        && !rt.preferences().local_only;
    let _lock = if op == "background_start" {
        ensure!(
            ready,
            "Start the Hermes companion and check Device only before requesting a briefing."
        );
        ensure!(
            !matches!(rt.preferences().control_mode, Mode::DryRun | Mode::Guide),
            "Preview mode cannot start background tasks."
        );
        let lock = fs::File::open(&dir)?;
        lock.try_lock()?;
        Some(lock)
    } else {
        None
    };
    let mut rows = jobs(&dir, now);
    let active = |j: &Job| matches!(j.state.as_str(), "running" | "queued");
    let desktop = |j: &&Job| j.origin == "desktop" && active(j);
    let answer = match op {
        "background_start" => {
            ensure!(
                !rows.iter().any(|j| desktop(&j)),
                "A desktop briefing is already in progress."
            );
            let key = Uuid::new_v4().simple().to_string();
            fs::File::create_new(dir.join(format!("{key}.request")))?;
            rows = jobs(&dir, now);
            "Briefing queued. Check Workspace for results.".to_owned()
        }
        "background_cancel" => {
            let job = rows
                .iter()
                .find(|j| active(j) && id.map_or_else(|| desktop(j), |key| key == j.id))
                .context("No matching active task.")?;
            fs::File::create_new(dir.join(format!("{}.cancel", job.id)))
                .context("Cancellation already requested or unavailable.")?;
            "Cancellation requested.".to_owned()
        }
        _ => match rows.iter().find(|j| j.origin == "desktop") {
            Some(j) => format!("Desktop briefing {}. Check Workspace for details.", j.state),
            None if !ready => "Briefing companion offline or Device only enabled.".into(),
            None => "No desktop briefing yet.".into(),
        },
    };
    Ok(json!({"ready":ready,"approval_pending":rt.card().is_some(),"jobs":rows,"answer":answer}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::Network,
        model::Origin,
        platform::Native,
        settings::{Keys, Prefs},
    };
    use std::sync::Arc;

    #[tokio::test]
    async fn local_voice_to_dashboard() -> Result<()> {
        let root = tempfile::tempdir()?;
        let rt = Runtime::new(
            root.path().into(),
            Arc::new(Native),
            Keys::default(),
            Prefs::default(),
            Arc::new(Network),
            Arc::new(|_, _| {}),
        )?;
        let dir = root.path().join("morning/tasks");
        assert!(!handle(&rt, "background", None)?["ready"].as_bool().unwrap());
        assert!(handle(&rt, "background_start", None).is_err());
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("heartbeat"),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)?
                .as_secs()
                .to_string(),
        )?;
        assert!(rt
            .run("remote".into(), "start a briefing".into(), Origin::Mcp)
            .await
            .is_err());
        let answer = rt
            .run_local_voice("spoken".into(), "Please start a briefing.".into())
            .await?;
        assert!(answer["answer"].as_str().unwrap().contains("queued"));
        assert!(handle(&rt, "background_start", None).is_err());
        let status = rt
            .run("typed".into(), "briefing status".into(), Origin::Local)
            .await?;
        assert!(status["answer"].as_str().unwrap().contains("queued"));
        let dashboard = handle(&rt, "background", None)?;
        let id = dashboard["jobs"][0]["id"].as_str().unwrap();
        assert!(handle(&rt, "background_cancel", Some("../other")).is_err());
        handle(&rt, "background_cancel", Some(id))?;
        assert!(dir.join(format!("{id}.cancel")).exists());
        fs::remove_file(dir.join("heartbeat"))?;
        assert!(!handle(&rt, "background", None)?["ready"].as_bool().unwrap());
        assert!(rt
            .run("offline".into(), "/recovery".into(), Origin::Local)
            .await
            .is_ok());
        Ok(())
    }
}
