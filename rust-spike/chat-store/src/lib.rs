//! The owner's Main chat thread and its messages in Postgres (`app.chat_threads`,
//! `app.chat_messages`, `app.chat_module_notices`), written the way the old app writes them.
//!
//! Every function takes the client of an open data context, so the signed-in owner's row-level
//! security applies and each call joins the caller's transaction. Nothing here opens a
//! connection, commits or switches roles.
use chrono::{DateTime, Utc};
use serde_json::Value;
use tokio_postgres::{Client, Error};
use uuid::Uuid;

/// Notify channel for a module notice landing in Main.
pub const NOTICE_ARRIVAL_CHANNEL: &str = "moss_chat_module_notice_arrival";

/// The surface every Main thread lives on.
const SURFACE: &str = "drawer";

/// Takes the transaction-scoped lock Chat holds while it picks or creates the owner's thread.
/// Two writers for the same owner queue here, so only one can create the thread.
pub async fn lock_thread_selection(db: &Client) -> Result<(), Error> {
    db.execute(
        "SELECT pg_advisory_xact_lock(hashtextextended('chat:thread-selection:' || app.current_actor_user_id()::text || ':drawer', 0))",
        &[],
    )
    .await?;
    Ok(())
}

/// The owner's Main thread, if one exists.
pub async fn find_main(db: &Client) -> Result<Option<Uuid>, Error> {
    let row = db
        .query_opt(
            "SELECT id FROM app.chat_threads WHERE owner_user_id = app.current_actor_user_id() AND surface = 'drawer' AND is_main AND NOT incognito",
            &[],
        )
        .await?;
    Ok(row.map(|r| r.get(0)))
}

/// The owner's Main thread, created when none exists. Takes the thread-selection lock first, so
/// concurrent callers get the same thread. The lock lasts until the caller's transaction ends.
pub async fn ensure_main(db: &Client) -> Result<Uuid, Error> {
    lock_thread_selection(db).await?;
    if let Some(id) = find_main(db).await? {
        return Ok(id);
    }
    let id = Uuid::new_v4();
    db.execute(
        "INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
         VALUES ($1, app.current_actor_user_id(), 'Main', false, $2, true, to_timestamp(0))",
        &[&id, &SURFACE],
    )
    .await?;
    Ok(id)
}

/// Who wrote a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}
impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

/// Where a message is in its life. Stored messages are final.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Stored,
    Pending,
    Blocked,
    NoModel,
    Working,
    Error,
}
impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Stored => "stored",
            Status::Pending => "pending",
            Status::Blocked => "blocked",
            Status::NoModel => "no_model",
            Status::Working => "working",
            Status::Error => "error",
        }
    }
}

/// A message to store. `origin` goes into `model_metadata` (for example a notice or reminder
/// origin the chat screen reads); an empty object is stored when it is `None`. `tool_metadata`
/// defaults to an empty tool selection.
pub struct NewMessage<'a> {
    pub id: Uuid,
    pub thread: Uuid,
    pub role: Role,
    pub status: Status,
    pub body: &'a str,
    pub origin: Option<&'a Value>,
    pub tool_metadata: Option<&'a Value>,
    /// Stored as the creation time. The database clock is used when `None`.
    pub created_at: Option<DateTime<Utc>>,
}

/// Stores one message for the signed-in owner and returns its id.
pub async fn insert_message(db: &Client, message: &NewMessage<'_>) -> Result<Uuid, Error> {
    let empty = Value::Object(Default::default());
    let metadata = message.origin.unwrap_or(&empty);
    let default_tools = serde_json::json!({"selectedTools": []});
    let tools = message.tool_metadata.unwrap_or(&default_tools);
    db.execute(
        "INSERT INTO app.chat_messages (id, thread_id, owner_user_id, role, status, body, model_metadata, tool_metadata, created_at, updated_at)
         VALUES ($1, $2, app.current_actor_user_id(), $3::text::app.chat_message_role, $4::text::app.chat_message_status, $5, $6, $7,
                 COALESCE($8, now()), COALESCE($8, now()))",
        &[&message.id, &message.thread, &message.role.as_str(), &message.status.as_str(), &message.body, metadata, tools, &message.created_at],
    )
    .await?;
    Ok(message.id)
}

/// Stores an assistant message. Shorthand for `insert_message` with `Role::Assistant`.
pub async fn insert_assistant_message(
    db: &Client,
    thread: Uuid,
    id: Uuid,
    body: &str,
    origin: Option<&Value>,
    created_at: Option<DateTime<Utc>>,
) -> Result<Uuid, Error> {
    insert_message(db, &NewMessage { id, thread, role: Role::Assistant, status: Status::Stored, body, origin, tool_metadata: None, created_at }).await
}

/// One module notice, identified by its module, source and version.
pub struct Notice<'a> {
    pub module_id: &'a str,
    pub source_id: Uuid,
    pub source_version: &'a str,
    pub notice_kind: &'a str,
}

/// Whether the owner already has a receipt for this notice.
pub async fn notice_exists(db: &Client, notice: &Notice<'_>) -> Result<bool, Error> {
    let row = db
        .query_opt(
            "SELECT 1 FROM app.chat_module_notices WHERE owner_user_id = app.current_actor_user_id()
             AND module_id = $1 AND source_id = $2 AND source_version = $3 AND notice_kind = $4",
            &[&notice.module_id, &notice.source_id, &notice.source_version, &notice.notice_kind],
        )
        .await?;
    Ok(row.is_some())
}

/// Records a notice receipt that points at a thread and the message about to be stored. Insert
/// the receipt before the message; the message follows in the same transaction. Returns the
/// receipt id.
pub async fn insert_notice_receipt(db: &Client, notice: &Notice<'_>, thread: Uuid, message: Uuid) -> Result<Uuid, Error> {
    let id = Uuid::new_v4();
    db.execute(
        "INSERT INTO app.chat_module_notices (id, owner_user_id, module_id, source_id, source_version, notice_kind, thread_id, message_id, actions)
         VALUES ($1, app.current_actor_user_id(), $2, $3, $4, $5, $6, $7, '[]'::jsonb)",
        &[&id, &notice.module_id, &notice.source_id, &notice.source_version, &notice.notice_kind, &thread, &message],
    )
    .await?;
    Ok(id)
}

/// The origin block a notice message carries in `model_metadata`.
pub fn notice_origin(receipt: Uuid, notice: &Notice<'_>) -> Value {
    serde_json::json!({"origin": {"version": 1, "kind": "module_notice", "noticeId": receipt.to_string(), "moduleId": notice.module_id,
        "sourceId": notice.source_id.to_string(), "sourceVersion": notice.source_version, "noticeKind": notice.notice_kind, "actions": []}})
}

/// Tells live screens a message arrived. The payload carries ids only. Delivered when the
/// caller's transaction commits.
pub async fn notify_arrival(db: &Client, channel: &str, owner: Uuid, thread: Uuid, message: Uuid) -> Result<(), Error> {
    let payload = serde_json::json!({"actorUserId": owner.to_string(), "threadId": thread.to_string(), "messageId": message.to_string()}).to_string();
    db.execute("SELECT pg_notify($1, $2)", &[&channel, &payload]).await?;
    Ok(())
}

/// Text that must never become a conversation title (credentials, tokens, private keys).
/// Postgres regular expression, matched case-insensitively.
pub const SENSITIVE: &str = r#"\y(api[-_\s]?key|access[-_\s]?token|refresh[-_\s]?token|id[-_\s]?token|auth(?:orization)?[-_\s]?token|bearer\s+[a-z0-9._~+/=-]+|oauth|password|passwd|pwd|passphrase|client[-_\s]?secret|secret[-_\s]?key|secret|private[-_\s]?key|credit[-_\s]?card|bank[-_\s]?account|database[-_\s]?url)\y|(?:^|[\s;,"'`])(?:[A-Z0-9_]*(?:TOKEN|SECRET|PASSWORD|PASSWD|PWD|API_KEY|PRIVATE_KEY|DATABASE_URL))\s*[:=]|[a-z][a-z0-9+.-]*://[^/\s:@]+:[^/\s@]+@|-----BEGIN [A-Z ]*PRIVATE KEY-----|(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{8,}|(?:sk|ghp|github_pat|xox[baprs]|AKIA)[-_A-Za-z0-9]{8,}"#;

/// The title a conversation has until its first question names it.
pub const DEFAULT_TITLE: &str = "Conversation";

/// The note stored when a turn ends without a reply. Matches the old app's wording.
pub const INTERRUPTED_REPLY_TEXT: &str = "Moss was interrupted before finishing this reply. Anything it started may not have completed, so check before asking again.";

/// One thread in the owner's conversation list.
pub struct ThreadRow {
    pub id: Uuid,
    pub title: String,
    pub is_main: bool,
}

/// One message as the drawer shows it.
pub struct StoredMessage {
    pub id: Uuid,
    pub role: Role,
    pub body: String,
}

/// The activity stamp that sorts after every thread the owner has on the drawer surface.
const NEXT_ACTIVITY: &str = "greatest(clock_timestamp(), (SELECT max(last_active_at) + interval '1 microsecond' FROM app.chat_threads WHERE owner_user_id = app.current_actor_user_id() AND surface = 'drawer'))";

/// The thread the drawer shows: the owner's most recently active one, private chats aside.
pub async fn find_current(db: &Client) -> Result<Option<Uuid>, Error> {
    let row = db
        .query_opt(
            "SELECT id FROM app.chat_threads WHERE owner_user_id = app.current_actor_user_id() AND surface = 'drawer' AND NOT incognito ORDER BY last_active_at DESC, id LIMIT 1",
            &[],
        )
        .await?;
    Ok(row.map(|r| r.get(0)))
}

/// The thread the drawer shows, creating Main when the owner has no thread at all.
pub async fn ensure_current(db: &Client) -> Result<Uuid, Error> {
    lock_thread_selection(db).await?;
    match find_current(db).await? {
        Some(id) => Ok(id),
        None => ensure_main(db).await,
    }
}

/// Starts a side chat and makes it the current thread. Main is created first when missing,
/// so the new thread is never mistaken for it.
pub async fn open_side_chat(db: &Client) -> Result<Uuid, Error> {
    ensure_main(db).await?;
    let id = Uuid::new_v4();
    db.execute(
        &format!(
            "INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
             VALUES ($1, app.current_actor_user_id(), $2, false, 'drawer', false, {NEXT_ACTIVITY})"
        ),
        &[&id, &DEFAULT_TITLE],
    )
    .await?;
    Ok(id)
}

/// Makes one of the owner's threads the current one. False when it is not theirs.
pub async fn select_thread(db: &Client, thread: Uuid) -> Result<bool, Error> {
    lock_thread_selection(db).await?;
    let n = db
        .execute(
            &format!("UPDATE app.chat_threads SET last_active_at = {NEXT_ACTIVITY} WHERE id = $1 AND owner_user_id = app.current_actor_user_id() AND surface = 'drawer' AND NOT incognito"),
            &[&thread],
        )
        .await?;
    Ok(n > 0)
}

/// Refreshes a thread's activity after a turn, unless the owner has since switched to another
/// thread or started a new one. Does nothing when the thread is not the owner's.
pub async fn touch_if_current(db: &Client, thread: Uuid) -> Result<(), Error> {
    lock_thread_selection(db).await?;
    if find_current(db).await? == Some(thread) {
        db.execute(
            &format!("UPDATE app.chat_threads SET last_active_at = {NEXT_ACTIVITY} WHERE id = $1 AND owner_user_id = app.current_actor_user_id()"),
            &[&thread],
        )
        .await?;
    }
    Ok(())
}

/// Whether the thread is the owner's, on the drawer, and not private.
pub async fn owns_thread(db: &Client, thread: Uuid) -> Result<bool, Error> {
    Ok(db
        .query_opt(
            "SELECT 1 FROM app.chat_threads WHERE id = $1 AND owner_user_id = app.current_actor_user_id() AND surface = 'drawer' AND NOT incognito",
            &[&thread],
        )
        .await?
        .is_some())
}

/// The owner's conversations: Main first, then side chats newest first.
pub async fn list_threads(db: &Client, limit: i64) -> Result<Vec<ThreadRow>, Error> {
    let rows = db
        .query(
            "SELECT id, title, is_main FROM app.chat_threads WHERE owner_user_id = app.current_actor_user_id() AND surface = 'drawer' AND NOT incognito ORDER BY is_main DESC, last_active_at DESC, id LIMIT $1",
            &[&limit],
        )
        .await?;
    Ok(rows.iter().map(|r| ThreadRow { id: r.get(0), title: r.get(1), is_main: r.get(2) }).collect())
}

/// The messages the drawer shows for one of the owner's threads, oldest first. Like the old
/// app, every message shows except the empty action outcomes it hides, so imported chats read
/// the same.
pub async fn messages(db: &Client, thread: Uuid) -> Result<Vec<StoredMessage>, Error> {
    let rows = db
        .query(
            "SELECT id, role::text, body FROM app.chat_messages
              WHERE thread_id = $1 AND owner_user_id = app.current_actor_user_id()
                AND NOT COALESCE(body = '' AND role = 'assistant' AND status = 'stored' AND tool_metadata->'actionOutcomeOnly' = 'true'::jsonb AND tool_metadata->'actionOutcomeHidden' = 'true'::jsonb, false)
              ORDER BY created_at, CASE WHEN role = 'user' THEN 0 ELSE 1 END, id",
            &[&thread],
        )
        .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let role: String = r.get(1);
            StoredMessage { id: r.get(0), role: if role == "user" { Role::User } else { Role::Assistant }, body: r.get(2) }
        })
        .collect())
}

/// One turn the summary and the replay both count: a stored message, or the note an
/// interrupted reply left in its place.
pub struct CoverageTurn {
    pub id: Uuid,
    pub user: bool,
    pub body: String,
}

impl CoverageTurn {
    /// Rough size the old app uses: one token per four characters of `role: body`.
    pub fn tokens(&self) -> usize {
        let role = if self.user { "user" } else { "assistant" };
        (role.len() + 2 + self.body.chars().count()).div_ceil(4)
    }
}

/// A thread's rolling summary and the turns it counts, as the old app's replay reads them.
pub struct SummaryState {
    pub summary: Option<String>,
    pub frontier: Option<Uuid>,
    pub revision: i32,
    /// Every counted turn, oldest first.
    pub turns: Vec<CoverageTurn>,
}

impl SummaryState {
    /// The accepted summary and the turns after its frontier. A summary counts only with a
    /// revision, a non-blank text and a frontier turn that is still present. Otherwise there is
    /// no summary and every turn is uncovered, so a stale summary can never hide a turn.
    pub fn split(&self) -> (Option<&str>, &[CoverageTurn]) {
        let summary = self.summary.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let at = self.frontier.and_then(|f| self.turns.iter().position(|t| t.id == f));
        match (summary, at) {
            (Some(s), Some(i)) if self.revision >= 1 => (Some(s), &self.turns[i + 1..]),
            _ => (None, &self.turns[..]),
        }
    }
}

/// The summary state of one of the owner's drawer threads. `None` when the thread is not the
/// owner's or is private. The turn set and order match the summary job's, so a frontier the job
/// saved is always found here.
pub async fn summary_state(db: &Client, thread: Uuid) -> Result<Option<SummaryState>, Error> {
    let Some(head) = db
        .query_opt(
            "SELECT conversation_summary, summary_covered_through_message_id, summary_revision FROM app.chat_threads
              WHERE id = $1 AND owner_user_id = app.current_actor_user_id() AND surface = 'drawer' AND NOT incognito",
            &[&thread],
        )
        .await?
    else {
        return Ok(None);
    };
    let rows = db
        .query(
            "SELECT id, role::text, body FROM app.chat_messages
              WHERE thread_id = $1 AND owner_user_id = app.current_actor_user_id() AND role IN ('user','assistant')
                AND (status = 'stored'
                     OR (role = 'assistant' AND status = 'error' AND tool_metadata->'interruptedTurn' = 'true'::jsonb))
                AND NOT (body = '' AND role = 'assistant'
                         AND tool_metadata->'actionOutcomeOnly' = 'true'::jsonb
                         AND tool_metadata->'actionOutcomeHidden' = 'true'::jsonb)
              ORDER BY created_at, CASE WHEN role = 'user' THEN 0 ELSE 1 END, id",
            &[&thread],
        )
        .await?;
    Ok(Some(SummaryState {
        summary: head.get(0),
        frontier: head.get(1),
        revision: head.get(2),
        turns: rows.iter().map(|r| CoverageTurn { id: r.get(0), user: r.get::<_, String>(1) == "user", body: r.get(2) }).collect(),
    }))
}

/// Names a conversation after its first question, as the old app does: the first sentence,
/// capped at 60 characters. A title that looks like a credential is not used.
pub async fn name_from_first_question(db: &Client, thread: Uuid, question: &str) -> Result<(), Error> {
    let first = question.split(['.', '!', '?', '\n']).next().unwrap_or(question);
    let cleaned = first.split_whitespace().collect::<Vec<_>>().join(" ");
    let capped: String = if cleaned.chars().count() > 60 {
        format!("{}…", cleaned.chars().take(57).collect::<String>().trim_end())
    } else {
        cleaned
    };
    let mut chars = capped.chars();
    let title = match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => return Ok(()),
    };
    db.execute(
        "UPDATE app.chat_threads SET title = $2 WHERE id = $1 AND owner_user_id = app.current_actor_user_id() AND title = $3 AND NOT is_main AND $2 !~* $4",
        &[&thread, &title, &DEFAULT_TITLE, &SENSITIVE],
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod summary_tests {
    use super::*;

    fn state(summary: Option<&str>, frontier_at: Option<usize>, revision: i32, n: usize) -> SummaryState {
        let turns: Vec<CoverageTurn> =
            (0..n).map(|i| CoverageTurn { id: Uuid::from_u128(i as u128 + 1), user: i % 2 == 0, body: format!("t{i}") }).collect();
        SummaryState {
            summary: summary.map(str::to_owned),
            frontier: frontier_at.map(|i| turns[i].id),
            revision,
            turns,
        }
    }

    #[test]
    fn a_summary_hides_only_the_turns_up_to_its_frontier() {
        let s = state(Some("early"), Some(2), 1, 6);
        let (sum, rest) = s.split();
        assert_eq!(sum, Some("early"));
        assert_eq!(rest.iter().map(|t| t.body.as_str()).collect::<Vec<_>>(), ["t3", "t4", "t5"]);
    }

    #[test]
    fn a_summary_without_revision_text_or_frontier_is_ignored() {
        for s in [
            state(Some("x"), Some(2), 0, 6),
            state(Some("  "), Some(2), 1, 6),
            state(None, Some(2), 1, 6),
            state(Some("x"), None, 1, 6),
        ] {
            let (sum, rest) = s.split();
            assert!(sum.is_none());
            assert_eq!(rest.len(), 6);
        }
        let mut gone = state(Some("x"), Some(2), 1, 6);
        gone.frontier = Some(Uuid::from_u128(999));
        assert_eq!(gone.split().1.len(), 6);
    }

    #[test]
    fn a_turn_costs_its_role_label_and_text() {
        let t = CoverageTurn { id: Uuid::nil(), user: true, body: "abcdefgh".into() };
        assert_eq!(t.tokens(), ("user: ".len() + 8).div_ceil(4));
    }
}
