use moss_agent_backend::contract::*;
use moss_agent_backend::herdr::actions::{Actions, HttpActions};
use moss_agent_backend::herdr::{recipe, snapshot, HerdrService, Token, WATCH_LIMIT};
use moss_agent_backend::*;
use serde_json::{json, Value};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn frames() -> Vec<String> {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/herdr/frames.jsonl"
    ))
    .unwrap()
    .lines()
    .map(String::from)
    .collect()
}

fn owner() -> OwnerId {
    OwnerId(uuid::Uuid::from_u128(1))
}

#[derive(Default)]
struct Rec {
    actions: Mutex<Vec<Value>>,
    gets: Mutex<Vec<String>>,
    streams: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl Actions for Rec {
    async fn action(&self, body: Value) -> Result<Value, BackendError> {
        self.actions.lock().unwrap().push(body.clone());
        match body.get("type").and_then(Value::as_str) {
            Some("task-show") => Ok(json!({
                "title": "Task title",
                "prompt": "Original brief",
                "state": "todo",
                "held": false,
                "notes": [{"at": 1798053063111u64, "by": "coordinator", "text": "hello"}]
            })),
            Some("task-add") => Ok(json!({"ok": true, "ref": "T-999"})),
            Some("evidence") => Ok(json!({
                "folder": "/secret/local/path",
                "agents": [{"argv": ["claude", "--secret-flag"]}],
                "evidence": {
                    "summary": "All checks passed",
                    "details": "- Verified v2 seam",
                    "proof": {"id": "art-1", "title": "Proof"}
                }
            })),
            Some("send") if body.get("hold") == Some(&json!(true)) => {
                Ok(json!({"ok": true, "waiting": true}))
            }
            _ => Ok(json!({"ok": true})),
        }
    }

    async fn health(&self) -> Result<Value, BackendError> {
        Ok(json!({"ok": true}))
    }

    async fn get_json(&self, path: &str) -> Result<Value, BackendError> {
        self.gets.lock().unwrap().push(path.to_string());
        Ok(json!({
            "recipe": 1,
            "blocks": [
                {"id": "b1", "type": "heading", "text": "Proof", "level": 1},
                {"id": "b2", "type": "image", "src": "shot.png", "caption": "After"},
                {"type": "future-widget", "x": 1}
            ]
        }))
    }

    async fn get_stream(&self, path: &str) -> Result<ByteStream, BackendError> {
        self.streams.lock().unwrap().push(path.to_string());
        if path.contains("bad.svg") {
            Ok(Box::pin(Cursor::new(
                b"<svg xmlns='http://www.w3.org/2000/svg'></svg>".to_vec(),
            )))
        } else {
            Ok(Box::pin(Cursor::new(
                b"\x89PNG\r\n\x1a\nrecorded-png-bytes".to_vec(),
            )))
        }
    }
}

fn service() -> (HerdrService, Arc<Rec>) {
    let rec = Arc::new(Rec::default());
    (
        HerdrService::from_frames(owner(), PathBuf::from("/home/test"), &frames(), rec.clone()),
        rec,
    )
}

fn v2_frames() -> Vec<String> {
    let mut raw = frames();
    let snap_line = raw
        .iter_mut()
        .find(|l| l.contains(r#""type": "snapshot""#))
        .unwrap();
    let mut v: Value = serde_json::from_str(snap_line).unwrap();
    v["snapshot"]["places"][0]["mode"] = json!("autopilot");
    v["snapshot"]["places"][0]["status"] = json!("work");
    v["snapshot"]["artifacts"][0]["v"] = json!(2);
    v["snapshot"]["artifacts"][1]["v"] = json!(3);
    v["snapshot"]["artifacts"][1]["machine"] = json!("machine-b");
    v["snapshot"]["needs"] = json!([
        {
            "id": "attention",
            "chat": "T-900/worker",
            "place": "space-1",
            "task": "T-900",
            "at": 1797644757898u64,
            "text": "Waiting in terminal"
        },
        {
            "id": "ask-perm",
            "chat": "p:space-1",
            "place": "space-1",
            "at": 1797644757899u64,
            "question": {
                "id": "ask-perm",
                "title": "Run command",
                "kind": "Question",
                "to": "p:space-1",
                "plan": "```text\ntouch probe-1\n```",
                "choices": [{"label": "Allow"}, {"label": "Deny"}]
            }
        },
        {
            "id": "ask-q1",
            "chat": "p:space-1",
            "place": "space-1",
            "at": 1797644757900u64,
            "question": {
                "id": "ask-q1",
                "title": "Which colour?",
                "kind": "Question",
                "to": "p:space-1",
                "other": true,
                "choices": [{"label": "Red"}, {"label": "Blue"}]
            }
        },
        {
            "id": "ask-q2",
            "chat": "p:space-1",
            "place": "space-1",
            "at": 1797644757901u64,
            "question": {
                "id": "ask-q2",
                "title": "2 questions",
                "kind": "Question",
                "to": "p:space-1",
                "other": true,
                "choices": [],
                "parts": [
                    {"title": "Pick one", "choices": [{"label": "Alpha"}, {"label": "Beta"}]},
                    {"title": "Any note?", "choices": [{"label": "None"}]}
                ]
            }
        },
        {
            "id": "ask-plan",
            "chat": "p:space-1",
            "place": "space-1",
            "at": 1797644757902u64,
            "question": {
                "id": "ask-plan",
                "title": "Approve plan",
                "kind": "Plan",
                "to": "p:space-1",
                "plan": "1. Do step one",
                "choices": [{"label": "Approve"}, {"label": "Keep planning"}],
                "noteRequiredFor": 1
            }
        },
        {
            "id": "secret:t1:API_KEY",
            "chat": "T-902/worker",
            "place": "space-1",
            "task": "T-902",
            "at": 1797644757903u64,
            "secret": {
                "id": "secret:t1:API_KEY",
                "name": "API_KEY",
                "why": "Needed for deploy"
            }
        }
    ]);
    *snap_line = v.to_string();
    raw
}

#[tokio::test]
async fn snapshot_fixture_parses_every_status() {
    let (svc, _) = service();
    let ov = svc.overview(&owner()).await.unwrap();
    use Status::*;
    for want in [
        ToDo, Queued, OnHold, Working, NeedsYou, Ready, Merging, Done,
    ] {
        assert!(
            ov.tasks.iter().any(|t| t.status == want),
            "missing {want:?}"
        );
    }
    let raw: Value = frames()
        .iter()
        .filter_map(|f| serde_json::from_str::<Value>(f).ok())
        .find(|v| v["type"] == "snapshot")
        .unwrap();
    assert_eq!(
        ov.tasks.len(),
        raw["snapshot"]["tasks"].as_array().unwrap().len()
    );
    // Local spaces get an absolute folder; the remote one gets none.
    let local = ov
        .spaces
        .iter()
        .filter(|s| s.machine == "machine-a")
        .count();
    assert!(local > 0);
    for s in &ov.spaces {
        match (&s.folder, s.machine.as_str()) {
            (Some(f), "machine-a") => assert!(f.is_absolute()),
            (None, "machine-a") => panic!("local space without folder"),
            (Some(_), _) => panic!("remote space with folder"),
            _ => {}
        }
    }
    assert!(ov
        .spaces
        .iter()
        .any(|s| s.folder.as_deref() == Some(std::path::Path::new("/home/test/space-1"))));
}

#[test]
fn snapshot_parses_space_mode_status_artifact_version_machine_and_todo_order() {
    let snap = json!({
        "machines": [{"machine": "m1", "name": "Local", "status": "idle", "here": true}],
        "places": [
            {"id": "s1", "name": "S1", "machine": "m1", "mode": "autopilot", "status": "need", "where": "~/s1"},
            {"id": "s2", "name": "S2", "machine": "m1", "mode": "regular", "status": "work", "where": "~/s2"}
        ],
        "tasks": [
            {"id": "T-1", "name": "First in file", "status": "todo", "place": "s1", "slot": {"at": 2, "of": 2}},
            {"id": "T-2", "name": "Second in file", "status": "todo", "place": "s1", "slot": {"at": 1, "of": 2}}
        ],
        "artifacts": [
            {"id": "a1", "title": "Local art", "place": "s1", "at": 1700000000000u64, "by": "Claude", "v": 4},
            {"id": "a2", "title": "Remote art", "place": "s1", "at": 1700000000000u64, "by": "Claude", "v": 2, "machine": "mac"}
        ]
    });
    let ov = snapshot::parse_snapshot(&snap, std::path::Path::new("/home/test")).unwrap();
    assert!(ov.spaces[0].autopilot);
    assert_eq!(ov.spaces[0].status, CoordinatorStatus::NeedsYou);
    assert!(!ov.spaces[1].autopilot);
    assert_eq!(ov.spaces[1].status, CoordinatorStatus::Working);
    // To do tasks ordered by slot.at (T-2 before T-1).
    assert_eq!(ov.tasks[0].reference, "T-2");
    assert_eq!(ov.tasks[1].reference, "T-1");
    assert_eq!(ov.artifacts[0].version, 4);
    assert_eq!(ov.artifacts[0].machine, None);
    assert_eq!(ov.artifacts[1].version, 2);
    assert_eq!(ov.artifacts[1].machine.as_deref(), Some("mac"));
}

#[test]
fn unknown_status_word_is_an_error() {
    let mut v: Value = frames()
        .iter()
        .filter_map(|f| serde_json::from_str::<Value>(f).ok())
        .find(|v| v["type"] == "snapshot")
        .unwrap();
    v["snapshot"]["tasks"][0]["status"] = json!("bogus");
    assert!(matches!(
        snapshot::parse_snapshot(&v["snapshot"], std::path::Path::new("/h")),
        Err(BackendError::Refused(_))
    ));
}

#[tokio::test]
async fn chat_read_twice_has_same_ids_and_kinds() {
    let (svc, _) = service();
    let ov = svc.overview(&owner()).await.unwrap();
    let key = ov.spaces[0].coordinator.clone().unwrap();
    let a = svc.chat(&owner(), &key).await.unwrap();
    let b = svc.chat(&owner(), &key).await.unwrap();
    let ids = |c: &Chat| c.messages.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&a), ids(&b));
    assert!(a.messages.iter().any(|m| m.kind == MessageKind::File));
    assert!(a.messages.iter().any(|m| m.kind == MessageKind::Card));
    assert!(a.messages.iter().any(|m| m.sender == Sender::Coordinator));
    assert!(a.messages.iter().any(|m| m.sender == Sender::Person));
    // A message with no time gives None, never zero.
    assert!(a.messages.iter().any(|m| m.at.is_none()));
}

#[tokio::test]
async fn watching_41_keys_keeps_40_and_reports_the_dropped_one() {
    let (svc, _) = service();
    let keys: Vec<ChatKey> = (0..41).map(|i| ChatKey(format!("k{i}"))).collect();
    svc.watch(&owner(), &keys).await.unwrap();
    assert_eq!(svc.watching().len(), WATCH_LIMIT);
    assert_eq!(svc.dropped(), vec![ChatKey("k40".into())]);
    svc.rotate();
    assert_eq!(svc.watching().len(), WATCH_LIMIT);
    assert_eq!(svc.dropped().len(), 1);
    assert_ne!(svc.dropped(), vec![ChatKey("k40".into())]);
}

#[tokio::test]
async fn an_open_chat_stays_watched_past_the_limit() {
    let (svc, _) = service();
    let ov = svc.overview(&owner()).await.unwrap();
    let open = ov.spaces[0].coordinator.clone().unwrap();
    svc.keep_open(&owner(), &open).await.unwrap();
    let others: Vec<ChatKey> = (0..80).map(|i| ChatKey(format!("k{i}"))).collect();
    svc.watch(&owner(), &others).await.unwrap();
    for _ in 0..4 {
        assert!(svc.watching().contains(&open.0));
        assert_eq!(svc.watching().len(), WATCH_LIMIT);
        assert!(svc.chat(&owner(), &open).await.is_ok());
        svc.rotate();
    }
}

#[tokio::test]
async fn herdr_service_passes_the_contract_on_fixtures() {
    let (svc, rec) = service();
    let ov = svc.overview(&owner()).await.unwrap();
    let ready = ov
        .tasks
        .iter()
        .find(|t| t.status == Status::Ready)
        .unwrap()
        .reference
        .clone();
    let working = ov
        .tasks
        .iter()
        .find(|t| t.chat.as_ref().map_or(false, |c| c.0 == "T-902/worker"))
        .unwrap();
    let script = ContractScript {
        owner: owner(),
        stranger: OwnerId(uuid::Uuid::from_u128(2)),
        local_machine: "machine-a".into(),
        chat: working.chat.clone().unwrap(),
        missing_chat: ChatKey("nope".into()),
        writes: true,
        ready_task: Some(ready.clone()),
    };
    run_contract(&svc, &script).await;
    let sent = rec.actions.lock().unwrap().clone();
    assert_eq!(
        sent[0],
        json!({"type": "send", "chat": "T-902/worker", "text": "hello"})
    );
    assert_eq!(
        sent[1],
        json!({"type": "accept", "task": ready, "comment": "ok"})
    );
}

#[tokio::test]
async fn herdr_service_passes_the_v2_contract_on_recorded_replies() {
    let rec = Arc::new(Rec::default());
    let svc = HerdrService::from_frames(
        owner(),
        PathBuf::from("/home/test"),
        &v2_frames(),
        rec.clone(),
    );

    let script = ContractV2Script {
        owner: owner(),
        stranger: OwnerId(uuid::Uuid::from_u128(2)),
        local_space: SpaceId("space-1".into()),
        remote_space: SpaceId("space-8".into()),
        missing_space: SpaceId("no-space".into()),
        todo_task: "T-8".into(),
        ready_task: "T-902".into(),
        working_chat: ChatKey("T-902/worker".into()),
        missing_chat: ChatKey("nope".into()),
        permission_ask: "ask-perm".into(),
        single_question_ask: "ask-q1".into(),
        multi_question_ask: "ask-q2".into(),
        plan_ask: "ask-plan".into(),
        secret_ask: "secret:t1:API_KEY".into(),
        artifact_id: "art-1".into(),
        artifact_version: 2,
        image_file: "shot.png".into(),
        svg_file: "bad.svg".into(),
    };
    run_contract_v2(&svc, &script).await;

    // Verify wire shapes sent by the adapter.
    let actions = rec.actions.lock().unwrap().clone();
    assert!(actions.contains(&json!({"type": "answer", "question": "ask-perm", "choice": 1})));
    assert!(actions.contains(&json!({"type": "answer", "question": "ask-q1", "choices": [1]})));
    assert!(actions.contains(&json!({
        "type": "answer",
        "question": "ask-q2",
        "answers": ["Alpha", "custom answer"]
    })));
    assert!(actions.contains(&json!({
        "type": "answer",
        "question": "ask-plan",
        "choice": 1,
        "note": "Add error tests"
    })));
    assert!(actions.contains(&json!({
        "type": "artifact-say",
        "artifact": "art-1",
        "v": 2,
        "text": "Looks great",
        "target": "b1"
    })));

    // Remote artifact includes &on=<machine> in the GET path.
    svc.artifact_get(&owner(), "art-2", 3).await.unwrap();
    let gets = rec.gets.lock().unwrap().clone();
    assert!(gets.contains(&"/api/artifacts/art-1/recipe?v=2".to_string()));
    assert!(gets.contains(&"/api/artifacts/art-2/recipe?v=3&on=machine-b".to_string()));
}

#[tokio::test]
async fn accept_refuses_a_task_that_is_not_ready() {
    let (svc, rec) = service();
    let ov = svc.overview(&owner()).await.unwrap();
    let todo = ov.tasks.iter().find(|t| t.status == Status::ToDo).unwrap();
    assert!(matches!(
        svc.accept(&owner(), &todo.reference, None).await,
        Err(BackendError::Refused(_))
    ));
    assert!(rec.actions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn autopilot_on_another_machine_is_never_sent() {
    let rec = Arc::new(Rec::default());
    let svc = HerdrService::from_frames(owner(), "/home/test".into(), &v2_frames(), rec.clone());
    let space = svc.overview(&owner()).await.unwrap().spaces[0].id.clone();
    svc.set_autopilot(&owner(), &space, true).await.unwrap();
    assert_eq!(rec.actions.lock().unwrap()[0]["type"], "mode");

    let mut raw = frames();
    let line = raw
        .iter_mut()
        .find(|l| l.contains(r#""type": "snapshot""#))
        .unwrap();
    let mut v: Value = serde_json::from_str(line).unwrap();
    v["snapshot"]["places"][0]["machine"] = json!("machine-b");
    *line = v.to_string();
    let rec = Arc::new(Rec::default());
    let svc = HerdrService::from_frames(owner(), PathBuf::from("/home/test"), &raw, rec.clone());
    let space = svc.overview(&owner()).await.unwrap().spaces[0].id.clone();
    assert_eq!(
        svc.set_autopilot(&owner(), &space, true).await,
        Err(BackendError::Refused(AUTOPILOT_OTHER_MACHINE.into()))
    );
    assert!(rec.actions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_task_says_if_its_agent_runs_and_has_no_time_of_zero() {
    let frames = [
        r#"{"type":"hello","version":"3.0.0"}"#.to_string(),
        json!({"type": "snapshot", "snapshot": {
            "places": [],
            "tasks": [
                {"id": "T-1", "name": "a", "place": "s", "status": "work", "at": 0,
                 "agent": {"chat": "T-1/worker", "running": true}},
                {"id": "T-2", "name": "b", "place": "s", "status": "need", "at": 1797644757898u64,
                 "agent": {"chat": "T-2/worker", "running": false}}
            ]
        }})
        .to_string(),
    ];
    let svc = HerdrService::from_frames(owner(), "/h".into(), &frames, Arc::new(Rec::default()));
    let tasks = svc.overview(&owner()).await.unwrap().tasks;
    assert!(tasks[0].agent_running);
    assert_eq!(tasks[0].updated_at, None);
    assert!(!tasks[1].agent_running);
    assert!(tasks[1].updated_at.is_some());
}

#[tokio::test]
async fn autopilot_returns_once_the_overview_shows_it() {
    let rec = Arc::new(Rec::default());
    let svc = Arc::new(HerdrService::from_frames(
        owner(),
        "/home/test".into(),
        &frames(),
        rec.clone(),
    ));
    let space = svc.overview(&owner()).await.unwrap().spaces[0].id.clone();
    assert!(!svc.overview(&owner()).await.unwrap().spaces[0].autopilot);

    let call = tokio::spawn({
        let (svc, space) = (svc.clone(), space.clone());
        async move { svc.set_autopilot(&owner(), &space, true).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        !call.is_finished(),
        "returned while the old value still showed"
    );

    let snapshot = v2_frames()
        .into_iter()
        .find(|l| l.contains(r#""type":"snapshot""#) || l.contains(r#""type": "snapshot""#))
        .unwrap();
    svc.feed_frame(&snapshot);
    tokio::time::timeout(Duration::from_secs(2), call)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(svc.overview(&owner()).await.unwrap().spaces[0].autopilot);
}

#[tokio::test]
async fn other_major_version_is_shown_as_wrong_version() {
    let rec = Arc::new(Rec::default());
    let svc = HerdrService::from_frames(
        owner(),
        "/h".into(),
        &[r#"{"type":"hello","version":"4.0.0"}"#.to_string()],
        rec,
    );
    assert!(matches!(svc.health().await, Health::WrongVersion { .. }));
    assert!(matches!(
        svc.overview(&owner()).await,
        Err(BackendError::WrongVersion(_))
    ));
}

/// Negative control 1: a reply cut off after the request gives Uncertain and one request on the wire.
#[tokio::test]
async fn control1_cutoff_reply_gives_uncertain_and_single_request() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = hits.clone();
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        while let Ok((mut c, _)) = l.accept().await {
            hits_srv.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf).await;
            // Drop immediately without sending any reply.
            drop(c);
        }
    });
    let h = HttpActions::new(port, Token::new("tok"));
    let err = h
        .action(json!({"type": "send", "chat": "p:s1", "text": "hi"}))
        .await
        .unwrap_err();
    assert_eq!(err, BackendError::Uncertain);
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // A truncated HTTP body (Content-Length unsatisfied) also yields Uncertain and 1 request.
    let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port2 = l2.local_addr().unwrap().port();
    let hits2 = Arc::new(AtomicUsize::new(0));
    let hits2_srv = hits2.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        while let Ok((mut c, _)) = l2.accept().await {
            hits2_srv.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf).await;
            let _ = c
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n{\"ok\":")
                .await;
            drop(c);
        }
    });
    let h2 = HttpActions::new(port2, Token::new("tok"));
    let err2 = h2
        .action(json!({"type": "stop", "chat": "p:s1"}))
        .await
        .unwrap_err();
    assert_eq!(err2, BackendError::Uncertain);
    assert_eq!(hits2.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn connect_failure_gives_down_and_reply_timeout_gives_uncertain() {
    // Closed port -> failure before request is written -> Down.
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_port = l.local_addr().unwrap().port();
    drop(l);
    let h_down = HttpActions::with_timeouts(
        closed_port,
        Token::new("tok"),
        Duration::from_millis(200),
        Duration::from_millis(200),
    );
    assert_eq!(
        h_down.action(json!({"type": "stop"})).await.unwrap_err(),
        BackendError::Down
    );

    // Server reads request and stalls past reply_timeout -> Uncertain and 1 request.
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = hits.clone();
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        if let Ok((mut c, _)) = l.accept().await {
            hits_srv.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
    let h_slow = HttpActions::with_timeouts(
        port,
        Token::new("tok"),
        Duration::from_millis(200),
        Duration::from_millis(100),
    );
    assert_eq!(
        h_slow.action(json!({"type": "stop"})).await.unwrap_err(),
        BackendError::Uncertain
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

/// Negative control 2: an ok:false reply with no error text gives Refused.
#[tokio::test]
async fn control2_ok_false_without_error_text_gives_refused() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut c, _) = l.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = c.read(&mut buf).await;
        let body = r#"{"ok":false}"#;
        let _ = c
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
    });
    let h = HttpActions::new(port, Token::new("tok"));
    let err = h
        .action(json!({"type": "stop", "chat": "p:s1"}))
        .await
        .unwrap_err();
    match err {
        BackendError::Refused(why) => assert!(!why.trim().is_empty()),
        other => panic!("expected Refused, got {other:?}"),
    }
}

/// Negative control 3: an answer that was not offered never reaches the service.
#[tokio::test]
async fn control3_unoffered_answer_never_reaches_service() {
    let rec = Arc::new(Rec::default());
    let svc = HerdrService::from_frames(
        owner(),
        PathBuf::from("/home/test"),
        &v2_frames(),
        rec.clone(),
    );
    let err = svc
        .answer_ask(
            &owner(),
            "ask-q1",
            AskAnswer::Answers(vec![QuestionAnswer::Picked(vec![5])]),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, BackendError::Refused(_)));
    assert!(
        rec.actions.lock().unwrap().is_empty(),
        "unoffered choice must never reach the service"
    );
}

/// Negative control 4: Deny sent to a question is refused before anything is sent.
#[tokio::test]
async fn control4_deny_sent_to_question_is_refused() {
    let rec = Arc::new(Rec::default());
    let svc = HerdrService::from_frames(
        owner(),
        PathBuf::from("/home/test"),
        &v2_frames(),
        rec.clone(),
    );
    let err = svc
        .answer_ask(&owner(), "ask-q1", AskAnswer::Deny)
        .await
        .unwrap_err();
    assert!(matches!(err, BackendError::Refused(_)));
    assert!(
        rec.actions.lock().unwrap().is_empty(),
        "Deny on a question must never reach the service"
    );
}

/// Streaming artifact_file decodes chunked HTTP responses without buffering the full body.
#[tokio::test]
async fn artifact_file_streams_chunked_png_and_refuses_svg() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let png_payload = {
        let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
        p.extend_from_slice(&vec![0x42u8; 32_768]);
        p
    };
    let expected = png_payload.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for _ in 0..2 {
            let (mut c, _) = l.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let n = c.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            if req.contains("evil.svg") {
                let body = b"<svg><script>alert(1)</script></svg>";
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                let _ = c.write_all(head.as_bytes()).await;
                let _ = c.write_all(body).await;
            } else {
                let _ = c
                    .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                    .await;
                for part in png_payload.chunks(5000) {
                    let hdr = format!("{:x}\r\n", part.len());
                    let _ = c.write_all(hdr.as_bytes()).await;
                    let _ = c.write_all(part).await;
                    let _ = c.write_all(b"\r\n").await;
                }
                let _ = c.write_all(b"0\r\n\r\n").await;
            }
        }
    });

    let http = Arc::new(HttpActions::new(port, Token::new("tok")));
    let svc = HerdrService::from_frames(owner(), PathBuf::from("/home/test"), &v2_frames(), http);

    let file = svc
        .artifact_file(&owner(), "art-1", 2, "shot.png")
        .await
        .unwrap();
    assert_eq!(file.image_type, ImageType::Png);
    let got = file.read_all().await.unwrap();
    assert_eq!(got, expected);

    // SVG renamed or served with image/png header is still refused by magic-byte sniffing.
    let err = svc
        .artifact_file(&owner(), "art-1", 2, "evil.svg")
        .await
        .unwrap_err();
    assert!(matches!(err, BackendError::Refused(_)));
}

#[test]
fn recipe_parser_handles_all_17_block_types_and_unknown() {
    let raw = json!({
        "recipe": 1,
        "blocks": [
            {"id": "h1", "type": "heading", "text": "Title", "level": 1},
            {"type": "text", "md": "**bold**"},
            {"type": "list", "items": ["a", "b"], "ordered": true},
            {"type": "table", "columns": ["Col", {"label": "Num", "align": "right"}], "rows": [["x", 42]]},
            {"type": "chart", "kind": "bar", "labels": ["Q1"], "series": [{"name": "S", "values": [1.5]}]},
            {"type": "stats", "items": [{"label": "Pass", "value": 17, "note": "all"}]},
            {"type": "image", "src": "a.png", "caption": "cap", "w": 100, "h": 50},
            {"type": "pair", "before": {"src": "b.png"}, "after": {"src": "a.png", "caption": "after"}},
            {"type": "code", "text": "echo hi", "lang": "sh"},
            {"type": "callout", "tone": "warn", "title": "Note", "md": "careful"},
            {"type": "columns", "columns": [[{"type": "text", "md": "left"}], [{"type": "divider"}]]},
            {"type": "tabs", "tabs": [{"label": "Tab 1", "blocks": [{"type": "text", "md": "in tab"}]}]},
            {"type": "details", "summary": "More", "blocks": [{"type": "text", "md": "hidden"}]},
            {"type": "divider"},
            {"type": "choice", "question": "Ship?", "options": [{"label": "Yes", "description": "now"}]},
            {"type": "form", "title": "Feedback", "fields": [{"name": "f", "label": "F", "kind": "select", "options": ["1", "2"]}], "submit": "Send"},
            {"type": "button", "label": "Go", "reply": "go"},
            {"type": "chart", "kind": "radar", "labels": ["A"], "series": []},
            {"type": "brand-new-block", "foo": "bar"}
        ]
    });
    let parsed = recipe::parse_recipe(&raw).unwrap();
    assert_eq!(parsed.version, 1);
    assert_eq!(parsed.blocks.len(), 19);
    assert!(matches!(
        parsed.blocks[17].kind,
        BlockKind::Unknown { ref block_type } if block_type == "chart"
    ));
    assert!(matches!(
        parsed.blocks.last().unwrap().kind,
        BlockKind::Unknown { ref block_type } if block_type == "brand-new-block"
    ));
}

#[tokio::test]
async fn plain_text_400_refusal_keeps_service_message() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut c, _) = l.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = c.read(&mut buf).await;
        let body = "Too long to show here in full: answer it in the terminal.";
        let _ = c
            .write_all(
                format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
    });
    let h = HttpActions::new(port, Token::new("tok"));
    let err = h
        .action(json!({"type": "answer", "question": "q1", "choice": 0}))
        .await
        .unwrap_err();
    assert_eq!(
        err,
        BackendError::Refused("Too long to show here in full: answer it in the terminal.".into())
    );
}

#[tokio::test]
async fn artifact_file_times_out_during_sniff_and_detects_truncated_content_length() {
    // 1. Server sends headers then stalls before body bytes -> Uncertain on reply_timeout.
    let l1 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port1 = l1.local_addr().unwrap().port();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        if let Ok((mut c, _)) = l1.accept().await {
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf).await;
            let _ = c
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n")
                .await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
    let http1 = Arc::new(HttpActions::with_timeouts(
        port1,
        Token::new("tok"),
        Duration::from_millis(200),
        Duration::from_millis(100),
    ));
    let svc1 = HerdrService::from_frames(owner(), PathBuf::from("/home/test"), &v2_frames(), http1);
    assert_eq!(
        svc1.artifact_file(&owner(), "art-1", 2, "shot.png")
            .await
            .unwrap_err(),
        BackendError::Uncertain
    );

    // 2. Server declares Content-Length: 100 but closes after 16 bytes -> UnexpectedEof on stream.
    let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port2 = l2.local_addr().unwrap().port();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        if let Ok((mut c, _)) = l2.accept().await {
            let mut buf = [0u8; 4096];
            let _ = c.read(&mut buf).await;
            let _ = c
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n\x89PNG\r\n\x1a\n12345678",
                )
                .await;
            drop(c);
        }
    });
    let http2 = Arc::new(HttpActions::new(port2, Token::new("tok")));
    let svc2 = HerdrService::from_frames(owner(), PathBuf::from("/home/test"), &v2_frames(), http2);
    let file = svc2
        .artifact_file(&owner(), "art-1", 2, "shot.png")
        .await
        .unwrap();
    assert_eq!(file.image_type, ImageType::Png);
    let err = file.read_all().await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof);
}

#[test]
fn waiting_message_in_chat_frame_parses_as_unsettled() {
    let raw = json!({
        "key": "p:space-1",
        "cli": "claude",
        "working": false,
        "finished": false,
        "messages": [
            {"id": "m1", "who": "agent", "text": "Done."},
            {"id": "m2", "who": "you", "text": "Queued follow-up", "waiting": true}
        ]
    });
    let parsed = moss_agent_backend::herdr::chat::parse_chat(&raw).unwrap();
    assert!(parsed.messages[0].settled);
    assert!(!parsed.messages[1].settled);
}

const SECRET: &str = "tok-SECRET-0123456789";

#[tokio::test]
async fn token_never_shows_in_debug_or_errors() {
    let t = Token::new(SECRET);
    assert!(!format!("{t:?}").contains(SECRET));
    // A fake service that checks the header, then answers with an error body.
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(String::new()));
    let s2 = seen.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut c, _) = l.accept().await.unwrap();
        let mut buf = vec![0u8; 8192];
        let n = c.read(&mut buf).await.unwrap();
        *s2.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).to_string();
        let body = r#"{"error":"nope"}"#;
        let _ = c
            .write_all(
                format!(
                    "HTTP/1.1 400 Bad Request\r\ncontent-length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
    });
    let h = HttpActions::new(port, t);
    assert!(!format!("{h:?}").contains(SECRET));
    let err = h.action(json!({"type": "send"})).await.unwrap_err();
    assert!(!format!("{err:?} {err}").contains(SECRET));
    let req = seen.lock().unwrap().clone();
    assert!(
        req.contains(&format!("Authorization: Bearer {SECRET}")),
        "the service must receive the token"
    );
    assert!(req.contains(&format!("Host: 127.0.0.1:{port}")));
    assert!(!req.to_lowercase().contains("origin:"));
}

#[tokio::test]
async fn non_live_coordinator_chat_returns_not_found_immediately() {
    let (svc, _) = service();
    // space-8 in frames.jsonl has assistantTab.live = false.
    let err = svc
        .chat(&owner(), &ChatKey("p:space-8".into()))
        .await
        .unwrap_err();
    assert!(
        matches!(err, BackendError::NotFound),
        "expected NotFound for non-live coordinator, got {err:?}"
    );
}

#[tokio::test]
async fn sending_to_a_stopped_coordinator_reaches_the_service() {
    let (svc, rec) = service();
    // space-8 has assistantTab.live = false, and this send is what starts it.
    let key = ChatKey("p:space-8".into());
    svc.send(&owner(), &key, "start").await.expect("send");
    assert_eq!(
        rec.actions.lock().unwrap().last(),
        Some(&json!({"type": "send", "chat": "p:space-8", "text": "start"}))
    );
}

#[tokio::test]
async fn watching_identical_keys_keeps_watch_list_stable() {
    let (svc, _) = service();
    let keys = vec![ChatKey("p:space-1".into()), ChatKey("p:space-2".into())];
    svc.watch(&owner(), &keys).await.unwrap();
    let first = svc.watching();
    svc.watch(&owner(), &keys).await.unwrap();
    assert_eq!(svc.watching(), first);
}

/// Frames whose pending requests are `needs`, on top of the v2 fixture.
fn frames_with_needs(needs: Value) -> Vec<String> {
    let mut raw = v2_frames();
    let line = raw
        .iter_mut()
        .find(|l| l.contains(r#""type":"snapshot""#) || l.contains(r#""type": "snapshot""#))
        .unwrap();
    let mut v: Value = serde_json::from_str(line).unwrap();
    v["snapshot"]["needs"] = needs;
    *line = v.to_string();
    raw
}

fn card(id: &str, question: Value) -> Value {
    json!({"id": id, "chat": "p:space-1", "place": "space-1", "at": 1u64, "question": question})
}

fn permission_card(id: &str, plan: &str, choices: Value) -> Value {
    card(
        id,
        json!({"title": "Run: x", "kind": "Question", "plan": plan, "choices": choices}),
    )
}

const CUT: &str =
    "```text\nx\n```\n\nSome of it is too long for the chat; the terminal shows it all.";

fn adapter(needs: Value) -> (HerdrService, Arc<Rec>) {
    let rec = Arc::new(Rec::default());
    let svc = HerdrService::from_frames(
        owner(),
        PathBuf::from("/home/test"),
        &frames_with_needs(needs),
        rec.clone(),
    );
    (svc, rec)
}

#[tokio::test]
async fn a_permissions_words_lose_only_the_services_code_fence() {
    let allow_deny = json!([{"label": "Allow"}, {"label": "Deny"}]);
    let cases = [
        ("```text\ntouch a\n```", "touch a"),
        ("````text\necho '```'\n````", "echo '```'"),
        (
            CUT,
            "x\n\nSome of it is too long for the chat; the terminal shows it all.",
        ),
        (
            "```text\ntouch a\n```\nrm -r b",
            "```text\ntouch a\n```\nrm -r b",
        ),
        ("```sh\ntouch a\n```", "```sh\ntouch a\n```"),
    ];
    for (plan, shown) in cases {
        let (svc, _) = adapter(json!([permission_card("p", plan, allow_deny.clone())]));
        let asks = svc.asks(&owner()).await.unwrap();
        assert_eq!(asks[0].text, format!("Run: x\n\n{shown}"), "{plan:?}");
    }
}

#[tokio::test]
async fn a_cut_short_request_is_not_approved_but_can_be_rejected() {
    let allow_deny = json!([{"label": "Allow"}, {"label": "Deny"}]);
    let (svc, rec) = adapter(json!([permission_card("cut", CUT, allow_deny)]));
    assert!(svc.asks(&owner()).await.unwrap()[0].cut);
    let err = svc
        .answer_ask(&owner(), "cut", AskAnswer::Allow)
        .await
        .unwrap_err();
    assert!(matches!(err, BackendError::Refused(_)));
    assert!(rec.actions.lock().unwrap().is_empty());
    svc.answer_ask(&owner(), "cut", AskAnswer::Deny)
        .await
        .unwrap();
    assert_eq!(
        rec.actions.lock().unwrap()[0],
        json!({"type": "answer", "question": "cut", "choice": 1})
    );
}

#[tokio::test]
async fn a_permission_card_is_answered_by_the_position_of_the_offered_label() {
    let (svc, rec) = adapter(json!([
        permission_card(
            "swapped",
            "x",
            json!([{"label": "Deny"}, {"label": "Allow"}])
        ),
        permission_card(
            "odd",
            "x",
            json!([{"label": "Allow always"}, {"label": "Deny"}])
        ),
    ]));
    for (id, answer) in [
        ("swapped", AskAnswer::Allow),
        ("swapped", AskAnswer::Deny),
        ("odd", AskAnswer::Allow),
    ] {
        let err = svc.answer_ask(&owner(), id, answer).await.unwrap_err();
        assert!(matches!(err, BackendError::Refused(_)), "{id}");
    }
    assert!(rec.actions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_questions_choices_keep_their_description_and_recommendation() {
    let question = json!({"title": "Clean up?", "kind": "Question", "other": true, "choices": [
        {"label": "Yes", "description": "Also deletes the database", "recommended": true},
        {"label": "No"},
    ]});
    let (svc, _) = adapter(json!([card("q", question)]));
    let asks = svc.asks(&owner()).await.unwrap();
    let notes = &asks[0].questions[0].notes;
    assert_eq!(notes[0].description, "Also deletes the database");
    assert!(notes[0].recommended);
    assert_eq!(notes[1].description, "");
    assert!(!notes[1].recommended);
}

#[tokio::test]
async fn a_later_question_that_needs_a_secret_leaves_the_card_to_the_window() {
    let question = json!({"title": "2 questions", "kind": "Question", "other": true, "choices": [],
    "parts": [
        {"title": "First?", "choices": [{"label": "A"}]},
        {"title": "Second?", "choices": [{"label": "B", "need": {"kind": "secret"}}]},
    ]});
    let (svc, _) = adapter(json!([card("q", question)]));
    assert!(svc.asks(&owner()).await.unwrap()[0].window_only);
}

#[tokio::test]
async fn a_cut_short_plan_is_marked_and_not_approved() {
    let plan = json!({"title": "Plan to approve", "kind": "Plan",
        "plan": "Step 1\n\nSome of it is too long for the chat; the terminal shows it all.",
        "choices": [{"label": "Approve"}, {"label": "Keep planning"}]});
    let (svc, rec) = adapter(json!([card("p", plan)]));
    assert!(svc.asks(&owner()).await.unwrap()[0].cut);
    let err = svc
        .answer_ask(&owner(), "p", AskAnswer::ApprovePlan)
        .await
        .unwrap_err();
    assert!(matches!(err, BackendError::Refused(_)));
    assert!(rec.actions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_choice_that_needs_a_secret_or_detail_is_left_to_the_herdr_window() {
    let question = |need: Value| {
        card(
            "q",
            json!({"title": "Which?", "kind": "Question", "other": true,
                   "choices": [{"label": "A", "need": need}]}),
        )
    };
    for need in [
        json!({"kind": "secret", "name": "KEY"}),
        json!({"kind": "text", "label": "Link"}),
    ] {
        let (svc, rec) = adapter(json!([question(need)]));
        assert!(svc.asks(&owner()).await.unwrap()[0].window_only);
        let answer = AskAnswer::Answers(vec![QuestionAnswer::Picked(vec![0])]);
        let err = svc.answer_ask(&owner(), "q", answer).await.unwrap_err();
        assert!(matches!(err, BackendError::Refused(_)));
        assert!(rec.actions.lock().unwrap().is_empty());
    }
}

struct Gone;

#[async_trait::async_trait]
impl Actions for Gone {
    async fn action(&self, _body: Value) -> Result<Value, BackendError> {
        Err(BackendError::Refused(
            "That question was already answered or closed, so nothing was sent.".into(),
        ))
    }

    async fn health(&self) -> Result<Value, BackendError> {
        Ok(json!({}))
    }
}

#[tokio::test]
async fn an_answer_that_arrives_late_reads_as_gone() {
    let allow_deny = json!([{"label": "Allow"}, {"label": "Deny"}]);
    let svc = HerdrService::from_frames(
        owner(),
        PathBuf::from("/home/test"),
        &frames_with_needs(json!([permission_card("late", "x", allow_deny)])),
        Arc::new(Gone),
    );
    assert_eq!(
        svc.answer_ask(&owner(), "late", AskAnswer::Deny)
            .await
            .err(),
        Some(BackendError::NotFound)
    );
}
