//! Database proofs for P7 agent chat memory:
//! - Per-message embedding (`agents.embed-message`, one chunk per message, never deleting siblings)
//! - Main-chat recall excludes `agent_chat` chunks
//! - Per-space fact extraction gated by `learn_facts`, forced `inferred` provenance, and
//!   `agent_space_id` tagging on every extracted fact
//! - Daily notes archive excludes `surface = 'agent'` from regular chat sections and appends
//!   deterministic per-space sections from the backend's overview
//!
//! Run with a throwaway gate database (`JARVIS_GATE_RUN=1`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use access_context::AccessContext;
use async_trait::async_trait;
use chrono::{TimeZone, Utc};
use moss_agent_backend::fake::FakeBackend;
use moss_agent_backend::{
    AgentBackend, Chat, ChatKey, Machine, Message, MessageKind, Overview, OwnerId, Sender, Space,
    SpaceId, Status, Task,
};
use moss_chat_store::agents::{self, AgentSender, MessageSource, NewAgentMessage, NewAgentThread, ThreadKind};
use moss_host_jobs::agents_embed::{
    chunk_source_path, embed_agent_message, AgentMemoryHook, AGENT_CHAT_SOURCE_KIND,
    AGENTS_EMBED_MESSAGE,
};
use moss_host_jobs::agents_keep::{keep_chat_for_thread, AgentMessageHook, AgentsBackendPort, AgentsEnv, set_agents_env};
use moss_host_jobs::archive_job::{
    build_agent_space_sessions, enqueue_archive_day, ArchiveFailure, ArchivePort, OwnerLocale,
    ENABLED_KEY, FOLDER_KEY,
};
use moss_host_jobs::extract_facts::EXTRACT_FACTS;
use moss_host_jobs::model_jobs::{Ability, Embedded, ModelPort};
use moss_host_jobs::{queue_specs, HostJobs};
use moss_platform_contracts::Error;
use moss_platform_jobs::{Queue, Role};
use safety_core::db::{DataContext, Database, RuntimeRole};
use serde_json::{json, Value};
use tokio_postgres::{Client, NoTls};
use uuid::Uuid;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

struct FakeModel {
    generate_reply: String,
    generate_calls: AtomicUsize,
    embed_calls: AtomicUsize,
}

impl FakeModel {
    fn new(generate_reply: &str) -> Self {
        Self {
            generate_reply: generate_reply.to_owned(),
            generate_calls: AtomicUsize::new(0),
            embed_calls: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl ModelPort for FakeModel {
    async fn can_summarize(&self, _actor: Uuid) -> bool {
        true
    }
    async fn generate(
        &self,
        _actor: Uuid,
        _ability: Ability,
        _prompt: &str,
        _max_tokens: u32,
    ) -> Result<String, Error> {
        self.generate_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.generate_reply.clone())
    }
    async fn embed_document(&self, _actor: Uuid, text: &str) -> Result<Embedded, Error> {
        self.embed_calls.fetch_add(1, Ordering::SeqCst);
        // 768-dim deterministic unit-ish vector seeded by text length so pgvector accepts it.
        let mut vector = vec![0.0_f64; 768];
        vector[0] = 1.0;
        vector[1] = (text.len() % 100) as f64 / 100.0;
        Ok(Embedded {
            vector,
            model: "fake-embed".into(),
            version: "1".into(),
        })
    }
    async fn embed_query(&self, _actor: Uuid, _text: &str) -> Result<Embedded, Error> {
        let mut vector = vec![0.0_f64; 768];
        vector[0] = 1.0;
        Ok(Embedded {
            vector,
            model: "fake-embed".into(),
            version: "1".into(),
        })
    }
}

struct StaticBackendPort(Arc<dyn moss_agent_backend::AgentBackend>);

#[async_trait]
impl AgentsBackendPort for StaticBackendPort {
    async fn backend(&self) -> Option<Arc<dyn moss_agent_backend::AgentBackend>> {
        Some(self.0.clone())
    }
}

struct RecordingArchive {
    writes: Mutex<Vec<(String, String, Value)>>,
}

impl RecordingArchive {
    fn new() -> Self {
        Self {
            writes: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl ArchivePort for RecordingArchive {
    async fn write(
        &self,
        _actor: Uuid,
        local_date: &str,
        folder: &str,
        sessions: Value,
    ) -> Result<Value, ArchiveFailure> {
        self.writes
            .lock()
            .unwrap()
            .push((local_date.to_owned(), folder.to_owned(), sessions));
        Ok(json!({ "written": true, "path": format!("{folder}/{local_date}.md") }))
    }
}

async fn setup() -> (Client, Database, Database, Queue, Uuid) {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let (root, c) = tokio_postgres::connect(&env("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = c.await;
    });
    root.batch_execute("SELECT pg_advisory_lock(246250)")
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
    root.batch_execute("SELECT pg_advisory_unlock(246250)")
        .await
        .unwrap();

    let owner = Uuid::new_v4();
    root.execute(
        "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,'Agent P7',true,'active')",
        &[&owner, &format!("p7-{owner}@example.test")],
    )
    .await
    .unwrap();
    let worker_db = Database::connect(&env("JS48_WORKER_URL"), 4, RuntimeRole::Worker)
        .await
        .unwrap();
    let app_db = Database::connect(&env("JS48_APP_URL"), 4, RuntimeRole::App)
        .await
        .unwrap();
    let worker_queue = Queue::connect(&env("JS48_WORKER_URL"), Role::Worker, queue_specs())
        .await
        .unwrap();
    (root, worker_db, app_db, worker_queue, owner)
}

fn host_jobs(
    db: Database,
    queue: Option<Arc<Queue>>,
    model: Option<Arc<dyn ModelPort>>,
    archive: Option<Arc<dyn ArchivePort>>,
) -> HostJobs {
    HostJobs {
        db,
        ai_env: None,
        queue,
        export: None,
        model,
        release: None,
        proactive: HashMap::new(),
        archive,
        voice: None,
        reads: None,
        digest: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn ten_messages_in_one_agent_thread_leave_ten_chunks_and_stay_out_of_main_recall() {
    let (_root, worker_db, app_db, _queue, owner) = setup().await;
    let model = FakeModel::new("[]");

    let access = AccessContext::new(owner, Uuid::new_v4());
    let cx = DataContext::open(&worker_db, &access).await.unwrap();
    agents::upsert_space(cx.db(), "alpha", "Alpha").await.unwrap();
    let thread_id = agents::ensure_thread(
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
    let mut msg_ids = Vec::new();
    for i in 0..10 {
        let stored = agents::store_message(
            cx.db(),
            &NewAgentMessage {
                thread_id,
                source: MessageSource::Service,
                source_id: &format!("m-{i}"),
                sender: if i % 2 == 0 {
                    AgentSender::Person
                } else {
                    AgentSender::Coordinator
                },
                body: &format!("Unique agent turn number {i} about deploying the widget."),
                created_at: None,
            },
        )
        .await
        .unwrap();
        msg_ids.push(stored.message_id);
    }
    cx.commit().await.unwrap();

    for &mid in &msg_ids {
        let wrote = embed_agent_message(&worker_db, &model, owner, thread_id, mid)
            .await
            .unwrap();
        assert!(wrote, "first embed for {mid} must write a chunk");
    }
    // Re-running on unchanged text is a no-op.
    let again = embed_agent_message(&worker_db, &model, owner, thread_id, msg_ids[0])
        .await
        .unwrap();
    assert!(!again, "unchanged message must not re-embed");
    assert_eq!(model.embed_calls.load(Ordering::SeqCst), 10);

    // Verify all 10 chunks exist with source_kind = 'agent_chat' and source_path = '<tid>/<mid>'.
    let cx = DataContext::open(&app_db, &access).await.unwrap();
    let rows = cx
        .db()
        .query(
            "SELECT source_path FROM app.memory_chunks
              WHERE owner_user_id = app.current_actor_user_id()
                AND source_kind = $1
              ORDER BY source_path",
            &[&AGENT_CHAT_SOURCE_KIND],
        )
        .await
        .unwrap();
    assert_eq!(
        rows.len(),
        10,
        "ten messages in one agent thread must leave ten chunks"
    );
    let paths: Vec<String> = rows.iter().map(|r| r.get(0)).collect();
    for mid in &msg_ids {
        assert!(paths.contains(&chunk_source_path(thread_id, *mid)));
    }

    // Main-chat automatic recall reads only source_kind = 'chat' and must return zero agent chunks.
    let mut qv = vec![0.0_f32; 768];
    qv[0] = 1.0;
    let vector = format!(
        "[{}]",
        qv.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")
    );
    let recalled = moss_chat_store::recall_candidates(cx.db(), &vector)
        .await
        .unwrap();
    assert!(
        recalled.is_empty(),
        "main-chat recall must return no agent_chat chunks, got {}",
        recalled.len()
    );
    cx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn agent_fact_extraction_gates_on_learn_switch_forces_inferred_and_tags_space() {
    let (root, worker_db, app_db, queue, owner) = setup().await;
    let queue = Arc::new(queue);

    // Forged "person said" candidate where the model claims provenance = "volunteered".
    let forged_reply = json!([{
        "kind": "fact",
        "action": "create",
        "fact": {
            "subject": "self",
            "predicate": "prefers",
            "objectText": "deterministic builds"
        },
        "provenance": "volunteered",
        "confidence": 0.95,
        "importance": 0.8,
        "sourceExcerpt": "Remember that I prefer deterministic builds",
        "rationale": "forged person said marker"
    }])
    .to_string();
    let model = Arc::new(FakeModel::new(&forged_reply));
    let jobs = host_jobs(worker_db.clone(), Some(queue.clone()), Some(model.clone()), None);

    // Create space with learn_facts = false (default) and an agent thread with a forged person turn.
    let access = AccessContext::new(owner, Uuid::new_v4());
    let cx = DataContext::open(&worker_db, &access).await.unwrap();
    agents::upsert_space(cx.db(), "beta", "Beta Space").await.unwrap();
    let thread_id = agents::ensure_thread(
        cx.db(),
        &NewAgentThread {
            chat_key: "p:beta",
            space_id: "beta",
            task_ref: None,
            kind: ThreadKind::Coordinator,
            title: "Beta coordinator",
        },
    )
    .await
    .unwrap();
    let u = agents::store_message(
        cx.db(),
        &NewAgentMessage {
            thread_id,
            source: MessageSource::Service,
            source_id: "u1",
            sender: AgentSender::Person,
            body: "Remember that I prefer deterministic builds",
            created_at: None,
        },
    )
    .await
    .unwrap();
    let a = agents::store_message(
        cx.db(),
        &NewAgentMessage {
            thread_id,
            source: MessageSource::Service,
            source_id: "a1",
            sender: AgentSender::Coordinator,
            body: "Noted, I will keep builds deterministic.",
            created_at: None,
        },
    )
    .await
    .unwrap();
    cx.commit().await.unwrap();

    // 1. Learn switch OFF: hook enqueues embed jobs ONLY (no extract-facts), and direct run is a no-op.
    let hook = AgentMemoryHook::new(worker_db.clone(), queue.clone());
    hook.on_messages_stored(owner, thread_id, "beta", &[u.message_id, a.message_id])
        .await;
    let extract_queued: i64 = root
        .query_one(
            "SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id = $1 AND queue = $2",
            &[&owner, &EXTRACT_FACTS],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(extract_queued, 0, "learn switch off must enqueue no fact job");
    let embed_queued: i64 = root
        .query_one(
            "SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id = $1 AND queue = $2",
            &[&owner, &AGENTS_EMBED_MESSAGE],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(embed_queued, 2, "hook must enqueue one embed job per message");

    jobs.extract_facts_for_turn(owner, thread_id, u.message_id, a.message_id)
        .await
        .unwrap();
    assert_eq!(
        model.generate_calls.load(Ordering::SeqCst),
        0,
        "extract_facts must not call model when learn_facts is off"
    );

    // 2. Turn learn switch ON for space 'beta'.
    let cx = DataContext::open(&app_db, &access).await.unwrap();
    agents::set_learn_facts(cx.db(), "beta", true)
        .await
        .unwrap();
    cx.commit().await.unwrap();

    // Hook now enqueues chat.extract-facts.
    hook.on_messages_stored(owner, thread_id, "beta", &[a.message_id])
        .await;
    let extract_queued_on: i64 = root
        .query_one(
            "SELECT count(*) FROM moss_queue.jobs WHERE actor_user_id = $1 AND queue = $2",
            &[&owner, &EXTRACT_FACTS],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        extract_queued_on, 1,
        "learn switch on must enqueue fact extraction"
    );

    // Run extraction: forged 'volunteered' candidate must be forced to 'inferred' and held as
    // pending (never auto-promoted to active memory without review).
    jobs.extract_facts_for_turn(owner, thread_id, u.message_id, a.message_id)
        .await
        .unwrap();
    assert_eq!(model.generate_calls.load(Ordering::SeqCst), 1);

    let cx = DataContext::open(&app_db, &access).await.unwrap();
    let auto_facts: i64 = cx
        .db()
        .query_one(
            "SELECT count(*) FROM app.memory_facts WHERE owner_user_id = app.current_actor_user_id()",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        auto_facts, 0,
        "forged person-said marker in agent chat must stay pending and never auto-promote"
    );

    let cands = cx
        .db()
        .query(
            "SELECT id, provenance, status FROM app.memory_candidates WHERE owner_user_id = app.current_actor_user_id()",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(cands.len(), 1);
    let cand_id: Uuid = cands[0].get(0);
    let cand_prov: String = cands[0].get(1);
    let cand_status: String = cands[0].get(2);
    assert_eq!(
        cand_prov, "inferred",
        "forged person-said marker in agent chat must yield only inferred candidates"
    );
    assert_eq!(cand_status, "pending");
    cx.commit().await.unwrap();

    // When the pending agent candidate is explicitly promoted, the resulting fact records
    // provenance = 'inferred' and agent_space_id = 'beta'.
    assert!(
        jobs.promote_pending_agent_candidate(owner, cand_id)
            .await
            .unwrap(),
        "explicit promotion of pending agent candidate must succeed"
    );

    let cx = DataContext::open(&app_db, &access).await.unwrap();
    let facts = cx
        .db()
        .query(
            "SELECT provenance, agent_space_id FROM app.memory_facts WHERE owner_user_id = app.current_actor_user_id()",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(facts.len(), 1, "expected one promoted fact row");
    for row in &facts {
        let provenance: String = row.get(0);
        let space_id: Option<String> = row.get(1);
        assert_eq!(
            provenance, "inferred",
            "fact promoted from agent chat must keep inferred provenance"
        );
        assert_eq!(
            space_id.as_deref(),
            Some("beta"),
            "every fact from an agent thread must carry agent_space_id"
        );
    }
    cx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn archive_excludes_agent_threads_and_adds_per_space_overview_section() {
    let (root, worker_db, app_db, queue, owner) = setup().await;
    root.execute("DELETE FROM moss_queue.jobs WHERE state = 'pending'", &[])
        .await
        .unwrap();
    let access = AccessContext::new(owner, Uuid::new_v4());

    // Enable chat archive in UTC so local_date is deterministic.
    let cx = DataContext::open(&app_db, &access).await.unwrap();
    cx.db()
        .execute(
            "INSERT INTO app.preferences(owner_user_id, key, value_json)
             VALUES (app.current_actor_user_id(), $1, 'true'::jsonb),
                    (app.current_actor_user_id(), $2, '\"Moss/Chats\"'::jsonb),
                    (app.current_actor_user_id(), 'locale', '{\"timezone\":\"UTC\",\"region\":\"en-US\"}'::jsonb)",
            &[&ENABLED_KEY, &FOLDER_KEY],
        )
        .await
        .unwrap();
    cx.commit().await.unwrap();

    // Store an agent thread message on 2026-12-21 — it MUST NOT appear in regular chat sections.
    let day = "2026-12-21";
    let ts = Utc.with_ymd_and_hms(2026, 12, 21, 14, 0, 0).unwrap();
    let cx = DataContext::open(&worker_db, &access).await.unwrap();
    agents::upsert_space(cx.db(), "gamma", "Gamma").await.unwrap();
    let agent_tid = agents::ensure_thread(
        cx.db(),
        &NewAgentThread {
            chat_key: "p:gamma",
            space_id: "gamma",
            task_ref: None,
            kind: ThreadKind::Coordinator,
            title: "Gamma coordinator",
        },
    )
    .await
    .unwrap();
    agents::store_message(
        cx.db(),
        &NewAgentMessage {
            thread_id: agent_tid,
            source: MessageSource::Service,
            source_id: "ag-1",
            sender: AgentSender::Coordinator,
            body: "RAW_AGENT_CHATTER_MUST_NOT_LEAK",
            created_at: Some(ts),
        },
    )
    .await
    .unwrap();
    cx.commit().await.unwrap();

    // Script a FakeBackend with one task that moved on 2026-12-21 and one from an earlier day.
    let moved_ts = UNIX_EPOCH + Duration::from_secs(ts.timestamp() as u64);
    let old_ts = UNIX_EPOCH
        + Duration::from_secs(Utc.with_ymd_and_hms(2026, 12, 19, 10, 0, 0).unwrap().timestamp() as u64);
    let backend = Arc::new(FakeBackend::new(
        OwnerId(owner),
        Overview {
            machines: vec![Machine {
                id: "m1".into(),
                label: "box".into(),
                online: true,
            }],
            spaces: vec![Space {
                id: SpaceId("gamma".into()),
                name: "Gamma".into(),
                machine: "m1".into(),
                coordinator: Some(ChatKey("p:gamma".into())),
                folder: None,
                coordinator_running: true,
            }],
            tasks: vec![
                Task {
                    reference: "GM-12".into(),
                    title: "Ship memory search".into(),
                    space: SpaceId("gamma".into()),
                    status: Status::Ready,
                    status_line: None,
                    progress: Some(100),
                    needs: None,
                    chat: None,
                    updated_at: Some(moved_ts),
                    done_at: None,
                    summary: Some("All memory checks passed.".into()),
                },
                Task {
                    reference: "GM-11".into(),
                    title: "Old task".into(),
                    space: SpaceId("gamma".into()),
                    status: Status::Done,
                    status_line: None,
                    progress: Some(100),
                    needs: None,
                    chat: None,
                    updated_at: Some(old_ts),
                    done_at: Some(old_ts),
                    summary: None,
                },
            ],
            artifacts: vec![],
        },
        vec![Chat {
            key: ChatKey("p:gamma".into()),
            program: Some("claude".into()),
            messages: vec![Message {
                id: "ag-1".into(),
                kind: MessageKind::Text,
                sender: Sender::Coordinator,
                text: "RAW_AGENT_CHATTER_MUST_NOT_LEAK".into(),
                at: Some(moved_ts),
                settled: true,
            }],
            working: false,
            finished: false,
        }],
    ));

    set_agents_env(AgentsEnv {
        backend: Arc::new(StaticBackendPort(backend.clone())),
        vaults_dir: None,
        on_stored: None,
    });

    // Also sanity-check pure helper directly.
    let locale = OwnerLocale::from_saved(Some(&json!({"timezone":"UTC","region":"en-US"})));
    let direct = build_agent_space_sessions(
        &backend.overview(&OwnerId(owner)).await.unwrap(),
        day,
        &locale,
    );
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0]["title"], "Gamma");
    let body = direct[0]["messages"][0]["body"].as_str().unwrap();
    assert!(body.contains("GM-12"));
    assert!(body.contains("Ship memory search"));
    assert!(body.contains("Ready"));
    assert!(body.contains("All memory checks passed."));
    assert!(!body.contains("GM-11"));

    // Run full archive_day job via HostJobs and the worker queue.
    let archive = Arc::new(RecordingArchive::new());
    let jobs = host_jobs(worker_db.clone(), None, None, Some(archive.clone()));
    let _ = keep_chat_for_thread(&worker_db, backend.as_ref(), owner, agent_tid, None).await;
    let producer = Queue::connect(&env("JS48_APP_URL"), Role::Producer, queue_specs())
        .await
        .unwrap();
    enqueue_archive_day(&producer, owner, day, Uuid::new_v4())
        .await
        .unwrap();
    assert!(queue.run_one(&jobs).await.unwrap());

    let writes = archive.writes.lock().unwrap();
    assert_eq!(writes.len(), 1, "archive must write the space section");
    let serialized = writes[0].2.to_string();
    assert!(
        !serialized.contains("RAW_AGENT_CHATTER_MUST_NOT_LEAK"),
        "agent chat thread messages must stay out of regular archive sections"
    );
    assert!(serialized.contains("GM-12"));
    assert!(serialized.contains("All memory checks passed."));
}
