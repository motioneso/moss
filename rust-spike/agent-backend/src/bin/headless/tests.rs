//! The four controls, against a fake service.

use super::*;
use std::any::Any;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

struct Fake {
    window: Window,
    /// Whether a hold really happens, and what the service claims about it.
    applies: bool,
    reply_ok: bool,
    kept: bool,
    held: Mutex<bool>,
    title: Mutex<String>,
    writes: AtomicUsize,
}

impl Fake {
    fn new() -> Self {
        Fake {
            window: Window::Closed,
            applies: true,
            reply_ok: true,
            kept: true,
            held: Mutex::new(false),
            title: Mutex::new(String::new()),
            writes: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl Svc for Fake {
    async fn action(&self, body: Value) -> Result<Value, ()> {
        match body["type"].as_str().unwrap_or("") {
            "task-show" => Ok(
                json!({"title": *self.title.lock().unwrap(), "prompt": "sleep 90", "held": *self.held.lock().unwrap(), "notes": []}),
            ),
            kind => {
                self.writes.fetch_add(1, Ordering::SeqCst);
                match kind {
                    "task-add" => {
                        *self.title.lock().unwrap() = body["title"].as_str().unwrap().into()
                    }
                    "task-hold" => {
                        if self.applies {
                            *self.held.lock().unwrap() = body["on"] == json!(true);
                        }
                        return Ok(json!({"ok": self.reply_ok}));
                    }
                    _ => {}
                }
                Ok(json!({"ok": true}))
            }
        }
    }

    async fn health(&self) -> Result<Value, ()> {
        Ok(json!({"version": "3.0.0", "jobs": true}))
    }

    async fn snapshot(&self) -> Result<Value, ()> {
        let task = |id: &str, place: &str| json!({"id": id, "place": place, "status": "ready"});
        let mut tasks = vec![
            task("A-1", "s"),
            task("A-2", "s"),
            task("A-3", "s"),
            task("B-1", "other"),
        ];
        let title = self.title.lock().unwrap().clone();
        if !title.is_empty() {
            tasks.push(json!({"id": "A-4", "place": "s", "name": title, "status": "todo"}));
        }
        Ok(
            json!({"machines": [{"here": true, "machine": "m"}], "places": [{"id": "s", "machine": "m"}],
            "tasks": tasks, "artifacts": [{"id": "art", "place": "s", "kind": "recipe", "v": 1}]}),
        )
    }

    async fn chat(&self, _: &str) -> Result<Value, ()> {
        Err(())
    }

    async fn kept_in(&self, _: &str, _: &str) -> Result<bool, ()> {
        Ok(self.kept)
    }

    async fn watch(&self, _: &str) -> Result<Box<dyn Any + Send>, ()> {
        Ok(Box::new(()))
    }

    async fn get(&self, _: &str) -> Result<(u16, Vec<u8>), ()> {
        Err(())
    }

    async fn window(&self) -> Window {
        self.window
    }
}

fn opts(only: &[&str]) -> Opts {
    Opts {
        space: "s".into(),
        accept_task: "A-1".into(),
        reject_task: "A-2".into(),
        resume_task: "A-3".into(),
        artifact: "art".into(),
        linked_windows_closed: false,
        rehearsal: !only.is_empty(),
        only: only.iter().map(|s| s.to_string()).collect(),
        worker_model: None,
        unit: Duration::from_millis(1),
    }
}

async fn hold_row(fake: &Fake) -> Value {
    let out = run(fake, &opts(&["new-task", "hold-release"]))
        .await
        .unwrap();
    out.report["rows"][1].clone()
}

#[tokio::test]
async fn an_open_window_refuses_before_any_case() {
    for window in [Window::Open, Window::Unknown] {
        let fake = Fake {
            window,
            ..Fake::new()
        };
        assert!(run(&fake, &opts(&[])).await.is_err());
        assert_eq!(fake.writes.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn a_task_from_another_space_refuses_and_changes_nothing() {
    let fake = Fake::new();
    let o = Opts {
        reject_task: "B-1".into(),
        ..opts(&[])
    };
    assert_eq!(
        run(&fake, &o).await.err(),
        Some("a named task is outside the space")
    );
    assert_eq!(fake.writes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_artifact_from_an_outside_agent_refuses_and_changes_nothing() {
    let fake = Fake {
        kept: false,
        ..Fake::new()
    };
    assert_eq!(
        run(&fake, &opts(&[])).await.err(),
        Some("the artifact was not published by a scratch task's agent")
    );
    assert_eq!(fake.writes.load(Ordering::SeqCst), 0);
}

#[test]
fn only_a_listed_tasks_agent_counts_as_the_publisher() {
    let tasks = json!({"tasks": [{"agents": [{"address": "t1"}]}]});
    assert!(live::published_by(&json!({"publisher": "t1"}), &tasks));
    assert!(!live::published_by(&json!({"publisher": "t2"}), &tasks));
    assert!(!live::published_by(&json!({}), &tasks));
}

#[test]
fn a_held_message_counts_only_below_the_end_of_the_turn() {
    let say = |id: u64, who: &str, words: &str| json!({"id": id, "who": who, "text": words});
    let (held, done) = (say(3, "you", "m held"), say(2, "agent", "Done."));
    assert!(cases::after_the_turn(
        &[done.clone(), held.clone()],
        &[],
        "m held"
    ));
    assert!(!cases::after_the_turn(
        &[held.clone(), done.clone()],
        &[],
        "m held"
    ));
    assert!(!cases::after_the_turn(
        &[say(1, "agent", "then I reply done"), held.clone()],
        &[],
        "m held"
    ));
    assert!(!cases::after_the_turn(&[done, held], &[json!(2)], "m held"));
}

#[tokio::test]
async fn an_ok_false_reply_fails_the_case() {
    assert_eq!(
        hold_row(&Fake::new()).await["passed"],
        json!(true),
        "the honest fake passes"
    );
    let row = hold_row(&Fake {
        reply_ok: false,
        ..Fake::new()
    })
    .await;
    assert_eq!(row["error"], json!("the service answered ok: false"));
}

#[tokio::test]
async fn a_change_that_does_not_read_back_fails_the_case() {
    let row = hold_row(&Fake {
        applies: false,
        ..Fake::new()
    })
    .await;
    assert_eq!(row["error"], json!("the hold flag did not change"));
}

#[tokio::test]
async fn a_rehearsal_never_passes() {
    let out = run(&Fake::new(), &opts(&["new-task"])).await.unwrap();
    assert_eq!(out.report["rows"][0]["passed"], json!(true));
    assert!(!out.passed);
}

#[test]
fn to_do_order_follows_the_place_number_not_the_list() {
    let task = |id: &str, at: u64| json!({"id": id, "slot": {"at": at, "of": 2}});
    let moved = json!({"tasks": [task("A-1", 2), task("A-2", 1)]});
    assert_eq!(cases::above(&moved, "A-2", "A-1"), Ok(true));
    assert_eq!(cases::above(&moved, "A-1", "A-2"), Ok(false));
}

#[test]
fn an_unrelated_card_is_never_answered() {
    let need = |id: &str, words: &str| json!({"id": id, "chat": "p:s", "question": {"plan": words, "choices": [{"label": "Allow"}, {"label": "Deny"}]}});
    let other = json!({"needs": [need("1", "hc read t1")]});
    assert_eq!(
        cases::card_in(&other, "p:s", &["Allow", "Deny"], "probe-1"),
        None
    );
    let both = json!({"needs": [need("1", "hc read t1"), need("2", "touch probe-1")]});
    assert_eq!(
        cases::card_in(&both, "p:s", &["Allow", "Deny"], "probe-1").map(|c| c.0),
        Some("2".into())
    );
}

#[test]
fn the_essential_cases_are_never_dropped() {
    for case in ESSENTIAL {
        assert!(CASES.iter().any(|(c, _)| c == case));
        assert!(!DROPPED.contains(case));
    }
}
