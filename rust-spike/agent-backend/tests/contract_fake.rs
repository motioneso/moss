use moss_agent_backend::contract::*;
use moss_agent_backend::fake::FakeBackend;
use moss_agent_backend::*;
use std::time::SystemTime;

fn owner(n: u128) -> OwnerId {
    OwnerId(uuid::Uuid::from_u128(n))
}

fn msg(id: &str, settled: bool) -> Message {
    Message {
        id: id.into(),
        sender: Sender::Agent,
        kind: MessageKind::Text,
        text: "t".into(),
        at: Some(SystemTime::UNIX_EPOCH),
        settled,
    }
}

fn fixture(
    working: bool,
    last_settled: bool,
    folder: Option<&str>,
    machine: &str,
) -> (FakeBackend, ContractScript) {
    let space = Space {
        id: SpaceId("s1".into()),
        name: "n".into(),
        machine: machine.into(),
        coordinator: None,
        folder: folder.map(Into::into),
        coordinator_running: true,
    };
    let task = Task {
        reference: "T-1".into(),
        title: "t".into(),
        space: SpaceId("s1".into()),
        status: Status::Ready,
        status_line: None,
        progress: None,
        needs: None,
        chat: None,
        updated_at: None,
        done_at: None,
        summary: None,
    };
    let ov = Overview {
        machines: vec![],
        spaces: vec![space],
        tasks: vec![task],
        artifacts: vec![],
    };
    let key = ChatKey("c1".into());
    let chat = Chat {
        key: key.clone(),
        program: None,
        messages: vec![msg("a", true), msg("b", last_settled)],
        working,
        finished: false,
    };
    let b = FakeBackend::new(owner(1), ov, vec![chat]);
    let s = ContractScript {
        owner: owner(1),
        stranger: owner(2),
        local_machine: "here".into(),
        chat: key,
        missing_chat: ChatKey("nope".into()),
        writes: true,
        ready_task: Some("T-1".into()),
    };
    (b, s)
}

#[tokio::test]
async fn fake_passes_contract() {
    let (b, s) = fixture(true, false, Some("/abs/path"), "here");
    run_contract(&b, &s).await;
    assert_eq!(b.sent().len(), 1);
    assert_eq!(b.accepted().len(), 1);
}

#[tokio::test]
#[should_panic(expected = "settled flag")]
async fn streaming_message_marked_settled_fails() {
    let (b, s) = fixture(true, true, None, "here");
    run_contract(&b, &s).await;
}

#[tokio::test]
#[should_panic(expected = "folder must be absolute")]
async fn relative_folder_fails() {
    let (b, s) = fixture(false, true, Some("rel/path"), "here");
    run_contract(&b, &s).await;
}

#[tokio::test]
#[should_panic(expected = "remote space")]
async fn remote_folder_fails() {
    let (b, s) = fixture(false, true, Some("/abs"), "elsewhere");
    run_contract(&b, &s).await;
}

#[tokio::test]
async fn wrong_owner_refused_everywhere() {
    let (b, s) = fixture(false, true, None, "here");
    assert_eq!(
        b.overview(&s.stranger).await.err(),
        Some(BackendError::WrongOwner)
    );
    assert_eq!(
        b.send(&s.stranger, &s.chat, "x").await.err(),
        Some(BackendError::WrongOwner)
    );
    assert!(b.sent().is_empty());
}

/// The seam crate's own types name no herdr shape and its manifest names no herdr crate.
#[test]
fn seam_has_no_herdr_leak() {
    let toml = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let deps = toml.split("[dependencies]").nth(1).unwrap();
    assert!(!deps.to_lowercase().contains("herdr"));
    let lib = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))
        .unwrap()
        .to_lowercase();
    let lib: String = lib.lines().filter(|l| !l.starts_with("pub mod")).collect();
    assert!(!lib.contains("herdr") && !lib.contains("shepherdr"));
}
