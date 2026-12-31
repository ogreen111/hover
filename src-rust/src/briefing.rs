//! Console-only controls for the optional, dedicated Hermes briefing profile.
use anyhow::{ensure, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

#[derive(Deserialize)]
struct Schedule {
    id: String,
    at: String,
    timezone: String,
}

#[derive(Deserialize, Serialize)]
struct Draft {
    day: String,
    calendar: Vec<String>,
    news: Vec<Article>,
    missing: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct Article {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    topic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    title: String,
    url: String,
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut buf = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(65537)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > 65536 {
        return None;
    }
    serde_json::from_slice(&buf).ok()
}

pub(super) fn status(dir: &Path) -> Result<Value> {
    let folder = dir.join("morning");
    ensure!(!folder.is_symlink(), "Unexpected briefing directory");
    let schedule = read::<Schedule>(&folder.join("schedule.json"))
        .filter(|s| !s.id.is_empty() && !s.at.is_empty() && !s.timezone.is_empty());
    let enabled = folder.join("enabled").try_exists()?;
    Ok(json!({
        "configured": schedule.is_some(),
        "enabled": enabled,
        "at": schedule.as_ref().map_or("07:00", |s| &s.at),
        "timezone": schedule.as_ref().map_or("America/Chicago", |s| &s.timezone),
        "last_tick": read::<u64>(&folder.join("last-tick.json")),
        "draft": if enabled { read::<Draft>(&folder.join("draft.json")) } else { None },
    }))
}

pub(super) fn set_enabled(dir: &Path, enabled: bool) -> Result<Value> {
    let folder = dir.join("morning");
    let state = status(dir)?;
    if !enabled && !folder.exists() {
        return Ok(state);
    }
    ensure!(
        !enabled || state["configured"] == true,
        "Set up the Hermes companion first"
    );
    let lock = folder.join("control.lock");
    ensure!(!lock.is_symlink(), "Unexpected briefing lock");
    let control = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(lock)?;
    with_control_lock(control, || {
        let marker = folder.join("enabled");
        if enabled {
            // A new generation prevents an old in-flight fetch from publishing after re-enable.
            let mut token = tempfile::NamedTempFile::new_in(&folder)?;
            write!(token, "{}", uuid::Uuid::new_v4())?;
            token.persist(marker)?;
        } else if marker.try_exists()? {
            fs::remove_file(marker)?;
        }
        status(dir)
    })
}

fn with_control_lock(control: fs::File, update: impl FnOnce() -> Result<Value>) -> Result<Value> {
    control.try_lock()?;
    // A duplicate descriptor can keep the lock alive after this handle closes.
    // Release it after the status read, including when the update failed.
    let result = update();
    control.unlock()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn retained_descriptor_does_not_delay_release() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("control.lock");
        let open = || fs::OpenOptions::new().create(true).append(true).open(&path);
        for fail in [false, true] {
            let control = open()?;
            let retained = control.try_clone()?;
            let result = with_control_lock(control, || {
                assert!(matches!(
                    open()?.try_lock(),
                    Err(std::fs::TryLockError::WouldBlock)
                ));
                if fail {
                    fs::remove_file(tmp.path().join("missing"))?;
                }
                Ok(Value::Null)
            });
            if fail {
                let error = result.unwrap_err().downcast::<std::io::Error>()?;
                assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
            } else {
                assert_eq!(result?, Value::Null);
            }
            let next = open()?;
            next.try_lock()
                .context("immediate acquisition while duplicate remains open")?;
            next.unlock()?;
            drop(retained);
        }
        Ok(())
    }

    #[test]
    fn active_control_lock_prevents_marker_changes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let folder = dir.join("morning");
        fs::create_dir(&folder)?;
        fs::write(
            folder.join("schedule.json"),
            br#"{"id":"one","at":"07:00","timezone":"UTC"}"#,
        )?;
        let marker = folder.join("enabled");
        fs::write(&marker, "original")?;
        let owner = fs::File::create(folder.join("control.lock"))?;
        owner.try_lock()?;
        for enabled in [true, false] {
            let error = set_enabled(dir, enabled).unwrap_err();
            assert!(matches!(
                error.downcast_ref::<fs::TryLockError>(),
                Some(fs::TryLockError::WouldBlock)
            ));
            assert_eq!(fs::read(&marker)?, b"original");
        }
        owner.unlock()?;
        set_enabled(dir, false)?;
        assert!(!marker.exists());
        Ok(())
    }

    #[test]
    fn opt_in_and_disable_survive_bad_state() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let folder = dir.join("morning");
        assert_eq!(status(dir)?["configured"], false);
        assert!(set_enabled(dir, true).is_err());
        assert!(!folder.exists());
        fs::create_dir(&folder)?;
        fs::write(
            folder.join("schedule.json"),
            br#"{"id":"one","at":"07:00","timezone":"UTC"}"#,
        )?;
        assert_eq!(status(dir)?["enabled"], false);
        assert_eq!(
            set_enabled(dir, true).context("initial enable")?["enabled"],
            true
        );
        let token = fs::read(folder.join("enabled"))?;
        fs::write(folder.join("draft.json"), br#"{"day":"2026-12-29","calendar":["Sample"],"news":[],"missing":["news"],"extra":"ignore"}"#)?;
        let draft = status(dir)?["draft"].clone();
        assert_eq!(draft["missing"][0], "news");
        assert!(draft.get("extra").is_none());
        fs::write(folder.join("draft.json"), br#"{"day":"2026-12-29","calendar":[],"news":[{"title":"Old","url":"legacy"},{"topic":"Technology","title":"New","url":"source","summary":"Detail"}],"missing":["World"]}"#)?;
        let draft = status(dir)?["draft"].clone();
        assert!(draft["news"][0].get("topic").is_none());
        assert_eq!(draft["news"][1]["topic"], "Technology");
        assert_eq!(draft["news"][1]["summary"], "Detail");
        assert_eq!(draft["news"][1]["url"], "source");
        assert_eq!(draft["missing"][0], "World");
        assert!(set_enabled(dir, false).context("first disable")?["draft"].is_null());
        set_enabled(dir, true).context("immediate re-enable")?;
        assert_ne!(token, fs::read(folder.join("enabled"))?);
        fs::write(folder.join("draft.json"), vec![0; 65537])?;
        fs::write(folder.join("schedule.json"), "broken")?;
        assert!(status(dir)?["draft"].is_null());
        assert_eq!(
            set_enabled(dir, false).context("disable with broken schedule")?["enabled"],
            false
        );
        assert!(!folder.join("enabled").exists());
        Ok(())
    }
}
