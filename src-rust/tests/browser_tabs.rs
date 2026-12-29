//! Platform-neutral regression tests for ordered browser tab strip identity,
//! switching, moving/reordering, closing, side-by-side Chrome+Terminal targeting,
//! and 3+ display resolution (regression matrix cases 01-06, 08-15).
use anyhow::{bail, Result};
use async_trait::async_trait;
use reflexdesk::model;
use reflexdesk::{
    engine::{
        displays::{self, TargetDisplay},
        tabs::{
            self, neighbor_tab, ordered_one_tab_removed_with_delays, tab_added_exact_with_delays,
            tab_closed_exact_with_delays, tab_moved_exact_with_delays,
            tab_selected_exact_with_delays,
        },
        Brain, Runtime, Session,
    },
    guard::Interlock,
    model::*,
    platform::{Capabilities, DesktopDriver, Display, LaunchInfo, TabInfo, TabStrip},
    settings::{Keys, Prefs},
    workflow::PlanningContext,
};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::Duration,
};
use tempfile::TempDir;

struct ZeroModelBrain {
    calls: AtomicUsize,
}

impl ZeroModelBrain {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl Brain for ZeroModelBrain {
    async fn route(&self, _: &Session<'_>, _: &str, _: &PlanningContext) -> Result<(Lane, bool)> {
        self.calls.fetch_add(1, SeqCst);
        bail!("Model should not be called for deterministic tab commands")
    }
    async fn plan(
        &self,
        _: &Session<'_>,
        _: &str,
        _: &Frame,
        _: &PlanningContext,
    ) -> Result<Vec<Step>> {
        self.calls.fetch_add(1, SeqCst);
        bail!("Model should not be called")
    }
    async fn choose(
        &self,
        _: &Session<'_>,
        _: &Frame,
        _: &Step,
        _: Option<&str>,
        _: bool,
    ) -> Result<Pick> {
        self.calls.fetch_add(1, SeqCst);
        bail!("Model should not be called")
    }
}

fn tab(id: u64, title: &str, selected: bool, index: usize) -> TabInfo {
    TabInfo {
        id,
        title: title.into(),
        selected,
        rect: Rect {
            x: 100. + index as f64 * 140.,
            y: 12.,
            w: 130.,
            h: 32.,
        },
        has_close: true,
    }
}

fn chrome_window(id: u64, pid: u32, title: &str, x: f64) -> WindowInfo {
    WindowInfo {
        id,
        pid,
        app: "Google Chrome".into(),
        title: title.into(),
        bounds: Rect {
            x,
            y: 0.,
            w: 1200.,
            h: 800.,
        },
    }
}

fn terminal_window(id: u64, pid: u32, x: f64) -> WindowInfo {
    WindowInfo {
        id,
        pid,
        app: "Terminal".into(),
        title: "zsh".into(),
        bounds: Rect {
            x,
            y: 0.,
            w: 900.,
            h: 800.,
        },
    }
}

#[derive(Default)]
struct BrowserLabDriver {
    unreadable: AtomicUsize,
    restrict_on_failure: AtomicBool,
    partial: AtomicBool,
    restricted: AtomicBool,
    displays: Mutex<Vec<Display>>,
    front: Mutex<WindowInfo>,
    strip: Mutex<Option<TabStrip>>,
    /// Optional scripted sequence of tab strip snapshots returned after an action.
    strip_reads: Mutex<VecDeque<TabStrip>>,
    /// If true, `close_identified_browser_tab` leaves the strip unchanged (unsaved dialog).
    simulate_dialog: AtomicBool,
    /// If true, `close_identified_browser_tab` removes the WRONG tab (last instead of intended).
    simulate_wrong_close: AtomicBool,
    /// If true, `activate_window` refuses activation.
    deny_activate: AtomicBool,
    activations: Mutex<Vec<(u32, u64)>>,
    selects: Mutex<Vec<u64>>,
    moves: Mutex<Vec<(u64, usize)>>,
    closes: Mutex<Vec<u64>>,
    detaches: Mutex<Vec<u64>>,
    popup_only: AtomicBool,
    dispatches: Mutex<Vec<(WindowInfo, Gesture)>>,
    placed: Mutex<Vec<(u32, u32)>>,
    window_actions: Mutex<Vec<(String, Option<u32>)>>,
    terminal_inputs: AtomicUsize,
}

impl BrowserLabDriver {
    fn total_inputs(&self) -> usize {
        self.selects.lock().unwrap().len()
            + self.moves.lock().unwrap().len()
            + self.closes.lock().unwrap().len()
            + self.detaches.lock().unwrap().len()
            + self.dispatches.lock().unwrap().len()
            + self.window_actions.lock().unwrap().len()
    }
}

impl DesktopDriver for BrowserLabDriver {
    fn supports(&self) -> Capabilities {
        Capabilities::everything()
    }
    fn permissions(&self) -> Permissions {
        Permissions {
            capture: true,
            accessibility: true,
            monitor: true,
            monitor_allowed: true,
            microphone: false,
        }
    }
    fn permissions_page(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn monitor(&self, _: Arc<Interlock>) -> Result<()> {
        Ok(())
    }
    fn displays(&self, _: bool) -> Result<Vec<Display>> {
        Ok(self.displays.lock().unwrap().clone())
    }
    fn observe_front_window(&self) -> Option<(u32, u64)> {
        let w = self.front.lock().unwrap();
        (w.pid > 0 && w.id > 0).then_some((w.pid, w.id))
    }
    fn observe(&self, _: bool) -> Result<Frame> {
        let w = self.front.lock().unwrap().clone();
        Ok(Frame {
            window: w,
            restricted: self.restricted.load(SeqCst),
            source: if self.partial.load(SeqCst) {
                "Accessibility (partial)"
            } else {
                "Accessibility"
            }
            .into(),
            ..Default::default()
        })
    }
    fn focus(&self, win: &WindowInfo) -> Result<()> {
        let front = self.front.lock().unwrap().clone();
        if front.pid == win.pid && front.id == win.id {
            Ok(())
        } else {
            bail!("Focus changed")
        }
    }
    fn activate_window(&self, win: &WindowInfo) -> Result<bool> {
        if self.deny_activate.load(SeqCst) {
            return Ok(false);
        }
        self.activations.lock().unwrap().push((win.pid, win.id));
        *self.front.lock().unwrap() = win.clone();
        Ok(true)
    }
    fn browser_tab_strip(&self, win: &WindowInfo) -> Result<Option<TabStrip>> {
        if self
            .unreadable
            .try_update(SeqCst, SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            if self.restrict_on_failure.load(SeqCst) {
                self.restricted.store(true, SeqCst);
            }
            bail!(reflexdesk::platform::TabStripUnavailable);
        }
        if let Some(next) = self.strip_reads.lock().unwrap().pop_front() {
            return Ok(Some(next));
        }
        if let Some(&id) = self.detaches.lock().unwrap().last() {
            if matches!(win.id, 998 | 999) {
                return Ok(Some(TabStrip {
                    window: win.clone(),
                    tabs: vec![tab(
                        if win.id == 998 { 777 } else { id },
                        "Same title",
                        true,
                        0,
                    )],
                }));
            }
        }
        let strip = self.strip.lock().unwrap().clone();
        Ok(strip.filter(|s| s.same_window(win)))
    }
    fn select_browser_tab(
        &self,
        win: &WindowInfo,
        tab_id: u64,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        if win.app == "Terminal" {
            self.terminal_inputs.fetch_add(1, SeqCst);
        }
        anyhow::ensure!(lock.live(ticket), "Stopped");
        self.selects.lock().unwrap().push(tab_id);
        if let Some(strip) = self.strip.lock().unwrap().as_mut() {
            for t in &mut strip.tabs {
                t.selected = t.id == tab_id;
            }
        }
        Ok(())
    }
    fn move_browser_tab(
        &self,
        win: &WindowInfo,
        tab_id: u64,
        to_index: usize,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        if win.app == "Terminal" {
            self.terminal_inputs.fetch_add(1, SeqCst);
        }
        anyhow::ensure!(lock.live(ticket), "Stopped");
        self.moves.lock().unwrap().push((tab_id, to_index));
        if let Some(strip) = self.strip.lock().unwrap().as_mut() {
            if let Some(from) = strip.tabs.iter().position(|t| t.id == tab_id) {
                let item = strip.tabs.remove(from);
                strip.tabs.insert(to_index, item);
            }
        }
        Ok(())
    }
    fn detach_browser_tab(
        &self,
        win: &WindowInfo,
        tab_id: u64,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        anyhow::ensure!(lock.live(ticket), "Stopped");
        self.detaches.lock().unwrap().push(tab_id);
        if let Some(strip) = self.strip.lock().unwrap().as_mut() {
            strip.tabs.retain(|t| t.id != tab_id);
            if let Some(first) = strip.tabs.first_mut() {
                first.selected = true;
            }
        }
        let mut displays = self.displays.lock().unwrap();
        if let Some(first) = displays.first_mut() {
            first
                .windows
                .push(chrome_window(998, win.pid, "Same title", 100.));
            if !self.popup_only.load(SeqCst) {
                first
                    .windows
                    .push(chrome_window(999, win.pid, "Same title", 100.));
            }
        }
        Ok(())
    }
    fn place_launch(&self, display: u32, info: &LaunchInfo) -> Result<()> {
        self.placed.lock().unwrap().push((display, info.window));
        Ok(())
    }
    fn window_action(
        &self,
        action: &str,
        display: Option<u32>,
        _expected: Option<(u32, u64)>,
        _lock: &Interlock,
        _ticket: u64,
    ) -> Result<String> {
        self.window_actions
            .lock()
            .unwrap()
            .push((action.to_owned(), display));
        Ok("Moved Google Chrome to the requested display.".into())
    }
    fn close_identified_browser_tab(
        &self,
        win: &WindowInfo,
        tab_id: u64,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        if win.app == "Terminal" {
            self.terminal_inputs.fetch_add(1, SeqCst);
        }
        anyhow::ensure!(lock.live(ticket), "Stopped");
        self.closes.lock().unwrap().push(tab_id);
        if self.simulate_dialog.load(SeqCst) {
            return Ok(());
        }
        if let Some(strip) = self.strip.lock().unwrap().as_mut() {
            if self.simulate_wrong_close.load(SeqCst) {
                let wrong = strip
                    .tabs
                    .iter()
                    .rev()
                    .find(|t| t.id != tab_id)
                    .map(|t| t.id);
                if let Some(w_id) = wrong {
                    strip.tabs.retain(|t| t.id != w_id);
                }
            } else {
                strip.tabs.retain(|t| t.id != tab_id);
                if !strip.tabs.iter().any(|t| t.selected) {
                    if let Some(first) = strip.tabs.first_mut() {
                        first.selected = true;
                    }
                }
            }
        }
        Ok(())
    }
    fn dispatch(&self, win: &WindowInfo, action: &Action, lock: &Interlock, t: u64) -> Result<()> {
        if win.app == "Terminal" {
            self.terminal_inputs.fetch_add(1, SeqCst);
        }
        anyhow::ensure!(lock.live(t), "Stopped");
        self.dispatches
            .lock()
            .unwrap()
            .push((win.clone(), action.gesture.clone()));
        if matches!(&action.gesture, Gesture::Shortcut { key } if key == "new_tab") {
            if let Some(strip) = self.strip.lock().unwrap().as_mut() {
                for t in &mut strip.tabs {
                    t.selected = false;
                }
                let next_id = strip.tabs.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                let idx = strip.tabs.len();
                strip.tabs.push(tab(next_id, "New Tab", true, idx));
            }
        }
        Ok(())
    }
}

struct Lab {
    _dir: TempDir,
    rt: Arc<Runtime>,
    driver: Arc<BrowserLabDriver>,
    brain: Arc<ZeroModelBrain>,
}

impl Lab {
    fn new(driver: BrowserLabDriver, mode: Mode) -> Self {
        let dir = TempDir::new().unwrap();
        let driver = Arc::new(driver);
        let brain = Arc::new(ZeroModelBrain::new());
        let prefs = Prefs {
            screen: true,
            ..Default::default()
        };
        let rt = Arc::new(
            Runtime::new(
                dir.path().to_path_buf(),
                driver.clone(),
                Keys::default(),
                prefs,
                brain.clone(),
                Arc::new(|_, _| {}),
            )
            .unwrap(),
        );
        rt.select_mode(mode, false).unwrap();
        Self {
            _dir: dir,
            rt,
            driver,
            brain,
        }
    }

    async fn pending_review(&self) -> Review {
        for _ in 0..200 {
            if let Some(card) = self.rt.card() {
                return card;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("Expected approval review card")
    }
}

// =========================================================================
// 1. Ordered Tab-Close Identity (Matrix 08, 09, 14)
// =========================================================================

#[test]
fn ordered_tab_verifiers_enforce_exact_identity_and_order() {
    let win = chrome_window(9, 25, "Work", 0.);
    let make = |ids: &[u64], sel: u64| TabStrip {
        window: win.clone(),
        tabs: ids
            .iter()
            .enumerate()
            .map(|(i, &id)| tab(id, &format!("Tab {id}"), id == sel, i))
            .collect(),
    };

    let before = make(&[11, 22, 33], 22);

    // Matrix 09: Only intended tab 22 disappears, twice-verified -> true.
    let mut ok_reads = VecDeque::from([make(&[11, 33], 33), make(&[11, 33], 33)]);
    assert!(tab_closed_exact_with_delays(&before, 22, &[0], 0, || {
        ok_reads.pop_front()
    }));

    // Matrix 08: Wrong tab 33 disappears instead of intended 22 -> MUST fail!
    let mut wrong_reads = VecDeque::from([make(&[11, 22], 22), make(&[11, 22], 22)]);
    assert!(!tab_closed_exact_with_delays(&before, 22, &[0], 0, || {
        wrong_reads.pop_front()
    }));

    // Remaining tabs reordered ([33, 11]) -> MUST fail!
    let mut reordered = VecDeque::from([make(&[33, 11], 33), make(&[33, 11], 33)]);
    assert!(!tab_closed_exact_with_delays(&before, 22, &[0], 0, || {
        reordered.pop_front()
    }));

    // Unstable revert on second read -> MUST fail!
    let mut reverted = VecDeque::from([make(&[11, 33], 33), make(&[11, 22, 33], 22)]);
    assert!(!tab_closed_exact_with_delays(&before, 22, &[0], 0, || {
        reverted.pop_front()
    }));

    // Legacy ordered fallback also rejects reorderings [1, 3] -> [3, 1].
    let mut legacy_reordered = VecDeque::from([vec![1, 3], vec![3, 1]]);
    assert!(!ordered_one_tab_removed_with_delays(
        &[1, 2, 3],
        &[0],
        0,
        || legacy_reordered.pop_front()
    ));

    // Switch verifier: exact target selected, unchanged order -> true; lost tab -> false.
    let mut sw_ok = VecDeque::from([make(&[11, 22, 33], 33), make(&[11, 22, 33], 33)]);
    assert!(tab_selected_exact_with_delays(&before, 33, &[0], 0, || {
        sw_ok.pop_front()
    }));
    let mut sw_lost = VecDeque::from([make(&[11, 33], 33)]);
    assert!(!tab_selected_exact_with_delays(
        &before,
        33,
        &[0],
        0,
        || { sw_lost.pop_front() }
    ));

    // Move verifier: 22 moves right to index 2 -> [11, 33, 22].
    let mut mv_ok = VecDeque::from([make(&[11, 33, 22], 22), make(&[11, 33, 22], 22)]);
    assert!(tab_moved_exact_with_delays(&before, 22, 2, &[0], 0, || {
        mv_ok.pop_front()
    }));
    let mut mv_wrong = VecDeque::from([make(&[22, 11, 33], 22), make(&[22, 11, 33], 22)]);
    assert!(!tab_moved_exact_with_delays(
        &before,
        22,
        2,
        &[0],
        0,
        || { mv_wrong.pop_front() }
    ));

    // Added tab verifier: preserves existing order and identifies single new ID.
    let mut add_ok = VecDeque::from([make(&[11, 22, 33, 44], 44), make(&[11, 22, 33, 44], 44)]);
    assert_eq!(
        tab_added_exact_with_delays(&before, &[0], 0, || add_ok.pop_front()),
        Some(44)
    );
}

#[tokio::test]
async fn matrix_08_wrong_tab_disappearing_never_claims_success_and_never_retries() {
    let win = chrome_window(9, 25, "Docs", 0.);
    let lab = Lab::new(
        BrowserLabDriver {
            front: Mutex::new(win.clone()),
            strip: Mutex::new(Some(TabStrip {
                window: win,
                tabs: vec![
                    tab(11, "One", false, 0),
                    tab(22, "Two", true, 1),
                    tab(33, "Three", false, 2),
                ],
            })),
            simulate_wrong_close: AtomicBool::new(true),
            ..Default::default()
        },
        Mode::Yolo,
    );
    let err = lab
        .rt
        .run("m08".into(), "Close this tab".into(), Origin::Local)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("could not confirm"), "{err}");
    assert_eq!(*lab.driver.closes.lock().unwrap(), vec![22]);
    assert_eq!(lab.brain.calls.load(SeqCst), 0);
}

#[tokio::test]
async fn matrix_09_intended_tab_close_verifies_exact_removal_once() {
    let win = chrome_window(9, 25, "Docs", 0.);
    let lab = Lab::new(
        BrowserLabDriver {
            front: Mutex::new(win.clone()),
            strip: Mutex::new(Some(TabStrip {
                window: win,
                tabs: vec![
                    tab(11, "One", false, 0),
                    tab(22, "Two", true, 1),
                    tab(33, "Three", false, 2),
                ],
            })),
            ..Default::default()
        },
        Mode::Yolo,
    );
    let out = lab
        .rt
        .run("m09".into(), "Close this tab".into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(out["verified"], true);
    assert_eq!(out["closed"], 1);
    assert_eq!(*lab.driver.closes.lock().unwrap(), vec![22]);
    assert_eq!(
        lab.driver.strip.lock().unwrap().as_ref().unwrap().ids(),
        vec![11, 33]
    );
    assert_eq!(lab.brain.calls.load(SeqCst), 0);
}

#[tokio::test]
async fn matrix_14_unsaved_dialog_no_tab_removed_reports_unverified_with_one_input_max() {
    let win = chrome_window(9, 25, "Unsaved Form", 0.);
    let lab = Lab::new(
        BrowserLabDriver {
            front: Mutex::new(win.clone()),
            strip: Mutex::new(Some(TabStrip {
                window: win,
                tabs: vec![tab(11, "One", false, 0), tab(22, "Form", true, 1)],
            })),
            simulate_dialog: AtomicBool::new(true),
            ..Default::default()
        },
        Mode::Yolo,
    );
    let err = lab
        .rt
        .run("m14".into(), "Close this tab".into(), Origin::Local)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("could not confirm"), "{err}");
    assert_eq!(lab.driver.closes.lock().unwrap().len(), 1);
    assert_eq!(lab.driver.total_inputs(), 1);
}

// =========================================================================
// 2. Next/Previous Wrap-Around, Duplicate Titles, Single Tab (Matrix 10, 11, 15)
// =========================================================================

#[tokio::test]
async fn matrix_10_11_15_next_prev_wrap_duplicate_titles_and_single_tab_noop() {
    let win = chrome_window(9, 25, "Inbox", 0.);

    // Matrix 10: [11, 22, 33] with duplicate "Inbox" titles, selected 33 -> Next wraps to 11.
    let lab = Lab::new(
        BrowserLabDriver {
            front: Mutex::new(win.clone()),
            strip: Mutex::new(Some(TabStrip {
                window: win.clone(),
                tabs: vec![
                    tab(11, "Inbox", false, 0),
                    tab(22, "Inbox", false, 1),
                    tab(33, "Docs", true, 2),
                ],
            })),
            ..Default::default()
        },
        Mode::Drive,
    );
    let out = lab
        .rt
        .run("m10".into(), "Next tab".into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(out["verified"], true);
    assert_eq!(*lab.driver.selects.lock().unwrap(), vec![11]);
    assert_eq!(
        lab.driver.strip.lock().unwrap().as_ref().unwrap().ids(),
        vec![11, 22, 33]
    );
    assert_eq!(lab.driver.closes.lock().unwrap().len(), 0);
    assert_eq!(lab.brain.calls.load(SeqCst), 0);

    // Matrix 11: Previous from first position (11) wraps to last (33), unchanged membership.
    let out = lab
        .rt
        .run("m11".into(), "Previous tab".into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(out["verified"], true);
    assert_eq!(*lab.driver.selects.lock().unwrap(), vec![11, 33]);
    assert_eq!(
        lab.driver.strip.lock().unwrap().as_ref().unwrap().ids(),
        vec![11, 22, 33]
    );

    // Matrix 15: Single tab -> explains there is one tab, zero input.
    let single = Lab::new(
        BrowserLabDriver {
            front: Mutex::new(win.clone()),
            strip: Mutex::new(Some(TabStrip {
                window: win,
                tabs: vec![tab(11, "Only Tab", true, 0)],
            })),
            ..Default::default()
        },
        Mode::Drive,
    );
    let err = single
        .rt
        .run("m15".into(), "Next tab".into(), Origin::Local)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("only one tab"), "{err}");
    assert_eq!(single.driver.total_inputs(), 0);
}

// =========================================================================
// 3. Move/Reorder Verification, Approval Reorder, Invalid Strips (Matrix 12, 13)
// =========================================================================

#[tokio::test]
async fn move_tab_left_right_start_end_and_detach_verify_ordered_position() {
    let lab = detach_lab();
    let out = lab
        .rt
        .run(
            "mv-right".into(),
            "Move this tab right".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert_eq!(out["verified"], true);
    assert_eq!(
        lab.driver.strip.lock().unwrap().as_ref().unwrap().ids(),
        vec![11, 33, 22]
    );

    // Already at far right -> zero extra input.
    let before_moves = lab.driver.moves.lock().unwrap().len();
    let noop = lab
        .rt
        .run(
            "mv-right-edge".into(),
            "Move this tab right".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert!(noop["answer"].as_str().unwrap().contains("far right"));
    assert_eq!(lab.driver.moves.lock().unwrap().len(), before_moves);

    // Move to start -> [22, 11, 33].
    let out = lab
        .rt
        .run(
            "mv-start".into(),
            "Move this tab to the start".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert_eq!(out["verified"], true);
    assert_eq!(
        lab.driver.strip.lock().unwrap().as_ref().unwrap().ids(),
        vec![22, 11, 33]
    );

    // Move tab to the right screen -> detaches and places on display 2.
    let out = lab
        .rt
        .run(
            "mv-disp".into(),
            "Move this tab to the right screen".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert_eq!(out["verified"], true);
    assert_eq!(*lab.driver.detaches.lock().unwrap(), vec![22]);
    assert_eq!(*lab.driver.placed.lock().unwrap(), vec![(2, 999)]);
    assert_eq!(lab.brain.calls.load(SeqCst), 0);
}

#[tokio::test]
async fn matrix_12_strip_reorder_during_approval_cancels_with_zero_input() {
    let win = chrome_window(9, 25, "Docs", 0.);
    let lab = Lab::new(
        BrowserLabDriver {
            front: Mutex::new(win.clone()),
            strip: Mutex::new(Some(TabStrip {
                window: win.clone(),
                tabs: vec![
                    tab(11, "One", false, 0),
                    tab(22, "Two", true, 1),
                    tab(33, "Three", false, 2),
                ],
            })),
            ..Default::default()
        },
        Mode::Drive,
    );
    let rt = lab.rt.clone();
    let task = tokio::spawn(async move {
        rt.run("m12".into(), "Close this tab".into(), Origin::Local)
            .await
    });
    let card = lab.pending_review().await;
    assert_eq!(lab.driver.total_inputs(), 0);
    // Reorder the strip (same membership, same selected ID 22, different order!).
    *lab.driver.strip.lock().unwrap() = Some(TabStrip {
        window: win,
        tabs: vec![
            tab(22, "Two", true, 0),
            tab(11, "One", false, 1),
            tab(33, "Three", false, 2),
        ],
    });
    lab.rt.respond(&card.nonce, true).unwrap();
    let err = task.await.unwrap().unwrap_err().to_string();
    assert!(err.contains("changed before input"), "{err}");
    assert_eq!(lab.driver.total_inputs(), 0);
}

#[tokio::test]
async fn matrix_13_missing_duplicate_selection_or_duplicate_ids_fail_closed() {
    let win = chrome_window(9, 25, "Docs", 0.);
    for bad_tabs in [
        vec![tab(11, "A", false, 0), tab(22, "B", false, 1)], // 0 selected
        vec![tab(11, "A", true, 0), tab(22, "B", true, 1)],   // 2 selected
        vec![tab(11, "A", true, 0), tab(11, "B", false, 1)],  // duplicate ID
        vec![tab(0, "A", true, 0), tab(22, "B", false, 1)],   // zero ID
    ] {
        let strip = TabStrip {
            window: win.clone(),
            tabs: bad_tabs,
        };
        assert!(!strip.valid());
        assert!(neighbor_tab(&strip, true).is_err());

        let lab = Lab::new(
            BrowserLabDriver {
                front: Mutex::new(win.clone()),
                strip: Mutex::new(Some(strip)),
                ..Default::default()
            },
            Mode::Yolo,
        );
        let err = lab
            .rt
            .run("m13".into(), "Next tab".into(), Origin::Local)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("No input sent"), "{err}");
        assert_eq!(lab.driver.total_inputs(), 0);
    }
}

// =========================================================================
// 4. Side-by-Side Terminal + Chrome & Multi-Display (Matrix 01, 02, 03, 04)
// =========================================================================

#[tokio::test]
async fn matrix_01_02_03_04_side_by_side_terminal_and_chrome_across_three_displays() {
    let term = terminal_window(6, 17, 0.);
    let chrome_right = chrome_window(9, 25, "Docs", 3840.);
    let chrome_right_2 = chrome_window(10, 25, "Mail", 4200.);
    let chrome_incognito = chrome_window(11, 25, "Incognito - Secret", 3840.);

    let three_displays = |right_windows: Vec<WindowInfo>| {
        vec![
            Display {
                id: 1,
                name: "Left Display".into(),
                primary: true,
                widget: true,
                bounds: Rect {
                    x: 0.,
                    y: 0.,
                    w: 1920.,
                    h: 1080.,
                },
                windows: vec![term.clone()],
            },
            Display {
                id: 2,
                name: "Middle Display".into(),
                primary: false,
                widget: false,
                bounds: Rect {
                    x: 1920.,
                    y: 0.,
                    w: 1920.,
                    h: 1080.,
                },
                windows: vec![],
            },
            Display {
                id: 3,
                name: "Right Display".into(),
                primary: false,
                widget: false,
                bounds: Rect {
                    x: 3840.,
                    y: 0.,
                    w: 1920.,
                    h: 1080.,
                },
                windows: right_windows,
            },
        ]
    };

    // Matrix 01: Terminal front, Chrome beside it. Generic "Close this tab" refuses with 0 Terminal inputs.
    let lab01 = Lab::new(
        BrowserLabDriver {
            displays: Mutex::new(three_displays(vec![chrome_right.clone()])),
            front: Mutex::new(term.clone()),
            strip: Mutex::new(Some(TabStrip {
                window: chrome_right.clone(),
                tabs: vec![tab(11, "A", true, 0), tab(22, "B", false, 1)],
            })),
            ..Default::default()
        },
        Mode::Yolo,
    );
    let err_local = lab01
        .rt
        .run("m01-local".into(), "Close this tab".into(), Origin::Local)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err_local.contains("Terminal") && err_local.contains("No input sent"),
        "{err_local}"
    );
    let err_voice = lab01
        .rt
        .run("m01-voice".into(), "Close this tab".into(), Origin::Voice)
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(
        err_voice,
        "No input sent. Bring the intended browser window to the front, then ask again."
    );
    assert_eq!(lab01.driver.terminal_inputs.load(SeqCst), 0);
    assert_eq!(lab01.driver.total_inputs(), 0);
    assert!(lab01.driver.activations.lock().unwrap().is_empty());

    // Matrix 02: Terminal front, 1 Chrome window on the right.
    // "Next tab in Chrome on the right" activates Chrome, switches once, never touches Terminal!
    let out02 = lab01
        .rt
        .run(
            "m02".into(),
            "Next tab in Chrome on the right".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert_eq!(out02["verified"], true);
    assert_eq!(*lab01.driver.activations.lock().unwrap(), vec![(25, 9)]);
    assert_eq!(*lab01.driver.selects.lock().unwrap(), vec![22]);
    assert_eq!(lab01.driver.terminal_inputs.load(SeqCst), 0);
    assert_eq!(lab01.brain.calls.load(SeqCst), 0);

    // Matrix 03: Two Chrome windows on the right. "Next tab in Chrome" prompts locally, 0 inputs!
    let lab03 = Lab::new(
        BrowserLabDriver {
            displays: Mutex::new(three_displays(vec![
                chrome_right.clone(),
                chrome_right_2.clone(),
            ])),
            front: Mutex::new(term.clone()),
            ..Default::default()
        },
        Mode::Yolo,
    );
    let out03 = lab03
        .rt
        .run("m03".into(), "Next tab in Chrome".into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(out03["clarification"], true);
    assert_eq!(out03["verified"], false);
    assert!(out03["answer"]
        .as_str()
        .unwrap()
        .contains("2 Google Chrome windows"));
    assert_eq!(lab03.driver.total_inputs(), 0);
    assert!(lab03.driver.activations.lock().unwrap().is_empty());
    assert_eq!(lab03.brain.calls.load(SeqCst), 0);

    // Matrix 04: Private/Incognito Chrome window is excluded and never leaks its title.
    let lab04 = Lab::new(
        BrowserLabDriver {
            displays: Mutex::new(three_displays(vec![chrome_incognito])),
            front: Mutex::new(term),
            ..Default::default()
        },
        Mode::Yolo,
    );
    let err04 = lab04
        .rt
        .run("m04".into(), "Next tab in Chrome".into(), Origin::Local)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err04.contains("Protected browser window excluded"),
        "{err04}"
    );
    assert!(!err04.contains("Secret"));
    assert_eq!(lab04.driver.total_inputs(), 0);
}

// =========================================================================
// 5. Three-Display Ambiguity & Disconnect During Approval (Matrix 05, 06)
// =========================================================================

#[test]
fn matrix_05_three_displays_stacked_left_refuses_ambiguous_other_and_left() {
    let screens = vec![
        Display {
            id: 1,
            name: "Main Top-Left".into(),
            primary: true,
            widget: true,
            bounds: Rect {
                x: 0.,
                y: 0.,
                w: 1920.,
                h: 1080.,
            },
            windows: vec![],
        },
        Display {
            id: 2,
            name: "Bottom-Left".into(),
            primary: false,
            widget: false,
            bounds: Rect {
                x: 0.,
                y: 1080.,
                w: 1920.,
                h: 1080.,
            },
            windows: vec![],
        },
        Display {
            id: 3,
            name: "Right".into(),
            primary: false,
            widget: false,
            bounds: Rect {
                x: 1920.,
                y: 0.,
                w: 1920.,
                h: 1080.,
            },
            windows: vec![],
        },
    ];

    // "other display" with 3 screens MUST NOT default to primary.
    assert!(displays::select(&screens, TargetDisplay::Other).is_err());
    // "secondary display" with 2 secondaries MUST NOT guess.
    assert!(displays::select(&screens, TargetDisplay::Secondary).is_err());
    // "left display" with 2 stacked screens on the left MUST NOT guess.
    assert!(displays::select(&screens, TargetDisplay::Left).is_err());
    // "right display" is unique -> Display 3.
    assert_eq!(
        displays::select(&screens, TargetDisplay::Right).unwrap().id,
        3
    );
    // "bottom display" is unique -> Display 2.
    assert_eq!(
        displays::select(&screens, TargetDisplay::Bottom)
            .unwrap()
            .id,
        2
    );
    // Numbered displays resolve deterministically.
    assert_eq!(
        displays::select(&screens, TargetDisplay::Index(1))
            .unwrap()
            .id,
        1
    );
    assert_eq!(
        displays::select(&screens, TargetDisplay::Index(2))
            .unwrap()
            .id,
        2
    );
    assert_eq!(
        displays::select(&screens, TargetDisplay::Index(3))
            .unwrap()
            .id,
        3
    );
}

#[tokio::test]
async fn matrix_06_unplugging_target_display_during_approval_invalidates_action() {
    let chrome_right = chrome_window(9, 25, "Docs", 1920.);
    let lab = Lab::new(
        BrowserLabDriver {
            displays: Mutex::new(vec![
                Display {
                    id: 1,
                    name: "Main".into(),
                    primary: true,
                    widget: true,
                    bounds: Rect {
                        x: 0.,
                        y: 0.,
                        w: 1920.,
                        h: 1080.,
                    },
                    windows: vec![terminal_window(6, 17, 0.)],
                },
                Display {
                    id: 2,
                    name: "Right".into(),
                    primary: false,
                    widget: false,
                    bounds: Rect {
                        x: 1920.,
                        y: 0.,
                        w: 1920.,
                        h: 1080.,
                    },
                    windows: vec![chrome_right.clone()],
                },
            ]),
            front: Mutex::new(terminal_window(6, 17, 0.)),
            strip: Mutex::new(Some(TabStrip {
                window: chrome_right,
                tabs: vec![tab(11, "One", false, 0), tab(22, "Two", true, 1)],
            })),
            ..Default::default()
        },
        Mode::Drive,
    );
    let rt = lab.rt.clone();
    let task = tokio::spawn(async move {
        rt.run(
            "m06".into(),
            "Close this tab in Chrome on the right screen".into(),
            Origin::Local,
        )
        .await
    });
    let card = lab.pending_review().await;
    assert_eq!(lab.driver.total_inputs(), 0);
    // Unplug Display 2 while the approval card is open.
    lab.driver.displays.lock().unwrap().retain(|d| d.id != 2);
    lab.rt.respond(&card.nonce, true).unwrap();
    let err = task.await.unwrap().unwrap_err().to_string();
    assert!(err.contains("disconnected"), "{err}");
    assert_eq!(lab.driver.total_inputs(), 0);
}

#[path = "../src/platform/windows/rules.rs"]
#[allow(dead_code)]
mod win_rules;

#[test]
fn windows_tab_and_display_rules_work_cross_platform() {
    assert_eq!(win_rules::runtime_id_hash(&[]), 0);
    let a = win_rules::runtime_id_hash(&[42, 100, 1]);
    let b = win_rules::runtime_id_hash(&[42, 100, 2]);
    assert_ne!(a, 0);
    assert_ne!(b, 0);
    assert_ne!(a, b);
    assert_eq!(a, win_rules::runtime_id_hash(&[42, 100, 1]));

    let screens = vec![
        (
            1,
            Rect {
                x: -1920.,
                y: 0.,
                w: 1920.,
                h: 1080.,
            },
        ),
        (
            2,
            Rect {
                x: 0.,
                y: 0.,
                w: 1920.,
                h: 1080.,
            },
        ),
        (
            3,
            Rect {
                x: 1920.,
                y: 0.,
                w: 1920.,
                h: 1080.,
            },
        ),
    ];
    assert_eq!(
        win_rules::display_for_rect(
            Rect {
                x: -1200.,
                y: 100.,
                w: 900.,
                h: 700.,
            },
            &screens
        ),
        Some(1)
    );
    assert_eq!(
        win_rules::display_for_rect(
            Rect {
                x: 2000.,
                y: 100.,
                w: 900.,
                h: 700.,
            },
            &screens
        ),
        Some(3)
    );
    assert_eq!(win_rules::tab_move_steps(1, 2, 3), Some((true, 1)));
    assert_eq!(win_rules::tab_move_steps(2, 0, 3), Some((false, 2)));
    assert_eq!(win_rules::tab_move_steps(0, 0, 3), None);
    assert_eq!(win_rules::tab_move_steps(0, 1, 1), None);
}

#[test]
fn tab_command_parser_handles_all_browser_tab_variants() {
    for (goal, expected_route) in [
        ("next tab", "browser.tab.switch"),
        ("previous tab in Safari", "browser.tab.switch"),
        ("go to tab 3 in Chrome", "browser.tab.switch"),
        ("switch to the GitHub tab in Chrome", "browser.tab.switch"),
        ("move tab left", "browser.tab.move"),
        (
            "move this tab right in Chrome on the right screen",
            "browser.tab.move",
        ),
        ("move this tab to the end", "browser.tab.move"),
        ("move this tab to a new window", "browser.tab.move"),
        ("move this tab to display 2", "browser.tab.move"),
        ("close this tab", "browser.tab.close_current"),
        (
            "close the active tab in Firefox",
            "browser.tab.close_current",
        ),
        ("close the Gmail tab in Safari", "browser.tab.close_named"),
        (
            "open a new tab in Chrome on the left screen",
            "browser.tab.new",
        ),
    ] {
        let cmd = tabs::parse(goal).unwrap_or_else(|| panic!("expected parse for: {goal}"));
        assert_eq!(cmd.route_name(), expected_route, "{goal}");
    }
}

fn detach_lab() -> Lab {
    let win = chrome_window(9, 25, "Work", 0.);
    Lab::new(
        BrowserLabDriver {
            displays: Mutex::new(vec![
                Display {
                    id: 1,
                    name: "Left".into(),
                    primary: true,
                    widget: true,
                    bounds: Rect {
                        x: 0.,
                        y: 0.,
                        w: 1920.,
                        h: 1080.,
                    },
                    windows: vec![win.clone()],
                },
                Display {
                    id: 2,
                    name: "Right".into(),
                    primary: false,
                    widget: false,
                    bounds: Rect {
                        x: 1920.,
                        y: 0.,
                        w: 1920.,
                        h: 1080.,
                    },
                    windows: vec![],
                },
            ]),
            front: Mutex::new(win.clone()),
            strip: Mutex::new(Some(TabStrip {
                window: win,
                tabs: vec![
                    tab(11, "One", false, 0),
                    tab(22, "Two", true, 1),
                    tab(33, "Three", false, 2),
                ],
            })),
            ..Default::default()
        },
        Mode::Drive,
    )
}

#[tokio::test]
async fn detach_does_not_place_an_unrelated_popup() {
    let lab = detach_lab();
    lab.driver.popup_only.store(true, SeqCst);
    let result = lab
        .rt
        .run(
            "popup".into(),
            "Move this tab to the right screen".into(),
            Origin::Local,
        )
        .await;
    assert_eq!(*lab.driver.detaches.lock().unwrap(), vec![22]);
    assert!(lab.driver.placed.lock().unwrap().is_empty());
    assert!(result.is_err());
}

#[tokio::test]
async fn review_side_hint_excludes_lone_opposite_window() {
    let lab = detach_lab();
    lab.driver.displays.lock().unwrap().truncate(1);
    let result = lab
        .rt
        .run(
            "side".into(),
            "Next tab in Chrome on the right".into(),
            Origin::Local,
        )
        .await;
    assert!(result.is_err());
    assert_eq!(lab.driver.total_inputs(), 0);
}

#[tokio::test]
async fn review_focus_change_does_not_reactivate_browser() {
    let lab = detach_lab();
    let rt = lab.rt.clone();
    let task = tokio::spawn(async move {
        rt.run("focus".into(), "Close this tab".into(), Origin::Local)
            .await
    });
    let card = lab.pending_review().await;
    *lab.driver.front.lock().unwrap() = terminal_window(101, 302, 0.);
    lab.rt.respond(&card.nonce, true).unwrap();
    assert!(task.await.unwrap().is_err());
    assert!(lab.driver.activations.lock().unwrap().is_empty());
    assert_eq!(lab.driver.total_inputs(), 0);
}

#[tokio::test]
async fn review_client_cannot_use_direct_tab_switch() {
    let lab = detach_lab();
    let result = lab
        .rt
        .run("client".into(), "Next tab".into(), Origin::Mcp)
        .await;
    assert!(result.is_err());
    assert_eq!(lab.driver.total_inputs(), 0);
    assert!(lab.driver.activations.lock().unwrap().is_empty());
}

#[test]
fn inline_browser_is_pinned_for_display_moves() {
    for (name, expected) in [
        ("Chrome", "Google Chrome"),
        ("Firefox", "Firefox"),
        ("Safari", "Safari"),
    ] {
        let cmd = tabs::parse(&format!("Move this {name} tab to display 2")).unwrap();
        assert_eq!(cmd.browser, Some(expected));
    }
}

#[test]
fn display_text_inside_a_tab_title_is_preserved() {
    for (text, display) in [
        ("Close the Report on display 2 tab in Safari", false),
        (
            "Close the Report on display 2 tab in Safari on display 3",
            true,
        ),
    ] {
        let cmd = tabs::parse(text).unwrap();
        assert!(
            matches!(cmd.action, tabs::TabAction::CloseNamed(ref name) if name=="Report on display 2")
        );
        assert_eq!(cmd.display.is_some(), display);
    }
}

#[tokio::test]
async fn cached_tab_frame_respects_browser_guard() {
    let lab = detach_lab();
    lab.rt.web_block("Work".into());
    let result = lab
        .rt
        .run("blocked-tab".into(), "Next tab".into(), Origin::Local)
        .await;
    assert!(result.is_err());
    assert_eq!(lab.driver.total_inputs(), 0);
}

#[tokio::test]
async fn tab_safety_review_precedes_input() {
    for (goal, partial) in [("Next tab", true), ("Move this tab to the left", false)] {
        let lab = detach_lab();
        if partial {
            lab.driver.partial.store(true, SeqCst);
        } else {
            lab.driver.front.lock().unwrap().title = "Online Banking - Checking".into();
        }
        let rt = lab.rt.clone();
        let task =
            tokio::spawn(async move { rt.run("safety".into(), goal.into(), Origin::Local).await });
        let card = lab.pending_review().await;
        assert_eq!(lab.driver.total_inputs(), 0);
        lab.rt.respond(&card.nonce, false).unwrap();
        assert!(task.await.unwrap().is_err());
        assert_eq!(lab.driver.total_inputs(), 0);
    }
}

#[tokio::test]
async fn tab_review_rechecks_restricted_window_after_approval() {
    let lab = detach_lab();
    let rt = lab.rt.clone();
    let task = tokio::spawn(async move {
        rt.run("alert".into(), "Close this tab".into(), Origin::Local)
            .await
    });
    let card = lab.pending_review().await;
    lab.driver.restricted.store(true, SeqCst);
    lab.rt.respond(&card.nonce, true).unwrap();
    assert!(task.await.unwrap().is_err());
    assert_eq!(lab.driver.total_inputs(), 0);
}

#[tokio::test]
async fn tab_review_close_rejects_substring() {
    let lab = detach_lab();
    lab.driver.front.lock().unwrap().app = "Safari".into();
    lab.driver
        .strip
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .window
        .app = "Safari".into();
    lab.rt.select_mode(Mode::Yolo, false).unwrap();
    lab.driver.strip.lock().unwrap().as_mut().unwrap().tabs[0].title = "Gmail".into();
    let result = lab
        .rt
        .run(
            "mail".into(),
            "Close the Mail tab in Safari".into(),
            Origin::Local,
        )
        .await;
    let err = result.unwrap_err().to_string();
    assert!(err.contains("exact title"), "{err}");
    assert_eq!(lab.driver.total_inputs(), 0);
}

#[tokio::test]
async fn single_tab_move_places_only_the_pinned_window() {
    let lab = detach_lab();
    lab.driver
        .strip
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .tabs
        .retain(|t| t.id == 22);
    let result = lab
        .rt
        .run(
            "single".into(),
            "Move this tab to the right screen".into(),
            Origin::Local,
        )
        .await
        .unwrap();
    assert_eq!(result["verified"], true);
    assert!(lab.driver.window_actions.lock().unwrap().is_empty());
    assert_eq!(*lab.driver.placed.lock().unwrap(), vec![(2, 9)]);
}

#[tokio::test]
async fn tab_read_recovery_switches_once() {
    let lab = detach_lab();
    lab.driver.unreadable.store(1, SeqCst);
    let r = lab
        .rt
        .run("recover".into(), "Next tab".into(), Origin::Local)
        .await
        .unwrap();
    assert_eq!(r["verified"], true);
    assert_eq!(lab.driver.total_inputs(), 1);
    assert_eq!(*lab.driver.selects.lock().unwrap(), vec![33]);
}

#[tokio::test]
async fn tab_read_recovery_is_bounded_and_rechecks_safety() {
    for (goal, restricted, remaining) in [
        ("Next tab", false, 1),
        ("Next tab", true, 2),
        ("Close this tab", false, 2),
    ] {
        let lab = detach_lab();
        lab.driver.unreadable.store(3, SeqCst);
        lab.driver.restrict_on_failure.store(restricted, SeqCst);
        assert!(lab
            .rt
            .run("stop".into(), goal.into(), Origin::Local)
            .await
            .is_err());
        assert_eq!(lab.driver.unreadable.load(SeqCst), remaining);
        assert_eq!(lab.driver.total_inputs(), 0);
    }
}
