use std::sync::atomic::{AtomicUsize, Ordering};

use moss_agent_backend::fake::FakeBackend;
use serde_json::Value;
use uuid::Uuid;

use super::*;
use crate::agents_task_routes::tests::{
    read_json, sample_overview, HiddenFromOverviewBackend, MemoryTaskEnv,
};

/// `sample_overview` plus one task in each status the guards care about. Its ref is `T-{status}`.
fn overview() -> Overview {
    let mut overview = sample_overview();
    let base = overview.tasks[0].clone();
    for (reference, status) in [
        ("T-todo", Status::ToDo),
        ("T-queued", Status::Queued),
        ("T-hold", Status::OnHold),
        ("T-working", Status::Working),
        ("T-needs", Status::NeedsYou),
        ("T-ready", Status::Ready),
        ("T-merging", Status::Merging),
        ("T-done", Status::Done),
    ] {
        let mut task = base.clone();
        task.reference = reference.into();
        task.status = status;
        task.chat = None;
        task.agent_running = false;
        overview.tasks.push(task);
    }
    let mut running = base.clone();
    running.reference = "T-running".into();
    running.status = Status::Working;
    running.agent_running = true;
    overview.tasks.push(running);
    overview
}

struct Fixture {
    env: MemoryTaskEnv,
    owner: AccessContext,
    backend: Arc<HiddenFromOverviewBackend>,
}

impl Fixture {
    fn new() -> Self {
        let owner_id = Uuid::new_v4();
        let fake = Arc::new(FakeBackend::new(OwnerId(owner_id), overview(), vec![]));
        let backend = Arc::new(HiddenFromOverviewBackend {
            inner: fake,
            hidden_space: "archived-space".into(),
            hidden_task: "GHOST-99".into(),
            backend_calls: AtomicUsize::new(0),
        });
        Self {
            env: MemoryTaskEnv::linked(owner_id, backend.clone()),
            owner: AccessContext::new(owner_id, "phase6-owner"),
            backend,
        }
    }

    /// Writes that reached the backend.
    fn calls(&self) -> usize {
        self.backend.backend_calls.load(Ordering::SeqCst)
    }

    fn logs(&self) -> Vec<(String, Value)> {
        self.env.logs.lock().unwrap().clone()
    }

    async fn change(&self, task: &str, body: Value) -> (StatusCode, Value) {
        let body = body.to_string();
        read_json(handle_task_change(&self.env, &self.owner, task, body.as_bytes()).await).await
    }

    async fn stop(&self, key: &str) -> (StatusCode, Value) {
        read_json(handle_chat_stop(&self.env, &self.owner, key).await).await
    }

    async fn autopilot(&self, space: &str, body: Value) -> (StatusCode, Value) {
        let body = body.to_string();
        read_json(handle_autopilot(&self.env, &self.owner, space, body.as_bytes()).await).await
    }
}

fn every_change() -> Vec<Value> {
    vec![
        json!({ "kind": "hold" }),
        json!({ "kind": "release" }),
        json!({ "kind": "move", "to": "first" }),
        json!({ "kind": "comment", "text": "c" }),
        json!({ "kind": "note", "text": "n" }),
        json!({ "kind": "edit", "text": "e" }),
        json!({ "kind": "resume" }),
        json!({ "kind": "close" }),
    ]
}

#[tokio::test]
async fn another_account_gets_403_on_every_write() {
    let f = Fixture::new();
    let other = AccessContext::new(Uuid::new_v4(), "phase6-other");

    let mut bodies: Vec<String> = every_change().iter().map(Value::to_string).collect();
    // A bad body must not turn the refusal into a 400.
    bodies.push("not json".into());
    for body in &bodies {
        let reply = handle_task_change(&f.env, &other, "T-ready", body.as_bytes()).await;
        assert_eq!(reply.status(), StatusCode::FORBIDDEN, "{body}");
    }
    let reply = handle_chat_stop(&f.env, &other, "p:alpha").await;
    assert_eq!(reply.status(), StatusCode::FORBIDDEN);
    for body in [r#"{"on":true}"#, "not json"] {
        let reply = handle_autopilot(&f.env, &other, "alpha", body.as_bytes()).await;
        assert_eq!(reply.status(), StatusCode::FORBIDDEN, "{body}");
    }

    assert_eq!(f.calls(), 0);
    assert!(f.logs().is_empty());
}

#[tokio::test]
async fn targets_missing_from_the_live_overview_are_not_written() {
    let f = Fixture::new();

    for body in every_change() {
        let (st, reply) = f.change("GHOST-99", body.clone()).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{body}");
        assert_eq!(reply["error"], "Task not found");
    }
    let (st, _) = f.stop("p:not-a-chat").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = f.autopilot("archived-space", json!({ "on": true })).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    assert_eq!(f.calls(), 0);
}

#[tokio::test]
async fn stop_reaches_the_coordinators_live_chat() {
    let owner_id = Uuid::new_v4();
    let chat = moss_agent_backend::Chat {
        key: ChatKey("p:alpha".into()),
        program: None,
        messages: vec![],
        working: true,
        finished: false,
    };
    let fake = Arc::new(FakeBackend::new(OwnerId(owner_id), overview(), vec![chat]));
    let env = MemoryTaskEnv::linked(owner_id, fake.clone());
    let owner = AccessContext::new(owner_id, "phase6-owner");

    let reply = handle_chat_stop(&env, &owner, "p:alpha").await;
    assert_eq!(reply.status(), StatusCode::OK);
    assert_eq!(fake.stopped(), vec![ChatKey("p:alpha".into())]);
}

#[tokio::test]
async fn no_body_can_name_a_delete_or_add_fields() {
    let f = Fixture::new();
    for body in [
        json!({ "kind": "delete" }),
        json!({ "kind": "send-back", "text": "x" }),
        json!({ "kind": "hold", "delete": true }),
        json!({ "kind": "close", "force": true }),
        json!({ "kind": "move", "to": "sideways" }),
        json!({}),
    ] {
        let (st, _) = f.change("T-todo", body.clone()).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    }
    let (st, _) = f.autopilot("alpha", json!({ "on": true, "x": 1 })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(f.calls(), 0);
}

#[tokio::test]
async fn only_to_do_tasks_can_be_reordered() {
    let f = Fixture::new();
    let first = json!({ "kind": "move", "to": "first" });
    for task in [
        "T-queued",
        "T-hold",
        "T-working",
        "T-needs",
        "T-ready",
        "T-merging",
        "T-done",
    ] {
        let (st, reply) = f.change(task, first.clone()).await;
        assert_eq!(st, StatusCode::CONFLICT, "{task}");
        assert_eq!(reply["error"], "Only To do tasks can be reordered");
    }
    let (st, _) = f.change("T-todo", json!({ "kind": "move", "to": 0 })).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(f.calls(), 0);

    for to in [json!("first"), json!("last"), json!(2)] {
        let (st, _) = f
            .change("T-todo", json!({ "kind": "move", "to": to }))
            .await;
        assert_eq!(st, StatusCode::OK, "{to}");
    }
    assert_eq!(f.calls(), 3);
}

#[tokio::test]
async fn comment_is_for_ready_tasks_only() {
    let f = Fixture::new();
    let comment = json!({ "kind": "comment", "text": "Looks right" });
    for task in [
        "T-todo",
        "T-queued",
        "T-hold",
        "T-working",
        "T-needs",
        "T-merging",
        "T-done",
    ] {
        let (st, reply) = f.change(task, comment.clone()).await;
        assert_eq!(st, StatusCode::CONFLICT, "{task}");
        assert_eq!(reply["error"], "Only ready tasks can be commented on");
    }
    assert_eq!(f.calls(), 0);

    let (st, _) = f.change("T-ready", comment).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(f.calls(), 1);
}

#[tokio::test]
async fn resume_hold_and_close_follow_the_task_status() {
    let f = Fixture::new();
    for (task, kind) in [
        ("T-todo", "resume"),
        ("T-queued", "resume"),
        ("T-hold", "resume"),
        ("T-done", "hold"),
        ("T-done", "release"),
        ("T-done", "close"),
    ] {
        let (st, _) = f.change(task, json!({ "kind": kind })).await;
        assert_eq!(st, StatusCode::CONFLICT, "{task} {kind}");
    }
    assert_eq!(f.calls(), 0);
}

#[tokio::test]
async fn resume_is_refused_while_the_agent_runs() {
    let f = Fixture::new();
    let (st, reply) = f.change("T-running", json!({ "kind": "resume" })).await;
    assert_eq!(st, StatusCode::CONFLICT, "{reply}");
    assert_eq!(f.calls(), 0);
}

#[tokio::test]
async fn over_long_text_is_refused_whole() {
    let f = Fixture::new();
    for (kind, max) in [
        ("note", MAX_NOTE_CHARS),
        ("edit", MAX_TEXT_CHARS),
        ("comment", MAX_TEXT_CHARS),
    ] {
        let over = "a".repeat(max + 1);
        let (st, reply) = f
            .change("T-ready", json!({ "kind": kind, "text": over }))
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{kind}");
        let error = reply["error"].as_str().unwrap();
        assert!(error.contains(&format!("at most {max}")), "{error}");

        let (st, _) = f
            .change("T-ready", json!({ "kind": kind, "text": "  " }))
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "empty {kind}");
    }
    // Two UTF-16 units each, the way the service counts them.
    let emoji = "\u{1F600}".repeat(MAX_NOTE_CHARS / 2 + 1);
    let (st, _) = f
        .change("T-ready", json!({ "kind": "note", "text": emoji }))
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(f.calls(), 0);

    let at_limit = "a".repeat(MAX_NOTE_CHARS);
    let (st, _) = f
        .change("T-ready", json!({ "kind": "note", "text": at_limit }))
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(f.calls(), 1);
}

#[tokio::test]
async fn autopilot_on_another_machine_is_refused_with_a_plain_reason() {
    let f = Fixture::new();
    f.backend.inner.set_local_machine("m:elsewhere");
    let (st, reply) = f.autopilot("alpha", json!({ "on": true })).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(reply["error"], AUTOPILOT_REMOTE_REPLY);
    assert!(f.logs().is_empty());

    f.backend.inner.set_local_machine("m:local");
    let (st, reply) = f.autopilot("alpha", json!({ "on": true })).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(reply["autopilot"], true);
    assert_eq!(f.logs()[0].1, json!({ "space_id": "alpha", "on": true }));
}

#[tokio::test]
async fn an_unanswered_write_is_reported_once_and_not_repeated() {
    let f = Fixture::new();
    f.backend.inner.fail_next(BackendError::Uncertain);
    let (st, reply) = f.change("T-working", json!({ "kind": "hold" })).await;
    assert_eq!(st, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(reply["error"], UNCERTAIN_REPLY);
    assert_eq!(f.calls(), 1);
    assert!(f.logs().is_empty());
}

#[tokio::test]
async fn the_services_refusal_text_is_not_shown() {
    let f = Fixture::new();
    f.backend
        .inner
        .fail_next(BackendError::Refused("/private/path: stack trace".into()));
    let (st, reply) = f.change("T-working", json!({ "kind": "hold" })).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply["error"], "Herdr didn't put this task on hold");
}

#[tokio::test]
async fn the_activity_log_holds_ids_and_never_the_text() {
    let f = Fixture::new();
    let (st, _) = f
        .change(
            "T-working",
            json!({ "kind": "note", "text": "PRIVATE-NOTE" }),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        f.logs(),
        vec![(
            AGENTS_TASK_CHANGE.to_string(),
            json!({ "task_ref": "T-working", "kind": "note" })
        )]
    );
}
