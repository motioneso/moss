//! Tests for `agents_events_routes`: unit checks and the real-PostgreSQL stream controls.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

use axum::body::{to_bytes, Body, BodyDataStream, Bytes};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use moss_agent_backend::fake::FakeBackend;
use moss_agent_backend::{
    BackendError, CoordinatorStatus, Machine, Message, MessageKind, Space, SpaceId, Status, Task,
};
use moss_chat_store::agents::{self, NewAgentThread, ThreadKind};
use portability::secrets::Env;
use safety_core::auth::SessionCookies;
use safety_core::db::{DataContext, RuntimeRole};
use safety_core::origin::TrustedOrigins;
use safety_core::secret::SecretCipher;
use tokio_postgres::NoTls;
use tower::ServiceExt;

use super::*;
use crate::agents_backend::{AgentBackendHolder, BackendConnector};
use crate::agents_chat_routes::handle_get_chat;
use crate::agents_routes::{handle_get_overview, handle_post_link};

struct StaticConnector(Arc<FakeBackend>);

#[async_trait::async_trait]
impl BackendConnector for StaticConnector {
    async fn connect(&self, _owner: OwnerId) -> Result<Arc<dyn AgentBackend>, BackendError> {
        Ok(self.0.clone())
    }
}

struct FlagRecheck {
    owner: Uuid,
    valid: Arc<AtomicBool>,
}

#[async_trait::async_trait]
impl SessionRecheck for FlagRecheck {
    async fn check(&self) -> Option<AccessContext> {
        self.valid
            .load(Ordering::SeqCst)
            .then(|| AccessContext::new(self.owner, "sse-recheck"))
    }
}

#[test]
fn a_brief_or_setup_text_is_never_sent_as_an_unfinished_reply() {
    let chat = Chat {
        key: ChatKey("p:alpha".into()),
        program: Some("claude".into()),
        messages: vec![Message {
            id: "m1".into(),
            sender: Sender::Unmarked,
            kind: MessageKind::Text,
            text: "You are the coordinator of one space in Herdr.".into(),
            at: None,
            settled: false,
        }],
        working: true,
        finished: false,
    };
    assert_eq!(
        chat_frame_payload(&chat, true),
        json!({ "key": "p:alpha", "working": true })
    );
}

#[test]
fn a_reply_waiting_on_the_person_is_not_sent_as_half_written() {
    let chat = Chat {
        key: ChatKey("p:alpha".into()),
        program: Some("claude".into()),
        messages: vec![Message {
            id: "m1".into(),
            sender: Sender::Coordinator,
            kind: MessageKind::Text,
            text: "Which branch should I use?".into(),
            at: None,
            settled: false,
        }],
        working: false,
        finished: false,
    };
    assert_eq!(
        chat_frame_payload(&chat, true),
        json!({ "key": "p:alpha", "working": false })
    );
}

#[test]
fn extract_unfinished_reply_masks_planted_secret_and_skips_settled_or_person() {
    let planted = "Checking config with api_key=FAKE-PLANTED-KEY-805-SECRET before retrying";
    let streaming_chat = Chat {
        key: ChatKey("p:alpha".into()),
        program: Some("claude".into()),
        messages: vec![
            Message {
                id: "m1".into(),
                sender: Sender::Person,
                kind: MessageKind::Text,
                text: "Run check".into(),
                at: None,
                settled: true,
            },
            Message {
                id: "m2".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: planted.into(),
                at: None,
                settled: false,
            },
        ],
        working: true,
        finished: false,
    };
    let redacted = extract_unfinished_reply(&streaming_chat).expect("unfinished reply");
    assert!(
        !redacted.contains("FAKE-PLANTED-KEY-805-SECRET"),
        "planted fake key leaked: {redacted}"
    );
    assert!(redacted.contains("api_key=[redacted]"), "got: {redacted}");

    // Unopened chats omit `text`; open chats include masked `text`.
    let unopened = chat_frame_payload(&streaming_chat, false);
    assert_eq!(unopened, json!({ "key": "p:alpha", "working": true }));
    let opened = chat_frame_payload(&streaming_chat, true);
    assert_eq!(opened["key"], "p:alpha");
    assert_eq!(opened["working"], true);
    assert_eq!(opened["text"], redacted);

    // Settled replies and waiting user messages do not emit unfinished `text`.
    let settled_chat = Chat {
        messages: vec![
            Message {
                id: "m2".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: "All done.".into(),
                at: None,
                settled: true,
            },
            Message {
                id: "m3".into(),
                sender: Sender::Person,
                kind: MessageKind::Text,
                text: "Held user note".into(),
                at: None,
                settled: false,
            },
        ],
        working: false,
        ..streaming_chat
    };
    assert_eq!(extract_unfinished_reply(&settled_chat), None);
}

#[test]
fn drain_changes_coalesces_1000_burst_and_flags_lagged_full_refresh() {
    let (tx, mut rx) = broadcast::channel::<Change>(64);
    let _ = tx.send(Change::Overview);
    let _ = tx.send(Change::Chat(ChatKey("p:alpha".into())));
    for _ in 0..998 {
        let _ = tx.send(Change::Chat(ChatKey("AL-1/worker".into())));
    }
    let first = rx.try_recv().map_err(|e| match e {
        TryRecvError::Lagged(n) => RecvError::Lagged(n),
        TryRecvError::Closed => RecvError::Closed,
        TryRecvError::Empty => unreachable!(),
    });
    let dirty = drain_changes(first, &mut rx).expect("channel open");
    assert!(
        dirty.full_refresh,
        "1,000-change burst overflowing channel must trigger full_refresh"
    );
}

#[tokio::test(start_paused = true)]
async fn comment_recheck_closes_idle_stream_on_20_second_tick() {
    let owner = Uuid::new_v4();
    let valid = Arc::new(AtomicBool::new(true));
    let recheck = FlagRecheck {
        owner,
        valid: valid.clone(),
    };
    let (tx, mut rx) = mpsc::channel::<Result<Event, Infallible>>(8);

    let handle = tokio::spawn(async move {
        let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
        keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        keepalive.tick().await;
        loop {
            keepalive.tick().await;
            if !emit_checked_comment(&tx, &recheck).await {
                return;
            }
        }
    });

    // The first interval while valid emits one keep-alive comment.
    tokio::time::advance(KEEPALIVE_INTERVAL).await;
    assert!(rx.recv().await.is_some());

    // Sign-out invalidates the session; the next tick closes the stream.
    valid.store(false, Ordering::SeqCst);
    tokio::time::advance(KEEPALIVE_INTERVAL).await;
    assert!(rx.recv().await.is_none());
    handle.await.unwrap();
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSseFrame {
    event: Option<String>,
    data: String,
    comment: Option<String>,
}

struct SseChunkReader {
    stream: BodyDataStream,
    buffer: String,
}

impl SseChunkReader {
    fn new(body: Body) -> Self {
        Self {
            stream: body.into_data_stream(),
            buffer: String::new(),
        }
    }

    async fn next_chunk(&mut self) -> Option<Bytes> {
        struct Next<'a>(&'a mut BodyDataStream);
        impl std::future::Future for Next<'_> {
            type Output = Option<Result<Bytes, axum::Error>>;
            fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
                Pin::new(&mut *self.0).poll_next(cx)
            }
        }
        match Next(&mut self.stream).await {
            Some(Ok(bytes)) => Some(bytes),
            _ => None,
        }
    }

    async fn next_frame(&mut self) -> Option<ParsedSseFrame> {
        loop {
            if let Some(pos) = self.buffer.find("\n\n") {
                let block = self.buffer[..pos].to_owned();
                self.buffer.drain(..pos + 2);
                let mut event = None;
                let mut data_lines = Vec::new();
                let mut comment = None;
                for line in block.lines() {
                    if let Some(rest) = line.strip_prefix(':') {
                        comment = Some(rest.trim().to_owned());
                    } else if let Some(rest) = line.strip_prefix("event:") {
                        event = Some(rest.trim().to_owned());
                    } else if let Some(rest) = line.strip_prefix("data:") {
                        data_lines.push(rest.strip_prefix(' ').unwrap_or(rest).to_owned());
                    }
                }
                return Some(ParsedSseFrame {
                    event,
                    data: data_lines.join("\n"),
                    comment,
                });
            }
            let bytes = self.next_chunk().await?;
            self.buffer.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
}

async fn read_json(resp: Response) -> (StatusCode, Value) {
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

/// Real PostgreSQL Phase 2 SSE gate test covering all 5 spec §7 controls:
/// 1. Non-linked account gets 403 (unlinked gets 404).
/// 2. Planted fake key in unfinished text arrives masked over SSE.
/// 3. No unfinished text is written to Postgres (even when `keep_chat_for_thread` runs).
/// 4. Burst of 1,000 changes overflowing the broadcast buffer ends identical to a fresh load.
/// 5. Idle stream closes within 20 seconds of real `POST /api/auth/sign-out`.
/// Run through `scripts/run-gate.sh` (`JARVIS_GATE_RUN=1`).
#[tokio::test]
#[ignore]
async fn agents_phase2_sse_events_controls_and_burst() {
    assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
    let env_var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} not set"));
    let (root, conn) = tokio_postgres::connect(&env_var("JS48_BOOTSTRAP_URL"), NoTls)
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });

    root.execute("DELETE FROM app.agent_links", &[])
        .await
        .unwrap();
    root.execute("DELETE FROM app.users", &[]).await.unwrap();

    let app_db = Database::connect(&env_var("JS48_APP_URL"), 6, RuntimeRole::App)
        .await
        .unwrap();
    let auth_db = Database::connect(&env_var("JS48_AUTH_URL"), 4, RuntimeRole::Auth)
        .await
        .unwrap();
    let mut vars = Env::new();
    vars.insert("NODE_ENV".into(), "test".into());
    let platform = Arc::new(Platform {
        app: app_db.clone(),
        auth: auth_db,
        sessions: SessionCookies::from_env(&vars).unwrap(),
        connectors: SecretCipher::connectors(&Env::new()).unwrap(),
        origins: TrustedOrigins::from_env(&Env::new(), 4466).unwrap(),
        act_as: Default::default(),
    });

    let auth_router = Router::new()
        .merge(safety_core::admin::routes())
        .merge(safety_core::auth::routes())
        .with_state(platform.clone());

    // Sign up owner (first user -> bootstrap admin) and a second non-linked user.
    let origin = "http://localhost:4466";
    let owner_signup = auth_router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/sign-up/email")
                .header("origin", origin)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "name": "Phase2 Owner",
                        "email": "p2-owner@example.test",
                        "password": "phase2-owner-password-123"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(owner_signup.status(), StatusCode::OK);
    let owner_cookie = owner_signup
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let (_, owner_json) = read_json(owner_signup).await;
    let owner_id = Uuid::parse_str(owner_json["user"]["id"].as_str().unwrap()).unwrap();

    // Enable registration and create/approve a second user.
    root.execute(
        "INSERT INTO app.instance_settings(key, value) VALUES('registration.open', '{\"value\":true}'::jsonb) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        &[],
    )
    .await
    .unwrap();
    let other_signup = auth_router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/sign-up/email")
                .header("origin", origin)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "name": "Phase2 Other",
                        "email": "p2-other@example.test",
                        "password": "phase2-other-password-123"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(other_signup.status(), StatusCode::OK);
    let (_, other_json) = read_json(other_signup).await;
    let other_id = Uuid::parse_str(other_json["user"]["id"].as_str().unwrap()).unwrap();
    root.execute(
        "UPDATE app.users SET status = 'active' WHERE id = $1",
        &[&other_id],
    )
    .await
    .unwrap();
    let other_signin = auth_router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/sign-in/email")
                .header("origin", origin)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "email": "p2-other@example.test",
                        "password": "phase2-other-password-123"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(other_signin.status(), StatusCode::OK);
    let other_cookie = other_signin
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();

    let initial_overview = Overview {
        machines: vec![Machine {
            id: "m:local".into(),
            label: "Local".into(),
            online: true,
        }],
        spaces: vec![Space {
            id: SpaceId("alpha".into()),
            name: "Alpha Space".into(),
            machine: "m:local".into(),
            coordinator: Some(ChatKey("p:alpha".into())),
            folder: Some(PathBuf::from("/tmp/alpha")),
            coordinator_running: true,
            autopilot: false,
            status: CoordinatorStatus::Idle,
        }],
        tasks: vec![Task {
            reference: "AL-1".into(),
            title: "Initial task".into(),
            space: SpaceId("alpha".into()),
            status: Status::Working,
            status_line: Some("Starting".into()),
            progress: Some(10),
            needs: None,
            chat: Some(ChatKey("AL-1/worker".into())),
            updated_at: Some(SystemTime::now()),
            done_at: None,
            agent_running: false,
            summary: None,
        }],
        artifacts: vec![],
    };
    let initial_chats = vec![
        Chat {
            key: ChatKey("p:alpha".into()),
            program: Some("claude".into()),
            messages: vec![Message {
                id: "m1".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: "Ready.".into(),
                at: Some(SystemTime::now()),
                settled: true,
            }],
            working: false,
            finished: false,
        },
        Chat {
            key: ChatKey("AL-1/worker".into()),
            program: Some("codex".into()),
            messages: vec![],
            working: true,
            finished: false,
        },
    ];
    let fake = Arc::new(FakeBackend::new(
        OwnerId(owner_id),
        initial_overview,
        initial_chats,
    ));
    let initial_watch = vec![ChatKey("p:alpha".into()), ChatKey("AL-1/worker".into())];
    fake.watch(&OwnerId(owner_id), &initial_watch)
        .await
        .unwrap();

    let api = AgentsApi {
        database: app_db.clone(),
        backend: AgentBackendHolder::with_connector(Arc::new(StaticConnector(fake.clone()))),
        queue: None,
    };
    let acc_owner = AccessContext::new(owner_id, "p2-owner");
    let acc_other = AccessContext::new(other_id, "p2-other");

    // Build mini SSE test router using real HttpSessionRecheck.
    let sse_api = api.clone();
    let sse_platform = platform.clone();
    let events_router = Router::new().route(
        "/api/agents/events",
        get(
            move |headers: HeaderMap, Query(query): Query<EventsQuery>| {
                let api = sse_api.clone();
                let platform = sse_platform.clone();
                async move {
                    let access = match safety_core::auth::resolve_access(&platform, &headers).await
                    {
                        Ok(a) => a,
                        Err(e) => return e.into_response(),
                    };
                    let recheck = Arc::new(HttpSessionRecheck {
                        platform,
                        database: api.database.clone(),
                        headers,
                        expected_owner: access.actor_user_id(),
                    });
                    handle_get_events_with(api, &access, query, recheck, KEEPALIVE_INTERVAL).await
                }
            },
        ),
    );

    // Before linking: 404.
    let unlinked_resp = events_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/agents/events")
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unlinked_resp.status(), StatusCode::NOT_FOUND);

    // Link as owner.
    let (st, _) = read_json(handle_post_link(&api, &acc_owner).await).await;
    assert_eq!(st, StatusCode::OK);

    // Control 1: Another signed-in account gets 403.
    let other_resp = events_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/agents/events?chat=p%3Aalpha")
                .header(header::COOKIE, &other_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(other_resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        other_resp.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    let _ = acc_other;

    // Open SSE stream as linked owner with `?chat=p%3Aalpha`.
    let owner_resp = events_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/agents/events?chat=p%3Aalpha")
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(owner_resp.status(), StatusCode::OK);
    assert_eq!(
        owner_resp.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    assert!(owner_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));

    let mut reader = SseChunkReader::new(owner_resp.into_body());
    let f_health = reader.next_frame().await.unwrap();
    assert_eq!(f_health.event.as_deref(), Some("health"));
    let f_overview = reader.next_frame().await.unwrap();
    assert_eq!(f_overview.event.as_deref(), Some("overview"));
    let f_asks = reader.next_frame().await.unwrap();
    assert_eq!(f_asks.event.as_deref(), Some("asks"));
    let f_chat = reader.next_frame().await.unwrap();
    assert_eq!(f_chat.event.as_deref(), Some("chat"));

    // Verify background watch list was NEVER replaced by opening the SSE stream.
    assert_eq!(fake.watched(), initial_watch);
    assert!(fake.kept_open().contains(&ChatKey("p:alpha".into())));

    // A change to a chat the browser has not opened sends no chat frame.
    // The next chat frame below must therefore be the open chat.
    fake.set_chat(Chat {
        key: ChatKey("AL-1/worker".into()),
        program: Some("codex".into()),
        messages: vec![],
        working: true,
        finished: false,
    });

    // Control 2 & Control 3: Planted fake key + unfinished sentinel in unfinished text.
    let unfinished_sentinel = "UNFINISHED-DRAFT-805-NEVER-STORE";
    let planted_secret = "FAKE-PLANTED-KEY-805-SECRET";
    fake.set_chat(Chat {
        key: ChatKey("p:alpha".into()),
        program: Some("claude".into()),
        messages: vec![
            Message {
                id: "m1".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: "Ready.".into(),
                at: Some(SystemTime::now()),
                settled: true,
            },
            Message {
                id: "m2".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: format!("{unfinished_sentinel} api_key={planted_secret} still typing"),
                at: Some(SystemTime::now()),
                settled: false,
            },
        ],
        working: true,
        finished: false,
    });

    let live_frame = tokio::time::timeout(Duration::from_secs(2), reader.next_frame())
        .await
        .expect("live frame within 2s")
        .expect("chat frame");
    assert_eq!(live_frame.event.as_deref(), Some("chat"));
    let live_json: Value = serde_json::from_str(&live_frame.data).unwrap();
    assert_eq!(live_json["key"], "p:alpha");
    assert_eq!(live_json["working"], true);
    let live_text = live_json["text"].as_str().expect("open chat carries text");
    assert!(
        !live_text.contains(planted_secret),
        "planted fake key arrived unmasked: {live_text}"
    );
    assert!(
        live_text.contains("api_key=[redacted]"),
        "expected masked key in: {live_text}"
    );
    assert!(live_text.contains(unfinished_sentinel));

    // Run background keeper while unfinished text is active and prove NO unfinished text is in Postgres.
    let cx = DataContext::open(&app_db, &acc_owner).await.unwrap();
    let thread_id = agents::ensure_thread(
        cx.db(),
        &NewAgentThread {
            chat_key: "p:alpha",
            space_id: "alpha",
            task_ref: None,
            kind: ThreadKind::Coordinator,
            title: "Alpha Space coordinator",
        },
    )
    .await
    .unwrap();
    cx.commit().await.unwrap();

    let keep_outcome = moss_host_jobs::agents_keep::keep_chat_for_thread(
        &app_db,
        fake.as_ref(),
        owner_id,
        thread_id,
        None,
    )
    .await
    .unwrap();
    assert_eq!(keep_outcome.skipped_unsettled, 1);

    let leaked_rows: i64 = root
        .query_one(
            "SELECT COUNT(*) FROM app.chat_messages WHERE body LIKE $1 OR body LIKE $2",
            &[
                &format!("%{unfinished_sentinel}%"),
                &format!("%{planted_secret}%"),
            ],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        leaked_rows, 0,
        "unfinished text or planted key must never be stored in Postgres"
    );

    // Control 4: Burst of 1,000 changes where early changes mutate Overview + Chat("p:alpha")
    // and >900 trailing background changes overflow the broadcast channel (`Lagged`).
    let mut burst_tasks = Vec::new();
    for i in 1..=10 {
        burst_tasks.push(Task {
            reference: format!("AL-{i}"),
            title: format!("Burst task {i}"),
            space: SpaceId("alpha".into()),
            status: if i % 2 == 0 {
                Status::Ready
            } else {
                Status::Working
            },
            status_line: Some(format!("Step {i}")),
            progress: Some((i * 10) as u8),
            needs: None,
            chat: Some(ChatKey("AL-1/worker".into())),
            updated_at: Some(SystemTime::now()),
            done_at: None,
            agent_running: false,
            summary: None,
        });
    }
    fake.set_overview(Overview {
        machines: vec![Machine {
            id: "m:local".into(),
            label: "Local".into(),
            online: true,
        }],
        spaces: vec![Space {
            id: SpaceId("alpha".into()),
            name: "Alpha Space".into(),
            machine: "m:local".into(),
            coordinator: Some(ChatKey("p:alpha".into())),
            folder: Some(PathBuf::from("/tmp/alpha")),
            coordinator_running: true,
            autopilot: false,
            status: CoordinatorStatus::Idle,
        }],
        tasks: burst_tasks,
        artifacts: vec![],
    });
    fake.set_chat(Chat {
        key: ChatKey("p:alpha".into()),
        program: Some("claude".into()),
        messages: vec![
            Message {
                id: "m1".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: "Ready.".into(),
                at: Some(SystemTime::now()),
                settled: true,
            },
            Message {
                id: "m2".into(),
                sender: Sender::Coordinator,
                kind: MessageKind::Text,
                text: "Final settled reply after 1,000-change burst.".into(),
                at: Some(SystemTime::now()),
                settled: true,
            },
        ],
        working: false,
        finished: false,
    });
    for i in 0..998 {
        fake.set_chat(Chat {
            key: ChatKey("AL-1/worker".into()),
            program: Some("codex".into()),
            messages: vec![Message {
                id: "w1".into(),
                sender: Sender::Agent,
                kind: MessageKind::Text,
                text: format!("Worker chunk {i}"),
                at: Some(SystemTime::now()),
                settled: i == 997,
            }],
            working: i < 997,
            finished: false,
        });
    }

    // Drain frames from the SSE stream until settled after the 1,000-change burst.
    let mut last_overview_from_sse: Option<Value> = None;
    let mut last_open_frame: Option<Value> = None;
    while let Ok(Some(frame)) =
        tokio::time::timeout(Duration::from_millis(400), reader.next_frame()).await
    {
        match frame.event.as_deref() {
            Some("overview") => {
                last_overview_from_sse = Some(serde_json::from_str(&frame.data).unwrap());
            }
            Some("chat") => {
                let chat_ev: Value = serde_json::from_str(&frame.data).unwrap();
                if chat_ev["key"] == "p:alpha" {
                    last_open_frame = Some(chat_ev);
                }
            }
            _ => {}
        }
    }
    let (_, fresh_overview) = read_json(handle_get_overview(&api, &acc_owner).await).await;
    let (_, fresh_chat) = read_json(handle_get_chat(&api, &acc_owner, "p:alpha").await).await;
    assert_eq!(
        last_overview_from_sse.expect("overview refreshed after burst"),
        fresh_overview,
        "1,000-change burst must end with exact same overview as fresh load"
    );
    assert_eq!(fresh_chat["working"], false);
    assert_eq!(
        last_open_frame.expect("open chat refreshed after burst"),
        json!({ "key": "p:alpha", "working": fresh_chat["working"] }),
        "1,000-change burst must leave the open chat settled, as a fresh load shows it"
    );
    drop(reader);

    // Control 5: Open a fresh idle stream, sign out via real `POST /api/auth/sign-out`,
    // and prove the idle stream closes within 20 seconds.
    let idle_resp = events_router
        .oneshot(
            Request::builder()
                .uri("/api/agents/events")
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(idle_resp.status(), StatusCode::OK);
    let mut idle_reader = SseChunkReader::new(idle_resp.into_body());
    // Consume the 3 initial frames (health, overview, asks).
    for _ in 0..3 {
        assert!(idle_reader.next_frame().await.is_some());
    }
    let beat = idle_reader.next_frame().await.expect("keep-alive");
    assert_eq!(beat.comment.as_deref(), Some("keep-alive"));

    let signout_at = Instant::now();
    let signout_resp = auth_router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/sign-out")
                .header("origin", origin)
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(signout_resp.status(), StatusCode::OK);

    let after_signout = tokio::time::timeout(Duration::from_secs(21), idle_reader.next_frame())
        .await
        .expect("idle stream did not close after sign-out");
    let elapsed = signout_at.elapsed();
    assert!(
        after_signout.is_none(),
        "signed-out stream emitted another frame instead of closing: {after_signout:?}"
    );
    assert!(
        elapsed < Duration::from_secs(20),
        "idle stream must close within 20s of sign-out, took {elapsed:?}"
    );
}
