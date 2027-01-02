//! The suite every implementation must pass.

use crate::*;

/// What the suite needs to know about the backend under test.
pub struct ContractScript {
    pub owner: OwnerId,
    pub stranger: OwnerId,
    /// The machine id this server runs on.
    pub local_machine: String,
    /// A chat that exists.
    pub chat: ChatKey,
    pub missing_chat: ChatKey,
    /// Also exercise send and accept (off for a read-only run).
    pub writes: bool,
    /// A Ready task for accept, when `writes` is on.
    pub ready_task: Option<String>,
}

pub async fn run_contract(b: &dyn AgentBackend, s: &ContractScript) {
    // A call naming another owner is refused by every method.
    assert_eq!(
        b.overview(&s.stranger).await.err(),
        Some(BackendError::WrongOwner),
        "overview"
    );
    assert_eq!(
        b.chat(&s.stranger, &s.chat).await.err(),
        Some(BackendError::WrongOwner),
        "chat"
    );
    assert_eq!(
        b.watch(&s.stranger, &[]).await.err(),
        Some(BackendError::WrongOwner),
        "watch"
    );
    assert_eq!(
        b.send(&s.stranger, &s.chat, "x").await.err(),
        Some(BackendError::WrongOwner),
        "send"
    );
    assert_eq!(
        b.accept(&s.stranger, "none", None).await.err(),
        Some(BackendError::WrongOwner),
        "accept"
    );

    let ov = b.overview(&s.owner).await.expect("overview for owner");
    for sp in &ov.spaces {
        match &sp.folder {
            Some(f) => {
                assert!(
                    f.is_absolute(),
                    "folder must be absolute: space {}",
                    sp.id.0
                );
                assert_eq!(
                    sp.machine, s.local_machine,
                    "folder set for a remote space {}",
                    sp.id.0
                );
            }
            None => {}
        }
    }

    let chat = b.chat(&s.owner, &s.chat).await.expect("chat");
    let n = chat.messages.len();
    for (i, m) in chat.messages.iter().enumerate() {
        let last = i + 1 == n;
        let expect_settled = !(chat.working && last);
        assert_eq!(m.settled, expect_settled, "settled flag, message {i}");
        assert!(!m.id.is_empty(), "message id");
    }
    // Ids come from the backend, not position: two reads agree.
    let again = b.chat(&s.owner, &s.chat).await.expect("chat again");
    let ids: Vec<_> = chat.messages.iter().map(|m| &m.id).collect();
    let ids2: Vec<_> = again.messages.iter().map(|m| &m.id).collect();
    assert_eq!(ids, ids2, "ids stable across reads");

    assert_eq!(
        b.chat(&s.owner, &s.missing_chat).await.err(),
        Some(BackendError::NotFound)
    );
    b.watch(&s.owner, &[s.chat.clone()]).await.expect("watch");

    if s.writes {
        assert_eq!(
            b.send(&s.owner, &s.missing_chat, "x").await.err(),
            Some(BackendError::NotFound)
        );
        b.send(&s.owner, &s.chat, "hello").await.expect("send");
        assert_eq!(
            b.accept(&s.owner, "no-such-task", None).await.err(),
            Some(BackendError::NotFound)
        );
        if let Some(t) = &s.ready_task {
            b.accept(&s.owner, t, Some("ok")).await.expect("accept");
        }
    }
}

/// What the version 2 contract suite needs to know about the backend under test.
pub struct ContractV2Script {
    pub owner: OwnerId,
    pub stranger: OwnerId,
    pub local_space: SpaceId,
    pub remote_space: SpaceId,
    pub missing_space: SpaceId,
    pub todo_task: String,
    pub ready_task: String,
    pub working_chat: ChatKey,
    pub missing_chat: ChatKey,
    pub permission_ask: String,
    pub single_question_ask: String,
    pub multi_question_ask: String,
    pub plan_ask: String,
    pub secret_ask: String,
    pub artifact_id: String,
    pub artifact_version: u32,
    pub image_file: String,
    pub svg_file: String,
}

pub async fn run_contract_v2(b: &dyn AgentBackend, s: &ContractV2Script) {
    assert_eq!(SEAM_VERSION, 3);

    // Every v2 method refuses another owner before doing anything else.
    assert_eq!(
        b.task_show(&s.stranger, &s.todo_task).await.err(),
        Some(BackendError::WrongOwner),
        "task_show wrong owner"
    );
    assert_eq!(
        b.task_add(
            &s.stranger,
            &s.local_space,
            NewTask {
                title: "x".into(),
                brief: "y".into(),
                routing: None,
            }
        )
        .await
        .err(),
        Some(BackendError::WrongOwner),
        "task_add wrong owner"
    );
    assert_eq!(
        b.task_mutate(&s.stranger, &s.todo_task, TaskChange::Hold)
            .await
            .err(),
        Some(BackendError::WrongOwner),
        "task_mutate wrong owner"
    );
    assert_eq!(
        b.task_evidence(&s.stranger, &s.ready_task).await.err(),
        Some(BackendError::WrongOwner),
        "task_evidence wrong owner"
    );
    assert_eq!(
        b.stop(&s.stranger, &s.working_chat).await.err(),
        Some(BackendError::WrongOwner),
        "stop wrong owner"
    );
    assert_eq!(
        b.send_with_options(
            &s.stranger,
            &s.working_chat,
            "x",
            SendOptions { hold: false }
        )
        .await
        .err(),
        Some(BackendError::WrongOwner),
        "send_with_options wrong owner"
    );
    assert_eq!(
        b.asks(&s.stranger).await.err(),
        Some(BackendError::WrongOwner),
        "asks wrong owner"
    );
    assert_eq!(
        b.answer_ask(&s.stranger, &s.permission_ask, AskAnswer::Deny)
            .await
            .err(),
        Some(BackendError::WrongOwner),
        "answer_ask wrong owner"
    );
    assert_eq!(
        b.set_autopilot(&s.stranger, &s.local_space, true)
            .await
            .err(),
        Some(BackendError::WrongOwner),
        "set_autopilot wrong owner"
    );
    assert_eq!(
        b.artifact_get(&s.stranger, &s.artifact_id, s.artifact_version)
            .await
            .err(),
        Some(BackendError::WrongOwner),
        "artifact_get wrong owner"
    );
    assert_eq!(
        b.artifact_file(
            &s.stranger,
            &s.artifact_id,
            s.artifact_version,
            &s.image_file
        )
        .await
        .err(),
        Some(BackendError::WrongOwner),
        "artifact_file wrong owner"
    );
    assert_eq!(
        b.artifact_reply(&s.stranger, &s.artifact_id, s.artifact_version, "hi", None)
            .await
            .err(),
        Some(BackendError::WrongOwner),
        "artifact_reply wrong owner"
    );

    // task_show
    assert_eq!(
        b.task_show(&s.owner, "no-such-task").await.err(),
        Some(BackendError::NotFound),
        "task_show missing"
    );
    let detail = b
        .task_show(&s.owner, &s.todo_task)
        .await
        .expect("task_show");
    assert_eq!(detail.task.reference, s.todo_task);

    // task_add
    assert_eq!(
        b.task_add(
            &s.owner,
            &s.missing_space,
            NewTask {
                title: "x".into(),
                brief: "y".into(),
                routing: None,
            }
        )
        .await
        .err(),
        Some(BackendError::NotFound),
        "task_add missing space"
    );
    assert!(matches!(
        b.task_add(
            &s.owner,
            &s.local_space,
            NewTask {
                title: "   ".into(),
                brief: "y".into(),
                routing: None,
            }
        )
        .await,
        Err(BackendError::Refused(_))
    ));
    let added = b
        .task_add(
            &s.owner,
            &s.local_space,
            NewTask {
                title: "New v2 task".into(),
                brief: "Do the thing".into(),
                routing: None,
            },
        )
        .await
        .expect("task_add");
    assert!(!added.is_empty(), "task_add must return a task ref");

    // task_mutate
    assert_eq!(
        b.task_mutate(&s.owner, "no-such-task", TaskChange::Hold)
            .await
            .err(),
        Some(BackendError::NotFound),
        "task_mutate missing"
    );
    // Reorder refused on non-ToDo; comment refused on non-Ready; note over 1,000 chars refused.
    assert!(matches!(
        b.task_mutate(&s.owner, &s.ready_task, TaskChange::Move(Position::First))
            .await,
        Err(BackendError::Refused(_))
    ));
    assert!(matches!(
        b.task_mutate(&s.owner, &s.todo_task, TaskChange::Comment("hi".into()))
            .await,
        Err(BackendError::Refused(_))
    ));
    assert!(matches!(
        b.task_mutate(
            &s.owner,
            &s.todo_task,
            TaskChange::Note("a".repeat(MAX_NOTE_CHARS + 1))
        )
        .await,
        Err(BackendError::Refused(_))
    ));
    b.task_mutate(
        &s.owner,
        &s.todo_task,
        TaskChange::Edit("Updated brief".into()),
    )
    .await
    .expect("edit");
    b.task_mutate(
        &s.owner,
        &s.todo_task,
        TaskChange::Note("Short note".into()),
    )
    .await
    .expect("note");
    b.task_mutate(&s.owner, &s.todo_task, TaskChange::Move(Position::First))
        .await
        .expect("move first");
    b.task_mutate(&s.owner, &s.todo_task, TaskChange::Move(Position::Place(1)))
        .await
        .expect("move place");
    b.task_mutate(&s.owner, &s.todo_task, TaskChange::Hold)
        .await
        .expect("hold");
    b.task_mutate(&s.owner, &s.todo_task, TaskChange::Release)
        .await
        .expect("release");
    b.task_mutate(
        &s.owner,
        &s.ready_task,
        TaskChange::Comment("Nice work".into()),
    )
    .await
    .expect("comment");
    b.task_mutate(
        &s.owner,
        &s.ready_task,
        TaskChange::SendBack("Fix typo".into()),
    )
    .await
    .expect("send back");
    b.task_mutate(&s.owner, &s.todo_task, TaskChange::Resume)
        .await
        .expect("resume");
    b.task_mutate(&s.owner, &s.todo_task, TaskChange::Close)
        .await
        .expect("close");

    // task_evidence
    assert_eq!(
        b.task_evidence(&s.owner, "no-such-task").await.err(),
        Some(BackendError::NotFound),
        "task_evidence missing"
    );
    let ev = b
        .task_evidence(&s.owner, &s.ready_task)
        .await
        .expect("task_evidence");
    assert!(!ev.summary.is_empty(), "evidence summary");
    assert_eq!(ev.proof.as_deref(), Some(s.artifact_id.as_str()));

    // send_with_options & stop
    assert_eq!(
        b.send_with_options(&s.owner, &s.missing_chat, "hi", SendOptions { hold: false })
            .await
            .err(),
        Some(BackendError::NotFound),
        "send_with_options missing chat"
    );
    let held = b
        .send_with_options(
            &s.owner,
            &s.working_chat,
            "after turn",
            SendOptions { hold: true },
        )
        .await
        .expect("send held");
    assert_eq!(held, SendOutcome::Waiting);
    let sent = b
        .send_with_options(
            &s.owner,
            &s.working_chat,
            "now",
            SendOptions { hold: false },
        )
        .await
        .expect("send now");
    assert_eq!(sent, SendOutcome::Sent);

    assert_eq!(
        b.stop(&s.owner, &s.missing_chat).await.err(),
        Some(BackendError::NotFound),
        "stop missing chat"
    );
    b.stop(&s.owner, &s.working_chat).await.expect("stop");

    // asks & answer_ask
    let asks = b.asks(&s.owner).await.expect("asks");
    for (id, kind) in [
        (&s.permission_ask, AskKind::Permission),
        (&s.single_question_ask, AskKind::Question),
        (&s.multi_question_ask, AskKind::Question),
        (&s.plan_ask, AskKind::Plan),
        (&s.secret_ask, AskKind::Secret),
    ] {
        let found = asks
            .iter()
            .find(|a| &a.id == id)
            .unwrap_or_else(|| panic!("missing ask {id}"));
        assert_eq!(found.kind, kind, "ask kind for {id}");
    }

    // Missing ask -> NotFound.
    assert_eq!(
        b.answer_ask(&s.owner, "no-such-ask", AskAnswer::Deny)
            .await
            .err(),
        Some(BackendError::NotFound),
        "answer_ask missing"
    );
    // Secret ask -> Refused.
    assert!(matches!(
        b.answer_ask(&s.owner, &s.secret_ask, AskAnswer::Allow)
            .await,
        Err(BackendError::Refused(_))
    ));
    // Control 4: Deny sent to a question is refused.
    assert!(matches!(
        b.answer_ask(&s.owner, &s.single_question_ask, AskAnswer::Deny)
            .await,
        Err(BackendError::Refused(_))
    ));
    // Control 3: An answer that was not offered is refused.
    assert!(matches!(
        b.answer_ask(
            &s.owner,
            &s.single_question_ask,
            AskAnswer::Answers(vec![QuestionAnswer::Picked(vec![99])])
        )
        .await,
        Err(BackendError::Refused(_))
    ));
    // Wrong answer variant on a permission or empty KeepPlanning note is refused.
    assert!(matches!(
        b.answer_ask(
            &s.owner,
            &s.permission_ask,
            AskAnswer::Answers(vec![QuestionAnswer::Picked(vec![0])])
        )
        .await,
        Err(BackendError::Refused(_))
    ));
    assert!(matches!(
        b.answer_ask(&s.owner, &s.plan_ask, AskAnswer::KeepPlanning("  ".into()))
            .await,
        Err(BackendError::Refused(_))
    ));
    // Valid answers succeed.
    b.answer_ask(&s.owner, &s.permission_ask, AskAnswer::Deny)
        .await
        .expect("deny permission");
    b.answer_ask(
        &s.owner,
        &s.single_question_ask,
        AskAnswer::Answers(vec![QuestionAnswer::Picked(vec![1])]),
    )
    .await
    .expect("answer single question");
    b.answer_ask(
        &s.owner,
        &s.multi_question_ask,
        AskAnswer::Answers(vec![
            QuestionAnswer::Picked(vec![0]),
            QuestionAnswer::Typed("custom answer".into()),
        ]),
    )
    .await
    .expect("answer multi question");
    b.answer_ask(
        &s.owner,
        &s.plan_ask,
        AskAnswer::KeepPlanning("Add error tests".into()),
    )
    .await
    .expect("keep planning");

    // set_autopilot
    assert_eq!(
        b.set_autopilot(&s.owner, &s.missing_space, true)
            .await
            .err(),
        Some(BackendError::NotFound),
        "set_autopilot missing space"
    );
    assert!(matches!(
        b.set_autopilot(&s.owner, &s.remote_space, true).await,
        Err(BackendError::Refused(_))
    ));
    b.set_autopilot(&s.owner, &s.local_space, true)
        .await
        .expect("set_autopilot on");
    b.set_autopilot(&s.owner, &s.local_space, false)
        .await
        .expect("set_autopilot off");

    // artifact_get, artifact_file, artifact_reply
    assert_eq!(
        b.artifact_get(&s.owner, "no-such-art", 1).await.err(),
        Some(BackendError::NotFound),
        "artifact_get missing"
    );
    let recipe = b
        .artifact_get(&s.owner, &s.artifact_id, s.artifact_version)
        .await
        .expect("artifact_get");
    assert_eq!(recipe.version, 1);
    assert!(!recipe.blocks.is_empty());

    assert!(matches!(
        b.artifact_file(
            &s.owner,
            &s.artifact_id,
            s.artifact_version,
            "../etc/passwd"
        )
        .await,
        Err(BackendError::Refused(_))
    ));
    assert!(matches!(
        b.artifact_file(&s.owner, &s.artifact_id, s.artifact_version, &s.svg_file)
            .await,
        Err(BackendError::Refused(_))
    ));
    let file = b
        .artifact_file(&s.owner, &s.artifact_id, s.artifact_version, &s.image_file)
        .await
        .expect("artifact_file");
    assert_eq!(file.image_type, ImageType::Png);
    let bytes = file.read_all().await.expect("read stream");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    assert_eq!(
        b.artifact_reply(&s.owner, "no-such-art", 1, "hi", None)
            .await
            .err(),
        Some(BackendError::NotFound),
        "artifact_reply missing"
    );
    assert!(matches!(
        b.artifact_reply(&s.owner, &s.artifact_id, s.artifact_version, "   ", None)
            .await,
        Err(BackendError::Refused(_))
    ));
    b.artifact_reply(
        &s.owner,
        &s.artifact_id,
        s.artifact_version,
        "Looks great",
        Some("b1"),
    )
    .await
    .expect("artifact_reply");

    // Version 3: task_delete and artifact_delete
    assert_eq!(
        b.task_delete(&s.stranger, &s.todo_task).await.err(),
        Some(BackendError::WrongOwner),
        "task_delete wrong owner"
    );
    assert_eq!(
        b.task_delete(&s.owner, "NO-SUCH-TASK").await.err(),
        Some(BackendError::NotFound),
        "task_delete missing"
    );
    assert_eq!(
        b.artifact_delete(&s.stranger, &s.artifact_id).await.err(),
        Some(BackendError::WrongOwner),
        "artifact_delete wrong owner"
    );
    assert_eq!(
        b.artifact_delete(&s.owner, "no-such-art").await.err(),
        Some(BackendError::NotFound),
        "artifact_delete missing"
    );
    assert!(matches!(
        b.artifact_delete(&s.owner, "../escape").await,
        Err(BackendError::Refused(_))
    ));
}
