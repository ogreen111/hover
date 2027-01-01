//! Offscreen AppKit and Vision only. No desktop session or normal application startup.
use super::{profile_lock, STARTED};
use crate::model::{Frame, Rect, Target, WindowInfo};
use crate::platform::{add_word, synthetic_vision};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn fixture() -> Value {
    json!({"local_only":true, "vessel":"local", "control_mode":"drive", "voice":"text",
        "onboarded":true, "reflex":false, "screen":false, "pixels":false})
}

fn validate(dir: &Path, id: &str, receipt: &Path, exit: Option<&str>) -> Result<()> {
    let profile = dir.join("settings.json");
    ensure!(
        exit == Some("1")
            && Uuid::parse_str(id)?.to_string() == id
            && dir.is_absolute()
            && !dir.components().collect::<PathBuf>().is_symlink()
            && dir.canonicalize()?.parent() == Some(std::env::temp_dir().canonicalize()?.as_path())
            && dir
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("hover-vision-"))
            && profile.is_file()
            && !profile.is_symlink()
            && !dir.join("instance.lock").is_symlink()
            && receipt == dir.join(format!("{id}.json"))
            && !receipt.is_symlink()
            && !receipt.try_exists()?,
        "Invalid vision fixture"
    );
    ensure!(
        serde_json::from_slice::<Value>(&std::fs::read(profile)?)? == fixture(),
        "Expected isolated offline settings"
    );
    Ok(())
}

fn check(words: Vec<Target>) -> (bool, bool) {
    let mut frame = Frame {
        window: WindowInfo {
            id: 1,
            pid: std::process::id(),
            bounds: Rect {
                x: 0.,
                y: 0.,
                w: 960.,
                h: 600.,
            },
            ..Default::default()
        },
        ..Default::default()
    };
    for word in words {
        add_word(&mut frame, word);
    }
    if frame.index().is_err() || frame.targets.len() != 1 {
        return (false, false);
    }
    let word = &frame.targets[0];
    let r = word.rect;
    (
        word.role == "ocr" && word.label == "River Road",
        r.x >= 0. && r.y >= 0. && r.x + r.w <= 480. && r.y + r.h <= 300.,
    )
}

fn check_squares(samples: &[Vec<(Target, Option<Rect>)>]) -> bool {
    let mut frame = Frame::default();
    frame.window.bounds = Rect { x: 0., y: 0., w: 960., h: 600. };
    let expected = Rect { x: 200., y: 186., w: 28., h: 28. };
    let redactor = crate::guard::Redactor::default();
    samples.len() == 4 && samples.iter().enumerate().all(|(i, words)| {
        // An empty or failed OCR pass cannot prove rejection of a distractor.
        if !words.iter().any(|(word, _)| word.role == "ocr" && word.label == "Layers"
            && word.context.is_empty() && word.rect.valid()) {
            return false;
        }
        let found = crate::engine::square_match(&frame, words, "Layers", &redactor);
        if i == 0 {
            found.is_ok_and(|(_, _, square)| expected.contains(square.center()) && square == expected)
        } else {
            found.is_err() && words.iter().all(|(_, mark)| mark.is_none())
        }
    })
}

fn check_plus(words: &[(Target, Option<Rect>)], checks: [bool; 8]) -> bool {
    let expected = Rect { x: 262., y: 166., w: 28., h: 28. };
    let mut labels = words.iter().filter(|(word, _)| word.label == "Layers");
    checks.into_iter().all(|ok| ok)
        && labels.next().is_some_and(|(word, mark)| word.role == "ocr"
            && word.context.is_empty() && word.rect.valid() && *mark == Some(expected))
        && labels.next().is_none()
        && words.iter().filter(|(_, mark)| mark.is_some()).count() == 1
}

fn report(id: &str, (text, quadrant): (bool, bool), blue: bool, squares: bool, counts: bool, plus: bool) -> Value {
    json!({
        "id":id, "surface":"offscreen-vision",
        "status":if text && quadrant && blue && squares && counts && plus { "ready" } else { "unavailable" },
        "text_matched":text, "box_in_expected_quadrant":quadrant, "colour_ok":blue,
        "square_ok":squares, "layout_counts_ok":counts, "plus_ok":plus,
        "window_onscreen":false, "elapsed_ms":STARTED.elapsed().as_millis() as u64,
    })
}

pub(super) fn run() -> Result<()> {
    ensure!(
        std::env::var_os("HOVER_SMOKE_WIDGET").is_none(),
        "Conflicting probes"
    );
    let id = std::env::var("HOVER_SMOKE_VISION")?;
    let dir = PathBuf::from(std::env::var("HOVER_DATA_DIR")?);
    let path = PathBuf::from(std::env::var("HOVER_SMOKE_FILE")?);
    validate(
        &dir,
        &id,
        &path,
        std::env::var("HOVER_SMOKE_EXIT").ok().as_deref(),
    )?;
    profile_lock(&dir)?;
    let (words, blue, samples, plus, checks) = synthetic_vision().unwrap_or_default();
    let receipt = report(&id, check(words), blue, check_squares(&samples),
        crate::engine::layout_self_check(), check_plus(&plus, checks));
    let tmp = tempfile::NamedTempFile::new_in(path.parent().context("Missing directory")?)?;
    std::fs::write(tmp.path(), receipt.to_string())?;
    tmp.persist_noclobber(path)?;
    ensure!(receipt["status"] == "ready", "Vision unavailable");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn phase171_requires_a_fresh_offline_temp_profile() {
        let tmp = tempfile::Builder::new()
            .prefix("hover-vision-")
            .tempdir()
            .unwrap();
        let dir = tmp.path();
        let id = Uuid::new_v4().to_string();
        let path = dir.join(format!("{id}.json"));
        let settings = dir.join("settings.json");
        let valid = |d: &Path| validate(d, &id, &d.join(format!("{id}.json")), Some("1"));
        std::fs::write(&settings, fixture().to_string()).unwrap();
        valid(dir).unwrap();
        assert!(validate(dir, &id, &path, None).is_err());
        assert!(validate(dir, &id, &dir.join("other.json"), Some("1")).is_err());
        assert!(validate(dir, "other", &dir.join("other.json"), Some("1")).is_err());
        let wrong = tempfile::tempdir().unwrap();
        std::fs::copy(&settings, wrong.path().join("settings.json")).unwrap();
        assert!(valid(wrong.path()).is_err());
        let nested = dir.join("hover-vision-nested");
        std::fs::create_dir(&nested).unwrap();
        std::fs::copy(&settings, nested.join("settings.json")).unwrap();
        assert!(valid(&nested).is_err());
        let alias = dir.with_file_name(format!("hover-vision-{id}"));
        symlink(dir, &alias).unwrap();
        assert!(valid(&alias).is_err());
        assert!(valid(&alias.join(".")).is_err());
        std::fs::remove_file(alias).unwrap();
        let lock = dir.join("instance.lock");
        symlink(&settings, &lock).unwrap();
        assert!(valid(dir).is_err());
        std::fs::remove_file(lock).unwrap();
        symlink(dir.join("missing"), &path).unwrap();
        assert!(valid(dir).is_err());
        std::fs::remove_file(&path).unwrap();
        let mut unsafe_prefs = fixture();
        unsafe_prefs["screen"] = json!(true);
        std::fs::write(&settings, unsafe_prefs.to_string()).unwrap();
        assert!(valid(dir).is_err());
        std::fs::remove_file(&settings).unwrap();
        symlink(nested.join("settings.json"), &settings).unwrap();
        assert!(valid(dir).is_err());
        std::fs::remove_file(&settings).unwrap();
        std::fs::write(settings, fixture().to_string()).unwrap();
        std::fs::write(&path, "existing").unwrap();
        assert!(valid(dir).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "existing");
    }

    #[test]
    fn phase189_offscreen_shape_and_layout_evidence() {
        assert!(crate::engine::layout_self_check());
        assert!(!check_squares(&[]));
        let word = Target {
            role: "ocr".into(), label: "Layers".into(),
            rect: Rect { x: 80., y: 190., w: 65., h: 20. },
            ..Default::default()
        };
        let mut samples = vec![vec![(word, None)]; 4];
        let square = Rect { x: 200., y: 186., w: 28., h: 28. };
        samples[0][0].1 = Some(square);
        assert!(check_squares(&samples));
        samples[1][0].1 = Some(square);
        assert!(!check_squares(&samples));
        samples[1].clear();
        assert!(!check_squares(&samples));
    }

    #[test]
    fn phase201_requires_one_exact_circled_plus_and_all_controls() {
        let word = Target {
            role: "ocr".into(), label: "Layers".into(),
            rect: Rect { x: 148., y: 169., w: 64., h: 22. },
            ..Default::default()
        };
        let mark = Rect { x: 262., y: 166., w: 28., h: 28. };
        let mut words = vec![(word.clone(), Some(mark))];
        assert!(check_plus(&words, [true; 8]));
        assert!(!check_plus(&[], [true; 8]));
        for i in 0..8 {
            let mut checks = [true; 8];
            checks[i] = false;
            assert!(!check_plus(&words, checks));
        }
        for invalid in [
            Target { role: "button".into(), ..word.clone() },
            Target { rect: Rect::default(), ..word.clone() },
        ] {
            assert!(!check_plus(&[(invalid, Some(mark))], [true; 8]));
        }
        words.push((word.clone(), None));
        assert!(!check_plus(&words, [true; 8]));
        words.pop();
        words.push((Target { label: "Other".into(), ..word }, Some(mark)));
        assert!(!check_plus(&words, [true; 8]));
        words.pop();
        words[0].1 = Some(Rect { x: 263., ..mark });
        assert!(!check_plus(&words, [true; 8]));
        words[0].1 = Some(mark);
        words[0].0.context = "uncertain".into();
        assert!(!check_plus(&words, [true; 8]));
        words[0].0.context.clear();
        words[0].0.label.clear();
        assert!(!check_plus(&words, [true; 8]));
    }

    #[test]
    fn phase171_checks_the_full_box_and_keeps_text_out_of_receipts() {
        let mut target = Target {
            role: "ocr".into(),
            label: "River Road".into(),
            rect: Rect {
                x: 80.,
                y: 146.,
                w: 269.,
                h: 43.,
            },
            ..Default::default()
        };
        let good = check(vec![target.clone()]);
        assert_eq!(good, (true, true));
        assert_eq!(report("id", good, false, true, true, true)["status"], "unavailable");
        assert_eq!(report("id", good, true, false, true, true)["status"], "unavailable");
        assert_eq!(report("id", good, true, true, false, true)["status"], "unavailable");
        assert_eq!(report("id", good, true, true, true, false)["status"], "unavailable");
        let receipt = report("id", good, true, true, true, true);
        assert_eq!(
            receipt,
            json!({
                "id":"id", "surface":"offscreen-vision", "status":"ready",
                "text_matched":true, "box_in_expected_quadrant":true, "colour_ok":true,
                "square_ok":true, "layout_counts_ok":true, "plus_ok":true,
                "window_onscreen":false, "elapsed_ms":receipt["elapsed_ms"],
            })
        );
        assert_eq!(check(vec![target.clone(), target.clone()]), (false, false));
        target.rect.x = 250.;
        assert_eq!(check(vec![target.clone()]), (true, false));
        target.label = "Other".into();
        assert_eq!(check(vec![target]), (false, false));
    }
}
