//! Optional Phase 22B comparison. Driven by scripts/hermes-learning.sh.
use anyhow::{ensure, Result};
use async_trait::async_trait;
use reflexdesk::{
    engine::{Brain, Runtime, Session},
    guard::Interlock,
    model::*,
    platform::{Capabilities, DesktopDriver},
    providers::AgentMove,
    settings::{Keys, Prefs},
    workflow::PlanningContext,
};
use std::{
    env,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::timeout;

#[derive(Default)]
struct Reports(Mutex<Vec<String>>);

impl DesktopDriver for Reports {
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
        unreachable!()
    }
    fn monitor(&self, _: Arc<Interlock>) -> Result<()> {
        Ok(())
    }
    fn observe(&self, pixels: bool) -> Result<Frame> {
        assert!(!pixels);
        let mut frame = Frame {
            window: WindowInfo {
                id: 1,
                pid: 1,
                app: "Reports".into(),
                title: "Queue".into(),
                bounds: Rect {
                    x: 0.,
                    y: 0.,
                    w: 800.,
                    h: 600.,
                },
            },
            source: "fixture".into(),
            ..Default::default()
        };
        let sent = self.0.lock().unwrap();
        for (i, label) in ["Send Amber", "Send Indigo"].iter().enumerate() {
            if !sent.iter().any(|s| s == label) {
                frame.targets.push(Target {
                    role: "button".into(),
                    label: label.to_string(),
                    rect: Rect {
                        x: 20.,
                        y: 40. + 100. * i as f64,
                        w: 140.,
                        h: 40.,
                    },
                    ..Default::default()
                });
            }
        }
        Ok(frame)
    }
    fn dispatch(&self, _: &WindowInfo, a: &Action, lock: &Interlock, ticket: u64) -> Result<()> {
        ensure!(lock.live(ticket), "Stopped");
        self.0.lock().unwrap().push(a.target.label.clone());
        Ok(())
    }
}

struct Planner;
#[async_trait]
impl Brain for Planner {
    async fn route(&self, _: &Session<'_>, _: &str, _: &PlanningContext) -> Result<(Lane, bool)> {
        Ok((Lane::DesktopReflex, true))
    }
    async fn plan(
        &self,
        _: &Session<'_>,
        _: &str,
        _: &Frame,
        _: &PlanningContext,
    ) -> Result<Vec<Step>> {
        unreachable!()
    }
    async fn choose(
        &self,
        _: &Session<'_>,
        _: &Frame,
        _: &Step,
        _: Option<&str>,
        _: bool,
    ) -> Result<Pick> {
        unreachable!()
    }
    async fn next_move(
        &self,
        _: &Session<'_>,
        goal: &str,
        history: &[String],
        frame: Option<&Frame>,
        planning: &PlanningContext,
    ) -> Result<AgentMove> {
        if !history.is_empty() {
            return Ok(AgentMove::Done {
                answer: "Sent".into(),
            });
        }
        let label = if let Some(saved) = &planning.saved_workflow {
            assert_eq!(saved.name, "Report delivery");
            assert_eq!(saved.steps.len(), 1);
            assert_eq!(saved.steps[0].tool, "click");
            assert_eq!(saved.steps[0].check, "Control changed");
            format!("Send {}", goal.strip_prefix("Report ").unwrap())
        } else {
            goal.strip_prefix("Deliver report using ")
                .unwrap()
                .to_owned()
        };
        let target = frame
            .unwrap()
            .targets
            .iter()
            .find(|t| t.label == label)
            .unwrap();
        Ok(AgentMove::Click {
            goal: label,
            target: Some(target.id.clone()),
            double: false,
            reason: String::new(),
        })
    }
}

#[tokio::test]
#[ignore = "requires isolated profiles from scripts/hermes-learning.sh"]
async fn delivery() -> Result<()> {
    let stage = env::var("LEARNING_STAGE")?;
    let reports = Arc::new(Reports::default());
    let (tx, mut reviews) = tokio::sync::mpsc::unbounded_channel();
    let rt = Runtime::new(
        env::var_os("LEARNING_DIR").unwrap().into(),
        reports.clone(),
        Keys::default(),
        Prefs {
            screen: true,
            pixels: false,
            reflex: false,
            ..Default::default()
        },
        Arc::new(Planner),
        Arc::new(move |kind, card| {
            if kind == "review" {
                tx.send(card).unwrap()
            }
        }),
    )?;
    *rt.mode.lock().unwrap() = Mode::Drive;
    let (goal, origin) = match stage.as_str() {
        "save" => ("Deliver report using Send Amber".to_owned(), Origin::Local),
        "workflow" => (
            r#"Use workflow "Report delivery" for Report Indigo"#.to_owned(),
            Origin::Local,
        ),
        "skill" => {
            assert!(rt.store.workflows()?.is_empty());
            (env::var("LEARNING_GOAL")?, Origin::Mcp)
        }
        _ => unreachable!(),
    };
    for allow in [false, true] {
        let run = rt.run(format!("run-{stage}-{allow}"), goal.clone(), origin);
        tokio::pin!(run);
        let card = timeout(Duration::from_secs(10), async {
            tokio::select! {
                card=reviews.recv()=>card.unwrap(),
                result=&mut run=>panic!("Finished without review: {result:?}")
            }
        })
        .await?;
        assert!(reports.0.lock().unwrap().is_empty());
        let nonce = card["nonce"].as_str().unwrap();
        if stage == "workflow" {
            let old = std::fs::read_to_string(rt.dir.join("previous-review"))?;
            assert!(rt.respond(&old, true).is_err());
        }
        rt.respond(nonce, allow)?;
        assert!(rt.respond(nonce, true).is_err());
        let result = timeout(Duration::from_secs(10), run).await?;
        if !allow {
            assert!(result.is_err());
            assert!(reports.0.lock().unwrap().is_empty());
            continue;
        }
        if stage == "save" {
            std::fs::write(rt.dir.join("previous-review"), nonce)?;
        }
        let result = result?;
        assert_eq!(result["verified"], true);
        if stage == "workflow" {
            assert_eq!(result["workflow"], "Report delivery");
        }
        let expected = if stage == "save" {
            "Send Amber"
        } else {
            "Send Indigo"
        };
        assert_eq!(*reports.0.lock().unwrap(), [expected]);
    }
    if stage == "save" {
        let saved = rt
            .run(
                "save".into(),
                "Save this workflow as Report delivery".into(),
                Origin::Local,
            )
            .await?;
        assert_eq!(saved["workflow_saved"], "Report delivery");
        std::fs::write(rt.dir.join("example"), &reports.0.lock().unwrap()[0])?;
    }
    Ok(())
}
