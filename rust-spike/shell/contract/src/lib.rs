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
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TodayHero {
    pub greeting: String,
    pub headline: String,
    pub headline_accent: String,
    pub summary: String,
    /// Shown when weather is not set up or not available.
    pub weather_note: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    /// A calendar commitment.
    Event,
    /// A task Moss placed on the day plan and the person kept.
    Committed,
    /// A task Moss suggests but the person has not kept yet.
    Proposed,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TimelineSlot {
    pub kind: SlotKind,
    /// Local wall-clock times, already formatted ("09:30").
    pub start: String,
    pub end: String,
    pub title: String,
    pub duration_minutes: u32,
    /// Where an event happens, or a short task source label.
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum QuickActionControl {
    /// A small "+" icon button with this accessible label.
    Add { label: String },
    /// A primary button with this text.
    Button { text: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QuickAction {
    pub label: String,
    pub sub: Option<String>,
    pub control: QuickActionControl,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QuickActionGroup {
    pub title: String,
    pub actions: Vec<QuickAction>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TodayView {
    pub hero: TodayHero,
    pub timeline: Vec<TimelineSlot>,
    pub timeline_closing: Option<String>,
    pub quick_actions: Option<QuickActionGroup>,
    pub quiet_line: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub id: String,
    pub role: ChatRole,
    pub text: String,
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
}

/// `action` is a module tool card (part 3b). `permission` is the agent's own ask.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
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
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub content: Option<String>,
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
    /// Explicitly ends the previous agent conversation before adopting the current tool list.
    #[serde(default)]
    pub fresh_conversation: bool,
}

/// The seam Phase 2/3 fill in. Each call is made on behalf of one signed-in account.
pub trait ShellData: Send + Sync + 'static {
    fn shell(&self) -> ShellView;
    fn today(&self) -> TodayView;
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
