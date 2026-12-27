use super::*;
use crate::chat_saved::{ChatStore, Outcome, Replay, View};
use moss_shell_contract::ShellData;

struct FailedSave;
impl ChatStore for FailedSave {
    fn view(&self) -> Result<View, String> {
        Ok(View {
            messages: vec![],
            last_assistant_turn_id: None,
            queued: vec![],
        })
    }
    fn current(&self) -> Result<uuid::Uuid, String> {
        Ok(uuid::Uuid::nil())
    }
    fn begin_turn(&self, _: &str, _: &str) -> Result<uuid::Uuid, String> {
        Err("injected save failure".into())
    }
    fn begin_attached(
        &self,
        text: &str,
        turn: &str,
        _: &[moss_shell_contract::ChatAttachment],
    ) -> Result<uuid::Uuid, String> {
        self.begin_turn(text, turn)
    }
    fn finish_turn(&self, _: uuid::Uuid, _: &str, _: Outcome<'_>) -> Result<(), String> {
        unreachable!("refused save cannot finish a turn")
    }
    fn record_mute(
        &self,
        _: uuid::Uuid,
        _: &moss_shell_contract::MuteResult,
    ) -> Result<(), String> {
        unreachable!()
    }
    fn replay(&self, _: uuid::Uuid) -> Result<Replay, String> {
        Ok(Replay::Nothing)
    }
    fn rollover(&self, _: uuid::Uuid) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn threads(&self) -> Result<Vec<moss_shell_contract::ChatThreadSummary>, String> {
        Ok(vec![])
    }
    fn open_side_chat(&self) -> Result<View, String> {
        Err("unused".into())
    }
    fn select(&self, _: uuid::Uuid) -> Result<Option<View>, String> {
        Ok(None)
    }
}
struct NoTools;
impl crate::chat_tools::ChatTools for NoTools {
    fn list(&self) -> Result<Vec<moss_agents::gateway::ToolDef>, String> {
        unreachable!("refused save cannot start a runner")
    }
    fn run(&self, _: &str, _: &str, _: Value) -> Result<String, String> {
        unreachable!()
    }
}
#[test]
fn a_failed_message_save_leaves_its_upload_unsent_and_reclaimable() {
    let root = std::env::temp_dir().join(format!("f38-save-failure-{}", uuid::Uuid::new_v4()));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let files = Arc::new(moss_chat_attachments::Store::new(
        vault::Vaults::create(&root).unwrap(),
    ));
    let _cleanup = Cleanup(root.clone());
    let access = safety_core::access::AccessContext::new(uuid::Uuid::new_v4(), "failed-save");
    let meta = files
        .save(&access, "pending.txt", "text/plain", b"pending content")
        .unwrap();
    let data = RunnerShellData::with_store(
        root,
        "synthetic-owner".into(),
        Arc::new(NoTools),
        Limits::default(),
        Arc::new(FailedSave),
    )
    .with_attachments(Some(files.clone()), access.clone());
    assert!(matches!(
        data.send_message(&SendMessage {
            attachment_ids: vec![meta.id.clone()],
            ..Default::default()
        }),
        Err(ChatError::Unavailable)
    ));
    assert!(
        files.meta(&access, &meta.id).unwrap().sent_at.is_none(),
        "failed saves must leave uploads eligible for unsent cleanup"
    );
    assert!(data.inner.state.lock().unwrap().turn.is_none());
    assert!(data.chat_thread().messages.is_empty());
}
