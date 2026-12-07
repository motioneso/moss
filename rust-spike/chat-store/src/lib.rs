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
