//! The four Phase 0 controls, exercised through the version 2 `AgentBackend` seam.

use super::*;
use moss_agent_backend::fake::FakeBackend;
use moss_agent_backend::*;
use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct ControlledBackend {
    inner: FakeBackend,
    applies_hold: bool,
    refuse_hold: bool,
    writes: AtomicUsize,
}

impl ControlledBackend {
    fn new(owner: OwnerId, applies_hold: bool, refuse_hold: bool) -> Self {
        let task = |reference: &str, space: &str| Task {
            reference: reference.into(),
            title: reference.into(),
            space: SpaceId(space.into()),
            status: Status::Ready,
            status_line: None,
            progress: None,
            needs: None,
            chat: None,
            updated_at: None,
            done_at: None,
            agent_running: false,
            summary: None,
        };
        let ov = Overview {
            machines: vec![Machine {
                id: "m".into(),
                label: "Local".into(),
                online: true,
            }],
            spaces: vec![Space {
                id: SpaceId("s".into()),
                name: "Scratch".into(),
                machine: "m".into(),
                coordinator: Some(ChatKey("p:s".into())),
                folder: Some(PathBuf::from("/tmp/scratch")),
                coordinator_running: false,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            }],
            tasks: vec![
                task("A-1", "s"),
                task("A-2", "s"),
                task("A-3", "s"),
                task("B-1", "other"),
            ],
            artifacts: vec![Artifact {
                id: "art".into(),
                title: "Proof".into(),
                space: SpaceId("s".into()),
                at: std::time::SystemTime::UNIX_EPOCH,
                by: "agent".into(),
                version: 1,
                machine: None,
            }],
        };
        let inner = FakeBackend::new(owner, ov, vec![]);
        inner.set_recipe(
            "art",
            1,
            Recipe {
                version: 1,
                blocks: vec![RecipeBlock {
                    id: None,
                    kind: BlockKind::Text { md: "ok".into() },
                }],
            },
        );
        ControlledBackend {
            inner,
            applies_hold,
            refuse_hold,
            writes: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl AgentBackend for ControlledBackend {
    async fn health(&self) -> Health {
        self.inner.health().await
    }
    async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError> {
        self.inner.overview(owner).await
    }
    async fn chat(&self, owner: &OwnerId, key: &ChatKey) -> Result<Chat, BackendError> {
        self.inner.chat(owner, key).await
    }
    async fn watch(&self, owner: &OwnerId, keys: &[ChatKey]) -> Result<(), BackendError> {
        self.inner.watch(owner, keys).await
    }
    fn changes(&self) -> tokio::sync::broadcast::Receiver<Change> {
        self.inner.changes()
    }
    async fn send(&self, owner: &OwnerId, key: &ChatKey, text: &str) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.send(owner, key, text).await
    }
    async fn accept(
        &self,
        owner: &OwnerId,
        task: &str,
        comment: Option<&str>,
    ) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.accept(owner, task, comment).await
    }
    async fn task_show(&self, owner: &OwnerId, task: &str) -> Result<TaskDetail, BackendError> {
        self.inner.task_show(owner, task).await
    }
    async fn task_add(
        &self,
        owner: &OwnerId,
        space: &SpaceId,
        new: NewTask,
    ) -> Result<String, BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.task_add(owner, space, new).await
    }
    async fn task_mutate(
        &self,
        owner: &OwnerId,
        task: &str,
        change: TaskChange,
    ) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        if matches!(change, TaskChange::Hold | TaskChange::Release) {
            if self.refuse_hold {
                return Err(BackendError::Refused(
                    "the service refused the request".into(),
                ));
            }
            if !self.applies_hold {
                return Ok(());
            }
        }
        self.inner.task_mutate(owner, task, change).await
    }
    async fn task_evidence(
        &self,
        owner: &OwnerId,
        task: &str,
    ) -> Result<TaskEvidence, BackendError> {
        self.inner.task_evidence(owner, task).await
    }
    async fn stop(&self, owner: &OwnerId, chat: &ChatKey) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.stop(owner, chat).await
    }
    async fn send_with_options(
        &self,
        owner: &OwnerId,
        chat: &ChatKey,
        text: &str,
        options: SendOptions,
    ) -> Result<SendOutcome, BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner
            .send_with_options(owner, chat, text, options)
            .await
    }
    async fn asks(&self, owner: &OwnerId) -> Result<Vec<Ask>, BackendError> {
        self.inner.asks(owner).await
    }
    async fn answer_ask(
        &self,
        owner: &OwnerId,
        ask: &str,
        answer: AskAnswer,
    ) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.answer_ask(owner, ask, answer).await
    }
    async fn set_autopilot(
        &self,
        owner: &OwnerId,
        space: &SpaceId,
        on: bool,
    ) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.set_autopilot(owner, space, on).await
    }
    async fn artifact_get(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
    ) -> Result<Recipe, BackendError> {
        self.inner.artifact_get(owner, id, version).await
    }
    async fn artifact_file(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
        name: &str,
    ) -> Result<ArtifactFile, BackendError> {
        self.inner.artifact_file(owner, id, version, name).await
    }
    async fn artifact_reply(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
        text: &str,
        block: Option<&str>,
    ) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner
            .artifact_reply(owner, id, version, text, block)
            .await
    }
    async fn task_delete(&self, owner: &OwnerId, task: &str) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.task_delete(owner, task).await
    }
    async fn artifact_delete(&self, owner: &OwnerId, id: &str) -> Result<(), BackendError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.artifact_delete(owner, id).await
    }
}

struct Fake {
    window: Window,
    kept: bool,
    owner: OwnerId,
    backend: ControlledBackend,
}

impl Fake {
    fn new() -> Self {
        let owner = OwnerId(uuid::Uuid::from_u128(1));
        Fake {
            window: Window::Closed,
            kept: true,
            owner,
            backend: ControlledBackend::new(owner, true, false),
        }
    }

    fn with_hold(applies_hold: bool, refuse_hold: bool) -> Self {
        let owner = OwnerId(uuid::Uuid::from_u128(1));
        Fake {
            window: Window::Closed,
            kept: true,
            owner,
            backend: ControlledBackend::new(owner, applies_hold, refuse_hold),
        }
    }
}

#[async_trait]
impl Svc for Fake {
    fn backend(&self) -> &dyn AgentBackend {
        &self.backend
    }
    fn owner(&self) -> OwnerId {
        self.owner
    }
    async fn health(&self) -> Result<Value, ()> {
        Ok(json!({"version": "3.0.0", "jobs": true}))
    }
    async fn kept_in(&self, _: &str, _: &Path) -> Result<bool, ()> {
        Ok(self.kept)
    }
    async fn publish_scratch_artifact(&self, _: &Path, title: &str) -> Result<String, ()> {
        let id = format!("probe-art-{}", uuid::Uuid::new_v4().simple());
        self.backend.inner.add_artifact(
            Artifact {
                id: id.clone(),
                title: title.to_string(),
                space: SpaceId("s".into()),
                at: std::time::SystemTime::UNIX_EPOCH,
                by: "probe".into(),
                version: 1,
                machine: None,
            },
            Some(Recipe {
                version: 1,
                blocks: vec![RecipeBlock {
                    id: None,
                    kind: BlockKind::Text { md: "ok".into() },
                }],
            }),
        );
        Ok(id)
    }
    async fn watch(&self, _: &str) -> Result<Box<dyn Any + Send>, ()> {
        Ok(Box::new(()))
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
        assert_eq!(fake.backend.writes.load(Ordering::SeqCst), 0);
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
    assert_eq!(fake.backend.writes.load(Ordering::SeqCst), 0);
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
    assert_eq!(fake.backend.writes.load(Ordering::SeqCst), 0);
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
    let say = |id: &str, sender: Sender, text: &str| Message {
        id: id.into(),
        sender,
        kind: MessageKind::Text,
        text: text.into(),
        at: None,
        settled: true,
    };
    let (held, done) = (
        say("3", Sender::Person, "m held"),
        say("2", Sender::Agent, "Done."),
    );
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
        &[say("1", Sender::Agent, "then I reply done"), held.clone()],
        &[],
        "m held"
    ));
    assert!(!cases::after_the_turn(
        &[done.clone(), held.clone()],
        &["2".to_string()],
        "m held"
    ));
    let mut queued = held;
    queued.settled = false;
    assert!(!cases::after_the_turn(&[done, queued], &[], "m held"));
}

#[tokio::test]
async fn a_refused_write_fails_the_case() {
    assert_eq!(
        hold_row(&Fake::new()).await["passed"],
        json!(true),
        "the honest fake passes"
    );
    let row = hold_row(&Fake::with_hold(true, true)).await;
    assert_eq!(row["error"], json!("the service refused the call"));
}

#[tokio::test]
async fn a_change_that_does_not_read_back_fails_the_case() {
    let row = hold_row(&Fake::with_hold(false, false)).await;
    assert_eq!(row["error"], json!("the hold flag did not change"));
}

#[tokio::test]
async fn a_rehearsal_never_passes() {
    let out = run(&Fake::new(), &opts(&["new-task"])).await.unwrap();
    assert_eq!(out.report["rows"][0]["passed"], json!(true));
    assert!(!out.passed);
}

#[test]
fn to_do_order_follows_overview_task_order() {
    let task = |reference: &str| Task {
        reference: reference.into(),
        title: reference.into(),
        space: SpaceId("s".into()),
        status: Status::ToDo,
        status_line: None,
        progress: None,
        needs: None,
        chat: None,
        updated_at: None,
        done_at: None,
        agent_running: false,
        summary: None,
    };
    let ov = Overview {
        tasks: vec![task("A-2"), task("A-1")],
        ..Overview::default()
    };
    assert_eq!(cases::above_in_overview(&ov, "s", "A-2", "A-1"), Ok(true));
    assert_eq!(cases::above_in_overview(&ov, "s", "A-1", "A-2"), Ok(false));
}

#[test]
fn an_unrelated_card_is_never_answered() {
    let perm = |id: &str, text: &str| Ask {
        id: id.into(),
        chat: ChatKey("p:s".into()),
        task: None,
        at: None,
        kind: AskKind::Permission,
        text: text.into(),
        questions: vec![],
        cut: false,
        window_only: false,
    };
    let other = vec![perm("1", "hc read t1")];
    assert_eq!(
        cases::find_permission_ask(&other, &ChatKey("p:s".into()), "probe-1"),
        None
    );
    let both = vec![perm("1", "hc read t1"), perm("2", "touch probe-1")];
    assert_eq!(
        cases::find_permission_ask(&both, &ChatKey("p:s".into()), "probe-1"),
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
