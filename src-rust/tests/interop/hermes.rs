use super::{Lab, TestWindow};
use reflexdesk::bridge;
use std::{env, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::{timeout, Duration},
};

#[tokio::test]
#[ignore = "requires the optional Hermes client from scripts/hermes-check.sh"]
async fn safety_review() {
    let lab = Lab::new(TestWindow::default(), 0, false);
    let _server = bridge::start(lab.rt.clone()).await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let mut client = Command::new(env::var_os("HERMES_TEST_PYTHON").unwrap())
        .env_clear()
        .env("HOME", home.path())
        .env("HERMES_HOME", home.path().join("profile"))
        .env("PATH", "/usr/bin:/bin")
        .current_dir(home.path())
        .arg("-I")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../scripts/hermes-check.py"
        ))
        .arg(lab.rt.dir.join("bridge.json"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = client.stdin.take().unwrap();
    let mut lines = BufReader::new(client.stdout.take().unwrap()).lines();
    timeout(Duration::from_secs(60), async {
        for action in ["deny", "cancel", "approve"] {
            assert_eq!(lines.next_line().await.unwrap().as_deref(), Some(action));
            assert_eq!(lab.count(), 0);
            let card = lab.rt.card().expect("local review");
            if action != "cancel" {
                lab.rt.respond(&card.nonce, action == "approve").unwrap();
            }
            input.write_all(b"continue\n").await.unwrap();
            assert_eq!(lines.next_line().await.unwrap().as_deref(), Some("idle"));
            assert!(lab.rt.card().is_none());
            assert!(lab.rt.respond(&card.nonce, true).is_err());
            assert_eq!(lab.count(), usize::from(action == "approve"));
            input.write_all(b"continue\n").await.unwrap();
        }
        assert!(client.wait().await.unwrap().success());
    })
    .await
    .expect("Hermes check timed out");
    assert!(lab
        .rt
        .store
        .history()
        .unwrap()
        .iter()
        .any(|entry| { entry.phase == "verified" && entry.reason == "Control changed" }));
}
