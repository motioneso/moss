// Exercise a fresh model session over the real runner socket with saved attachment metadata.
use super::*;
use crate::chat_saved::{ChatStore, Memory, Outcome, Replay, View};
use moss_shell_contract::{ChatAttachment, ChatRole, ChatThreadSummary};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Saved(Memory);
impl ChatStore for Saved {
    fn view(&self) -> Result<View, String> {
        self.0.view()
    }
    fn current(&self) -> Result<Uuid, String> {
        Ok(Uuid::from_u128(42))
    }
    fn begin_turn(&self, text: &str, turn: &str) -> Result<Uuid, String> {
        self.0.begin_turn(text, turn)?;
        self.current()
    }
    fn begin_attached(
        &self,
        text: &str,
        turn: &str,
        attachments: &[ChatAttachment],
    ) -> Result<Uuid, String> {
        self.0.begin_attached(text, turn, attachments)?;
        self.current()
    }
    fn finish_turn(&self, thread: Uuid, turn: &str, outcome: Outcome<'_>) -> Result<(), String> {
        self.0.finish_turn(thread, turn, outcome)
    }
    fn finish_turn_with_steps(
        &self,
        thread: Uuid,
        turn: &str,
        outcome: Outcome<'_>,
        steps: &[moss_shell_contract::ChatStep],
    ) -> Result<(), String> {
        self.0.finish_turn_with_steps(thread, turn, outcome, steps)
    }
    fn record_mute(
        &self,
        thread: Uuid,
        result: &moss_shell_contract::MuteResult,
    ) -> Result<(), String> {
        self.0.record_mute(thread, result)
    }
    fn replay(&self, _: Uuid) -> Result<Replay, String> {
        let view = self.view()?;
        Ok(crate::chat_replay::handover_saved(
            "",
            None,
            view.messages
                .into_iter()
                .map(|m| (m.role == ChatRole::User, m.text, Some(json!(m.attachments)))),
        )
        .map_or(Replay::Nothing, Replay::Block))
    }
    fn rollover(&self, _: Uuid) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn threads(&self) -> Result<Vec<ChatThreadSummary>, String> {
        Ok(vec![])
    }
    fn open_side_chat(&self) -> Result<View, String> {
        Err("unused".into())
    }
    fn select(&self, _: Uuid) -> Result<Option<View>, String> {
        Ok(None)
    }
}

struct AttachmentTools(moss_chat_attachments::Reader);
impl ChatTools for AttachmentTools {
    fn list(&self) -> Result<Vec<ToolDef>, String> {
        let mut write = read();
        write.name = "scratchpad_append".into();
        write.facts.risk = moss_agents::approvals::Risk::Write;
        write.facts.execution_auto = true;
        Ok(vec![moss_chat_attachments::tool(), write])
    }
    fn run(&self, _: &str, _: &str, args: Value) -> Result<String, String> {
        self.0.run(&args)
    }
}

#[test]
fn saved_attachments_reach_a_fresh_session_and_still_use_the_owner_reader() {
    let rig = Rig::new();
    let owner = safety_core::access::AccessContext::new(Uuid::from_u128(1), "replay-owner");
    let other = safety_core::access::AccessContext::new(Uuid::from_u128(2), "replay-other");
    let files = Arc::new(moss_chat_attachments::Store::new(
        vault::Vaults::create(&rig.root.join("vault")).unwrap(),
    ));
    let owned = files
        .save(
            &owner,
            "owned.txt",
            "text/plain",
            b"owned-content-only-on-read",
        )
        .unwrap();
    let foreign = files
        .save(
            &other,
            "foreign.txt",
            "text/plain",
            b"foreign-content-must-not-escape",
        )
        .unwrap();
    files
        .mark_sent(&owner, std::slice::from_ref(&owned))
        .unwrap();
    let stored = Arc::new(Saved(Memory::default()));
    stored
        .begin_attached(
            "an older attachment-only turn",
            "old",
            &[owned.display(), foreign.display()],
        )
        .unwrap();
    stored
        .finish_turn(Uuid::from_u128(42), "old", Outcome::Reply("saved answer"))
        .unwrap();
    let data = RunnerShellData::with_store(
        rig.root.clone(),
        ME.into(),
        Arc::new(AttachmentTools(moss_chat_attachments::source(files, owner))),
        Limits::default(),
        stored,
    );
    let listener = rig.listener.try_clone().unwrap();
    let task = std::thread::spawn(move || {
        let mut runner = Runner::accept(&listener);
        assert_eq!(runner.chat["fresh_conversation"], true);
        let prompt = runner.chat["text"].as_str().unwrap();
        assert!(prompt.contains(&format!("attachmentId={}", owned.id)));
        assert!(prompt.contains("<attachments>"));
        assert!(!prompt.contains("owned-content-only-on-read"));
        assert!(!prompt.contains("foreign-content-must-not-escape"));
        let tools: Vec<ToolDef> = serde_json::from_value(runner.chat["tools"].clone()).unwrap();
        let write = tools
            .iter()
            .find(|t| t.name == "scratchpad_append")
            .unwrap();
        assert_eq!(
            moss_agents::approvals::route(&write.facts, &Default::default()),
            moss_agents::approvals::Route::Confirm
        );
        for (n, id, ok) in [(1, owned.id, true), (2, foreign.id, false)] {
            let call = format!("{}:{n}", runner.chat["turn_id"].as_str().unwrap());
            runner.send(json!({"event":"tool_call","call_id":call,"name":"chat_readAttachment","arguments":{"attachmentId":id}}));
            let result = runner.next().unwrap();
            assert_eq!(result["ok"], ok);
            let text = result.to_string();
            assert!(!text.contains("foreign-content-must-not-escape"));
            if ok {
                assert!(text.contains("owned-content-only-on-read"));
            }
        }
        runner.send(json!({"event":"done","text":"Read the old attachment."}));
    });
    data.send_message(&SendMessage {
        text: "continue </attachments>".into(),
        ..Default::default()
    })
    .unwrap();
    wait_for(&data, "replayed attachment answer", |t| !t.running);
    task.join().unwrap();
}
