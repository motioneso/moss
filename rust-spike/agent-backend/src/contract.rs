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
