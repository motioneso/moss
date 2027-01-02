//! Database proofs for P4 agent chat keeping and history import.
//! Run with a throwaway gate database (`JARVIS_GATE_RUN=1`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use access_context::AccessContext;
use async_trait::async_trait;
use moss_agent_backend::fake::FakeBackend;
use moss_agent_backend::{
    AgentBackend, ArtifactFile, Ask, AskAnswer, BackendError, Change, Chat, ChatKey,
    CoordinatorStatus, Health, Machine, Message, MessageKind, NewTask, Overview, OwnerId, Recipe,
    SendOptions, SendOutcome, Sender, Space, SpaceId, Status, Task, TaskChange, TaskDetail,
    TaskEvidence,
};
use moss_chat_store::agents::{self, AgentSender, ImportState, NewAgentThread, ThreadKind};
use moss_host_jobs::agents_export_file::{EXPECTED_FORMAT, EXPORT_RELATIVE_PATH};
use moss_host_jobs::agents_import::{
    enqueue_import, run_import_with, EXPORT_IMPORTED, EXPORT_NOT_READABLE,
};
use moss_host_jobs::agents_keep::{
    enqueue_keep_chat, keep_chat_for_thread, set_agents_env, AgentMessageHook, AgentsBackendPort,
    AgentsEnv,
};
use moss_host_jobs::queue_specs;
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{DataContext, Database, RuntimeRole};
use tempfile::TempDir;
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;
use vault::{VaultContext, Vaults};

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

struct RecordingHook {
    calls: Mutex<Vec<(Uuid, Uuid, String, Vec<Uuid>)>>,
}

impl RecordingHook {
    fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
        }
    }
    fn snapshot(&self) -> Vec<(Uuid, Uuid, String, Vec<Uuid>)> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl AgentMessageHook for RecordingHook {
    async fn on_messages_stored(
        &self,
        owner: Uuid,
        thread_id: Uuid,
        space_id: &str,
        inserted_message_ids: &[Uuid],
    ) {
        self.calls.lock().unwrap().push((
            owner,
            thread_id,
            space_id.to_owned(),
            inserted_message_ids.to_vec(),
        ));
    }
}

async fn setup() -> (Client, Database, Queue, Uuid) {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = c.await;
    });
    root.batch_execute("SELECT pg_advisory_lock(246249)")
        .await
        .unwrap();
    let has_queue: bool = root
        .query_one("SELECT to_regclass('moss_queue.jobs') IS NOT NULL", &[])
        .await
        .unwrap()
        .get(0);
    if !has_queue {
        root.batch_execute(moss_platform_jobs::MIGRATION)
            .await
            .unwrap();
    }
    root.batch_execute("SELECT pg_advisory_unlock(246249)")
        .await
        .unwrap();

    let owner = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,'Agent P4',true,'active')",
        &[&owner, &format!("p4-{owner}@example.test")],
    )
    .await
    .unwrap();
    let worker_db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
        .await
        .unwrap();
    let worker_queue = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
        .await
        .unwrap();
    (root, worker_db, worker_queue, owner)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn keep_chat_is_idempotent_skips_unsettled_and_redacts_secrets() {
    let (_root, db, _queue, owner) = setup().await;
    let chat_key = ChatKey("p:alpha".into());

    let access = AccessContext::new(owner, Uuid::new_v4());
    let cx = DataContext::open(&db, &access).await.unwrap();
    let thread_id = agents::ensure_thread(
        cx.db(),
        &NewAgentThread {
            chat_key: &chat_key.0,
            space_id: "alpha",
            task_ref: None,
            kind: ThreadKind::Coordinator,
            title: "Alpha coordinator",
        },
    )
    .await
    .unwrap();
    cx.commit().await.unwrap();

    let t1 = UNIX_EPOCH + Duration::from_secs(1_700_000_100);
    let t2 = UNIX_EPOCH + Duration::from_secs(1_700_000_200);

    // Round 1: m1 settled (with secret), m2 still streaming (unsettled).
    let chat_round1 = Chat {
        key: chat_key.clone(),
        program: Some("claude".into()),
        working: true,
        finished: false,
        messages: vec![
            Message {
                id: "m1".into(),
                sender: Sender::Person,
                kind: MessageKind::Text,
                text: "Check token=ghp_supersecret123456".into(),
                at: Some(t1),
                settled: true,
            },
            Message {
                id: "m2".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: "Still typing...".into(),
                at: Some(t2),
                settled: false,
            },
        ],
    };
    let backend1 = FakeBackend::new(OwnerId(owner), Overview::default(), vec![chat_round1]);
    let hook = RecordingHook::new();

    let out1 = keep_chat_for_thread(&db, &backend1, owner, thread_id, Some(&hook))
        .await
        .unwrap();
    assert_eq!(out1.inserted.len(), 1);
    assert_eq!(out1.skipped_unsettled, 1);
    assert_eq!(out1.skipped_duplicate, 0);
    assert_eq!(hook.snapshot().len(), 1);

    // Repeat round 1: m1 is deduplicated (0 new inserts), m2 still skipped.
    let out1_repeat = keep_chat_for_thread(&db, &backend1, owner, thread_id, Some(&hook))
        .await
        .unwrap();
    assert_eq!(out1_repeat.inserted.len(), 0);
    assert_eq!(out1_repeat.skipped_unsettled, 1);
    assert_eq!(out1_repeat.skipped_duplicate, 1);
    assert_eq!(hook.snapshot().len(), 1);

    // Round 2: m2 settles. Only m2 is inserted now.
    let chat_round2 = Chat {
        key: chat_key.clone(),
        program: Some("claude".into()),
        working: false,
        finished: false,
        messages: vec![
            Message {
                id: "m1".into(),
                sender: Sender::Person,
                kind: MessageKind::Text,
                text: "Check token=ghp_supersecret123456".into(),
                at: Some(t1),
                settled: true,
            },
            Message {
                id: "m2".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: "Finished reply.".into(),
                at: Some(t2),
                settled: true,
            },
        ],
    };
    let backend2 = FakeBackend::new(OwnerId(owner), Overview::default(), vec![chat_round2]);
    let out2 = keep_chat_for_thread(&db, &backend2, owner, thread_id, Some(&hook))
        .await
        .unwrap();
    assert_eq!(out2.inserted.len(), 1);
    assert_eq!(out2.skipped_unsettled, 0);
    assert_eq!(out2.skipped_duplicate, 1);
    assert_eq!(hook.snapshot().len(), 2);

    // Verify stored messages: exactly 2 messages, m1 redacted, m2 stored with coordinator sender.
    let cx = DataContext::open(&db, &AccessContext::new(owner, Uuid::new_v4()))
        .await
        .unwrap();
    let stored = agents::list_thread_messages(cx.db(), thread_id)
        .await
        .unwrap()
        .unwrap();
    cx.commit().await.unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].sender, AgentSender::Person);
    assert!(!stored[0].body.contains("ghp_supersecret123456"));
    assert_eq!(stored[1].sender, AgentSender::Coordinator);
    assert_eq!(stored[1].body, "Finished reply.");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn import_walks_overview_imports_export_and_respects_existing_notes() {
    let (_root, db, queue, owner) = setup().await;
    let space_dir = TempDir::new().unwrap();
    let vault_dir = TempDir::new().unwrap();

    // Seed an existing note in the owner's vault to verify it is never overwritten.
    {
        let vaults = Vaults::create(vault_dir.path()).unwrap();
        let vault =
            VaultContext::for_access(&vaults, &AccessContext::new(owner, Uuid::new_v4())).unwrap();
        vault.create_dir("Agents").unwrap();
        vault.create_dir("Agents/alpha").unwrap();
        vault
            .write("Agents/alpha/existing-note.md", b"Owner edit kept\n")
            .unwrap();
    }

    // Write a small valid coordinator export file in the local space folder.
    let export_path = space_dir.path().join(EXPORT_RELATIVE_PATH);
    std::fs::create_dir_all(export_path.parent().unwrap()).unwrap();
    let export_lines = [
        serde_json::json!({
            "type": "header",
            "format": EXPECTED_FORMAT,
            "version": 1,
            "space": "alpha",
            "coordinator": "coord-alpha",
            "written_at": "2026-12-18T12:00:00Z"
        })
        .to_string(),
        serde_json::json!({
            "type": "chat",
            "id": "old-coord",
            "title": "Previous coordinator session",
            "started_at": "2026-12-01T08:00:00Z"
        })
        .to_string(),
        serde_json::json!({
            "type": "chat",
            "id": "task-hist",
            "title": "Task history",
            "started_at": "2026-12-05T08:00:00Z",
            "task": "AL-1"
        })
        .to_string(),
        serde_json::json!({
            "type": "turn",
            "chat": "old-coord",
            "id": "t1",
            "at": "2026-12-01T08:01:00Z",
            "who": "you",
            "text": "Old question"
        })
        .to_string(),
        serde_json::json!({
            "type": "turn",
            "chat": "task-hist",
            "id": "t2",
            "at": "2026-12-05T08:05:00Z",
            "who": "agent",
            "text": "Task turn joined to AL-1"
        })
        .to_string(),
        serde_json::json!({
            "type": "note",
            "id": "existing-note",
            "title": "Should not overwrite",
            "written_at": "2026-12-05T09:00:00Z",
            "body": "Overwritten!"
        })
        .to_string(),
        serde_json::json!({
            "type": "note",
            "id": "new-decision",
            "title": "Architecture Decision",
            "written_at": "2026-12-05T09:30:00Z",
            "body": "Use clean seams."
        })
        .to_string(),
        serde_json::json!({ "type": "unknown_future_kind", "x": 1 }).to_string(),
    ]
    .join("\n");
    std::fs::write(&export_path, export_lines).unwrap();

    let overview = Overview {
        machines: vec![
            Machine {
                id: "local".into(),
                label: "Local".into(),
                online: true,
            },
            Machine {
                id: "remote".into(),
                label: "Remote".into(),
                online: true,
            },
        ],
        spaces: vec![
            Space {
                id: SpaceId("alpha".into()),
                name: "Alpha".into(),
                machine: "local".into(),
                coordinator: Some(ChatKey("p:alpha".into())),
                folder: Some(space_dir.path().to_path_buf()),
                coordinator_running: true,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            },
            Space {
                id: SpaceId("remote-space".into()),
                name: "Remote Space".into(),
                machine: "remote".into(),
                coordinator: Some(ChatKey("p:remote-space".into())),
                folder: None,
                coordinator_running: false,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            },
        ],
        tasks: vec![Task {
            reference: "AL-1".into(),
            title: "First task".into(),
            space: SpaceId("alpha".into()),
            status: Status::Done,
            agent_running: false,
            status_line: None,
            progress: Some(100),
            needs: None,
            chat: Some(ChatKey("t:AL-1".into())),
            updated_at: None,
            done_at: None,
            summary: None,
        }],
        artifacts: vec![],
    };

    let backend = Arc::new(FakeBackend::new(OwnerId(owner), overview, vec![]));

    let cx = DataContext::open(&db, &AccessContext::new(owner, Uuid::new_v4()))
        .await
        .unwrap();
    let run = agents::create_import_run(cx.db(), true).await.unwrap();
    cx.commit().await.unwrap();

    let counts = run_import_with(
        &db,
        Some(&queue),
        backend.as_ref(),
        Some(vault_dir.path()),
        None,
        owner,
        run.id,
    )
    .await
    .unwrap();

    assert_eq!(counts.spaces_seen, 2);
    assert_eq!(counts.chats_queued, 3); // p:alpha, t:AL-1, p:remote-space
    assert_eq!(counts.export_chats, 2);
    assert_eq!(counts.export_turns_imported, 2);
    assert_eq!(counts.export_turns_existing, 0);
    assert_eq!(counts.notes_imported, 1);
    assert_eq!(counts.notes_skipped_existing, 1);
    assert_eq!(counts.skipped_unknown_type, 1);
    assert_eq!(counts.spaces["alpha"].export_status, EXPORT_IMPORTED);
    assert_eq!(
        counts.spaces["remote-space"].export_status,
        EXPORT_NOT_READABLE
    );

    // Run state transitioned to done.
    let cx = DataContext::open(&db, &AccessContext::new(owner, Uuid::new_v4()))
        .await
        .unwrap();
    let finished = agents::get_import_run(cx.db(), run.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(finished.state, ImportState::Done);
    assert!(finished.finished_at.is_some());

    // Task-linked export chat joined AL-1's task thread with unmarked origin.
    let task_thread = agents::find_task_thread(cx.db(), "alpha", "AL-1")
        .await
        .unwrap()
        .unwrap();
    let task_msgs = agents::list_thread_messages(cx.db(), task_thread.thread_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task_msgs.len(), 1);
    assert_eq!(task_msgs[0].sender, AgentSender::Unmarked);
    assert_eq!(task_msgs[0].body, "Task turn joined to AL-1");
    assert!(agents::has_imported_note(cx.db(), "alpha", "new-decision")
        .await
        .unwrap());
    cx.commit().await.unwrap();

    // Existing note untouched; new note written.
    let vaults = Vaults::create(vault_dir.path()).unwrap();
    let vault =
        VaultContext::for_access(&vaults, &AccessContext::new(owner, Uuid::new_v4())).unwrap();
    assert_eq!(
        vault
            .read_to_string("Agents/alpha/existing-note.md")
            .unwrap(),
        "Owner edit kept\n"
    );
    assert!(vault
        .read_to_string("Agents/alpha/new-decision.md")
        .unwrap()
        .contains("Use clean seams."));
}

struct StaticBackendPort(Arc<dyn AgentBackend>);

#[async_trait]
impl AgentsBackendPort for StaticBackendPort {
    async fn backend(&self) -> Option<Arc<dyn AgentBackend>> {
        Some(self.0.clone())
    }
}

struct SlowChatBackend {
    owner: OwnerId,
    overview: Overview,
    chat_delay: Duration,
    fail_overview: bool,
}

#[async_trait]
impl AgentBackend for SlowChatBackend {
    async fn health(&self) -> Health {
        Health::Up {
            version: "3.1.0".into(),
        }
    }

    async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError> {
        if *owner != self.owner {
            return Err(BackendError::WrongOwner);
        }
        if self.fail_overview {
            return Err(BackendError::Down);
        }
        Ok(self.overview.clone())
    }

    async fn chat(&self, owner: &OwnerId, _key: &ChatKey) -> Result<Chat, BackendError> {
        if *owner != self.owner {
            return Err(BackendError::WrongOwner);
        }
        tokio::time::sleep(self.chat_delay).await;
        Err(BackendError::Down)
    }

    async fn watch(&self, _owner: &OwnerId, _keys: &[ChatKey]) -> Result<(), BackendError> {
        Ok(())
    }

    fn changes(&self) -> tokio::sync::broadcast::Receiver<Change> {
        tokio::sync::broadcast::channel(16).1
    }

    async fn send(
        &self,
        _owner: &OwnerId,
        _key: &ChatKey,
        _text: &str,
    ) -> Result<(), BackendError> {
        Ok(())
    }

    async fn accept(
        &self,
        _owner: &OwnerId,
        _task: &str,
        _comment: Option<&str>,
    ) -> Result<(), BackendError> {
        Ok(())
    }

    // The import path calls none of the methods below.

    async fn task_show(&self, _: &OwnerId, _: &str) -> Result<TaskDetail, BackendError> {
        Err(BackendError::NotFound)
    }

    async fn task_add(&self, _: &OwnerId, _: &SpaceId, _: NewTask) -> Result<String, BackendError> {
        Err(BackendError::NotFound)
    }

    async fn task_mutate(&self, _: &OwnerId, _: &str, _: TaskChange) -> Result<(), BackendError> {
        Err(BackendError::NotFound)
    }

    async fn task_evidence(&self, _: &OwnerId, _: &str) -> Result<TaskEvidence, BackendError> {
        Err(BackendError::NotFound)
    }

    async fn stop(&self, _: &OwnerId, _: &ChatKey) -> Result<(), BackendError> {
        Err(BackendError::NotFound)
    }

    async fn send_with_options(
        &self,
        _: &OwnerId,
        _: &ChatKey,
        _: &str,
        _: SendOptions,
    ) -> Result<SendOutcome, BackendError> {
        Err(BackendError::NotFound)
    }

    async fn asks(&self, _: &OwnerId) -> Result<Vec<Ask>, BackendError> {
        Err(BackendError::NotFound)
    }

    async fn answer_ask(&self, _: &OwnerId, _: &str, _: AskAnswer) -> Result<(), BackendError> {
        Err(BackendError::NotFound)
    }

    async fn set_autopilot(&self, _: &OwnerId, _: &SpaceId, _: bool) -> Result<(), BackendError> {
        Err(BackendError::NotFound)
    }

    async fn artifact_get(&self, _: &OwnerId, _: &str, _: u32) -> Result<Recipe, BackendError> {
        Err(BackendError::NotFound)
    }

    async fn artifact_file(
        &self,
        _: &OwnerId,
        _: &str,
        _: u32,
        _: &str,
    ) -> Result<ArtifactFile, BackendError> {
        Err(BackendError::NotFound)
    }

    async fn artifact_reply(
        &self,
        _: &OwnerId,
        _: &str,
        _: u32,
        _: &str,
        _: Option<&str>,
    ) -> Result<(), BackendError> {
        Err(BackendError::NotFound)
    }

    async fn task_delete(&self, _: &OwnerId, _: &str) -> Result<(), BackendError> {
        Err(BackendError::NotFound)
    }

    async fn artifact_delete(&self, _: &OwnerId, _: &str) -> Result<(), BackendError> {
        Err(BackendError::NotFound)
    }
}

/// Regression test for JS-801: when slow/retrying `agents.keep-chat` jobs back up the
/// background queue, `agents.import` must still start promptly, advance counts from zero,
/// and reach `done` instead of hanging at `running` with all zeros.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn import_advances_and_completes_under_keep_chat_backlog() {
    let (_root, db, _worker_queue, owner) = setup().await;
    let overview = Overview {
        machines: vec![Machine {
            id: "local".into(),
            label: "Local".into(),
            online: true,
        }],
        spaces: vec![
            Space {
                id: SpaceId("alpha".into()),
                name: "Alpha".into(),
                machine: "local".into(),
                coordinator: Some(ChatKey("p:alpha".into())),
                folder: None,
                coordinator_running: true,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            },
            Space {
                id: SpaceId("beta".into()),
                name: "Beta".into(),
                machine: "local".into(),
                coordinator: Some(ChatKey("p:beta".into())),
                folder: None,
                coordinator_running: true,
                autopilot: false,
                status: CoordinatorStatus::Idle,
            },
        ],
        tasks: vec![Task {
            reference: "AL-1".into(),
            title: "First task".into(),
            space: SpaceId("alpha".into()),
            status: Status::Working,
            agent_running: false,
            status_line: None,
            progress: Some(50),
            needs: None,
            chat: Some(ChatKey("AL-1/worker".into())),
            updated_at: None,
            done_at: None,
            summary: None,
        }],
        artifacts: vec![],
    };

    let backend: Arc<dyn AgentBackend> = Arc::new(SlowChatBackend {
        owner: OwnerId(owner),
        overview,
        chat_delay: Duration::from_millis(1500),
        fail_overview: false,
    });
    set_agents_env(AgentsEnv {
        backend: Arc::new(StaticBackendPort(backend)),
        vaults_dir: None,
        on_stored: None,
    });

    let stop = Arc::new(AtomicBool::new(false));
    let producer = moss_host_jobs::start(
        &env("JS48_APP_URL"),
        &env("JS48_WORKER_URL"),
        stop.clone(),
        None,
        None,
        None,
        None,
        Default::default(),
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap();

    // Seed a thread and enqueue a backlog of slow `agents.keep-chat` jobs ahead of import.
    let cx = DataContext::open(&db, &AccessContext::new(owner, Uuid::new_v4()))
        .await
        .unwrap();
    let tid = agents::ensure_thread(
        cx.db(),
        &NewAgentThread {
            chat_key: "p:alpha",
            space_id: "alpha",
            task_ref: None,
            kind: ThreadKind::Coordinator,
            title: "Alpha coordinator",
        },
    )
    .await
    .unwrap();
    cx.commit().await.unwrap();

    for _ in 0..10 {
        enqueue_keep_chat(&producer, owner, tid).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(100)).await;

    let cx = DataContext::open(&db, &AccessContext::new(owner, Uuid::new_v4()))
        .await
        .unwrap();
    let run = agents::create_import_run(cx.db(), false).await.unwrap();
    cx.commit().await.unwrap();
    enqueue_import(&producer, owner, run.id).await.unwrap();

    let deadline = Instant::now() + Duration::from_secs(4);
    let mut latest = None;
    while Instant::now() < deadline {
        let cx = DataContext::open(&db, &AccessContext::new(owner, Uuid::new_v4()))
            .await
            .unwrap();
        let current = agents::get_import_run(cx.db(), run.id)
            .await
            .unwrap()
            .unwrap();
        cx.commit().await.unwrap();
        let done = current.state == ImportState::Done;
        latest = Some(current);
        if done {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    stop.store(true, Ordering::Relaxed);

    let final_run = latest.unwrap();
    assert_eq!(
        final_run.state,
        ImportState::Done,
        "agents.import stayed {:?} with counts {} under keep-chat backlog",
        final_run.state,
        final_run.counts
    );
    assert_eq!(final_run.counts["spaces_seen"].as_u64(), Some(2));
    assert_eq!(final_run.counts["chats_queued"].as_u64(), Some(3));
}

/// Regression test for JS-801: when an import fails (e.g., backend unreachable), the run
/// transitions to `failed` with a visible plain-language `counts.error` reason.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn import_failure_records_visible_error_reason() {
    let (_root, db, _worker_queue, owner) = setup().await;
    let backend = SlowChatBackend {
        owner: OwnerId(owner),
        overview: Overview {
            machines: vec![],
            spaces: vec![],
            tasks: vec![],
            artifacts: vec![],
        },
        chat_delay: Duration::from_millis(10),
        fail_overview: true,
    };

    let cx = DataContext::open(&db, &AccessContext::new(owner, Uuid::new_v4()))
        .await
        .unwrap();
    let run = agents::create_import_run(cx.db(), false).await.unwrap();
    cx.commit().await.unwrap();

    let _ = run_import_with(&db, None, &backend, None, None, owner, run.id)
        .await
        .unwrap();

    let cx = DataContext::open(&db, &AccessContext::new(owner, Uuid::new_v4()))
        .await
        .unwrap();
    let finished = agents::get_import_run(cx.db(), run.id)
        .await
        .unwrap()
        .unwrap();
    cx.commit().await.unwrap();

    assert_eq!(finished.state, ImportState::Failed);
    let reason = finished.counts["error"].as_str().unwrap_or("");
    assert!(
        !reason.is_empty(),
        "failed import run must include a visible error reason, got counts={}",
        finished.counts
    );
}
