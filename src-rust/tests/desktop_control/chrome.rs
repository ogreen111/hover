// Only browser observations and pinned fields go to macOS. No general desktop input.
use super::*;
use anyhow::{bail, ensure, Context};
use reflexdesk::platform::{BrowserPage, Native, PreparedField};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

use std::sync::atomic::{AtomicBool, Ordering};

struct Fixture(u32, AtomicBool);

impl Fixture {
    // A completed DOM reload does not mean Chrome has published its new AX tree.
    // Wait only during fixture setup, never during a review or after a write.
    async fn wait_for_fields(&self) -> Result<()> {
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let page = self.browser_page(true)?.context("Missing fixture page")?;
            if self.prepare_field(&page, "City", "City").is_ok()
                && self.prepare_field(&page, "Destination", "City").is_ok()
                && self.prepare_field(&page, "Topic", "City").is_ok()
            {
                return Ok(());
            }
        }
        bail!("Chrome did not expose all three empty fixture fields")
    }

    fn check(&self, page: &BrowserPage) -> Result<()> {
        ensure!(
            page.window.pid == self.0
                && page.document == "https://forms.example/hover"
                && page.window.title.contains("Hover approval fixture"),
            "Unexpected browser page"
        );
        Ok(())
    }
}

impl DesktopDriver for Fixture {
    fn permissions(&self) -> Permissions {
        Permissions {
            accessibility: true,
            monitor: true,
            monitor_allowed: true,
            capture: true,
            microphone: false,
        }
    }
    fn permissions_page(&self, _: &str) -> Result<()> {
        bail!("No permission changes")
    }
    fn monitor(&self, _: Arc<Interlock>) -> Result<()> {
        Ok(())
    }
    fn observe(&self, _: bool) -> Result<Frame> {
        bail!("No desktop capture")
    }
    fn dispatch(&self, _: &WindowInfo, _: &Action, _: &Interlock, _: u64) -> Result<()> {
        bail!("No desktop input")
    }
    fn browser_page(&self, read_links: bool) -> Result<Option<BrowserPage>> {
        ensure!(
            matches!(Native.observe_front_window(), Some((pid, _)) if pid == self.0),
            "Fixture lost focus"
        );
        let page = Native
            .browser_page(read_links)?
            .context("Chrome page unavailable")?;
        self.check(&page)?;
        if read_links {
            self.1.store(true, Ordering::SeqCst);
        }
        Ok(Some(page))
    }
    fn focus(&self, window: &WindowInfo) -> Result<()> {
        ensure!(window.pid == self.0, "Wrong Chrome process");
        Native.focus(window)
    }
    fn prepare_field(
        &self,
        page: &BrowserPage,
        label: &str,
        anchor: &str,
    ) -> Result<Box<dyn PreparedField>> {
        self.check(page)?;
        Native.prepare_field(page, label, anchor)
    }
}

#[tokio::test]
#[ignore = "opens isolated foreground Chrome and requires Accessibility"]
async fn phase13_chrome_approvals() -> Result<()> {
    // AppKit can retain the previous foreground process in a test harness
    // without a running main event loop. Keep each Chrome session isolated.
    const CHILD: &str = "HOVER_APPROVAL_FIXTURE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = Command::new(std::env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "chrome::phase13_chrome_approvals",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()?;
        ensure!(status.success(), "Isolated approval test failed");
        return Ok(());
    }
    let mut child = Command::new("node")
        .arg("../scripts/phase13-chrome.mjs")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let result = async {
        let mut input = child.stdin.take().unwrap();
        let mut request = |command: &str| -> Result<Value> {
            if !command.is_empty() {
                writeln!(input, "{command}")?;
            }
            Ok(serde_json::from_str(
                &output.next().context("Fixture exited")??,
            )?)
        };
        let pid: u32 = serde_json::from_value(request("")?["pid"].take())?;
        let brain = ScriptedBrain::new(vec![]);
        let fixture = Arc::new(Fixture(pid, AtomicBool::new(false)));
        let (rt, _, _dir) = runtime_with(fixture.clone(), brain.clone(), Mode::Drive, true);
        fixture.wait_for_fields().await?;
        let check = rt
            .run(
                "check".into(),
                "Check the City, Destination and Topic fields".into(),
                Origin::Local,
            )
            .await?;
        ensure!(check["checked"] == 3 && check["filled"] == 0);
        for case in [
            "link", "late", "scroll", "decline", "replace", "reload", "approve", "autofill",
            "three",
        ] {
            if case != "link" {
                ensure!(request("reset")?["reset"] == true);
                fixture
                    .wait_for_fields()
                    .await
                    .with_context(|| format!("{case} setup"))?;
            }
            let mut waiting = case == "late";
            fixture.1.store(false, Ordering::SeqCst);
            let goal = if waiting {
                "On this site find FAQ"
            } else if case == "link" {
                "On this site open Support"
            } else if case == "scroll" {
                "Fill the City field with Charleston"
            } else if matches!(case, "autofill" | "three") {
                "Fill the City field with Charleston then fill the Destination field with Boston then fill the Topic field with Air Travel"
            } else {
                "Fill the City field with Charleston then fill the Destination field with Boston"
            };
            let job = rt.run(case.into(), goal.into(), Origin::Local);
            tokio::pin!(job);
            let mut reviews = 0;
            let result = loop {
                tokio::select! {
                    result = &mut job => break result,
                    _ = tokio::time::sleep(Duration::from_millis(20)) => {
                        if waiting && fixture.1.load(Ordering::SeqCst) {
                            ensure!(request("faq")?["added"] == true);
                            waiting = false;
                        }
                        let Some(card) = rt.card() else { continue };
                        ensure!(card.req_id == case);
                        if case == "late" {
                            ensure!(!waiting && reviews == 0 && card.details == "Open in a new tab · https://forms.example/faq");
                        } else if case == "link" {
                            ensure!(reviews == 0 && card.details == format!("Open in a new tab · https://forms.example/support/{}", "policy/".repeat(26)));
                        } else {
                            let (details, city, destination) = match reviews {
                                0 => ("City · Charleston", "", ""),
                                1 => ("Destination · Boston", "Charleston", ""),
                                2 if case == "three" => ("Topic · Air Travel", "Charleston", "Boston"),
                                _ => bail!("Unexpected additional approval"),
                            };
                            ensure!(card.details == format!("https://forms.example · {details}"));
                            ensure!(request("read")? == serde_json::json!({"city":city,"destination":destination,"topic":""}));
                            match (case, reviews) {
                                ("scroll", 0) => {
                                    ensure!(request("scroll")?["offscreen"] == true);
                                    tokio::time::sleep(Duration::from_millis(350)).await;
                                }
                                ("autofill", 0) => ensure!(request("autofill")?["autofilled"] == true),
                                ("replace", 1) => ensure!(request("replace")?["replaced"] == true),
                                ("reload", 1) => ensure!(request("reset")?["reset"] == true),
                                _ => {}
                            }
                        }
                        let allow = !matches!(case, "link" | "late") && (reviews == 0 || case != "decline");
                        let decision = request(&serde_json::json!({"card":card, "allow":allow}).to_string())?;
                        ensure!(decision["nonce"] == card.nonce && decision["allow"] == allow);
                        rt.respond(
                            decision["nonce"].as_str().context("Missing approval nonce")?,
                            decision["allow"].as_bool().context("Missing decision")?,
                        )?;
                        reviews += 1;
                    }
                }
            };
            ensure!(
                reviews
                    == match case {
                        "scroll" | "link" | "late" | "autofill" => 1,
                        "three" => 3,
                        _ => 2,
                    },
                "{case}: unexpected review count {reviews}: {result:?}"
            );
            if matches!(case, "approve" | "three") {
                let receipt = result?;
                ensure!(
                    receipt["filled"] == reviews
                        && receipt["verified"] == true
                        && receipt["submitted"] == false
                );
            } else {
                ensure!(result.is_err(), "{case} should stop");
            }
            let city = if matches!(case, "scroll" | "reload" | "link" | "late" | "autofill") {
                ""
            } else {
                "Charleston"
            };
            let destination = if matches!(case, "approve" | "three") {
                "Boston"
            } else {
                ""
            };
            let topic = match case {
                "autofill" => "Travel",
                "three" => "Air Travel",
                _ => "",
            };
            let values = request("read")?;
            ensure!(
                values == serde_json::json!({"city":city,"destination":destination,"topic":topic}),
                "{case}: unexpected fixture values {values}"
            );
        }
        ensure!(brain.call_count() == 0);
        Ok::<_, anyhow::Error>(())
    };
    let result = tokio::time::timeout(Duration::from_secs(30), result).await;
    let status = child.wait()?;
    result??;
    ensure!(status.success(), "Chrome fixture failed");
    Ok(())
}

#[tokio::test]
#[ignore = "reads the offline practice page in a temporary Chrome profile"]
async fn phase13_chrome_practice() -> Result<()> {
    let mut child = Command::new("node")
        .args(["../scripts/phase13-chrome.mjs", "--practice"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = async {
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut read = || -> Result<Value> {
            Ok(serde_json::from_str(
                &output.next().context("Practice page closed")??,
            )?)
        };
        let pid: u32 = serde_json::from_value(read()?["pid"].take())?;
        tokio::time::sleep(Duration::from_millis(650)).await;
        ensure!(
            matches!(Native.observe_front_window(), Some((id, _)) if id == pid),
            "Practice window lost focus"
        );
        let page = Native
            .browser_page(false)?
            .context("Missing practice page")?;
        ensure!(
            page.window.pid == pid
                && page.window.title.contains("Hover navigation practice")
                && page.document == "https://forms.example/hover"
                && !page.restricted
        );
        // Pointing uses the window server title. Chrome's AX page title can differ.
        extern "C" {
            fn rd_top() -> *mut std::ffi::c_char;
            fn rd_free(ptr: *mut std::ffi::c_char);
        }
        let raw = unsafe { rd_top() };
        ensure!(!raw.is_null());
        let window = serde_json::from_slice::<WindowInfo>(
            unsafe { std::ffi::CStr::from_ptr(raw) }.to_bytes(),
        );
        unsafe { rd_free(raw) };
        let window = window?;
        ensure!(
            window.pid == pid
                && window.id == page.window.id
                && window.bounds == page.window.bounds
                && window.title.contains("Hover navigation practice")
        );
        let mut frames = vec![];
        for _ in 0..2 {
            let scan = Native.observe_for_point(&window);
            Native.release_capture();
            let frame = scan?;
            ensure!(frame.window == window && frame.jpeg.is_empty());
            frames.push(frame);
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        let driver = ControlledDriver::new("macos", frames[0].clone());
        let brain = ScriptedBrain::new(vec![]);
        let (rt, events, _dir) = runtime_with(driver.clone(), brain.clone(), Mode::Drive, true);
        for (id, request, area) in [
            ("map", "Map the controls in this window", ""),
            (
                "left",
                "Point to the Export button in the top left",
                "top left",
            ),
            (
                "right",
                "Point to the Export button in the top right",
                "top right",
            ),
        ] {
            *driver.observe_queue.lock().unwrap() = frames.iter().cloned().map(Ok).collect();
            let reply = rt
                .run(id.into(), request.into(), Origin::Local)
                .await
                .with_context(|| format!("Practice {id}"))?;
            ensure!(reply["verified"] == true && !reply.to_string().contains("Export"));
            if !area.is_empty() {
                ensure!(reply["area"] == area);
            }
        }
        for (name, role) in [
            ("tab", "AXTabButton"),
            ("checkbox", "AXCheckBox"),
            ("switch", "AXSwitch"),
            ("menu item", "AXMenuItem"),
        ] {
            let expected = frames[0].targets.iter().find(|t| {
                t.label == "Review" && (t.role == role || (name == "tab" && t.role == "AXTab"))
            });
            events.lock().unwrap().clear();
            *driver.observe_queue.lock().unwrap() = frames.iter().cloned().map(Ok).collect();
            let result = rt
                .run(
                    name.into(),
                    format!("Point to the Review {name}"),
                    Origin::Local,
                )
                .await;
            let log = events.lock().unwrap();
            let point = log
                .iter()
                .find(|(kind, v)| kind == "step" && v["phase"] == "point");
            if let Some(t) = expected {
                ensure!(result?["verified"] == true);
                ensure!(
                    point.context("Missing highlight")?.1["rect"] == serde_json::to_value(t.rect)?
                );
            } else {
                ensure!(result.is_err() && point.is_none(), "Guessed missing {name}");
            }
        }
        let mut scans = vec![frames[0].clone()];
        scans.extend(frames);
        let expected = scans[2]
            .targets
            .iter()
            .find(|t| {
                t.role == "ocr"
                    && t.label == "River Road"
                    && t.rect.center().0 > window.bounds.center().0
            })
            .context("Missing right phrase")?;
        check_vision_point(&scans, "bottom right", expected.rect).await?;
        ensure!(
            driver.actions().is_empty() && driver.launches().is_empty() && brain.call_count() == 0
        );
        writeln!(input, "verify")?;
        ensure!(read()?["checked"] == 0);
        Ok::<_, anyhow::Error>(())
    }
    .await;
    let status = child.wait()?;
    result?;
    ensure!(status.success());
    Ok(())
}
