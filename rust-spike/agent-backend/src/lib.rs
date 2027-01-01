//! The agent backend seam. Everything above it sees only these types.

pub mod contract;
pub mod fake;
pub mod herdr;

use std::collections::HashSet;
use std::path::PathBuf;
use std::pin::Pin;
use std::time::SystemTime;

pub const SEAM_VERSION: u32 = 3;

/// Maximum length (in Unicode scalar values) accepted for notes, answers, briefs, and replies.
pub const MAX_NOTE_CHARS: usize = 1_000;
pub const MAX_TEXT_CHARS: usize = 4_000;

/// Why `set_autopilot` refuses a space on a linked machine. Callers match on it.
pub const AUTOPILOT_OTHER_MACHINE: &str =
    "autopilot can only be changed on the space's own machine";
pub const MAX_TITLE_CHARS: usize = 300;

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

/// What a space's coordinator is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CoordinatorStatus {
    #[default]
    Idle,
    Working,
    NeedsYou,
    Offline,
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
    pub autopilot: bool,
    pub status: CoordinatorStatus,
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
    /// An agent is alive on the task now, so it can be stopped and cannot be resumed.
    pub agent_running: bool,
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
    pub version: u32,
    pub machine: Option<String>,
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
pub struct NewTask {
    pub title: String,
    pub brief: String,
    /// The model the task's agent should run on. Send it only to a backend that
    /// answers `applies_routing_plan` with true.
    pub routing: Option<SpawnRoutingPlan>,
}

/// The router's pick for a new task's agent. Ids and labels only, never a credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnRoutingPlan {
    pub agent_kind: String,
    pub route_id: uuid::Uuid,
    pub provider_model_id: String,
    pub effort: Option<String>,
    pub privacy_class: String,
    pub receipt_id: uuid::Uuid,
    /// The pick for the task's reviewer, preferably from another model family.
    pub reviewer: Option<Box<SpawnRoutingPlan>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    First,
    Last,
    /// 1-based place in the To do list.
    Place(u32),
}

/// Every task change allowed by version 2 of the seam. Deliberately has no Delete variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskChange {
    Hold,
    Release,
    Move(Position),
    Comment(String),
    Note(String),
    SendBack(String),
    Edit(String),
    Resume,
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskNote {
    pub at: Option<SystemTime>,
    pub author: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDetail {
    pub task: Task,
    pub brief: String,
    pub held: bool,
    pub notes: Vec<TaskNote>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskEvidence {
    pub summary: String,
    pub details: String,
    /// Artifact id of the task's proof, when one was published.
    pub proof: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SendOptions {
    /// Wait for the current turn to end before delivering.
    pub hold: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendOutcome {
    Sent,
    /// Held in the service's memory until the turn or prompt clears; lost if the service restarts.
    Waiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AskKind {
    Permission,
    Question,
    Plan,
    Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceNote {
    pub description: String,
    pub recommended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskQuestion {
    pub text: String,
    pub choices: Vec<String>,
    /// One per choice, in the same order.
    pub notes: Vec<ChoiceNote>,
    pub many: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub id: String,
    pub chat: ChatKey,
    pub task: Option<String>,
    pub at: Option<SystemTime>,
    pub kind: AskKind,
    pub text: String,
    pub questions: Vec<AskQuestion>,
    /// The service cut the request short, so it refuses to approve it.
    pub cut: bool,
    /// A choice needs a detail or a secret that Moss cannot collect.
    pub window_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionAnswer {
    /// 0-based positions in the question's offered choices.
    Picked(Vec<usize>),
    Typed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskAnswer {
    Allow,
    AlwaysAllow,
    Deny,
    ApprovePlan,
    KeepPlanning(String),
    /// One entry per question on the card, in order.
    Answers(Vec<QuestionAnswer>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    pub version: u32,
    pub blocks: Vec<RecipeBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecipeBlock {
    pub id: Option<String>,
    pub kind: BlockKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableColumn {
    pub label: String,
    pub align: Option<TextAlign>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Pie,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeries {
    pub name: Option<String>,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatItem {
    pub label: String,
    pub value: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeImage {
    pub src: String,
    pub caption: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalloutTone {
    Info,
    Good,
    Warn,
    Bad,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecipeTab {
    pub label: String,
    pub blocks: Vec<RecipeBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormFieldKind {
    Text,
    Textarea,
    Select,
    Checkbox,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormField {
    pub name: String,
    pub label: Option<String>,
    pub kind: FormFieldKind,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BlockKind {
    Heading {
        text: String,
        level: u8,
    },
    Text {
        md: String,
    },
    List {
        items: Vec<String>,
        ordered: bool,
    },
    Table {
        columns: Vec<TableColumn>,
        rows: Vec<Vec<String>>,
    },
    Chart {
        kind: ChartKind,
        labels: Vec<String>,
        series: Vec<ChartSeries>,
    },
    Stats {
        items: Vec<StatItem>,
    },
    Image(RecipeImage),
    Pair {
        before: RecipeImage,
        after: RecipeImage,
    },
    Code {
        text: String,
        lang: Option<String>,
    },
    Callout {
        tone: CalloutTone,
        title: Option<String>,
        md: Option<String>,
    },
    Columns {
        columns: Vec<Vec<RecipeBlock>>,
    },
    Tabs {
        tabs: Vec<RecipeTab>,
    },
    Details {
        summary: String,
        blocks: Vec<RecipeBlock>,
    },
    Divider,
    Choice {
        question: String,
        options: Vec<ChoiceOption>,
    },
    Form {
        title: Option<String>,
        fields: Vec<FormField>,
        submit: Option<String>,
    },
    Button {
        label: String,
        reply: String,
    },
    Unknown {
        block_type: String,
    },
}

/// Checked image formats served by Moss. SVG and all other formats are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageType {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageType {
    pub fn content_type(self) -> &'static str {
        match self {
            ImageType::Png => "image/png",
            ImageType::Jpeg => "image/jpeg",
            ImageType::Gif => "image/gif",
            ImageType::Webp => "image/webp",
        }
    }

    /// Sniffs the image type from its leading magic bytes. Refuses SVG and everything else.
    pub fn sniff(head: &[u8]) -> Option<Self> {
        if head.len() >= 8 && head.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(ImageType::Png)
        } else if head.len() >= 3 && head.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(ImageType::Jpeg)
        } else if head.len() >= 6 && (head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a")) {
            Some(ImageType::Gif)
        } else if head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
            Some(ImageType::Webp)
        } else {
            None
        }
    }
}

pub type ByteStream = Pin<Box<dyn tokio::io::AsyncRead + Send>>;

pub struct ArtifactFile {
    pub image_type: ImageType,
    pub bytes: ByteStream,
}

impl std::fmt::Debug for ArtifactFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArtifactFile")
            .field("image_type", &self.image_type)
            .finish_non_exhaustive()
    }
}

impl ArtifactFile {
    /// Reads the whole stream into memory. Intended for tests and probes, not HTTP routes.
    pub async fn read_all(mut self) -> std::io::Result<Vec<u8>> {
        use tokio::io::AsyncReadExt;
        let mut out = Vec::new();
        self.bytes.read_to_end(&mut out).await?;
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    NotLinked,
    WrongOwner,
    Down,
    /// The request left Moss and no reply came back. Never repeat a write after this.
    Uncertain,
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
            BackendError::Uncertain => write!(f, "no reply; result unknown"),
            BackendError::NotFound => write!(f, "not found"),
            BackendError::Refused(why) => write!(f, "refused: {why}"),
            BackendError::WrongVersion(v) => write!(f, "unsupported version {v}"),
        }
    }
}

impl std::error::Error for BackendError {}

/// Checks that an answer matches the request's kind, offered choices, and length limits.
pub fn validate_ask_answer(ask: &Ask, answer: &AskAnswer) -> Result<(), BackendError> {
    match (ask.kind, answer) {
        (AskKind::Secret, _) => Err(BackendError::Refused(
            "secret requests cannot be answered here".into(),
        )),
        _ if ask.window_only => Err(BackendError::Refused(
            "this request can only be answered in its terminal".into(),
        )),
        (AskKind::Permission, AskAnswer::Allow | AskAnswer::AlwaysAllow)
        | (AskKind::Plan, AskAnswer::ApprovePlan)
            if ask.cut =>
        {
            Err(BackendError::Refused(
                "the request is cut short and cannot be approved here".into(),
            ))
        }
        (AskKind::Permission, AskAnswer::Allow | AskAnswer::AlwaysAllow | AskAnswer::Deny) => {
            Ok(())
        }
        (AskKind::Permission, _) => Err(BackendError::Refused(
            "answer does not match permission request".into(),
        )),
        (AskKind::Plan, AskAnswer::ApprovePlan) => Ok(()),
        (AskKind::Plan, AskAnswer::KeepPlanning(note)) => {
            if note.trim().is_empty() {
                return Err(BackendError::Refused(
                    "keep planning requires a note".into(),
                ));
            }
            if note.encode_utf16().count() > MAX_TEXT_CHARS {
                return Err(BackendError::Refused(format!(
                    "note must be at most {MAX_TEXT_CHARS} characters"
                )));
            }
            Ok(())
        }
        (AskKind::Plan, _) => Err(BackendError::Refused(
            "answer does not match plan request".into(),
        )),
        (AskKind::Question, AskAnswer::Answers(answers)) => {
            if ask.questions.is_empty() {
                return Err(BackendError::Refused(
                    "question request has no prompts".into(),
                ));
            }
            if answers.len() != ask.questions.len() {
                return Err(BackendError::Refused(
                    "answer every question on the card".into(),
                ));
            }
            for (q, a) in ask.questions.iter().zip(answers.iter()) {
                match a {
                    QuestionAnswer::Picked(indices) => {
                        if indices.is_empty() {
                            return Err(BackendError::Refused(
                                "pick at least one offered choice".into(),
                            ));
                        }
                        if !q.many && indices.len() > 1 {
                            return Err(BackendError::Refused(
                                "only one choice may be picked".into(),
                            ));
                        }
                        let mut seen = HashSet::with_capacity(indices.len());
                        for &idx in indices {
                            if idx >= q.choices.len() {
                                return Err(BackendError::Refused("choice was not offered".into()));
                            }
                            if !seen.insert(idx) {
                                return Err(BackendError::Refused(
                                    "duplicate choice picked".into(),
                                ));
                            }
                        }
                    }
                    QuestionAnswer::Typed(text) => {
                        if text.trim().is_empty() {
                            return Err(BackendError::Refused("answer text is required".into()));
                        }
                        if text.encode_utf16().count() > MAX_TEXT_CHARS {
                            return Err(BackendError::Refused(format!(
                                "answer must be at most {MAX_TEXT_CHARS} characters"
                            )));
                        }
                    }
                }
            }
            Ok(())
        }
        (AskKind::Question, _) => Err(BackendError::Refused(
            "answer does not match question".into(),
        )),
    }
}

/// Checks that an artifact id is a safe single token.
pub fn validate_artifact_id(id: &str) -> Result<(), BackendError> {
    if id.is_empty()
        || id.len() > 120
        || id == "."
        || id == ".."
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(BackendError::Refused("invalid artifact id".into()));
    }
    Ok(())
}

/// Checks that an artifact file name is a single file name with no path separator.
pub fn validate_artifact_filename(name: &str) -> Result<(), BackendError> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.contains('?')
        || name.contains('#')
    {
        return Err(BackendError::Refused("invalid artifact file name".into()));
    }
    Ok(())
}

/// Reads the leading magic bytes of a stream, verifies the image type, and returns the intact stream.
pub async fn sniff_artifact_stream(mut stream: ByteStream) -> Result<ArtifactFile, BackendError> {
    use tokio::io::AsyncReadExt;
    let mut head = Vec::with_capacity(12);
    let mut buf = [0u8; 12];
    while head.len() < 12 {
        let n = stream
            .read(&mut buf[..12 - head.len()])
            .await
            .map_err(|_| BackendError::Uncertain)?;
        if n == 0 {
            break;
        }
        head.extend_from_slice(&buf[..n]);
    }
    let image_type = ImageType::sniff(&head)
        .ok_or_else(|| BackendError::Refused("not a supported image".into()))?;
    let chained: ByteStream = Box::pin(std::io::Cursor::new(head).chain(stream));
    Ok(ArtifactFile {
        image_type,
        bytes: chained,
    })
}

#[async_trait::async_trait]
pub trait AgentBackend: Send + Sync {
    // Version 1 methods (unchanged).
    async fn health(&self) -> Health;
    async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError>;
    async fn chat(&self, owner: &OwnerId, key: &ChatKey) -> Result<Chat, BackendError>;
    async fn watch(&self, owner: &OwnerId, keys: &[ChatKey]) -> Result<(), BackendError>;
    fn changes(&self) -> tokio::sync::broadcast::Receiver<Change>;

    /// Keeps a chat the person has open in the watched set, leaving the background list alone.
    async fn keep_open(&self, _owner: &OwnerId, _key: &ChatKey) -> Result<(), BackendError> {
        Ok(())
    }
    async fn send(&self, owner: &OwnerId, key: &ChatKey, text: &str) -> Result<(), BackendError>;
    async fn accept(
        &self,
        owner: &OwnerId,
        task: &str,
        comment: Option<&str>,
    ) -> Result<(), BackendError>;

    /// True when the service starts a task's agent on the plan it is given.
    async fn applies_routing_plan(&self) -> bool {
        false
    }

    // Version 2 methods.
    async fn task_show(&self, owner: &OwnerId, task: &str) -> Result<TaskDetail, BackendError>;
    async fn task_add(
        &self,
        owner: &OwnerId,
        space: &SpaceId,
        new: NewTask,
    ) -> Result<String, BackendError>;
    async fn task_mutate(
        &self,
        owner: &OwnerId,
        task: &str,
        change: TaskChange,
    ) -> Result<(), BackendError>;
    async fn task_evidence(
        &self,
        owner: &OwnerId,
        task: &str,
    ) -> Result<TaskEvidence, BackendError>;
    async fn stop(&self, owner: &OwnerId, chat: &ChatKey) -> Result<(), BackendError>;
    async fn send_with_options(
        &self,
        owner: &OwnerId,
        chat: &ChatKey,
        text: &str,
        options: SendOptions,
    ) -> Result<SendOutcome, BackendError>;
    async fn asks(&self, owner: &OwnerId) -> Result<Vec<Ask>, BackendError>;
    async fn answer_ask(
        &self,
        owner: &OwnerId,
        ask: &str,
        answer: AskAnswer,
    ) -> Result<(), BackendError>;
    async fn set_autopilot(
        &self,
        owner: &OwnerId,
        space: &SpaceId,
        on: bool,
    ) -> Result<(), BackendError>;
    async fn artifact_get(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
    ) -> Result<Recipe, BackendError>;
    async fn artifact_file(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
        name: &str,
    ) -> Result<ArtifactFile, BackendError>;
    async fn artifact_reply(
        &self,
        owner: &OwnerId,
        id: &str,
        version: u32,
        text: &str,
        block: Option<&str>,
    ) -> Result<(), BackendError>;

    // Version 3 methods.
    async fn task_delete(&self, owner: &OwnerId, task: &str) -> Result<(), BackendError>;
    async fn artifact_delete(&self, owner: &OwnerId, id: &str) -> Result<(), BackendError>;
}
