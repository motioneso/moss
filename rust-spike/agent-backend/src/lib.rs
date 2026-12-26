//! The agent backend seam. Everything above it sees only these types.

pub mod contract;
pub mod fake;
pub mod herdr;

use std::path::PathBuf;
use std::time::SystemTime;

pub const SEAM_VERSION: u32 = 1;

/// The eight statuses a task can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    ToDo,
    Queued,
    OnHold,
    Working,
    NeedsYou,
    Ready,
    Merging,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sender {
    Person,
    Agent,
    Coordinator,
    Moss,
    Schedule,
    Unmarked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Health {
    Up { version: String },
    Down { since: SystemTime },
    WrongVersion { found: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SpaceId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChatKey(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub label: String,
    pub online: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Space {
    pub id: SpaceId,
    pub name: String,
    pub machine: String,
    pub coordinator: Option<ChatKey>,
    /// Absolute, and set only for a space on this machine.
    pub folder: Option<PathBuf>,
    pub coordinator_running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub reference: String,
    pub title: String,
    pub space: SpaceId,
    pub status: Status,
    pub status_line: Option<String>,
    pub progress: Option<u8>,
    pub needs: Option<String>,
    pub chat: Option<ChatKey>,
    pub updated_at: Option<SystemTime>,
    pub done_at: Option<SystemTime>,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artifact {
    pub id: String,
    pub title: String,
    pub space: SpaceId,
    pub at: SystemTime,
    pub by: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Overview {
    pub machines: Vec<Machine>,
    pub spaces: Vec<Space>,
    pub tasks: Vec<Task>,
    pub artifacts: Vec<Artifact>,
}

/// What a message is, so cards, questions and files can be kept and shown, not dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MessageKind {
    Text,
    Card,
    Question,
    File,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Stable across reads: never built from position.
    pub id: String,
    pub sender: Sender,
    pub kind: MessageKind,
    /// Empty for kinds that carry no words of their own.
    pub text: String,
    /// None when the backend gave no time.
    pub at: Option<SystemTime>,
    /// False while the chat is working and this is its last message: it may still grow.
    pub settled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chat {
    pub key: ChatKey,
    pub program: Option<String>,
    pub messages: Vec<Message>,
    pub working: bool,
    pub finished: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Overview,
    Chat(ChatKey),
    Health,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OwnerId(pub uuid::Uuid);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    NotLinked,
    WrongOwner,
    Down,
    NotFound,
    Refused(String),
    WrongVersion(String),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendError::NotLinked => write!(f, "not linked"),
            BackendError::WrongOwner => write!(f, "wrong owner"),
            BackendError::Down => write!(f, "not reachable"),
            BackendError::NotFound => write!(f, "not found"),
            BackendError::Refused(why) => write!(f, "refused: {why}"),
            BackendError::WrongVersion(v) => write!(f, "unsupported version {v}"),
        }
    }
}

impl std::error::Error for BackendError {}

#[async_trait::async_trait]
pub trait AgentBackend: Send + Sync {
    async fn health(&self) -> Health;
    async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError>;
    async fn chat(&self, owner: &OwnerId, key: &ChatKey) -> Result<Chat, BackendError>;
    async fn watch(&self, owner: &OwnerId, keys: &[ChatKey]) -> Result<(), BackendError>;
    fn changes(&self) -> tokio::sync::broadcast::Receiver<Change>;
    async fn send(&self, owner: &OwnerId, key: &ChatKey, text: &str) -> Result<(), BackendError>;
    async fn accept(
        &self,
        owner: &OwnerId,
        task: &str,
        comment: Option<&str>,
    ) -> Result<(), BackendError>;
}
