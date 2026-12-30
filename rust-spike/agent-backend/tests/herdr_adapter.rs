use moss_agent_backend::contract::*;
use moss_agent_backend::herdr::actions::{Actions, HttpActions};
use moss_agent_backend::herdr::{snapshot, HerdrService, Token, WATCH_LIMIT};
use moss_agent_backend::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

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
struct Rec(Mutex<Vec<Value>>);

#[async_trait::async_trait]
impl Actions for Rec {
    async fn action(&self, body: Value) -> Result<Value, BackendError> {
        self.0.lock().unwrap().push(body);
        Ok(json!({"ok": true}))
    }
    async fn health(&self) -> Result<Value, BackendError> {
        Ok(json!({"ok": true}))
    }
}

fn service() -> (HerdrService, Arc<Rec>) {
    let rec = Arc::new(Rec::default());
    (
        HerdrService::from_frames(owner(), PathBuf::from("/home/test"), &frames(), rec.clone()),
        rec,
    )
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
    let sent = rec.0.lock().unwrap().clone();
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
async fn accept_refuses_a_task_that_is_not_ready() {
    let (svc, rec) = service();
    let ov = svc.overview(&owner()).await.unwrap();
    let todo = ov.tasks.iter().find(|t| t.status == Status::ToDo).unwrap();
    assert!(matches!(
        svc.accept(&owner(), &todo.reference, None).await,
        Err(BackendError::Refused(_))
    ));
    assert!(rec.0.lock().unwrap().is_empty());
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
    let h = HttpActions { port, token: t };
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
async fn watching_identical_keys_keeps_watch_list_stable() {
    let (svc, _) = service();
    let keys = vec![ChatKey("p:space-1".into()), ChatKey("p:space-2".into())];
    svc.watch(&owner(), &keys).await.unwrap();
    let first = svc.watching();
    svc.watch(&owner(), &keys).await.unwrap();
    assert_eq!(svc.watching(), first);
}
