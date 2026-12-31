//! What the UI shell asks the server for, and the seam the core platform fills in.
//!
//! The browser build and the desktop window both read these shapes as JSON from the same
//! server. `ShellData` is the server-side seam: Phase 0 ships `StubShellData`, and Phase 2/3
//! replace it with an implementation backed by the database and the chat runner.

use serde::{Deserialize, Serialize};

/// Signed-in account as the frame shows it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Account {
    pub display_name: String,
    pub unread_notifications: u32,
    /// True for an instance admin. Screens use it to word hints for admins and members.
    #[serde(default)]
    pub is_admin: bool,
    /// The signed-in user's id. The chat draft is stored under it so a draft typed on the
    /// old web app still shows after the server moves.
    #[serde(default)]
    pub owner_id: String,
    /// The Clock choice in Settings, Profile. False means a 24 hour clock.
    #[serde(default)]
    pub twelve_hour_clock: bool,
}

/// One entry in the main navigation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NavLink {
    pub path: String,
    pub label: String,
    /// Icon name from the shell's icon set, for example `house` or `calendar-days`.
    pub icon: String,
    pub unread: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NavSection {
    /// `None` for the unlabelled first group.
    pub label: Option<String>,
    pub links: Vec<NavLink>,
}

/// Everything the frame needs before any screen draws.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ShellView {
    pub assistant_name: String,
    pub account: Account,
    pub nav: Vec<NavSection>,
    pub chat_unread: u32,
    /// True while the data comes from `StubShellData`. The frame says so on screen.
    pub sample_data: bool,
    /// The Settings index for this actor, built on the server.
    #[serde(default)]
    pub settings: Vec<settings::SettingsGroup>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatAttachment {
    pub id: String,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: usize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Now,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatStep {
    pub id: String,
    pub text: String,
    pub status: StepStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<String>,
}

/// Live steps and streamed reply text for a turn that is currently running.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatLiveProgress {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ChatStep>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Running,
    Stopped,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobWarningKind {
    Long,
    Costly,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobWarning {
    pub kind: JobWarningKind,
    pub message: String,
}

/// A long-running chat turn promoted to a background job card.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatJob {
    pub id: String,
    pub title: String,
    pub state: JobState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    pub elapsed_secs: u64,
    pub steps_done: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<JobWarning>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ChatStep>,
}

/// A follow-up message queued to run after the current job finishes.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct QueuedMessage {
    pub id: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub id: String,
    pub role: ChatRole,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<ChatAttachment>,
    /// A persisted failure is guidance, not a successful model reply.
    #[serde(default)]
    pub failed: bool,
    /// The saved result of "stop telling me about X", shown as a pill or as choices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mute: Option<MuteResult>,
    /// Completed steps for this reply, shown folded above the final answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ChatStep>,
    /// Settled background job card attached to this reply, when the turn ran as a job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<ChatJob>,
}

/// One saved check-in mute, as the old `HeartbeatMute` in `heartbeat-api.ts`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MuteView {
    pub id: String,
    pub label: String,
    pub scope: String,
    #[serde(rename = "createdAt")]
    pub created_at: String,
}

/// One item the person can pick when a phrase matched several.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MuteChoice {
    pub label: String,
    #[serde(rename = "findingId")]
    pub finding_id: String,
}

/// What a mute request saved or needs answered. `not_found` has no variant because the old chat
/// shows nothing for it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MuteResult {
    Muted { mute: MuteView },
    Choose { candidates: Vec<MuteChoice> },
}

impl MuteResult {
    /// The result when `value` is a whole, well-formed one. Port of `readHeartbeatMuteResult`.
    pub fn read(value: &serde_json::Value) -> Option<Self> {
        let result: Self = serde_json::from_value(value.clone()).ok()?;
        match &result {
            Self::Muted { mute } if !matches!(mute.scope.as_str(), "item" | "topic") => None,
            Self::Choose { candidates } if candidates.is_empty() => None,
            _ => Some(result),
        }
    }

    /// The plain text kept in the saved history for this result.
    pub fn text(&self) -> String {
        match self {
            Self::Muted { mute } => format!("Muted: {}", mute.label),
            Self::Choose { .. } => "Which one should I stop?".into(),
        }
    }
}

impl ChatMessage {
    pub fn is_successful_reply(&self) -> bool {
        self.role == ChatRole::Assistant && !self.failed && !self.text.trim().is_empty()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChatThread {
    pub status: String,
    pub model_label: String,
    pub messages: Vec<ChatMessage>,
    /// True while a turn is running in the background. The drawer polls until it clears.
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub approvals: Vec<ApprovalView>,
    #[serde(default)]
    pub completed: Vec<CompletedWrite>,
    /// Live steps and streamed reply text while a turn is running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<ChatLiveProgress>,
    /// Promoted background job card while a long turn is running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_job: Option<ChatJob>,
    /// Messages queued to run after the active job finishes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued: Vec<QueuedMessage>,
}

/// `action` is a module tool card (part 3b). `permission` is the agent's own ask.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalKind {
    Action,
    Permission,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalState {
    Pending,
    Approved,
    Used,
    Declined,
    TimedOut,
    Voided,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CardField {
    pub label: String,
    pub value: String,
}

/// One pending request inside a grouped multi-call approval card.
/// Never carries raw tool parameters.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ApprovalItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<CardField>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// What the browser may see of an approval. It never carries raw tool parameters.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ApprovalView {
    #[serde(default)]
    pub batch: bool,
    pub id: String,
    pub kind: ApprovalKind,
    pub state: ApprovalState,
    pub title: String,
    pub fields: Vec<CardField>,
    pub danger: bool,
    /// The server will accept "approve for this turn" on this card.
    #[serde(default)]
    pub allow_for_turn: bool,
    /// Moss cannot say what the tool does, so the answer covers this one call.
    #[serde(default)]
    pub once: bool,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub content: Option<String>,
    /// Individual pending calls grouped into this card (empty for single-call cards).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ApprovalItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChangedField {
    pub label: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CompletedWrite {
    pub id: String,
    pub changed: Vec<ChangedField>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Approve,
    Reject,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DecideApproval {
    pub decision: Decision,
    /// With `Approve`, also approves every later call of the same tool in this turn. Ignored
    /// for danger, preview-content and agent permission cards, which the server refuses.
    #[serde(default)]
    pub for_turn: bool,
}

/// Resolves a grouped approval card, naming every item the person approved or declined.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DecideApprovalBatch {
    #[serde(default)]
    pub approved_ids: Vec<String>,
    #[serde(default)]
    pub declined_ids: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatError {
    /// A turn is already running for this account.
    Busy,
    /// The approval is not this account's, or is gone.
    NotFound,
    /// The approval was already answered, expired or voided.
    Closed,
    /// The saved conversation could not be read or written.
    Unavailable,
    /// The saved conversation is too long to hand to a fresh agent session. The text says why
    /// and is safe to show.
    Refused(&'static str),
}

/// One conversation in the drawer's list.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChatThreadSummary {
    pub id: String,
    pub title: String,
    pub is_main: bool,
    /// The conversation the drawer is showing.
    pub current: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SendMessage {
    pub text: String,
    #[serde(default, rename = "attachmentIds")]
    pub attachment_ids: Vec<String>,
    /// Explicitly ends the previous agent conversation before adopting the current tool list.
    #[serde(default)]
    pub fresh_conversation: bool,
}

/// The seam Phase 2/3 fill in. Each call is made on behalf of one signed-in account.
pub trait ShellData: Send + Sync + 'static {
    fn shell(&self) -> ShellView;
    fn chat_thread(&self) -> ChatThread;
    /// Stores the person's message and starts the turn. The reply arrives in the thread.
    fn send_message(&self, message: &SendMessage) -> Result<ChatThread, ChatError>;
    /// Answers one pending approval on behalf of `actor`. Any other account's id is unknown.
    fn decide_approval(
        &self,
        actor: &str,
        id: &str,
        decision: Decision,
    ) -> Result<ChatThread, ChatError>;
    /// Approves one pending approval and every later call of the same tool in the same turn.
    fn decide_approval_for_turn(&self, _actor: &str, _id: &str) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
    /// Resolves a grouped batch of pending approvals on behalf of `actor`, approving only
    /// `approved_ids` and declining only `declined_ids`. Any record not listed is untouched.
    fn decide_approval_batch(
        &self,
        _actor: &str,
        _approved_ids: &[String],
        _declined_ids: &[String],
    ) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
    /// Stops the currently running turn for `actor` and clears every pending approval card for it.
    fn stop_chat_turn(&self, _actor: &str) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
    /// Acknowledges an active long-run or costly-job warning and keeps the job running.
    fn keep_going_job(&self, _actor: &str) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
    /// Queues a follow-up message to run after the current job finishes (or starts it if idle).
    fn queue_message(&self, _message: &SendMessage) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
    /// Discards a queued follow-up message owned by the signed-in account.
    fn discard_queued_message(&self, _id: &str) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
    /// Steers a running turn/job by cleanly cancelling and continuing with the new instruction.
    fn steer_message(&self, _message: &SendMessage) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
    /// The owner's saved conversations: Main first, then side chats, newest first.
    fn chat_threads(&self) -> Result<Vec<ChatThreadSummary>, ChatError> {
        Ok(Vec::new())
    }
    /// Starts a side chat and shows it. Refused while a turn is running.
    fn new_side_chat(&self) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
    /// Shows one of the owner's conversations. Refused while a turn is running.
    fn select_chat_thread(&self, _id: &str) -> Result<ChatThread, ChatError> {
        Err(ChatError::NotFound)
    }
}

pub mod hero_note;
pub mod today_rules;

/// Fixed sample data, so the frame and the first two screens can be built and checked before
/// the database and chat runner exist. Every word here is invented; nothing is personal.
#[cfg(feature = "stub")]
pub mod stub;

/// Module catalog, digest-bound reviews and durable operation results.
pub mod module_management;

/// Account-owned module install requests.
pub mod install_requests;

pub mod catalog_view;

pub mod module_trust;

#[cfg(test)]
mod chat_result_tests {
    use super::*;
    #[test]
    fn failed_turn_is_not_a_successful_reply_regardless_of_wording() {
        let mut reply = ChatMessage {
            id: "reply".into(),
            role: ChatRole::Assistant,
            attachments: Vec::new(),
            text: "Moss was interrupted before finishing this reply.".into(),
            failed: true,
            mute: None,
            steps: Vec::new(),
            job: None,
        };
        assert!(!reply.is_successful_reply());
        reply.text = "A vendor refused this request".into();
        assert!(!reply.is_successful_reply());
        reply.failed = false;
        assert!(reply.is_successful_reply());
        reply.role = ChatRole::User;
        assert!(!reply.is_successful_reply());
    }
}

#[cfg(test)]
mod mute_result_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_whole_results_are_read() {
        let mute = json!({"id":"a","label":"Timecards","scope":"topic","createdAt":"2026-01-01T00:00:00.000Z"});
        assert!(matches!(
            MuteResult::read(&json!({"status":"muted","mute":mute})),
            Some(MuteResult::Muted { .. })
        ));
        let mut bad = mute.clone();
        bad["scope"] = json!("other");
        assert!(MuteResult::read(&json!({"status":"muted","mute":bad})).is_none());
        assert!(MuteResult::read(&json!({"status":"not_found"})).is_none());
        assert!(MuteResult::read(&json!({"status":"choose","candidates":[]})).is_none());
        assert!(
            MuteResult::read(&json!({"status":"choose","candidates":[{"label":"x"}]})).is_none()
        );
        assert!(MuteResult::read(
            &json!({"status":"choose","candidates":[{"label":"x","findingId":"f"}]})
        )
        .is_some());
    }
}

pub mod notifications;
pub mod settings;

const HERDR_SETUP_PREFIXES: &[&str] = &[
    "You are the coordinator of one space in Herdr",
    "You are the assistant for one space in Herdr",
];

const HERDR_SETUP_CLOSERS: &[&str] = &[
    "If the person's first message follows these instructions, it is your first ask: start on it. Otherwise say in one short line that you are ready, then wait for the person.",
    "Otherwise say in one short line that you are ready, then wait for the person.",
];

fn strip_frontmatter(text: &str) -> &str {
    let trimmed = text.trim_start();
    if let Some(rest) = trimmed.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            return rest[end + 4..].trim_start();
        }
    }
    trimmed
}

/// Returns true when `text` starts with herdr's coordinator bootstrap setup prompt (JS-723).
pub fn is_herdr_coordinator_setup(text: &str) -> bool {
    let body = strip_frontmatter(text);
    HERDR_SETUP_PREFIXES.iter().any(|p| body.starts_with(p))
}

/// JS-723 display filter: strips herdr's coordinator setup prompt from a coordinator's first
/// message. Returns `None` if the message contains only setup text, or `Some(remainder)` if the
/// person's actual first message follows the setup block. Never modifies stored data.
pub fn strip_coordinator_setup_prefix(text: &str) -> Option<String> {
    let body = strip_frontmatter(text);
    if !HERDR_SETUP_PREFIXES.iter().any(|p| body.starts_with(p)) {
        return Some(text.to_string());
    }
    for closer in HERDR_SETUP_CLOSERS {
        if let Some(pos) = body.find(closer) {
            let after = body[pos + closer.len()..].trim();
            return if after.is_empty() {
                None
            } else {
                Some(after.to_string())
            };
        }
    }
    None
}
