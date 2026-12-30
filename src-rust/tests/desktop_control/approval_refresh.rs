use super::*;

#[tokio::test]
async fn phase37_navigation_rechecks_the_reviewed_button_before_dispatch() {
    for case in [
        "source",
        "partial",
        "protected",
        "duplicate",
        "moved",
        "dialog",
        "stable",
    ] {
        let mut frame = Frame {
            window: sample_window("Fixture", "Workspace", 50, 500),
            source: "Accessibility".into(),
            targets: vec![button("", "More", 60., 48.)],
            ..Default::default()
        };
        frame.index().unwrap();
        let driver = ControlledDriver::new("macos", frame);
        *driver.on_dispatch.lock().unwrap() = Some(Box::new(|_, f| {
            f.targets[0].label = "Preferences".into();
        }));
        let brain = ScriptedBrain::new(vec![]);
        let (rt, _events, _dir) = runtime_with(driver.clone(), brain.clone(), Mode::Drive, true);
        let goal = "Navigate in this window to Preferences";
        let run = rt.run(case.into(), goal.into(), Origin::Local);
        let mut reviewed = false;
        let result = tokio::select! {
            result = run => result,
            _ = async {
                for _ in 0..400 {
                    if let Some(card) = rt.card() {
                        assert!(!reviewed, "unexpected second review for {case}");
                        reviewed = true;
                        {
                            let mut latest = driver.steady_frame.lock().unwrap();
                            match case {
                                "source" => latest.source = "OCR".into(),
                                "partial" => latest.source.push_str(" (partial)"),
                                "protected" => latest.targets[0].protected = true,
                                "duplicate" => latest.targets.push(button("el_002", "More", 200., 48.)),
                                "moved" => latest.targets[0].rect.x += 30.,
                                "dialog" => driver.dialog.store(true, SeqCst),
                                _ => {}
                            }
                        }
                        rt.respond(&card.nonce, true).unwrap();
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                }
            } => panic!("navigation stalled for {case}"),
        };
        assert!(reviewed, "{case}: {result:?}");
        assert_eq!(brain.call_count(), 0);
        assert_eq!(
            driver.actions().len(),
            usize::from(case == "stable"),
            "{case}"
        );
        assert_eq!(result.is_ok(), case == "stable", "{case}: {result:?}");
    }
}
