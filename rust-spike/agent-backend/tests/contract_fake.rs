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
        autopilot: false,
        status: CoordinatorStatus::Idle,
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
        agent_running: false,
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

#[tokio::test]
async fn fake_passes_v2_contract() {
    let local_space = Space {
        id: SpaceId("s1".into()),
        name: "Local".into(),
        machine: "here".into(),
        coordinator: Some(ChatKey("p:s1".into())),
        folder: Some("/abs/path".into()),
        coordinator_running: true,
        autopilot: false,
        status: CoordinatorStatus::Idle,
    };
    let remote_space = Space {
        id: SpaceId("there/s2".into()),
        name: "Remote".into(),
        machine: "there".into(),
        coordinator: Some(ChatKey("p:there:s2".into())),
        folder: None,
        coordinator_running: false,
        autopilot: false,
        status: CoordinatorStatus::Idle,
    };
    let todo = Task {
        reference: "T-1".into(),
        title: "Todo task".into(),
        space: SpaceId("s1".into()),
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
    let ready = Task {
        reference: "T-2".into(),
        title: "Ready task".into(),
        space: SpaceId("s1".into()),
        status: Status::Ready,
        status_line: None,
        progress: Some(100),
        needs: None,
        chat: Some(ChatKey("T-2/worker".into())),
        updated_at: None,
        done_at: None,
        agent_running: true,
        summary: Some("Done".into()),
    };
    let art = Artifact {
        id: "art-1".into(),
        title: "Proof".into(),
        space: SpaceId("s1".into()),
        at: SystemTime::UNIX_EPOCH,
        by: "Claude Code".into(),
        version: 2,
        machine: None,
    };
    let ov = Overview {
        machines: vec![
            Machine {
                id: "here".into(),
                label: "This computer".into(),
                online: true,
            },
            Machine {
                id: "there".into(),
                label: "Remote".into(),
                online: true,
            },
        ],
        spaces: vec![local_space, remote_space],
        tasks: vec![todo, ready],
        artifacts: vec![art],
    };
    let working_chat = Chat {
        key: ChatKey("T-2/worker".into()),
        program: Some("claude".into()),
        messages: vec![msg("m1", false)],
        working: true,
        finished: false,
    };
    let b = FakeBackend::new(owner(1), ov, vec![working_chat]);
    b.set_local_machine("here");
    b.set_task_detail("T-1", "Original brief", false, vec![]);
    b.set_evidence(
        "T-2",
        TaskEvidence {
            summary: "All tests pass".into(),
            details: "- Built v2 seam".into(),
            proof: Some("art-1".into()),
        },
    );
    b.set_asks(vec![
        Ask {
            id: "ask-perm".into(),
            chat: ChatKey("p:s1".into()),
            task: None,
            at: Some(SystemTime::UNIX_EPOCH),
            kind: AskKind::Permission,
            text: "Run command\n\n```text\ntouch x\n```".into(),
            questions: vec![],
            cut: false,
            window_only: false,
        },
        Ask {
            id: "ask-q1".into(),
            chat: ChatKey("p:s1".into()),
            task: None,
            at: Some(SystemTime::UNIX_EPOCH),
            kind: AskKind::Question,
            text: "Which colour?".into(),
            questions: vec![AskQuestion {
                text: "Which colour?".into(),
                choices: vec!["Red".into(), "Blue".into()],
                notes: vec![],
                many: false,
            }],
            cut: false,
            window_only: false,
        },
        Ask {
            id: "ask-q2".into(),
            chat: ChatKey("p:s1".into()),
            task: None,
            at: Some(SystemTime::UNIX_EPOCH),
            kind: AskKind::Question,
            text: "2 questions".into(),
            questions: vec![
                AskQuestion {
                    text: "Pick one".into(),
                    choices: vec!["A".into(), "B".into()],
                    notes: vec![],
                    many: false,
                },
                AskQuestion {
                    text: "Any note?".into(),
                    choices: vec!["None".into()],
                    notes: vec![],
                    many: false,
                },
            ],
            cut: false,
            window_only: false,
        },
        Ask {
            id: "ask-plan".into(),
            chat: ChatKey("p:s1".into()),
            task: None,
            at: Some(SystemTime::UNIX_EPOCH),
            kind: AskKind::Plan,
            text: "Approve plan\n\n1. Step one".into(),
            questions: vec![],
            cut: false,
            window_only: false,
        },
        Ask {
            id: "ask-secret".into(),
            chat: ChatKey("p:s1".into()),
            task: None,
            at: Some(SystemTime::UNIX_EPOCH),
            kind: AskKind::Secret,
            text: "API_KEY: Needed for test".into(),
            questions: vec![],
            cut: false,
            window_only: false,
        },
    ]);
    b.set_recipe(
        "art-1",
        2,
        Recipe {
            version: 1,
            blocks: vec![RecipeBlock {
                id: Some("b1".into()),
                kind: BlockKind::Image(RecipeImage {
                    src: "shot.png".into(),
                    caption: Some("Screenshot".into()),
                    width: None,
                    height: None,
                }),
            }],
        },
    );
    b.set_artifact_file(
        "art-1",
        2,
        "shot.png",
        b"\x89PNG\r\n\x1a\nfake-png".to_vec(),
    );
    b.set_artifact_file("art-1", 2, "bad.svg", b"<svg></svg>".to_vec());

    let script = ContractV2Script {
        owner: owner(1),
        stranger: owner(2),
        local_space: SpaceId("s1".into()),
        remote_space: SpaceId("there/s2".into()),
        missing_space: SpaceId("missing".into()),
        todo_task: "T-1".into(),
        ready_task: "T-2".into(),
        working_chat: ChatKey("T-2/worker".into()),
        missing_chat: ChatKey("nope".into()),
        permission_ask: "ask-perm".into(),
        single_question_ask: "ask-q1".into(),
        multi_question_ask: "ask-q2".into(),
        plan_ask: "ask-plan".into(),
        secret_ask: "ask-secret".into(),
        artifact_id: "art-1".into(),
        artifact_version: 2,
        image_file: "shot.png".into(),
        svg_file: "bad.svg".into(),
    };
    run_contract_v2(&b, &script).await;
    assert_eq!(b.stopped(), vec![ChatKey("T-2/worker".into())]);
    assert_eq!(b.answered_asks().len(), 4);
    assert_eq!(b.artifact_replies().len(), 1);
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
